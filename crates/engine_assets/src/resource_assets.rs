//! Standalone texture/material formats; leaf image reads stay on the current loader worker.
use crate::{
    AssetId, AssetRequest, Decoded, LoadContext, MaterialData, SamplerSettings,
    SharedCpuAllocation, TextureBinding, TextureData, shared::SharedAssets,
};
use serde::{Deserialize, Serialize};
use std::{fs::File, io::Read, sync::Arc};
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureColorSpace {
    #[default]
    Srgb,
    Linear,
}
#[derive(Clone, Debug)]
pub struct TextureAsset {
    pub image: Arc<TextureData>,
    pub color_space: TextureColorSpace,
}
#[derive(Clone, Debug)]
pub struct MaterialAsset {
    pub material: Arc<MaterialData>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceReference {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<AssetId>,
}
impl ResourceReference {
    pub fn request(&self) -> AssetRequest {
        match self.id {
            Some(id) => AssetRequest::Id {
                id,
                path_hint: self.path.clone(),
            },
            None => self.path.clone().into(),
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextureSource {
    pub asset: ResourceReference,
    #[serde(default)]
    pub tex_coord: u32,
    #[serde(default)]
    pub sampler: SamplerSettings,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MaterialDocument {
    pub version: u32,
    pub base_color_factor: [f32; 4],
    pub base_color_texture: Option<TextureSource>,
    pub alpha_mode: crate::AlphaMode,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    pub emissive_factor: [f32; 3],
    pub emissive_texture: Option<TextureSource>,
    pub metallic_factor: f32,
    pub roughness_factor: f32,
    pub metallic_roughness_texture: Option<TextureSource>,
    pub normal_texture: Option<TextureSource>,
    pub normal_scale: f32,
    pub occlusion_texture: Option<TextureSource>,
    pub occlusion_strength: f32,
}
impl Default for MaterialDocument {
    fn default() -> Self {
        Self {
            version: 1,
            base_color_factor: [1.; 4],
            base_color_texture: None,
            alpha_mode: Default::default(),
            alpha_cutoff: 0.5,
            double_sided: false,
            emissive_factor: [0.; 3],
            emissive_texture: None,
            metallic_factor: 1.,
            roughness_factor: 1.,
            metallic_roughness_texture: None,
            normal_texture: None,
            normal_scale: 1.,
            occlusion_texture: None,
            occlusion_strength: 1.,
        }
    }
}
fn read_bounded(path: &std::path::Path, limit: usize) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err(format!("{} input exceeds {limit} bytes", path.display()));
    }
    Ok(bytes)
}
fn image(
    context: &LoadContext,
    request: AssetRequest,
    cache: &SharedAssets,
    limit: usize,
) -> Result<(Arc<TextureData>, Option<TextureColorSpace>), String> {
    let virtual_path = context.resolve(request)?;
    if context.root.is_packed() {
        if context
            .root
            .resource_kind(virtual_path.as_str())
            .map_err(|e| e.to_string())?
            .is_some_and(|k| k != crate::pack::PackKind::Texture)
        {
            return Err("packed resource is not a texture".into());
        }
        let bytes = context
            .root
            .read_view(
                virtual_path.as_str(),
                limit.min(crate::DDS_INPUT_LIMIT) as u64,
            )
            .map_err(|e| e.to_string())?;
        let (data, space) = decode_image_bytes(&bytes, true, limit)?;
        return Ok((cache.image(Arc::new(data))?, space));
    }
    let path = context
        .root
        .resolve(virtual_path.as_str())
        .map_err(|e| e.to_string())?;
    let is_dds = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("dds"));
    let bytes = read_bounded(
        &path,
        limit.min(if is_dds {
            crate::DDS_INPUT_LIMIT
        } else {
            64 * 1024 * 1024
        }),
    )?;
    let (image, space) = decode_image_bytes(&bytes, is_dds, limit)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((cache.image(Arc::new(image))?, space))
}
pub(crate) fn decode_image_bytes(
    bytes: &[u8],
    dds: bool,
    limit: usize,
) -> Result<(TextureData, Option<TextureColorSpace>), String> {
    if dds || bytes.starts_with(b"DDS ") {
        if bytes.len() > crate::DDS_INPUT_LIMIT {
            return Err("DDS input exceeds limit".into());
        }
        let d = crate::DdsTexture::parse(bytes, limit)?;
        Ok((d.to_rgba8(limit)?, Some(d.color_space)))
    } else {
        if bytes.len() > crate::image_decode::MAX_IMAGE_INPUT {
            return Err("image input exceeds limit".into());
        }
        Ok((crate::image_decode::rgba8(bytes, None, limit, false)?, None))
    }
}
pub(crate) fn texture(
    context: LoadContext,
    cache: &SharedAssets,
    limit: usize,
) -> Result<Decoded<TextureAsset>, String> {
    let requested_space = match context
        .metadata
        .as_ref()
        .and_then(|m| m.settings.get("color_space"))
    {
        Some(v) => Some(
            serde_json::from_value(v.clone())
                .map_err(|e| format!("invalid texture color_space: {e}"))?,
        ),
        None => None,
    };
    let (image, header_space) =
        if let Some(bytes) = context.cooked_bytes(crate::CookAssetKind::Texture, limit)? {
            let (data, space) = decode_image_bytes(&bytes, true, limit)?;
            (cache.image(Arc::new(data))?, space)
        } else {
            image(&context, context.path.as_str().into(), cache, limit)?
        };
    let color_space = requested_space.or(header_space).unwrap_or_default();
    let shared = SharedCpuAllocation::image(&image);
    let bytes = shared.bytes;
    let upload = image.upload_bytes();
    Ok(Decoded::new(
        TextureAsset { image, color_space },
        size_of::<TextureAsset>() + bytes,
        upload,
    )
    .with_shared_cpu(vec![shared]))
}
pub(crate) fn material(
    context: LoadContext,
    cache: &SharedAssets,
    limit: usize,
) -> Result<Decoded<MaterialAsset>, String> {
    if let Some(bytes) = context.cooked_bytes(crate::CookAssetKind::Material, limit)? {
        let data = crate::material_codec::decode_material(&bytes, limit)?;
        return material_result((*data).clone(), cache);
    }
    if context.root.is_packed() {
        if context
            .root
            .resource_kind(context.path.as_str())
            .map_err(|e| e.to_string())?
            .is_some_and(|k| k != crate::pack::PackKind::Material)
        {
            return Err("packed resource is not a material".into());
        }
        let bytes = context
            .root
            .read_view(context.path.as_str(), limit as u64)
            .map_err(|e| e.to_string())?;
        let data = crate::material_codec::decode_material(&bytes, limit)?;
        return material_result((*data).clone(), cache);
    }
    let path = context
        .root
        .resolve(context.path.as_str())
        .map_err(|e| e.to_string())?;
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("ubemat"))
    {
        let data = crate::material_codec::decode_material(&read_bounded(&path, limit)?, limit)?;
        return material_result((*data).clone(), cache);
    }
    let doc: MaterialDocument = serde_json::from_slice(&read_bounded(&path, 64 * 1024)?)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let mut leaves = std::collections::HashMap::new();
    let mut remaining = limit.saturating_sub(material_reserve());
    let data = material_document(doc, |reference| {
        let path = context.resolve(reference.request())?;
        if let Some(image) = leaves.get(path.as_str()) {
            return Ok(Arc::clone(image));
        }
        let (image, _) = image(&context, path.as_str().into(), cache, remaining)?;
        remaining = remaining
            .checked_sub(image.stored_pixel_and_block_bytes())
            .ok_or("material images exceed remaining limit")?;
        leaves.insert(path.as_str().to_owned(), image.clone());
        Ok(image)
    })?;
    material_result(data, cache)
}
fn material_result(
    data: MaterialData,
    cache: &SharedAssets,
) -> Result<Decoded<MaterialAsset>, String> {
    let material = cache.material(data)?;
    let shared = SharedCpuAllocation::material(&material);
    let cpu = size_of::<MaterialAsset>() + shared.iter().map(|a| a.bytes).sum::<usize>();
    let upload = material_upload_bytes(&material);
    Ok(Decoded::new(MaterialAsset { material }, cpu, upload).with_shared_cpu(shared))
}
pub(crate) fn material_reserve() -> usize {
    size_of::<MaterialAsset>()
        + size_of::<MaterialData>()
        + 2 * size_of::<usize>()
        + 5 * (size_of::<TextureData>() + 2 * size_of::<usize>())
}
pub(crate) fn material_document(
    doc: MaterialDocument,
    mut load: impl FnMut(&ResourceReference) -> Result<Arc<TextureData>, String>,
) -> Result<MaterialData, String> {
    if doc.version != 1 {
        return Err(format!("unsupported material version {}", doc.version));
    }
    let mut slot = |s: Option<TextureSource>| -> Result<Option<TextureBinding>, String> {
        s.map(|s| {
            Ok(TextureBinding {
                image: load(&s.asset)?,
                tex_coord: s.tex_coord,
                sampler: s.sampler,
            })
        })
        .transpose()
    };
    let data = MaterialData {
        base_color_factor: doc.base_color_factor,
        base_color_texture: slot(doc.base_color_texture)?,
        alpha_mode: doc.alpha_mode,
        alpha_cutoff: doc.alpha_cutoff,
        double_sided: doc.double_sided,
        emissive_factor: doc.emissive_factor,
        emissive_texture: slot(doc.emissive_texture)?,
        metallic_factor: doc.metallic_factor,
        roughness_factor: doc.roughness_factor,
        metallic_roughness_texture: slot(doc.metallic_roughness_texture)?,
        normal_texture: slot(doc.normal_texture)?,
        normal_scale: doc.normal_scale,
        occlusion_texture: slot(doc.occlusion_texture)?,
        occlusion_strength: doc.occlusion_strength,
    };
    data.validate()?;
    Ok(data)
}
pub fn material_upload_bytes(material: &MaterialData) -> usize {
    let mut seen = std::collections::HashSet::new();
    crate::MATERIAL_UNIFORM_BYTES
        + material
            .gpu_textures()
            .iter()
            .filter(|(t, space)| seen.insert((Arc::as_ptr(&t.image), *space)))
            .map(|(t, _)| t.image.upload_bytes())
            .sum::<usize>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        AssetKey, AssetPayload, AssetRegistry, AssetRoot, AssetServer, AssetServerConfig,
        AssetState, AssetUploader, ResidentAsset, UploadAllowance, UploadStep,
    };
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
        time::{Duration, Instant},
    };
    struct Fixture {
        dir: PathBuf,
        root: AssetRoot,
    }
    impl Fixture {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let dir = std::env::temp_dir().join(format!(
                "ube-resource-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            let dir = fs::canonicalize(dir).unwrap();
            let root = AssetRoot::select(Some(&dir), None, &dir, &dir).unwrap();
            image::save_buffer_with_format(
                dir.join("shared.png"),
                &[255; 16],
                2,
                2,
                image::ColorType::Rgba8,
                image::ImageFormat::Png,
            )
            .unwrap();
            Self { dir, root }
        }
        fn server(&self, limit: usize) -> AssetServer {
            AssetServer::new(
                self.root.clone(),
                AssetRegistry::scan_legacy(&self.root).unwrap(),
                AssetServerConfig {
                    cache_bytes: 0,
                    max_decoded_bytes: limit,
                    ..Default::default()
                },
            )
            .unwrap()
        }
        fn write(&self, path: &str, doc: serde_json::Value) {
            fs::write(self.dir.join(path), serde_json::to_vec(&doc).unwrap()).unwrap();
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let temp = fs::canonicalize(std::env::temp_dir()).unwrap();
            if self.dir.parent() == Some(temp.as_path())
                && self
                    .dir
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("ube-resource-")
            {
                let _ = fs::remove_dir_all(&self.dir);
            }
        }
    }
    struct CpuAcceptance;
    impl AssetUploader for CpuAcceptance {
        fn step(
            &mut self,
            _: AssetKey,
            p: &AssetPayload,
            a: UploadAllowance,
        ) -> Result<UploadStep, String> {
            assert!(p.upload_bytes <= a.bytes);
            Ok(UploadStep {
                bytes: p.upload_bytes,
                reused_bytes: 0,
                pending_gpu_bytes: 0,
                ready: Some(ResidentAsset {
                    token: 1,
                    gpu_bytes: 0,
                }),
            })
        }
        fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {}
    }
    fn finish<T>(s: &mut AssetServer, h: &crate::Handle<T>) {
        let end = Instant::now() + Duration::from_secs(3);
        while s.state(h) == Some(AssetState::Pending) {
            assert!(Instant::now() < end);
            s.commit(Default::default(), &mut CpuAcceptance);
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    #[test]
    fn actual_workers_resolve_ids_share_typed_image_data_and_release_final_owner() {
        let f = Fixture::new();
        crate::create_metadata(&f.root, &["shared.png".into()]).unwrap();
        let registry = AssetRegistry::scan_legacy(&f.root).unwrap();
        let id = registry.metadata("shared.png").unwrap().unwrap().id;
        f.write("surface.material.json",serde_json::json!({"version":1,"base_color_texture":{"asset":{"id":id,"path":"wrong-hint.png"}},"emissive_texture":{"asset":{"path":"shared.png"}}}));
        crate::create_metadata(&f.root, &["surface.material.json".into()]).unwrap();
        assert_eq!(
            AssetRegistry::scan_legacy(&f.root)
                .unwrap()
                .metadata("surface.material.json")
                .unwrap()
                .unwrap()
                .importer,
            "material"
        );
        let mut s = f.server(4096);
        let t = s.load::<TextureAsset>("shared.png");
        let m = s.load::<MaterialAsset>("surface.material.json");
        finish(&mut s, &t);
        finish(&mut s, &m);
        assert_eq!(s.state(&m), Some(AssetState::Ready));
        let image = s.with_ready(&t, |t| t.image.clone()).unwrap();
        let weak = Arc::downgrade(&image);
        s.with_ready(&m, |m| {
            assert!(Arc::ptr_eq(
                &image,
                &m.material.base_color_texture.as_ref().unwrap().image
            ));
            assert!(Arc::ptr_eq(
                &image,
                &m.material.emissive_texture.as_ref().unwrap().image
            ));
        })
        .unwrap();
        assert_ne!(s.decode_thread(&t), Some(std::thread::current().id()));
        assert_ne!(s.decode_thread(&m), Some(std::thread::current().id()));
        let before = s.stats().cpu_bytes;
        drop(t);
        s.commit(Default::default(), &mut CpuAcceptance);
        assert_eq!(before - s.stats().cpu_bytes, size_of::<TextureAsset>());
        drop(image);
        assert!(weak.upgrade().is_some());
        drop(m);
        s.commit(Default::default(), &mut CpuAcceptance);
        assert_eq!(s.stats().cpu_bytes, 0);
        assert!(weak.upgrade().is_none());
    }
    #[test]
    fn malformed_version_unknown_field_escape_and_image_budget_fail_without_ready_data() {
        let f = Fixture::new();
        for (name, doc) in [
            ("version", serde_json::json!({"version":2})),
            ("unknown", serde_json::json!({"version":1,"typo":true})),
            (
                "escape",
                serde_json::json!({"version":1,"base_color_texture":{"asset":{"path":"../escape.png"}}}),
            ),
            (
                "uv",
                serde_json::json!({"version":1,"base_color_texture":{"asset":{"path":"shared.png"},"tex_coord":2}}),
            ),
        ] {
            f.write(&format!("{name}.material.json"), doc);
        }
        image::save_buffer_with_format(
            f.dir.join("large.png"),
            &vec![255; 100 * 100 * 4],
            100,
            100,
            image::ColorType::Rgba8,
            image::ImageFormat::Png,
        )
        .unwrap();
        fs::write(f.dir.join("bad.png"), b"not png").unwrap();
        fs::write(f.dir.join("large.material.json"), vec![b' '; 65537]).unwrap();
        let mut s = f.server(4096);
        for name in ["version", "unknown", "escape", "uv", "large"] {
            let h = s.load::<MaterialAsset>(format!("{name}.material.json"));
            finish(&mut s, &h);
            assert!(matches!(s.state(&h), Some(AssetState::Failed(_))), "{name}");
            assert!(s.with_ready(&h, |_| ()).is_none());
        }
        for name in ["large.png", "bad.png"] {
            let h = s.load::<TextureAsset>(name);
            finish(&mut s, &h);
            assert!(matches!(s.state(&h), Some(AssetState::Failed(_))));
        }
    }
    #[test]
    fn jpeg_and_explicit_linear_color_space_use_same_scoped_loader() {
        let f = Fixture::new();
        image::save_buffer_with_format(
            f.dir.join("sample.jpg"),
            &[100; 12],
            2,
            2,
            image::ColorType::Rgb8,
            image::ImageFormat::Jpeg,
        )
        .unwrap();
        crate::create_metadata(&f.root, &["sample.jpg".into()]).unwrap();
        let path = f.dir.join("sample.jpg.meta");
        let mut m: crate::AssetMetadata =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        m.settings
            .insert("color_space".into(), serde_json::json!("linear"));
        fs::write(path, serde_json::to_vec(&m).unwrap()).unwrap();
        let mut s = f.server(4096);
        let h = s.load::<TextureAsset>("sample.jpg");
        finish(&mut s, &h);
        s.with_ready(&h, |t| {
            assert_eq!(t.color_space, TextureColorSpace::Linear);
            assert_eq!(
                (t.image.width, t.image.height, t.image.rgba8.len()),
                (2, 2, 16)
            );
        })
        .unwrap();
    }
}
