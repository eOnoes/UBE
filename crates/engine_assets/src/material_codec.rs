//! Standalone material runtime resource; shares the exact bounded model image/material tables.
#[cfg(all(test, feature = "material-cook"))]
#[path = "material_codec_tests.rs"]
mod tests;
use crate::{
    MaterialData,
    resource_codec::{ImageRecord, MaterialRecord, Reader},
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
const MAGIC: &[u8; 8] = b"UBEMAT\0\0";
const HEADER: usize = 88;
const META_LIMIT: usize = 1024 * 1024;
const HARD_LIMIT: usize = 512 * 1024 * 1024;
pub const MATERIAL_COOK_VERSION: &str = "ube-material-1/materials-1/dual-mips-1/id-references-1";
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    materials: Vec<MaterialRecord>,
    images: Vec<ImageRecord>,
}
pub fn decode_material(bytes: &[u8], limit: usize) -> Result<Arc<MaterialData>, String> {
    if limit > HARD_LIMIT || bytes.len() > limit || bytes.len() < HEADER || &bytes[..8] != MAGIC {
        return Err("invalid/oversized cooked material header".into());
    }
    let mut head = Reader {
        bytes: &bytes[8..24],
        offset: 0,
    };
    if head.word()? != 1 {
        return Err("unsupported cooked material version".into());
    }
    let meta = head.word()? as usize;
    let size = u64::from_le_bytes(head.take(8)?.try_into().map_err(|_| "material size")?);
    if meta > META_LIMIT || size > limit as u64 {
        return Err("cooked material section exceeds limit".into());
    }
    let end = HEADER
        .checked_add(meta)
        .and_then(|n| n.checked_add(size as usize))
        .ok_or("material offset overflow")?;
    if end != bytes.len()
        || crate::cook_cache::content_hash(&bytes[HEADER..]).as_bytes() != &bytes[24..88]
    {
        return Err("cooked material size/hash mismatch".into());
    }
    let m: Manifest =
        serde_json::from_slice(&bytes[HEADER..HEADER + meta]).map_err(|e| e.to_string())?;
    if m.materials.len() != 1 || m.images.len() > 5 {
        return Err("cooked material table count exceeds limit".into());
    }
    let mut materials = crate::resource_codec::decode_resources(
        &m.images,
        m.materials,
        &bytes[HEADER + meta..],
        limit,
    )?;
    materials
        .pop()
        .ok_or_else(|| "missing cooked material".into())
}
#[cfg(feature = "material-cook")]
pub fn encode_material(material: Arc<MaterialData>, limit: usize) -> Result<Vec<u8>, String> {
    use crate::resource_codec::Writer;
    if !(HEADER..=HARD_LIMIT).contains(&limit) {
        return Err("invalid material cook limit".into());
    }
    let retained = crate::SharedCpuAllocation::material(&material)
        .iter()
        .map(|a| a.bytes)
        .sum::<usize>();
    if retained > limit {
        return Err("material retained data exceeds limit".into());
    }
    let resource = crate::resource_codec::encode_resources(&[material], limit)?;
    let mut meta = Writer {
        bytes: Vec::new(),
        limit: META_LIMIT,
    };
    serde_json::to_writer(
        &mut meta,
        &Manifest {
            materials: resource.materials,
            images: resource.images,
        },
    )
    .map_err(|e| e.to_string())?;
    let mut out = Writer {
        bytes: Vec::new(),
        limit,
    };
    out.push(MAGIC)?;
    out.word(1)?;
    out.word(meta.bytes.len() as u32)?;
    out.push(&(resource.bytes.len() as u64).to_le_bytes())?;
    out.push(&[0; 64])?;
    out.push(&meta.bytes)?;
    out.push(&resource.bytes)?;
    let hash = crate::cook_cache::content_hash(&out.bytes[HEADER..]);
    out.bytes[24..88].copy_from_slice(hash.as_bytes());
    decode_material(&out.bytes, limit)?;
    Ok(out.bytes)
}
#[cfg(feature = "material-cook")]
pub fn cook_material(
    snapshot: &crate::cook_cache::CookSnapshot,
    limit: usize,
) -> Result<Vec<u8>, String> {
    if !snapshot
        .recipe()
        .options
        .as_object()
        .is_some_and(|o| o.is_empty())
    {
        return Err("unsupported material cook options; expected an empty object".into());
    }
    if snapshot.source_bytes().len() > 64 * 1024 || limit > HARD_LIMIT {
        return Err("material source/limit exceeds bounds".into());
    }
    let doc: crate::MaterialDocument =
        serde_json::from_slice(snapshot.source_bytes()).map_err(|e| e.to_string())?;
    let cache = crate::shared::SharedAssets::default();
    let mut leaves = std::collections::HashMap::new();
    let mut remaining = limit.saturating_sub(crate::resource_assets::material_reserve());
    let material = crate::resource_assets::material_document(doc, |reference| {
        let path = snapshot
            .reference_path(&snapshot.recipe().source, reference)
            .ok_or("material reference was not captured")?;
        if let Some(image) = leaves.get(path) {
            return Ok(Arc::clone(image));
        }
        let bytes = snapshot
            .input(path)
            .ok_or("captured material image missing")?;
        let (image, _) = crate::resource_assets::decode_image_bytes(
            bytes,
            path.to_ascii_lowercase().ends_with(".dds"),
            remaining,
        )?;
        remaining = remaining
            .checked_sub(image.stored_pixel_and_block_bytes())
            .ok_or("material images exceed remaining limit")?;
        let image = cache.image(Arc::new(image))?;
        leaves.insert(path.to_owned(), image.clone());
        Ok(image)
    })?;
    encode_material(Arc::new(material), limit)
}
