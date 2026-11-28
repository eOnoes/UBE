use super::*;
use glam::{Mat4, Vec3};
use std::{fs, sync::Arc};
fn node(name: &str, parent: Option<usize>, matrix: Mat4, primitives: Vec<usize>) -> ModelNode {
    ModelNode {
        source_index: 0,
        name: Some(name.into()),
        parent,
        local: matrix.to_cols_array_2d(),
        primitives,
    }
}
#[test]
fn exact_affine_hierarchy_preserves_shear_instances_and_atomic_named_edits() {
    let mut graph = ModelGraph::new(
        vec![
            node(
                "root",
                None,
                Mat4::from_scale(Vec3::new(2., 1., 1.)),
                vec![],
            ),
            node(
                "child",
                Some(0),
                Mat4::from_rotation_z(std::f32::consts::FRAC_PI_4),
                vec![0],
            ),
            node(
                "instance",
                None,
                Mat4::from_translation(Vec3::X * 3.),
                vec![0],
            ),
        ],
        1,
    )
    .unwrap();
    let m = graph.instances()[0].transform;
    assert!((m[0][0] - 2f32.sqrt()).abs() < 1e-6);
    assert!((m[0][1] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
    assert!((m[0][0] * m[1][0] + m[0][1] * m[1][1]).abs() > 1.);
    assert_eq!(
        graph.instances()[0].primitive,
        graph.instances()[1].primitive
    );
    let old = graph.clone();
    for matrix in [
        Mat4::ZERO,
        Mat4::from_scale(Vec3::splat(f32::INFINITY)),
        Mat4::from_cols_array(&[
            1., 0., 0., 0.5, 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
        ]),
    ] {
        assert!(
            graph
                .set_named_local("child", matrix.to_cols_array_2d())
                .is_err()
        );
        assert_eq!(graph, old);
    }
    graph
        .set_named_local(
            "root",
            Mat4::from_translation(Vec3::X * 4.).to_cols_array_2d(),
        )
        .unwrap();
    assert_eq!(graph.instances()[0].transform[3][0], 4.);
    assert_eq!(graph.instances()[1].transform[3][0], 3.);
    assert!(
        graph
            .set_named_local("missing", Mat4::IDENTITY.to_cols_array_2d())
            .is_err()
    );
    assert!(ModelGraph::new(vec![node("bad", Some(0), Mat4::IDENTITY, vec![0])], 1).is_err());
    assert!(ModelGraph::new(vec![node("bad", None, Mat4::IDENTITY, vec![1])], 1).is_err());
    let duplicate = ModelGraph::new(
        vec![
            node("same", None, Mat4::IDENTITY, vec![]),
            node("same", None, Mat4::IDENTITY, vec![]),
        ],
        0,
    )
    .unwrap();
    assert!(
        duplicate
            .node_named("same")
            .unwrap_err()
            .to_string()
            .contains("ambiguous")
    );
}
#[test]
fn bake_uses_inverse_transpose_and_reflection_winding_with_shared_images() {
    let mut model = StaticModel::placeholder();
    model.meshes[0].vertices = vec![
        ModelVertex {
            position: [1., 0., 0.],
            normal: [std::f32::consts::FRAC_1_SQRT_2; 3],
            tex_coord: [0.; 2],
            tex_coord_1: [0.; 2],
            ..Default::default()
        };
        3
    ];
    for v in &mut model.meshes[0].vertices {
        v.normal[2] = 0.;
    }
    model.meshes[0].indices = vec![0, 1, 2];
    model.graph = ModelGraph::new(
        vec![node(
            "mirror",
            None,
            Mat4::from_scale(Vec3::new(-2., 1., 1.)),
            vec![0],
        )],
        1,
    )
    .unwrap();
    let baked = model.baked().unwrap();
    let mesh = &baked.meshes[0];
    assert_eq!(mesh.vertices[0].position, [-2., 0., 0.]);
    assert_eq!(mesh.indices, [0, 2, 1]);
    let n = mesh.vertices[0].normal;
    assert!((n[0] + 1. / 5f32.sqrt()).abs() < 1e-6 && (n[1] - 2. / 5f32.sqrt()).abs() < 1e-6);
    assert!((-2. * n[0] - n[1]).abs() < 1e-6);
    assert!(Arc::ptr_eq(&mesh.material, &model.meshes[0].material));
}
struct Fixture {
    dir: PathBuf,
    document: serde_json::Value,
    bin: Vec<u8>,
}
impl Fixture {
    fn new() -> Self {
        static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "ube-graph-{}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let dir = fs::canonicalize(dir).unwrap();
        let bytes = fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models/BoxTextured.glb"),
        )
        .unwrap();
        let length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let document = serde_json::from_slice(&bytes[20..20 + length]).unwrap();
        let start = 20 + length;
        let count = u32::from_le_bytes(bytes[start..start + 4].try_into().unwrap()) as usize;
        Self {
            dir,
            document,
            bin: bytes[start + 8..start + 8 + count].to_vec(),
        }
    }
    fn write(&self) -> PathBuf {
        let mut json = serde_json::to_vec(&self.document).unwrap();
        while !json.len().is_multiple_of(4) {
            json.push(b' ');
        }
        let mut out = Vec::new();
        for v in [
            0x46546c67u32,
            2,
            (28 + json.len() + self.bin.len()) as u32,
            json.len() as u32,
            0x4e4f534a,
        ] {
            out.extend(v.to_le_bytes());
        }
        out.extend(json);
        out.extend((self.bin.len() as u32).to_le_bytes());
        out.extend(0x004e4942u32.to_le_bytes());
        out.extend(&self.bin);
        let path = self.dir.join("fixture.glb");
        fs::write(&path, out).unwrap();
        path
    }
    fn load(&self) -> Result<StaticModel, AssetError> {
        load_static_gltf(self.write())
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
                .starts_with("ube-graph-")
        {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}
#[test]
fn selected_scene_skips_unused_mesh_images_buffers_and_shares_geometry_and_image_payloads() {
    let mut f = Fixture::new();
    let primitive = f.document["meshes"][0]["primitives"][0].clone();
    f.document["meshes"][0]["primitives"]
        .as_array_mut()
        .unwrap()
        .push(primitive.clone());
    let mut unused = primitive;
    unused["mode"] = serde_json::json!(0);
    f.document["meshes"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"primitives":[unused]}));
    f.document["nodes"] = serde_json::json!([{"name":"root","scale":[2,1,1],"children":[1,2]}, {"name":"a","mesh":0,"translation":[1,0,0]}, {"name":"b","mesh":0,"scale":[-1,1,1]}, {"mesh":1}]);
    f.document["scenes"] = serde_json::json!([{"nodes":[3]},{"nodes":[0]}]);
    f.document["scene"] = serde_json::json!(1);
    f.document["images"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"uri":"missing-unused.png"}));
    f.document["buffers"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"uri":"missing-unused.bin","byteLength":4}));
    let model = f.load().unwrap();
    assert_eq!(model.meshes.len(), 2);
    assert_eq!(model.graph.nodes().len(), 3);
    assert_eq!(model.graph.instances().len(), 4);
    assert_eq!(model.graph.instances()[0].transform[3][0], 2.);
    assert!(Arc::ptr_eq(
        &model.meshes[0].material,
        &model.meshes[1].material
    ));
    let baked = model.baked().unwrap();
    assert_eq!(baked.meshes.len(), 4);
    assert!(baked.retained_bytes() > model.retained_bytes());
    f.document["scenes"][0]["nodes"] = serde_json::json!([0]);
    f.document.as_object_mut().unwrap().remove("scene");
    assert_eq!(f.load().unwrap().graph.instances().len(), 4);
    f.document["scenes"] = serde_json::json!([]);
    assert!(f.load().unwrap_err().to_string().contains("no scene"));
}
#[test]
fn malformed_or_unsupported_selected_graphs_and_dependencies_fail_with_context() {
    let mut f = Fixture::new();
    let original = f.document.clone();
    for kind in [
        "cycle",
        "singular",
        "morph",
        "missing-image",
        "accessor",
        "attribute-count",
    ] {
        f.document = original.clone();
        match kind {
            "cycle" => {
                f.document["nodes"][0]["children"] = serde_json::json!([0]);
            }
            "singular" => {
                f.document["nodes"][0]
                    .as_object_mut()
                    .unwrap()
                    .remove("matrix");
                f.document["nodes"][0]["scale"] = serde_json::json!([0, 1, 1]);
            }
            "morph" => {
                f.document["meshes"][0]["primitives"][0]["targets"] =
                    serde_json::json!([{"POSITION":0}]);
            }
            "missing-image" => {
                f.document["images"][0] = serde_json::json!({"uri":"missing-image.png"});
            }
            "accessor" => {
                f.document["bufferViews"][0]["byteOffset"] = serde_json::json!(1000000);
            }
            _ => {
                let index = f.document["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_0"]
                    .as_u64()
                    .unwrap() as usize;
                f.document["accessors"][index]["count"] = serde_json::json!(2);
            }
        }
        let error = f.load().unwrap_err().to_string();
        assert!(error.contains("fixture.glb"), "{kind}: {error}");
        if kind == "cycle" {
            assert!(error.contains("cycle"), "{error}");
        }
        if kind == "attribute-count" {
            assert!(error.contains("counts differ"), "{error}");
        }
    }
}

#[test]
fn flat_graph_rejects_oversized_instance_count_before_collecting_indices() {
    assert!(ModelGraph::flat(super::graph::MAX_MODEL_INSTANCES + 1).is_err());
}

#[test]
fn gltf_material_fields_uv1_and_shared_images_survive_import_and_bake() {
    let mut f = Fixture::new();
    let uv = f.document["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_0"].clone();
    f.document["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_1"] = uv;
    f.document["samplers"] =
        serde_json::json!([{"magFilter":9728,"minFilter":9986,"wrapS":33071,"wrapT":33648}]);
    f.document["textures"][0]["sampler"] = serde_json::json!(0);
    f.document["materials"][0] = serde_json::json!({"pbrMetallicRoughness":{"baseColorFactor":[0.2,0.4,0.8,0.6],"baseColorTexture":{"index":0,"texCoord":1},"metallicFactor":0.3,"roughnessFactor":0.7,"metallicRoughnessTexture":{"index":0}},"alphaMode":"MASK","alphaCutoff":0.25,"doubleSided":true,"emissiveFactor":[0.1,0.2,0.3],"emissiveTexture":{"index":0},"normalTexture":{"index":0,"scale":0.4},"occlusionTexture":{"index":0,"strength":0.6}});
    let model = f.load().unwrap();
    let m = &model.meshes[0].material;
    assert_eq!(m.base_color_factor, [0.2, 0.4, 0.8, 0.6]);
    assert_eq!(m.alpha_mode, AlphaMode::Mask);
    assert_eq!(m.alpha_cutoff, 0.25);
    assert!(m.double_sided);
    assert_eq!(m.emissive_factor, [0.1, 0.2, 0.3]);
    assert_eq!(
        (
            m.metallic_factor,
            m.roughness_factor,
            m.normal_scale,
            m.occlusion_strength
        ),
        (0.3, 0.7, 0.4, 0.6)
    );
    let base = m.base_color_texture.as_ref().unwrap();
    assert_eq!(base.tex_coord, 1);
    assert_eq!(
        base.sampler,
        SamplerSettings {
            wrap_u: WrapMode::Clamp,
            wrap_v: WrapMode::Mirror,
            mag: TextureFilter::Nearest,
            min: TextureFilter::Nearest,
            mip: Some(TextureFilter::Linear)
        }
    );
    assert!(m.textures().all(|t| Arc::ptr_eq(&t.image, &base.image)));
    assert!(
        model.meshes[0]
            .vertices
            .iter()
            .all(|v| v.tex_coord == v.tex_coord_1)
    );
    let baked = model.baked().unwrap();
    assert!(Arc::ptr_eq(m, &baked.meshes[0].material));
    let mut duplicate = model.clone();
    duplicate.meshes.push(model.meshes[0].clone());
    assert_eq!(
        duplicate.upload_bytes() - model.upload_bytes(),
        model.meshes[0].vertices.len() * size_of::<ModelVertex>()
            + model.meshes[0].indices.len() * 4
    );
}
#[test]
fn textureless_material_does_not_require_uvs_or_unused_images() {
    let mut f = Fixture::new();
    f.document["materials"][0] =
        serde_json::json!({"pbrMetallicRoughness":{"baseColorFactor":[1,0,0,1]}});
    f.document["meshes"][0]["primitives"][0]["attributes"]
        .as_object_mut()
        .unwrap()
        .remove("TEXCOORD_0");
    f.document["images"][0] = serde_json::json!({"uri":"unused-missing.png"});
    let model = f.load().unwrap();
    let m = &model.meshes[0].material;
    assert!(m.base_color_texture.is_none());
    assert_eq!(m.base_color_factor, [1., 0., 0., 1.]);
    assert_eq!((m.metallic_factor, m.roughness_factor), (1., 1.));
    assert!(
        model.meshes[0]
            .vertices
            .iter()
            .all(|v| v.tex_coord == [0.; 2])
    );
}
#[test]
fn missing_referenced_uvs_and_pbr_images_fail_contextually() {
    let mut f = Fixture::new();
    let original = f.document.clone();
    for set in [1, 2] {
        f.document = original.clone();
        f.document["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"]["texCoord"] =
            serde_json::json!(set);
        let e = f.load().unwrap_err().to_string();
        assert!(e.contains("fixture.glb"));
        assert!(
            e.contains(if set == 1 {
                "missing TEXCOORD_1"
            } else {
                "unsupported UV set 2"
            }),
            "{e}"
        );
    }
    f.document = original;
    f.document["materials"][0]["normalTexture"] = serde_json::json!({"index":1});
    f.document["images"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"uri":"missing-normal.png"}));
    f.document["textures"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"source":1}));
    assert!(f.load().unwrap_err().to_string().contains("fixture.glb"));
}

#[test]
fn required_material_extension_is_rejected_instead_of_silently_rendered_as_core() {
    let mut f = Fixture::new();
    f.document["extensionsUsed"] = serde_json::json!(["KHR_materials_unlit"]);
    f.document["extensionsRequired"] = serde_json::json!(["KHR_materials_unlit"]);
    let error = f.load().unwrap_err().to_string();
    assert!(
        error.contains("KHR_materials_unlit") && error.contains("fixture.glb"),
        "{error}"
    );
}

#[test]
fn gltf_emissive_strength_survives_import_and_cooking() {
    use serde_json::json;
    const EXT: &str = "KHR_materials_emissive_strength";
    let mut f = Fixture::new();
    f.document["materials"][0]["emissiveFactor"] = json!([0.25, 0.5, 1.0]);
    f.document["materials"][0]["emissiveTexture"] = json!({"index": 0});
    f.document["extensionsUsed"] = json!([EXT]);
    let root = AssetRoot::discover(Some(&f.dir)).unwrap();
    for (extension, expected) in [
        (json!({}), [0.25, 0.5, 1.]),
        (json!({"emissiveStrength": 0}), [0.; 3]),
        (json!({"emissiveStrength": 4}), [1., 2., 4.]),
    ] {
        f.document["materials"][0]["extensions"][EXT] = extension;
        for required in [false, true] {
            f.document["extensionsRequired"] = if required { json!([EXT]) } else { json!([]) };
            let model = f.load().unwrap();
            let material = &model.meshes[0].material;
            assert_eq!(material.emissive_factor, expected);
            assert!(material.emissive_texture.is_some());
            assert!(
                animation::load_gltf_clips(&root, "fixture.glb")
                    .unwrap()
                    .is_empty()
            );
            #[cfg(feature = "model-cook")]
            {
                let bytes = model_codec::encode_model(model, Default::default(), 8 << 20).unwrap();
                let cooked = model_codec::decode_model(&bytes, 8 << 20).unwrap();
                let material = &cooked.model.meshes[0].material;
                assert_eq!(material.emissive_factor, expected);
                assert!(material.emissive_texture.is_some());
            }
        }
    }
    f.document["materials"][0]["extensions"][EXT] = json!({"emissiveStrength": -1});
    assert!(
        f.load()
            .unwrap_err()
            .to_string()
            .contains("emissiveStrength")
    );
    f.document["materials"][0]["extensions"][EXT] = json!({});
    f.document["materials"][0]["extensions"]["KHR_materials_unlit"] = json!({});
    assert!(f.load().unwrap_err().to_string().contains("unlit"));
    f.document["materials"][0]["extensions"] = json!({});
    f.document["materials"][0]["emissiveFactor"] = json!([1.5, 0, 0]);
    assert!(f.load().unwrap_err().to_string().contains("emissiveFactor"));
}
