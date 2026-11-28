use super::*;
use crate::{
    AssetKey, AssetPayload, AssetRegistry, AssetRoot, AssetServer, AssetServerConfig, AssetState,
    AssetUploader, ResidentAsset, UploadAllowance, UploadStep,
    cook_cache::{CookLimits, CookSnapshot},
};
use crate::{MaterialData, TextureBinding};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
const LIMIT: usize = 16 * 1024 * 1024;
fn sample() -> StaticModel {
    crate::load_static_gltf(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models/BoxTextured.glb"),
    )
    .unwrap()
}
fn triangles(mesh: &TexturedMesh) -> Vec<Vec<u32>> {
    mesh.indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| {
            t.iter()
                .flat_map(|&i| {
                    let v = &mesh.vertices[i as usize];
                    v.position
                        .iter()
                        .chain(&v.normal)
                        .chain(&v.tex_coord)
                        .chain(&v.tex_coord_1)
                        .map(|f| f.to_bits())
                        .collect::<Vec<_>>()
                })
                .collect()
        })
        .collect()
}
fn same_geometry(a: &StaticModel, b: &StaticModel, ordered: bool) {
    assert_eq!(a.meshes.len(), b.meshes.len());
    for (a, b) in a.meshes.iter().zip(&b.meshes) {
        let mut x = triangles(a);
        let mut y = triangles(b);
        if !ordered {
            x.sort();
            y.sort();
        }
        assert_eq!(x, y);
        assert_eq!(a.material, b.material);
        assert_eq!(a.uv_sets, b.uv_sets);
    }
}
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let p = std::env::temp_dir().join(format!(
            "ube-model-cook-{}-{}-{}",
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
    fn registry(&self) -> AssetRegistry {
        crate::create_metadata(&self.root(), &[]).unwrap();
        AssetRegistry::scan(&self.root()).unwrap()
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
                .starts_with("ube-model-cook-")
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
#[test]
fn deterministic_codec_preserves_topology_graph_materials_images_and_shared_identity() {
    let mut model = sample();
    model.meshes.push(model.meshes[0].clone());
    model.graph = ModelGraph::flat(model.meshes.len()).unwrap();
    let bytes = encode_model(model.clone(), Default::default(), LIMIT).unwrap();
    assert_eq!(
        bytes,
        encode_model(model.clone(), Default::default(), LIMIT).unwrap()
    );
    let output = decode_model(&bytes, LIMIT).unwrap();
    same_geometry(&model, &output.model, false);
    assert_eq!(model.graph, output.model.graph);
    assert!(Arc::ptr_eq(
        &output.model.meshes[0].material,
        &output.model.meshes[1].material
    ));
    assert_eq!(output.bounds.len(), 2);
    assert!(output.stats.vertices_after <= output.stats.vertices_before);
    assert!(output.stats.cache_misses_after <= output.stats.cache_misses_before);
    assert_eq!(
        output.model.meshes[0]
            .material
            .base_color_texture
            .as_ref()
            .unwrap()
            .image,
        model.meshes[0]
            .material
            .base_color_texture
            .as_ref()
            .unwrap()
            .image
    );
}
#[test]
fn native_optimizer_reduces_bad_grid_cache_misses_removes_unused_vertices_and_preserves_blend_order()
 {
    let mut vertices = Vec::new();
    for y in 0..=16 {
        for x in 0..=16 {
            vertices.push(ModelVertex {
                position: [x as f32, y as f32, 0.],
                normal: [0., 0., 1.],
                tex_coord: [x as f32 / 16., y as f32 / 16.],
                tex_coord_1: [0.; 2],
                ..Default::default()
            });
        }
    }
    let mut faces: Vec<[u32; 3]> = Vec::new();
    for y in 0..16 {
        for x in 0..16 {
            let a = y * 17 + x;
            faces.push([a, a + 1, a + 17]);
            faces.push([a + 1, a + 18, a + 17]);
        }
    }
    faces.sort_by_key(|t| t[0].wrapping_mul(747796405u32).wrapping_add(t[1] * 31));
    vertices.push(vertices[0]);
    let duplicate = vertices.len() as u32 - 1;
    vertices.push(ModelVertex {
        position: [99., 99., 0.],
        normal: [0., 0., 1.],
        ..Default::default()
    });
    let mut indices = faces.into_iter().flatten().collect::<Vec<_>>();
    for i in &mut indices {
        if *i == 0 {
            *i = duplicate;
        }
    }
    let mesh = TexturedMesh {
        name: "original grid".into(),
        vertices,
        indices,
        uv_sets: 1,
        material: Arc::new(MaterialData::default()),
    };
    let model = StaticModel::from_meshes(vec![mesh]).unwrap();
    let output = decode_model(
        &encode_model(model.clone(), Default::default(), LIMIT).unwrap(),
        LIMIT,
    )
    .unwrap();
    same_geometry(&model, &output.model, false);
    assert!(output.stats.cache_misses_after < output.stats.cache_misses_before);
    assert!(output.stats.vertices_after < output.stats.source_vertices);
    assert!(output.stats.vertices_after <= output.stats.vertices_before);
    assert_eq!(output.bounds[0].max, [16., 16., 0.]);
    let mut blend = model;
    Arc::make_mut(&mut blend.meshes[0].material).alpha_mode = AlphaMode::Blend;
    let output = decode_model(
        &encode_model(blend.clone(), Default::default(), LIMIT).unwrap(),
        LIMIT,
    )
    .unwrap();
    same_geometry(&blend, &output.model, true);
}
#[test]
fn baked_mode_preserves_inverse_transpose_mirrors_and_rejects_expansion_before_copy() {
    let mut model = sample();
    let mut nodes = model.graph.nodes().to_vec();
    nodes[0].local = glam::Mat4::from_scale_rotation_translation(
        glam::Vec3::new(-1., 2., 0.75),
        glam::Quat::from_rotation_z(0.3),
        glam::Vec3::new(2., 3., 4.),
    )
    .to_cols_array_2d();
    model.graph = ModelGraph::new(nodes, model.meshes.len()).unwrap();
    let baked = model.baked().unwrap();
    let options = ModelCookOptions {
        mode: ModelCookMode::Bake,
        optimize: true,
        ..Default::default()
    };
    let bytes = encode_model(model.clone(), options, LIMIT).unwrap();
    let output = decode_model(&bytes, LIMIT).unwrap();
    same_geometry(&baked, &output.model, false);
    assert_eq!(output.options.mode, ModelCookMode::Bake);
    let primitive = model.meshes[0].clone();
    model.meshes = vec![primitive];
    model.graph = ModelGraph::new(
        vec![ModelNode {
            source_index: 0,
            name: None,
            parent: None,
            local: glam::Mat4::IDENTITY.to_cols_array_2d(),
            primitives: vec![0; 10000],
        }],
        1,
    )
    .unwrap();
    assert!(
        encode_model(model, options, 4 * 1024 * 1024)
            .unwrap_err()
            .contains("before expansion")
    );
}
fn edit_manifest(bytes: &[u8], edit: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
    let n = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let mut meta: serde_json::Value = serde_json::from_slice(&bytes[HEADER..HEADER + n]).unwrap();
    edit(&mut meta);
    let json = serde_json::to_vec(&meta).unwrap();
    let mut out = bytes[..HEADER].to_vec();
    out[12..16].copy_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend(json);
    out.extend(&bytes[HEADER + n..]);
    rehash(&mut out);
    out
}
fn rehash(bytes: &mut [u8]) {
    let h = crate::cook_cache::content_hash(&bytes[HEADER..]);
    bytes[32..96].copy_from_slice(h.as_bytes());
}
#[test]
fn runtime_reader_rejects_truncation_corruption_overflow_bad_references_bounds_and_nonfinite_vertices()
 {
    let bytes = encode_model(sample(), Default::default(), LIMIT).unwrap();
    for n in [0, 1, 7, 8, HEADER - 1, HEADER, bytes.len() - 1] {
        assert!(decode_model(&bytes[..n], LIMIT).is_err());
    }
    for at in [0, 8, 12, 16, 24, 32, bytes.len() - 1] {
        let mut bad = bytes.clone();
        bad[at] ^= 0xff;
        assert!(decode_model(&bad, LIMIT).is_err());
    }
    for kind in 0..8 {
        let bad = edit_manifest(&bytes, |m| match kind {
            0 => m["meshes"][0]["vertices"] = serde_json::json!(u64::MAX),
            1 => m["meshes"][0]["material"] = serde_json::json!(u64::MAX),
            2 => m["nodes"][0]["parent"] = serde_json::json!(0),
            3 => m["meshes"][0]["bounds"]["max"][0] = serde_json::json!(99999.),
            4 => m["images"][0]["mips"] = serde_json::json!(u64::MAX),
            5 => m["materials"][0]["textures"][0]["image"] = serde_json::json!(999999),
            6 => m["meshes"][0]["uv_sets"] = serde_json::json!(4),
            _ => m["nodes"][0]["primitives"] = serde_json::json!([999999]),
        });
        assert!(decode_model(&bad, LIMIT).is_err(), "case {kind}");
    }
    let mut bad = bytes.clone();
    let n = u32::from_le_bytes(bad[12..16].try_into().unwrap()) as usize;
    bad[HEADER + n..HEADER + n + 4].copy_from_slice(&f32::NAN.to_bits().to_le_bytes());
    rehash(&mut bad);
    assert!(decode_model(&bad, LIMIT).is_err());
    assert!(decode_model(&bytes, bytes.len() - 1).is_err());
    assert!(decode_model(&bytes, HARD_LIMIT + 1).is_err());
}
#[test]
fn exact_dual_color_mips_and_compressed_blocks_round_trip() {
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
        (128, 80),
        (132, 3),
        (140, 1),
    ] {
        dds[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }
    dds.extend([128u8, 128, 0, 0, 0, 0, 0, 0].repeat(3));
    let image = Arc::new(
        crate::DdsTexture::parse(&dds, 4096)
            .unwrap()
            .to_rgba8(4096)
            .unwrap(),
    );
    let mut model = sample();
    let binding = TextureBinding::new(image.clone());
    let mut material = MaterialData::textured(image.clone());
    material.emissive_texture = Some(binding);
    model.meshes[0].material = Arc::new(material);
    let out = decode_model(
        &encode_model(model, Default::default(), LIMIT).unwrap(),
        LIMIT,
    )
    .unwrap();
    let m = &out.model.meshes[0].material;
    assert_eq!(m.base_color_texture.as_ref().unwrap().image, image);
    assert!(Arc::ptr_eq(
        &m.base_color_texture.as_ref().unwrap().image,
        &m.emissive_texture.as_ref().unwrap().image
    ));
}
#[test]
fn selected_snapshot_cooks_after_sources_change_and_does_not_require_unused_files() {
    for inline in [false, true] {
        let f = Fixture::new();
        let source = fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models/BoxTextured.glb"),
        )
        .unwrap();
        let n = u32::from_le_bytes(source[12..16].try_into().unwrap()) as usize;
        let mut doc: serde_json::Value = serde_json::from_slice(&source[20..20 + n]).unwrap();
        let start = 20 + n;
        let size = u32::from_le_bytes(source[start..start + 4].try_into().unwrap()) as usize;
        let bin = &source[start + 8..start + 8 + size];
        let view = doc["images"][0]["bufferView"].as_u64().unwrap() as usize;
        let offset = doc["bufferViews"][view]["byteOffset"].as_u64().unwrap_or(0) as usize;
        let count = doc["bufferViews"][view]["byteLength"].as_u64().unwrap() as usize;
        fs::write(f.0.join("image tex.png"), &bin[offset..offset + count]).unwrap();
        doc["images"][0] = serde_json::json!({"uri":"image%20tex.png"});
        doc["buffers"][0]["uri"] = serde_json::json!(if inline {
            format!(
                "data:application/octet-stream;base64,{}",
                base64::encode(bin)
            )
        } else {
            "data.bin".into()
        });
        doc["buffers"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"uri":"absent.bin","byteLength":4}));
        doc["images"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"uri":"absent.png"}));
        fs::write(f.0.join("data.bin"), bin).unwrap();
        fs::write(f.0.join("source.gltf"), serde_json::to_vec(&doc).unwrap()).unwrap();
        let expected = crate::load_static_gltf_from_root(&f.root(), "source.gltf").unwrap();
        let registry = f.registry();
        let s = CookSnapshot::capture_selected_model(
            &f.root(),
            &registry,
            "source.gltf",
            serde_json::json!({}),
            MODEL_COOK_VERSION,
            CookLimits::default(),
        )
        .unwrap();
        fs::write(f.0.join("source.gltf"), b"changed source").unwrap();
        fs::write(f.0.join("data.bin"), b"changed buffer").unwrap();
        fs::remove_file(f.0.join("image tex.png")).unwrap();
        let captured = crate::load_static_gltf_snapshot(&s, LIMIT).unwrap();
        assert_eq!(expected, captured);
        let cooked =
            decode_model(&cook_model(&s, Default::default(), LIMIT).unwrap(), LIMIT).unwrap();
        same_geometry(&expected, &cooked.model, false);
    }
}
#[test]
fn actual_asset_worker_reads_exported_model_and_releases_shared_payload() {
    let f = Fixture::new();
    let bytes = encode_model(sample(), Default::default(), LIMIT).unwrap();
    fs::write(f.0.join("cooked.ubem"), &bytes).unwrap();
    let mut server = AssetServer::new(
        f.root(),
        f.registry(),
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
            p: &AssetPayload,
            a: UploadAllowance,
        ) -> Result<UploadStep, String> {
            assert!(p.downcast_ref::<StaticModel>().is_some());
            Ok(UploadStep {
                bytes: a.bytes,
                reused_bytes: 0,
                pending_gpu_bytes: 0,
                ready: Some(ResidentAsset {
                    token: 1,
                    gpu_bytes: a.bytes,
                }),
            })
        }
        fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {}
    }
    let h = server.load::<StaticModel>("cooked.ubem");
    let end = Instant::now() + Duration::from_secs(3);
    while server.state(&h) == Some(AssetState::Pending) {
        assert!(Instant::now() < end);
        server.commit(Default::default(), &mut Sink);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(server.state(&h), Some(AssetState::Ready));
    assert_ne!(server.decode_thread(&h), Some(std::thread::current().id()));
    let image = server
        .with_ready(&h, |m| {
            Arc::downgrade(
                &m.meshes[0]
                    .material
                    .base_color_texture
                    .as_ref()
                    .unwrap()
                    .image,
            )
        })
        .unwrap();
    drop(h);
    server.commit(Default::default(), &mut Sink);
    assert_eq!((server.stats().cpu_bytes, server.stats().gpu_bytes), (0, 0));
    assert!(image.upgrade().is_none());
    let mut bad = bytes;
    bad[0] ^= 1;
    fs::write(f.0.join("cooked.ubem"), bad).unwrap();
    let h = server.load::<StaticModel>("cooked.ubem");
    while server.state(&h) == Some(AssetState::Pending) {
        assert!(Instant::now() < end);
        server.commit(Default::default(), &mut Sink);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(matches!(server.state(&h), Some(AssetState::Failed(_))));
}

#[test]
fn tangent_v3_payload_has_a_pinned_deterministic_golden() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/models/BoxTextured.glb");
    let model = crate::load_static_gltf(path).unwrap();
    let bytes =
        crate::model_codec::encode_model(model, Default::default(), 16 * 1024 * 1024).unwrap();
    assert_eq!(
        crate::cook_cache::content_hash(&bytes),
        "e418570e1a809b16aadc23b7e7bedd16ef1b7b8dd0f604fd22bfa210d865c17e"
    );
}
