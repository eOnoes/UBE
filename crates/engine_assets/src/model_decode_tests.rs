use super::*;
use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use serde_json::{Value, json};
use std::{
    fs,
    io::Cursor,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

fn png(width: u32, height: u32) -> Vec<u8> {
    encode(
        DynamicImage::ImageRgba8(RgbaImage::from_pixel(
            width,
            height,
            Rgba([10, 200, 30, 255]),
        )),
        ImageFormat::Png,
    )
}
fn encode(image: DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, format).unwrap();
    out.into_inner()
}
fn oversized_header(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = png(1, 1);
    bytes[16..20].copy_from_slice(&width.to_be_bytes());
    bytes[20..24].copy_from_slice(&height.to_be_bytes());
    let mut crc = !0u32;
    for byte in &bytes[12..29] {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    bytes[29..33].copy_from_slice(&(!crc).to_be_bytes());
    bytes
}
struct Fixture {
    dir: PathBuf,
    doc: Value,
    bin: Vec<u8>,
}
impl Fixture {
    fn new() -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "ube-decode-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let dir = fs::canonicalize(dir).unwrap();
        let mut bin = Vec::new();
        for n in [
            -0.5f32, 0., 0., 0.5, 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 1., 0., 0., 1., 0., 0.,
            1., 0., 0., 1.,
        ] {
            bin.extend(n.to_le_bytes());
        }
        for n in [0u16, 1, 2] {
            bin.extend(n.to_le_bytes());
        }
        bin.resize(104, 0);
        let doc = json!({"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],
            "buffers":[{"uri":"mesh.bin","byteLength":104}],
            "bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":36},{"buffer":0,"byteOffset":72,"byteLength":24},{"buffer":0,"byteOffset":96,"byteLength":6}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[-0.5,0,0],"max":[0.5,1,0]},{"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"},{"bufferView":2,"componentType":5126,"count":3,"type":"VEC2"},{"bufferView":3,"componentType":5123,"count":3,"type":"SCALAR"}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1,"TEXCOORD_0":2},"indices":3}]}]});
        Self { dir, doc, bin }
    }
    fn texture(&mut self, image: Value) {
        self.doc["images"] = json!([image]);
        self.doc["textures"] = json!([{"source":0}]);
        self.doc["materials"] = json!([{"pbrMetallicRoughness":{"baseColorTexture":{"index":0}}}]);
        self.doc["meshes"][0]["primitives"][0]["material"] = json!(0);
    }
    fn write(&self) -> PathBuf {
        fs::write(self.dir.join("mesh.bin"), &self.bin).unwrap();
        let path = self.dir.join("fixture.gltf");
        fs::write(&path, serde_json::to_vec(&self.doc).unwrap()).unwrap();
        path
    }
    fn load(&self, limit: usize) -> Result<StaticModel, AssetError> {
        load_static_gltf_impl(&self.write(), None, limit)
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
                .starts_with("ube-decode-")
        {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

#[test]
fn bounded_image_path_preserves_rgb_alpha_jpeg_and_legacy_gl_tf_depth_rejection() {
    let rgb = encode(
        DynamicImage::ImageRgb8(RgbImage::from_raw(2, 1, vec![10, 20, 30, 40, 50, 60]).unwrap()),
        ImageFormat::Png,
    );
    assert_eq!(
        image_decode::rgba8(&rgb, None, 4096, true).unwrap().rgba8,
        [10, 20, 30, 255, 40, 50, 60, 255]
    );
    let la = encode(
        DynamicImage::ImageLumaA8(image::ImageBuffer::from_raw(1, 1, vec![128, 42]).unwrap()),
        ImageFormat::Png,
    );
    assert_eq!(
        image_decode::rgba8(&la, None, 4096, true).unwrap().rgba8,
        [128, 128, 128, 42]
    );
    let jpg = encode(
        DynamicImage::ImageRgb8(RgbImage::from_pixel(8, 8, Rgb([220, 20, 20]))),
        ImageFormat::Jpeg,
    );
    let t = image_decode::rgba8(&jpg, None, 4096, true).unwrap();
    assert_eq!((t.width, t.height, t.rgba8.len()), (8, 8, 256));
    assert!(
        t.rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| p[0] > 180 && p[1] < 50 && p[3] == 255)
    );
    let deep = encode(
        DynamicImage::ImageLuma16(image::ImageBuffer::from_raw(1, 1, vec![65535u16]).unwrap()),
        ImageFormat::Png,
    );
    assert!(
        image_decode::rgba8(&deep, None, 4096, true)
            .unwrap_err()
            .contains("8-bit")
    );
    assert_eq!(
        image_decode::rgba8(&deep, None, 4096, false).unwrap().rgba8,
        [255; 4]
    );
}

#[test]
fn tiny_png_headers_reject_huge_pixel_output_and_side_before_decode() {
    let bomb = oversized_header(16_000, 16_000);
    assert!(bomb.len() < 256);
    let error = image_decode::rgba8(&bomb, None, 1024 * 1024, true).unwrap_err();
    assert!(error.contains("limit"), "{error}");
    let side = oversized_header(16_385, 1);
    assert!(
        image_decode::rgba8(&side, None, 1024 * 1024, true)
            .unwrap_err()
            .contains("limit")
    );
    assert!(
        image_decode::rgba8(&png(1, 1), None, 16, true)
            .unwrap_err()
            .contains("input")
    );
}

#[test]
fn model_external_data_uri_and_buffer_view_images_decode_identically_and_skip_unused() {
    let bytes = png(8, 8);
    let mut f = Fixture::new();
    fs::write(f.dir.join("surface.png"), &bytes).unwrap();
    f.texture(json!({"uri":"surface.png"}));
    f.doc["images"]
        .as_array_mut()
        .unwrap()
        .push(json!({"uri":"missing-unused.png"}));
    let external = f.load(64 * 1024).unwrap();
    f.doc["images"][0] = json!({"uri":format!("data:image/png;base64,{}",base64::encode(&bytes))});
    let data = f.load(64 * 1024).unwrap();
    f.doc["bufferViews"]
        .as_array_mut()
        .unwrap()
        .push(json!({"buffer":0,"byteOffset":104,"byteLength":bytes.len()}));
    f.bin.extend(&bytes);
    f.doc["buffers"][0]["byteLength"] = json!(f.bin.len());
    f.doc["images"][0] = json!({"bufferView":4,"mimeType":"image/png"});
    let embedded = f.load(64 * 1024).unwrap();
    let texture = |m: &StaticModel| {
        m.meshes[0]
            .material
            .base_color_texture
            .as_ref()
            .unwrap()
            .image
            .clone()
    };
    assert_eq!(texture(&external), texture(&data));
    assert_eq!(texture(&data), texture(&embedded));
}

#[test]
fn model_input_and_external_buffers_are_bounded_before_reader_allocation() {
    let mut f = Fixture::new();
    let path = f.write();
    assert!(
        model_decode::read(&path, 16)
            .unwrap_err()
            .to_string()
            .contains("input exceeds")
    );
    f.bin.resize(10_000, 0);
    assert!(
        f.load(4096)
            .unwrap_err()
            .to_string()
            .contains("input exceeds 4096")
    );
    f.doc["buffers"][0]["byteLength"] = json!(10_000);
    assert!(
        f.load(4096)
            .unwrap_err()
            .to_string()
            .contains("selected buffer 0")
    );
    let data = format!(
        "data:application/octet-stream;base64,{}",
        base64::encode([1u8; 9])
    );
    assert!(
        model_decode::uri(&path, None, &data, 8, None)
            .unwrap_err()
            .to_string()
            .contains("data URI exceeds")
    );
    assert_eq!(
        model_decode::uri(&path, None, &data, 9, None).unwrap(),
        vec![1; 9]
    );
    for payload in ["AQ==", "AQ"] {
        assert_eq!(
            model_decode::uri(&path, None, &format!("data:;base64,{payload}"), 1, None).unwrap(),
            [1]
        );
    }
    assert!(
        model_decode::uri(&path, None, "bad%FF.bin", 4096, None)
            .unwrap_err()
            .to_string()
            .contains("UTF-8")
    );
}

#[test]
fn selected_buffers_have_an_aggregate_limit_not_just_per_file_caps() {
    let mut f = Fixture::new();
    f.bin.resize(3000, 0);
    fs::write(f.dir.join("second.bin"), &f.bin).unwrap();
    f.doc["buffers"] =
        json!([{"uri":"mesh.bin","byteLength":3000},{"uri":"second.bin","byteLength":3000}]);
    f.doc["bufferViews"][1]["buffer"] = json!(1);
    let e = f.load(4096).unwrap_err().to_string();
    assert!(e.contains("selected buffer 1"), "{e}");
}

#[test]
fn selected_images_share_budget_with_geometry_and_one_source_is_charged_once() {
    let mut f = Fixture::new();
    fs::write(f.dir.join("surface.png"), png(64, 64)).unwrap();
    f.texture(json!({"uri":"surface.png"}));
    let mut primitive = f.doc["meshes"][0]["primitives"][0].clone();
    f.doc["meshes"][0]["primitives"]
        .as_array_mut()
        .unwrap()
        .push(primitive.clone());
    let shared = f.load(30_000).unwrap();
    assert!(std::sync::Arc::ptr_eq(
        &shared.meshes[0].material,
        &shared.meshes[1].material
    ));
    f.doc["images"]
        .as_array_mut()
        .unwrap()
        .push(json!({"uri":"surface.png"}));
    f.doc["textures"]
        .as_array_mut()
        .unwrap()
        .push(json!({"source":1}));
    f.doc["materials"]
        .as_array_mut()
        .unwrap()
        .push(json!({"pbrMetallicRoughness":{"baseColorTexture":{"index":1}}}));
    primitive["material"] = json!(1);
    f.doc["meshes"][0]["primitives"][1] = primitive;
    let e = f.load(30_000).unwrap_err().to_string();
    assert!(
        e.contains("selected scene image") && e.contains("limit"),
        "{e}"
    );
}

#[test]
fn sparse_huge_counts_and_mismatched_attributes_reject_before_collecting() {
    let mut f = Fixture::new();
    f.doc["accessors"][0]
        .as_object_mut()
        .unwrap()
        .remove("bufferView");
    f.doc["accessors"][0]["sparse"] = json!({"count":1,"indices":{"bufferView":3,"componentType":5123},"values":{"bufferView":0}});
    f.doc["accessors"][0]["count"] = json!(50_000_000);
    f.doc["accessors"][1]["count"] = json!(50_000_000);
    f.doc["accessors"][2]["count"] = json!(50_000_000);
    let e = f.load(64 * 1024).unwrap_err().to_string();
    assert!(
        e.contains("selected geometry") && e.contains("limit"),
        "{e}"
    );
    f.doc["accessors"][0]["count"] = json!(3);
    let e = f.load(64 * 1024).unwrap_err().to_string();
    assert!(e.contains("attribute counts differ"), "{e}");
}

#[test]
fn accessor_range_overflow_and_scoped_dependency_escape_are_errors() {
    let mut f = Fixture::new();
    f.doc["accessors"][0]["byteOffset"] = json!(usize::MAX - 3);
    let e = f.load(64 * 1024).unwrap_err().to_string();
    assert!(e.contains("accessor byte range"), "{e}");
    f.doc["accessors"][0]
        .as_object_mut()
        .unwrap()
        .remove("byteOffset");
    f.texture(json!({"uri":"../escape.png"}));
    f.write();
    let root = AssetRoot::discover(Some(&f.dir)).unwrap();
    let e = load_static_gltf_from_root(&root, "fixture.gltf")
        .unwrap_err()
        .to_string();
    assert!(e.contains("escapes asset root"), "{e}");
}

#[test]
fn sparse_indices_are_checked_for_order_and_range_before_iteration() {
    let mut f = Fixture::new();
    f.doc["accessors"][0]
        .as_object_mut()
        .unwrap()
        .remove("bufferView");
    f.doc["accessors"][0]["sparse"] = json!({"count":2,"indices":{"bufferView":3,"componentType":5123},"values":{"bufferView":0}});
    assert_eq!(
        f.load(64 * 1024).unwrap().meshes[0].vertices[0].position,
        [-0.5, 0., 0.]
    );
    f.bin[98..100].copy_from_slice(&0u16.to_le_bytes());
    assert!(
        f.load(64 * 1024)
            .unwrap_err()
            .to_string()
            .contains("strictly increasing")
    );
    f.bin[96..98].copy_from_slice(&3u16.to_le_bytes());
    assert!(
        f.load(64 * 1024)
            .unwrap_err()
            .to_string()
            .contains("within accessor count")
    );
}

#[test]
fn real_worker_uses_configured_model_decode_limit_before_gpu_submission() {
    let mut f = Fixture::new();
    fs::write(f.dir.join("surface.png"), oversized_header(16_000, 16_000)).unwrap();
    f.texture(json!({"uri":"surface.png"}));
    f.write();
    let root = AssetRoot::discover(Some(&f.dir)).unwrap();
    let registry = AssetRegistry::scan_legacy(&root).unwrap();
    let mut server = AssetServer::new(
        root,
        registry,
        AssetServerConfig {
            max_decoded_bytes: 16 * 1024,
            ..Default::default()
        },
    )
    .unwrap();
    let model = server.load::<StaticModel>("fixture.gltf");
    struct NoUpload;
    impl AssetUploader for NoUpload {
        fn step(
            &mut self,
            _: AssetKey,
            _: &AssetPayload,
            _: UploadAllowance,
        ) -> Result<UploadStep, String> {
            panic!("invalid model reached GPU uploader")
        }
        fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {}
    }
    let end = Instant::now() + Duration::from_secs(3);
    loop {
        server.commit(Default::default(), &mut NoUpload);
        if let Some(AssetState::Failed(error)) = server.state(&model) {
            assert!(
                error.contains("selected scene image") && error.contains("limit"),
                "{error}"
            );
            break;
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!((server.stats().cpu_bytes, server.stats().gpu_bytes), (0, 0));
}

#[test]
fn huge_sparse_tangent_count_is_rejected_before_any_reader_collection() {
    let mut fixture = Fixture::new();
    fixture.doc["accessors"].as_array_mut().unwrap().push(json!({"componentType":5126,"count":100_000_000,"type":"VEC4","sparse":{"count":1,"indices":{"bufferView":3,"componentType":5123},"values":{"bufferView":0}}}));
    fixture.doc["meshes"][0]["primitives"][0]["attributes"]["TANGENT"] = json!(4);
    let gltf = gltf::Gltf::from_slice(&serde_json::to_vec(&fixture.doc).unwrap()).unwrap();
    let primitive = gltf.meshes().next().unwrap().primitives().next().unwrap();
    // Call the preflight directly: this regression must never try to allocate
    // the 1.6 GB tangent accessor, even if the guard accidentally regresses.
    let error = crate::model_decode::geometry(
        std::path::Path::new("sparse-tangent.gltf"),
        &primitive,
        &mut (1024 * 1024),
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("attribute counts differ"),
        "{error}"
    );
}

#[test]
fn linear_vertex_paint_imports_rgb_rgba_and_rejects_invalid_accessors() {
    let limit = 1024 * 1024;
    for component in [5121, 5123, 5126] {
        for channels in [3, 4] {
            let mut f = Fixture::new();
            let offset = f.bin.len();
            let colors = [[1., 0., 0., 0.], [0., 1., 0., 1.], [0., 0., 1., 1.]];
            for (i, color) in colors.iter().enumerate() {
                let start = f.bin.len();
                for &value in &color[..channels] {
                    match component {
                        5121 => f.bin.push((value * 255.) as u8),
                        5123 => f.bin.extend(((value * 65535.) as u16).to_le_bytes()),
                        _ => f.bin.extend(f32::to_le_bytes(value)),
                    }
                }
                // glTF vertex elements start on four-byte boundaries.
                while !f.bin.len().is_multiple_of(4) {
                    f.bin.push(0);
                }
                if i == 0 {
                    f.doc["bufferViews"].as_array_mut().unwrap().push(
                        json!({"buffer":0,"byteOffset":offset,"byteStride":f.bin.len()-start}),
                    );
                }
            }
            f.doc["buffers"][0]["byteLength"] = json!(f.bin.len());
            f.doc["bufferViews"][4]["byteLength"] = json!(f.bin.len() - offset);
            f.doc["accessors"]
                .as_array_mut()
                .unwrap()
                .push(json!({"bufferView":4,"componentType":component,
                "normalized":component != 5126,"count":3,"type":format!("VEC{channels}")}));
            f.doc["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"] = json!(4);
            let source = f.load(limit).unwrap();
            for (i, v) in source.meshes[0].vertices.iter().enumerate() {
                let mut expected = colors[i];
                if channels == 3 {
                    expected[3] = 1.;
                }
                assert_eq!(v.color, expected);
            }
            assert_eq!(
                source.baked().unwrap().meshes[0].vertices,
                source.meshes[0].vertices
            );
            #[cfg(feature = "model-cook")]
            {
                let bytes =
                    model_codec::encode_model(source.clone(), Default::default(), limit).unwrap();
                assert_eq!(bytes[8], 6);
                let mesh = &model_codec::decode_model(&bytes, limit)
                    .unwrap()
                    .model
                    .meshes[0];
                for (a, b) in mesh.indices.iter().zip(&source.meshes[0].indices) {
                    assert_eq!(
                        mesh.vertices[*a as usize].color,
                        source.meshes[0].vertices[*b as usize].color
                    );
                }
            }
            f.doc["accessors"][4]["count"] = json!(2);
            assert!(f.load(limit).is_err());
            f.doc["accessors"][4]["count"] = json!(3);
            if component == 5126 {
                f.bin[offset..offset + 4].copy_from_slice(&1.5_f32.to_le_bytes());
            } else {
                f.doc["accessors"][4]["normalized"] = json!(false);
            }
            assert!(f.load(limit).is_err());
        }
    }
}

#[test]
fn surface_modes_keep_flat_normals_and_skin_weights_in_corner_order() {
    let positions = [[0f32, 0., 0.], [1., 0., 0.], [0., 1., 0.], [1., 1., 0.5]];
    let mut f = Fixture::new();
    f.bin = positions
        .iter()
        .flatten()
        .flat_map(|v| v.to_le_bytes())
        .collect();
    for i in 0..4u8 {
        f.bin.extend([i, 0, 0, 0]);
    }
    for _ in 0..4 {
        f.bin.extend([255, 0, 0, 0]);
    }
    f.bin.extend([2, 0, 3, 1]);
    f.doc = json!({
        "asset":{"version":"2.0"}, "scene":0, "scenes":[{"nodes":[0]}],
        "nodes":[{"mesh":0,"skin":0,"children":[1,2,3,4]},{},{},{},{}],
        "skins":[{"joints":[1,2,3,4]}],
        "buffers":[{"uri":"mesh.bin","byteLength":84}],
        "bufferViews":[{"buffer":0,"byteLength":48},{"buffer":0,"byteOffset":48,"byteLength":16},
                       {"buffer":0,"byteOffset":64,"byteLength":16},{"buffer":0,"byteOffset":80,"byteLength":4}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3","min":[0,0,0],"max":[1,1,0.5]},
                     {"bufferView":1,"componentType":5121,"count":4,"type":"VEC4"},
                     {"bufferView":2,"componentType":5121,"normalized":true,"count":4,"type":"VEC4"},
                     {"bufferView":3,"componentType":5121,"count":4,"type":"SCALAR"}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0,"JOINTS_0":1,"WEIGHTS_0":2}}]}]
    });
    for (mode, indexed, corners) in [
        (5, false, [0, 1, 2, 2, 1, 3]),
        (5, true, [2, 0, 3, 3, 0, 1]),
        (6, false, [0, 1, 2, 0, 2, 3]),
        (6, true, [2, 0, 3, 2, 3, 1]),
    ] {
        let primitive = &mut f.doc["meshes"][0]["primitives"][0];
        primitive["mode"] = json!(mode);
        if indexed {
            primitive["indices"] = json!(3);
        } else {
            primitive.as_object_mut().unwrap().remove("indices");
        }
        let model =
            load_model_input(&f.write(), None, 1 << 20, None, ImportMode::Animated).unwrap();
        let mesh = &model.geometry.meshes[0];
        assert_eq!(mesh.indices, [0, 1, 2, 3, 4, 5]);
        let weights = model.rig.influences[0].as_ref().unwrap();
        assert_eq!(weights.len(), 6);
        for (i, &source) in corners.iter().enumerate() {
            assert_eq!(mesh.vertices[i].position, positions[source]);
            assert_eq!(weights[i].joints[0], source as u16);
            assert_eq!(weights[i].weights[0], 1.);
        }
        for (verts, ids) in mesh
            .vertices
            .as_chunks::<3>()
            .0
            .iter()
            .zip(corners.as_chunks::<3>().0)
        {
            let xyz = |i: usize| glam::Vec3::from_array(positions[ids[i]]);
            let normal = (xyz(1) - xyz(0)).cross(xyz(2) - xyz(0)).normalize();
            assert!(
                verts
                    .iter()
                    .all(|v| glam::Vec3::from_array(v.normal).abs_diff_eq(normal, 1e-6))
            );
        }
    }
}
