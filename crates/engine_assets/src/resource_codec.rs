//! Shared bounded material/image tables for static model and standalone material runtime payloads.
use crate::{
    AlphaMode, DdsFormat, MaterialData, SamplerSettings, TextureBinding, TextureColorSpace,
    TextureData, TextureMip,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ImageRecord {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) mips: usize,
    pub(crate) compressed: Option<(DdsFormat, TextureColorSpace)>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BindingRecord {
    pub(crate) image: usize,
    pub(crate) tex_coord: u32,
    pub(crate) sampler: SamplerSettings,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct MaterialRecord {
    pub(crate) base: [f32; 4],
    pub(crate) alpha: AlphaMode,
    pub(crate) cutoff: f32,
    pub(crate) double_sided: bool,
    pub(crate) emissive: [f32; 3],
    pub(crate) metallic: f32,
    pub(crate) roughness: f32,
    pub(crate) normal_scale: f32,
    pub(crate) occlusion_strength: f32,
    pub(crate) textures: [Option<BindingRecord>; 5],
}
#[cfg(any(feature = "model-cook", feature = "material-cook"))]
fn slots(m: &MaterialData) -> [Option<&TextureBinding>; 5] {
    [
        m.base_color_texture.as_ref(),
        m.emissive_texture.as_ref(),
        m.metallic_roughness_texture.as_ref(),
        m.normal_texture.as_ref(),
        m.occlusion_texture.as_ref(),
    ]
}
#[cfg(any(feature = "model-cook", feature = "material-cook"))]
pub(crate) struct Writer {
    pub(crate) bytes: Vec<u8>,
    pub(crate) limit: usize,
}
#[cfg(any(feature = "model-cook", feature = "material-cook"))]
impl std::io::Write for Writer {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if self
            .bytes
            .len()
            .checked_add(b.len())
            .is_none_or(|n| n > self.limit)
        {
            return Err(std::io::Error::other("model output exceeds limit"));
        }
        self.bytes.extend_from_slice(b);
        Ok(b.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
#[cfg(any(feature = "model-cook", feature = "material-cook"))]
impl Writer {
    pub(crate) fn push(&mut self, b: &[u8]) -> Result<(), String> {
        std::io::Write::write_all(self, b).map_err(|e| e.to_string())
    }
    pub(crate) fn word(&mut self, n: u32) -> Result<(), String> {
        self.push(&n.to_le_bytes())
    }
}
pub(crate) struct Reader<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) offset: usize,
}
impl<'a> Reader<'a> {
    pub(crate) fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let end = self.offset.checked_add(n).ok_or("model offset overflow")?;
        let b = self
            .bytes
            .get(self.offset..end)
            .ok_or("truncated model payload")?;
        self.offset = end;
        Ok(b)
    }
    pub(crate) fn word(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().map_err(|_| "model word")?,
        ))
    }
    pub(crate) fn float(&mut self) -> Result<f32, String> {
        Ok(f32::from_bits(self.word()?))
    }
}
pub(crate) fn image_layout(r: &ImageRecord) -> Result<usize, String> {
    if r.width == 0 || r.height == 0 || r.width > 16384 || r.height > 16384 {
        return Err("invalid cooked image dimensions".into());
    }
    let levels = (u32::BITS - r.width.max(r.height).leading_zeros()) as usize;
    if r.mips != 0 && (r.mips >= levels || r.mips + 1 != levels) {
        return Err("incomplete cooked image mip chain".into());
    }
    if let Some((format, space)) = r.compressed
        && (format == DdsFormat::Rgba8
            || !r.width.is_multiple_of(4)
            || !r.height.is_multiple_of(4)
            || r.mips + 1 != levels
            || (format != DdsFormat::Bc7 && space != TextureColorSpace::Linear))
    {
        return Err("invalid cooked compressed representation".into());
    }
    let mut bytes = r.width as usize * r.height as usize * 4;
    let (mut w, mut h) = (r.width, r.height);
    for level in 0..=r.mips {
        if level > 0 {
            bytes += w as usize * h as usize * 8;
        }
        if let Some((format, _)) = r.compressed {
            bytes += w.div_ceil(4) as usize
                * h.div_ceil(4) as usize
                * if format == DdsFormat::Bc4 { 8 } else { 16 };
        }
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    Ok(bytes)
}
pub(crate) fn decode_resources(
    image_records: &[ImageRecord],
    material_records: Vec<MaterialRecord>,
    payload: &[u8],
    limit: usize,
) -> Result<Vec<Arc<MaterialData>>, String> {
    if image_records.len() > 4096
        || material_records.len() > 100000
        || limit > 512 * 1024 * 1024
        || payload.len() > limit
    {
        return Err("resource table exceeds limit".into());
    }
    let mut expected = 0usize;
    for image in image_records {
        expected = expected
            .checked_add(image_layout(image)?)
            .ok_or("resource size overflow")?;
    }
    if expected != payload.len() {
        return Err("resource image section layout mismatch".into());
    }
    let mut data = Reader {
        bytes: payload,
        offset: 0,
    };
    let mut images = Vec::new();
    for i in image_records {
        let rgba8 = data
            .take(i.width as usize * i.height as usize * 4)?
            .to_vec();
        let mut mips = Vec::new();
        let (mut w, mut h) = (i.width, i.height);
        for _ in 0..i.mips {
            w = (w / 2).max(1);
            h = (h / 2).max(1);
            let n = w as usize * h as usize * 4;
            mips.push(TextureMip {
                width: w,
                height: h,
                srgb: data.take(n)?.to_vec(),
                linear: data.take(n)?.to_vec(),
            });
        }
        let compressed = if let Some((format, color_space)) = i.compressed {
            let (mut w, mut h) = (i.width, i.height);
            let mut levels = Vec::new();
            for _ in 0..=i.mips {
                let n = w.div_ceil(4) as usize
                    * h.div_ceil(4) as usize
                    * if format == DdsFormat::Bc4 { 8 } else { 16 };
                let blocks = data.take(n)?.to_vec();
                if format == DdsFormat::Bc7 && blocks.as_chunks::<16>().0.iter().any(|b| b[0] == 0)
                {
                    return Err("reserved cooked BC7 block mode".into());
                }
                levels.push(blocks);
                w = (w / 2).max(1);
                h = (h / 2).max(1);
            }
            Some(crate::CompressedTexture {
                format,
                color_space,
                width: i.width,
                height: i.height,
                levels,
            })
        } else {
            None
        };
        let image = TextureData {
            width: i.width,
            height: i.height,
            rgba8,
            mips,
            compressed,
        };
        image.validate()?;
        images.push(Arc::new(image));
    }
    let mut materials = Vec::new();
    for mat in material_records {
        let mut textures = Vec::new();
        for slot in mat.textures {
            textures.push(
                slot.map(|s| {
                    Ok::<_, String>(TextureBinding {
                        image: images
                            .get(s.image)
                            .ok_or("cooked image reference out of range")?
                            .clone(),
                        tex_coord: s.tex_coord,
                        sampler: s.sampler,
                    })
                })
                .transpose()?,
            );
        }
        let material = MaterialData {
            base_color_factor: mat.base,
            alpha_mode: mat.alpha,
            alpha_cutoff: mat.cutoff,
            double_sided: mat.double_sided,
            emissive_factor: mat.emissive,
            metallic_factor: mat.metallic,
            roughness_factor: mat.roughness,
            normal_scale: mat.normal_scale,
            occlusion_strength: mat.occlusion_strength,
            base_color_texture: textures[0].take(),
            emissive_texture: textures[1].take(),
            metallic_roughness_texture: textures[2].take(),
            normal_texture: textures[3].take(),
            occlusion_texture: textures[4].take(),
        };
        material.validate()?;
        materials.push(Arc::new(material));
    }
    Ok(materials)
}
#[cfg(any(feature = "model-cook", feature = "material-cook"))]
pub(crate) struct EncodedResources {
    pub(crate) materials: Vec<MaterialRecord>,
    pub(crate) images: Vec<ImageRecord>,
    pub(crate) bytes: Vec<u8>,
}
#[cfg(any(feature = "model-cook", feature = "material-cook"))]
pub(crate) fn encode_resources(
    materials: &[Arc<MaterialData>],
    limit: usize,
) -> Result<EncodedResources, String> {
    if materials.len() > 100000 || limit > 512 * 1024 * 1024 {
        return Err("resource encoding limit exceeded".into());
    }
    let mut images = std::collections::HashMap::new();
    let mut image_data = Vec::new();
    let mut out_materials = Vec::new();
    let mut out_images = Vec::new();
    for material in materials {
        material.validate()?;
        let mut refs = Vec::new();
        for slot in slots(material) {
            refs.push(if let Some(t) = slot {
                let key = Arc::as_ptr(&t.image) as usize;
                let id = if let Some(&i) = images.get(&key) {
                    i
                } else {
                    t.image.validate()?;
                    if image_data.len() >= 4096 {
                        return Err("resource image count exceeds limit before retention".into());
                    }
                    let id = image_data.len();
                    images.insert(key, id);
                    image_data.push(t.image.clone());
                    let c = t
                        .image
                        .compressed
                        .as_ref()
                        .map(|c| (c.format(), c.color_space()));
                    out_images.push(ImageRecord {
                        width: t.image.width,
                        height: t.image.height,
                        mips: t.image.mips.len(),
                        compressed: c,
                    });
                    id
                };
                Some(BindingRecord {
                    image: id,
                    tex_coord: t.tex_coord,
                    sampler: t.sampler,
                })
            } else {
                None
            });
        }
        let m = &material;
        out_materials.push(MaterialRecord {
            base: m.base_color_factor,
            alpha: m.alpha_mode,
            cutoff: m.alpha_cutoff,
            double_sided: m.double_sided,
            emissive: m.emissive_factor,
            metallic: m.metallic_factor,
            roughness: m.roughness_factor,
            normal_scale: m.normal_scale,
            occlusion_strength: m.occlusion_strength,
            textures: refs.try_into().map_err(|_| "material slot count")?,
        });
    }
    if out_images.len() > 4096 {
        return Err("resource image count exceeds limit".into());
    }
    for image in &out_images {
        image_layout(image)?;
    }
    let mut image_bytes = Writer {
        bytes: Vec::new(),
        limit,
    };
    for t in &image_data {
        image_bytes.push(&t.rgba8)?;
        for mip in &t.mips {
            image_bytes.push(&mip.srgb)?;
            image_bytes.push(&mip.linear)?;
        }
        if let Some(c) = &t.compressed {
            for level in 0..c.level_count() {
                image_bytes.push(c.level(level).ok_or("missing compressed mip")?)?;
            }
        }
    }
    Ok(EncodedResources {
        materials: out_materials,
        images: out_images,
        bytes: image_bytes.bytes,
    })
}
