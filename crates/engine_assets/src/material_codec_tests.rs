use super::*;
use crate::{
    AssetKey, AssetPayload, AssetRegistry, AssetRoot, AssetServer, AssetServerConfig, AssetState,
    AssetUploader, MaterialAsset, ResidentAsset, SamplerSettings, TextureAsset, TextureBinding,
    TextureData, TextureFilter, UploadAllowance, UploadStep, WrapMode,
    cook_cache::{CookLimits, CookSnapshot},
};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
fn image() -> Arc<TextureData> {
    Arc::new(
        TextureData {
            width: 2,
            height: 2,
            rgba8: vec![
                0, 0, 0, 0, 255, 255, 255, 255, 255, 0, 0, 128, 0, 0, 255, 255,
            ],
            mips: Vec::new(),
            compressed: None,
        }
        .generate_mips(4096)
        .unwrap(),
    )
}
fn material() -> Arc<MaterialData> {
    let binding = TextureBinding {
        image: image(),
        tex_coord: 1,
        sampler: SamplerSettings {
            wrap_u: WrapMode::Mirror,
            wrap_v: WrapMode::Clamp,
            mag: TextureFilter::Nearest,
            min: TextureFilter::Linear,
            mip: None,
        },
    };
    Arc::new(MaterialData {
        base_color_factor: [0.25, 0.5, 0.75, 0.9],
        base_color_texture: Some(binding.clone()),
        alpha_mode: crate::AlphaMode::Mask,
        alpha_cutoff: 0.4,
        double_sided: true,
        emissive_factor: [0.8, 0.4, 0.2],
        emissive_texture: Some(binding.clone()),
        metallic_factor: 0.3,
        roughness_factor: 0.7,
        metallic_roughness_texture: Some(binding.clone()),
        normal_texture: Some(binding.clone()),
        normal_scale: 2.,
        occlusion_texture: Some(binding),
        occlusion_strength: 0.6,
    })
}
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!(
            "ube-material-cook-{}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&p).unwrap();
        Self(fs::canonicalize(p).unwrap())
    }
    fn root(&self) -> AssetRoot {
        AssetRoot::discover(Some(&self.0)).unwrap()
    }
    fn metadata(&self) -> AssetRegistry {
        crate::create_metadata(&self.root(), &[]).unwrap();
        AssetRegistry::scan(&self.root()).unwrap()
    }
    fn png(&self) {
        let t = image();
        image::RgbaImage::from_raw(t.width, t.height, t.rgba8.clone())
            .unwrap()
            .save(self.0.join("image.png"))
            .unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let temp = fs::canonicalize(std::env::temp_dir()).unwrap();
        if self.0.parent() == Some(temp.as_path())
            && self
                .0
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("ube-material-cook-")
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
#[test]
fn full_material_round_trip_preserves_factors_sampler_uv_dual_mips_and_shared_identity() {
    let original = material();
    let bytes = encode_material(original.clone(), 4096).unwrap();
    assert_eq!(bytes, encode_material(original.clone(), 4096).unwrap());
    let decoded = decode_material(&bytes, bytes.len()).unwrap();
    assert_eq!(original, decoded);
    let base = &decoded.base_color_texture.as_ref().unwrap().image;
    assert_ne!(base.mips[0].srgb, base.mips[0].linear);
    for slot in decoded.textures() {
        assert!(Arc::ptr_eq(base, &slot.image));
    }
    assert_eq!(decoded.required_uv_sets(), 2);
}
#[test]
fn textureless_and_complete_bc_data_round_trip_without_native_encoder() {
    let plain = Arc::new(MaterialData::default());
    let bytes = encode_material(plain.clone(), 4096).unwrap();
    assert_eq!(decode_material(&bytes, 4096).unwrap(), plain);
    let mut dds = vec![0u8; 148];
    dds[..4].copy_from_slice(b"DDS ");
    dds[84..88].copy_from_slice(b"DX10");
    for (o, v) in [
        (4, 124u32),
        (12, 4),
        (16, 4),
        (28, 3),
        (76, 32),
        (80, 4),
        (128, 83),
        (132, 3),
        (140, 1),
    ] {
        dds[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    dds.extend([64u8, 64, 0, 0, 0, 0, 0, 0, 192, 192, 0, 0, 0, 0, 0, 0].repeat(3));
    let image = Arc::new(
        crate::DdsTexture::parse(&dds, 4096)
            .unwrap()
            .to_rgba8(4096)
            .unwrap(),
    );
    let m = Arc::new(MaterialData::textured(image.clone()));
    let decoded = decode_material(&encode_material(m, 4096).unwrap(), 4096).unwrap();
    assert_eq!(decoded.base_color_texture.as_ref().unwrap().image, image);
}
fn rehash(bytes: &mut [u8]) {
    let h = crate::cook_cache::content_hash(&bytes[HEADER..]);
    bytes[24..88].copy_from_slice(h.as_bytes());
}
fn edit(bytes: &[u8], f: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
    let n = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let mut m: serde_json::Value = serde_json::from_slice(&bytes[HEADER..HEADER + n]).unwrap();
    f(&mut m);
    let meta = serde_json::to_vec(&m).unwrap();
    let mut out = bytes[..HEADER].to_vec();
    out[12..16].copy_from_slice(&(meta.len() as u32).to_le_bytes());
    out.extend(meta);
    out.extend(&bytes[HEADER + n..]);
    rehash(&mut out);
    out
}
#[test]
fn material_reader_rejects_corruption_overflow_unknown_fields_references_uvs_and_bad_layouts() {
    let bytes = encode_material(material(), 4096).unwrap();
    for n in [0, 7, 8, HEADER - 1, HEADER, bytes.len() - 1] {
        assert!(decode_material(&bytes[..n], 4096).is_err());
    }
    for at in [0, 8, 12, 16, 24, bytes.len() - 1] {
        let mut bad = bytes.clone();
        bad[at] ^= 0xff;
        assert!(decode_material(&bad, 4096).is_err());
    }
    for k in 0..9 {
        let bad = edit(&bytes, |m| match k {
            0 => m["images"][0]["mips"] = serde_json::json!(u64::MAX),
            1 => m["images"][0]["width"] = serde_json::json!(16385),
            2 => m["materials"][0]["textures"][0]["image"] = serde_json::json!(999999),
            3 => m["materials"][0]["textures"][0]["tex_coord"] = serde_json::json!(2),
            4 => m["materials"][0]["base"][0] = serde_json::json!(1.1),
            5 => m["materials"][0]["unknown"] = serde_json::json!(true),
            6 => {
                let duplicate = m["materials"][0].clone();
                m["materials"].as_array_mut().unwrap().push(duplicate)
            }
            7 => m["images"] = serde_json::to_value(vec![m["images"][0].clone(); 6]).unwrap(),
            _ => {
                m["materials"][0]["textures"][0]["sampler"]["wrap_u"] = serde_json::json!("invalid")
            }
        });
        assert!(decode_material(&bad, 4096).is_err(), "case {k}");
    }
    assert!(decode_material(&bytes, bytes.len() - 1).is_err());
    assert!(decode_material(&bytes, HARD_LIMIT + 1).is_err());
    assert!(encode_material(material(), 100).is_err());
}
#[test]
fn material_snapshot_uses_captured_id_first_sources_after_files_are_removed() {
    let f = Fixture::new();
    f.png();
    let r = f.metadata();
    let id = r.metadata("image.png").unwrap().unwrap().id;
    let doc = serde_json::json!({"version":1,"base_color_factor":[0.25,0.5,0.75,1.0],
        "base_color_texture":{"asset":{"id":id,"path":"missing-hint.png"}},"emissive_texture":{"asset":{"path":"image.png"}}});
    fs::write(
        f.0.join("source.material.json"),
        serde_json::to_vec(&doc).unwrap(),
    )
    .unwrap();
    let r = f.metadata();
    let s = CookSnapshot::capture(
        &f.root(),
        &r,
        "source.material.json",
        serde_json::json!({}),
        MATERIAL_COOK_VERSION,
        CookLimits::default(),
    )
    .unwrap();
    fs::remove_file(f.0.join("image.png")).unwrap();
    fs::write(f.0.join("source.material.json"), b"changed source").unwrap();
    let data = decode_material(&cook_material(&s, 4096).unwrap(), 4096).unwrap();
    assert_eq!(data.base_color_factor, [0.25, 0.5, 0.75, 1.]);
    assert_eq!(data.base_color_texture.as_ref().unwrap().image, image());
    assert!(Arc::ptr_eq(
        &data.base_color_texture.as_ref().unwrap().image,
        &data.emissive_texture.as_ref().unwrap().image
    ));
    assert!(cook_material(&s, 64).is_err());
}
#[test]
fn raw_document_versions_and_escaping_captured_references_fail_without_publication() {
    let f = Fixture::new();
    f.png();
    f.metadata();
    fs::write(f.0.join("source.material.json"), br#"{"version":2}"#).unwrap();
    let r = f.metadata();
    let s = CookSnapshot::capture(
        &f.root(),
        &r,
        "source.material.json",
        serde_json::json!({}),
        MATERIAL_COOK_VERSION,
        Default::default(),
    )
    .unwrap();
    assert!(cook_material(&s, 4096).unwrap_err().contains("version"));
    fs::write(
        f.0.join("source.material.json"),
        br#"{"version":1,"base_color_texture":{"asset":{"path":"../escape.png"}}}"#,
    )
    .unwrap();
    assert!(
        CookSnapshot::capture(
            &f.root(),
            &r,
            "source.material.json",
            serde_json::json!({}),
            MATERIAL_COOK_VERSION,
            Default::default()
        )
        .is_err()
    );
    let mut data = (*material()).clone();
    data.normal_scale = f32::NAN;
    assert!(encode_material(Arc::new(data), 4096).is_err());
    fs::write(f.0.join("source.material.json"), br#"{"version":1}"#).unwrap();
    let bad_options = CookSnapshot::capture(
        &f.root(),
        &r,
        "source.material.json",
        serde_json::json!({"unsupported":true}),
        MATERIAL_COOK_VERSION,
        Default::default(),
    )
    .unwrap();
    assert!(
        cook_material(&bad_options, 4096)
            .unwrap_err()
            .contains("options")
    );
    let mut exact = br#"{"version":1}"#.to_vec();
    exact.resize(64 * 1024, b' ');
    fs::write(f.0.join("source.material.json"), &exact).unwrap();
    let bounded = CookSnapshot::capture(
        &f.root(),
        &r,
        "source.material.json",
        serde_json::json!({}),
        MATERIAL_COOK_VERSION,
        Default::default(),
    )
    .unwrap();
    assert!(cook_material(&bounded, 4096).is_ok());
    exact.push(b' ');
    fs::write(f.0.join("source.material.json"), exact).unwrap();
    assert!(
        CookSnapshot::capture(
            &f.root(),
            &r,
            "source.material.json",
            serde_json::json!({}),
            MATERIAL_COOK_VERSION,
            Default::default()
        )
        .is_err()
    );
}
#[test]
fn typed_workers_share_images_across_cooked_materials_and_raw_texture_then_release_and_isolate_failure()
 {
    let f = Fixture::new();
    f.png();
    let data = material();
    fs::write(
        f.0.join("a.ubemat"),
        encode_material(data.clone(), 4096).unwrap(),
    )
    .unwrap();
    let mut different = (*data).clone();
    different.base_color_factor = [1.; 4];
    fs::write(
        f.0.join("b.ubemat"),
        encode_material(Arc::new(different), 4096).unwrap(),
    )
    .unwrap();
    let mut server = AssetServer::new(
        f.root(),
        f.metadata(),
        AssetServerConfig {
            cache_bytes: 0,
            ..Default::default()
        },
    )
    .unwrap();
    struct Sink;
    impl AssetUploader for Sink {
        fn step(
            &mut self,
            _: AssetKey,
            _: &AssetPayload,
            a: UploadAllowance,
        ) -> Result<UploadStep, String> {
            Ok(UploadStep {
                bytes: a.bytes,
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
    let a = server.load::<MaterialAsset>("a.ubemat");
    let b = server.load::<MaterialAsset>("b.ubemat");
    let t = server.load::<TextureAsset>("image.png");
    let end = Instant::now() + Duration::from_secs(3);
    while server.state(&a) == Some(AssetState::Pending)
        || server.state(&b) == Some(AssetState::Pending)
        || server.state(&t) == Some(AssetState::Pending)
    {
        assert!(Instant::now() < end);
        server.commit(Default::default(), &mut Sink);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(server.state(&a), Some(AssetState::Ready));
    assert_eq!(server.state(&b), Some(AssetState::Ready));
    assert_eq!(server.state(&t), Some(AssetState::Ready));
    assert_ne!(server.decode_thread(&a), Some(std::thread::current().id()));
    let x = server
        .with_ready(&a, |m| {
            m.material
                .base_color_texture
                .as_ref()
                .unwrap()
                .image
                .clone()
        })
        .unwrap();
    let y = server
        .with_ready(&b, |m| {
            m.material
                .base_color_texture
                .as_ref()
                .unwrap()
                .image
                .clone()
        })
        .unwrap();
    let z = server.with_ready(&t, |t| t.image.clone()).unwrap();
    assert!(Arc::ptr_eq(&x, &y) && Arc::ptr_eq(&x, &z));
    let weak = Arc::downgrade(&x);
    drop((a, b, t, x, y, z));
    server.commit(Default::default(), &mut Sink);
    assert_eq!((server.stats().cpu_bytes, server.stats().gpu_bytes), (0, 0));
    assert!(weak.upgrade().is_none());
    fs::write(f.0.join("a.ubemat"), b"corrupt material").unwrap();
    let bad = server.load::<MaterialAsset>("a.ubemat");
    while server.state(&bad) == Some(AssetState::Pending) {
        assert!(Instant::now() < end);
        server.commit(Default::default(), &mut Sink);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(matches!(server.state(&bad), Some(AssetState::Failed(_))));
}
