use super::*;
use serde_json::{Value, json};
use std::{fs, path::PathBuf};
const BUDGETS: &str = include_str!("../../../assets/budgets.toml");
struct Fixture {
    dir: PathBuf,
    doc: Value,
    bin: Vec<u8>,
}
impl Fixture {
    fn new() -> Self {
        static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "ube-check-{}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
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
        let f = Self { dir, doc, bin };
        f.write();
        f.image(8, 8);
        fs::write(f.dir.join("budgets.toml"), BUDGETS).unwrap();
        crate::create_metadata(&f.root(), &[]).unwrap();
        f
    }
    fn root(&self) -> AssetRoot {
        AssetRoot::discover(Some(&self.dir)).unwrap()
    }
    fn write(&self) {
        fs::write(
            self.dir.join("model.gltf"),
            serde_json::to_vec(&self.doc).unwrap(),
        )
        .unwrap();
        fs::write(self.dir.join("mesh.bin"), &self.bin).unwrap();
    }
    fn image(&self, w: u32, h: u32) {
        image::RgbaImage::from_pixel(w, h, image::Rgba([128u8, 64, 32, 255]))
            .save(self.dir.join("image.png"))
            .unwrap();
    }
    fn report(&self, path: &str) -> ValidationReport {
        self.write();
        check_assets(&self.root(), &[path.into()], "budgets.toml")
    }
    fn has(&self, path: &str, rule: Rule) {
        let r = self.report(path);
        assert!(!r.passed, "{r:?}");
        assert!(r.issues.iter().any(|i| i.rule == rule), "{r:?}");
    }
    fn settings(&self, path: &str, v: Value) {
        let file = self.dir.join(format!("{path}.meta"));
        let mut m: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        m["settings"] = v;
        fs::write(file, serde_json::to_vec(&m).unwrap()).unwrap();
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
                .starts_with("ube-check-")
        {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}
#[cfg(feature = "model-cook")]
#[test]
fn validation_checks_rigged_source_and_cooked_geometry_without_losing_the_animation() {
    let fixture = Fixture::new();
    let root = fixture.root();
    let worker =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/models/StreetWorker.glb");
    fs::copy(worker, fixture.dir.join("actor.glb")).unwrap();
    crate::create_metadata(&root, &[]).unwrap();
    let registry = AssetRegistry::scan_legacy(&root).unwrap();
    let snapshot = crate::cook_cache::CookSnapshot::capture_selected_model(
        &root,
        &registry,
        "actor.glb",
        json!({}),
        crate::model_codec::MODEL_COOK_VERSION,
        crate::cook_cache::CookLimits::default(),
    )
    .unwrap();
    let bytes = crate::model_codec::cook_model(&snapshot, Default::default(), LIMIT).unwrap();
    fs::write(fixture.dir.join("actor.ubem"), bytes).unwrap();
    crate::create_metadata(&root, &[]).unwrap();
    for path in ["actor.glb", "actor.ubem"] {
        let report = fixture.report(path);
        assert!(report.passed, "{report:?}");
        assert!(report.assets[0].content_decoded && report.assets[0].triangles > 0);
        let actor = crate::rig::load_animated_gltf(&root, path).unwrap();
        assert!(!actor.clips.is_empty());
        assert!(crate::load_static_gltf_from_root(&root, path).is_err());
    }
}

#[test]
fn budget_schema_is_strict_bounded_and_inclusive() {
    assert_eq!(
        AssetBudgets::parse(BUDGETS.as_bytes())
            .unwrap()
            .prop
            .max_triangles,
        50000
    );
    for s in [
        BUDGETS.replace("version = 1", "version = 2"),
        BUDGETS.replace("[prop]", "[unknown]"),
        BUDGETS.replace("max_texture_side = 2048", "max_texture_side = 0"),
        BUDGETS.replace("33554432", "536870913"),
        format!("{BUDGETS}\nunknown = 2"),
        "x".repeat(65537),
    ] {
        assert!(AssetBudgets::parse(s.as_bytes()).is_err());
    }
    let padding = format!("{BUDGETS}#{}", " ".repeat(65536 - BUDGETS.len() - 1));
    assert_eq!(padding.len(), 65536);
    assert!(AssetBudgets::parse(padding.as_bytes()).is_ok());
    let f = Fixture::new();
    fs::write(f.dir.join("budgets.toml"), "version=2").unwrap();
    f.has("model.gltf", Rule::BudgetConfig);
}
#[test]
fn missing_attributes_and_primitive_modes_have_specific_rules_but_textureless_uv_is_optional() {
    let mut f = Fixture::new();
    assert!(f.report("model.gltf").passed);
    let attrs = f.doc["meshes"][0]["primitives"][0]["attributes"].clone();
    f.doc["meshes"][0]["primitives"][0]["attributes"]
        .as_object_mut()
        .unwrap()
        .remove("TEXCOORD_0");
    assert!(f.report("model.gltf").passed);
    f.doc["meshes"][0]["primitives"][0]["attributes"] = attrs;
    f.doc["meshes"][0]["primitives"][0]["attributes"]
        .as_object_mut()
        .unwrap()
        .remove("NORMAL");
    f.has("model.gltf", Rule::MissingNormals);
    f.doc["meshes"][0]["primitives"][0]["attributes"]["NORMAL"] = json!(1);
    f.doc["images"] = json!([{"uri":"image.png"}]);
    f.doc["textures"] = json!([{"source":0}]);
    f.doc["materials"] = json!([{"pbrMetallicRoughness":{"baseColorTexture":{"index":0}}}]);
    f.doc["meshes"][0]["primitives"][0]["material"] = json!(0);
    f.doc["meshes"][0]["primitives"][0]["attributes"]
        .as_object_mut()
        .unwrap()
        .remove("TEXCOORD_0");
    f.has("model.gltf", Rule::MissingUv);
    f.doc["meshes"][0]["primitives"][0]["mode"] = json!(1);
    f.has("model.gltf", Rule::PrimitiveType);
}
#[test]
fn graph_instance_budgets_unapplied_scale_and_scale_independent_degeneracy_are_checked() {
    let mut f = Fixture::new();
    fs::write(
        f.dir.join("budgets.toml"),
        BUDGETS.replace("max_triangles = 50000", "max_triangles = 1"),
    )
    .unwrap();
    let first = f.report("model.gltf");
    assert!(first.passed);
    assert_eq!(first.assets[0].triangles, 1);
    f.doc["nodes"] = json!([{"mesh":0},{"mesh":0}]);
    f.doc["scenes"][0]["nodes"] = json!([0, 1]);
    f.has("model.gltf", Rule::TriangleBudget);
    let m = f.report("model.gltf").assets.remove(0);
    assert_eq!((m.unique_triangles, m.triangles), (1, 2));
    f.doc["nodes"] = json!([{"mesh":0,"scale":[2,1,1]}]);
    f.doc["scenes"][0]["nodes"] = json!([0]);
    f.has("model.gltf", Rule::UnappliedScale);
    f.doc["nodes"] = json!([{"mesh":0}]);
    let first = f.bin[..12].to_vec();
    f.bin[24..36].copy_from_slice(&first);
    f.has("model.gltf", Rule::DegenerateTriangles);
    let mut tiny = Fixture::new();
    for coordinate in tiny.bin[..36].as_chunks_mut::<4>().0 {
        *coordinate = (f32::from_le_bytes(*coordinate) * 1e-8).to_le_bytes();
    }
    let valid = tiny.report("model.gltf");
    assert!(
        valid.passed,
        "valid tiny geometry must not trip an absolute area threshold: {valid:?}"
    );
}
#[test]
fn texture_dimensions_mips_bytes_and_categories_are_enforced_at_exact_boundaries() {
    let f = Fixture::new();
    let budgets = BUDGETS
        .replace("max_texture_side = 2048", "max_texture_side = 8")
        .replace("33554432", "340");
    fs::write(f.dir.join("budgets.toml"), &budgets).unwrap();
    let r = f.report("image.png");
    assert!(r.passed);
    assert_eq!(r.assets[0].texture_rgba_bytes, 340);
    fs::write(f.dir.join("budgets.toml"), budgets.replace("340", "339")).unwrap();
    f.has("image.png", Rule::TextureBudget);
    fs::write(
        f.dir.join("budgets.toml"),
        BUDGETS.replace("max_texture_side = 2048", "max_texture_side = 4"),
    )
    .unwrap();
    f.has("image.png", Rule::TextureSize);
    f.settings("image.png", json!({"category":"building"}));
    assert!(f.report("image.png").passed);
    f.settings("image.png", json!({"category":"hero"}));
    f.has("image.png", Rule::Category);
    f.settings("image.png", json!({}));
    f.image(5, 3);
    f.has("image.png", Rule::MissingMips);
    fs::write(f.dir.join("image.png"), b"invalid image").unwrap();
    f.has("image.png", Rule::InvalidAsset);
}
#[test]
fn metadata_errors_and_bounded_selection_fail_without_writes() {
    let f = Fixture::new();
    fs::remove_file(f.dir.join("image.png.meta")).unwrap();
    f.has("model.gltf", Rule::MissingMetadata);
    crate::create_metadata(&f.root(), &[]).unwrap();
    fs::copy(f.dir.join("image.png"), f.dir.join("copy.png")).unwrap();
    fs::copy(f.dir.join("image.png.meta"), f.dir.join("copy.png.meta")).unwrap();
    f.has("model.gltf", Rule::DuplicateId);
    fs::remove_file(f.dir.join("copy.png.meta")).unwrap();
    fs::remove_file(f.dir.join("copy.png")).unwrap();
    fs::write(f.dir.join("image.png.meta"), b"bad metadata").unwrap();
    f.has("model.gltf", Rule::Metadata);
    fs::remove_file(f.dir.join("image.png.meta")).unwrap();
    crate::create_metadata(&f.root(), &[]).unwrap();
    let names = (0..4097)
        .map(|n| format!("asset-{n}.png"))
        .collect::<Vec<_>>();
    let r = check_assets(&f.root(), &names, "budgets.toml");
    assert!(r.issues.iter().any(|i| i.rule == Rule::ValidationLimit));
}
#[test]
fn standalone_material_counts_shared_images_once_and_checks_leaf_mips() {
    let f = Fixture::new();
    let doc = json!({"version":1,"base_color_texture":{"asset":{"path":"image.png"}},"emissive_texture":{"asset":{"path":"image.png"}}});
    fs::write(
        f.dir.join("surface.material.json"),
        serde_json::to_vec(&doc).unwrap(),
    )
    .unwrap();
    crate::create_metadata(&f.root(), &[]).unwrap();
    fs::write(
        f.dir.join("budgets.toml"),
        BUDGETS.replace("33554432", "340"),
    )
    .unwrap();
    let r = f.report("surface.material.json");
    assert!(r.passed, "{r:?}");
    assert_eq!(
        (r.assets[0].images, r.assets[0].texture_rgba_bytes),
        (1, 340)
    );
    f.image(5, 3);
    f.has("surface.material.json", Rule::MissingMips);
}
#[cfg(feature = "texture-cook")]
#[test]
fn full_npot_dds_mips_pass_while_base_only_dds_is_reported() {
    let f = Fixture::new();
    f.image(5, 3);
    let bytes = crate::cook_dds(
        &f.root(),
        "image.png",
        crate::DdsFormat::Rgba8,
        crate::TextureColorSpace::Srgb,
        4096,
    )
    .unwrap();
    fs::write(f.dir.join("cooked.dds"), &bytes).unwrap();
    crate::create_metadata(&f.root(), &[]).unwrap();
    let r = f.report("cooked.dds");
    assert!(r.passed, "{r:?}");
    let mut base = bytes[..148 + 5 * 3 * 4].to_vec();
    base[28..32].copy_from_slice(&1u32.to_le_bytes());
    fs::write(f.dir.join("cooked.dds"), base).unwrap();
    f.has("cooked.dds", Rule::MissingMips);
}

#[cfg(all(feature = "texture-cook", feature = "model-cook"))]
#[test]
fn dds_model_texture_selects_snapshots_and_preserves_authored_mips() {
    let mut f = Fixture::new();
    f.image(5, 3);
    let root = f.root();
    let mut bytes = crate::cook_dds(
        &root,
        "image.png",
        crate::DdsFormat::Rgba8,
        crate::TextureColorSpace::Srgb,
        4096,
    )
    .unwrap();
    let marker = [7, 29, 113, 217];
    let tail = bytes.len() - 4;
    bytes[tail..].copy_from_slice(&marker);
    fs::write(f.dir.join("wire.dds"), &bytes).unwrap();
    crate::create_metadata(&root, &[]).unwrap();
    f.doc["images"] = json!([{"uri":"unused.png"},{"uri":"wire.dds"}]);
    f.doc["extensionsUsed"] = json!(["MSFT_texture_dds"]);
    f.doc["textures"] = json!([{"source":0,"extensions":{"MSFT_texture_dds":{"source":1}}}]);
    f.doc["materials"] = json!([{"pbrMetallicRoughness":{"baseColorTexture":{"index":0}}}]);
    f.doc["meshes"][0]["primitives"][0]["material"] = json!(0);
    assert!(f.report("model.gltf").passed);
    f.doc["textures"][0]
        .as_object_mut()
        .unwrap()
        .remove("source");
    f.doc["extensionsRequired"] = json!(["MSFT_texture_dds"]);
    assert!(f.report("model.gltf").passed);
    let registry = AssetRegistry::scan_legacy(&root).unwrap();
    let snapshot = crate::cook_cache::CookSnapshot::capture_selected_model(
        &root,
        &registry,
        "model.gltf",
        json!({}),
        crate::model_codec::MODEL_COOK_VERSION,
        crate::cook_cache::CookLimits::default(),
    )
    .unwrap();
    let mut base_only = bytes[..148 + 5 * 3 * 4].to_vec();
    base_only[28..32].copy_from_slice(&1u32.to_le_bytes());
    fs::write(f.dir.join("wire.dds"), base_only).unwrap();
    f.has("model.gltf", Rule::MissingMips);
    fs::write(f.dir.join("wire.dds"), b"invalid DDS").unwrap();
    f.has("model.gltf", Rule::InvalidAsset);
    f.doc["textures"][0]["extensions"]["MSFT_texture_dds"]["source"] = json!(9999);
    f.has("model.gltf", Rule::InvalidAsset);
    let cooked = crate::model_codec::cook_model(&snapshot, Default::default(), LIMIT).unwrap();
    let model = crate::model_codec::decode_model(&cooked, LIMIT)
        .unwrap()
        .model;
    let image = &model.meshes[0]
        .material
        .base_color_texture
        .as_ref()
        .unwrap()
        .image;
    assert_eq!(image.mips.last().unwrap().srgb, marker);
}

#[test]
fn selected_scene_ignores_unused_primitives_and_bounds_root_collection() {
    let mut f = Fixture::new();
    f.doc["meshes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"primitives":[{"attributes":{"POSITION":0},"indices":3,"mode":1}]}));
    assert!(f.report("model.gltf").passed);
    f.doc["nodes"] = Value::Array((0..=crate::MAX_MODEL_NODES).map(|_| json!({})).collect());
    f.doc["scenes"][0]["nodes"] =
        Value::Array((0..=crate::MAX_MODEL_NODES).map(|n| json!(n)).collect());
    let r = f.report("model.gltf");
    assert!(!r.passed);
    assert!(
        r.issues
            .iter()
            .any(|i| i.details.contains("pending roots exceed limit")),
        "{r:?}"
    );
}

#[test]
fn unsupported_images_scene_validation_metadata_coverage_and_utf8_diagnostics_are_explicit() {
    let f = Fixture::new();
    fs::write(f.dir.join("bad.ktx2"), b"unsupported").unwrap();
    fs::write(f.dir.join("note.scene.json"), b"invalid scene").unwrap();
    fs::write(f.dir.join("note.prefab.json"), b"invalid prefab").unwrap();
    fs::write(f.dir.join("note.ttf"), b"invalid font").unwrap();
    crate::create_metadata(&f.root(), &[]).unwrap();
    f.has("bad.ktx2", Rule::InvalidAsset);
    f.has("note.scene.json", Rule::InvalidAsset);
    f.has("note.prefab.json", Rule::InvalidAsset);
    fs::write(
        f.dir.join("note.scene.json"),
        serde_json::to_vec(&engine_scene::Scene::new().to_document().unwrap()).unwrap(),
    )
    .unwrap();
    let scene = f.report("note.scene.json");
    assert!(scene.passed && scene.content_coverage_complete);
    assert!(scene.assets[0].content_decoded);
    assert_eq!(scene.assets[0].coverage, "scene");
    let root = f.root();
    let assets = AssetRegistry::scan(&root).unwrap();
    let id = assets.metadata("note.prefab.json").unwrap().unwrap().id;
    let prefab = engine_scene::PrefabDocument {
        version: engine_scene::PREFAB_FORMAT_VERSION,
        id,
        nodes: Vec::new(),
        mounts: Vec::new(),
    };
    fs::write(
        f.dir.join("note.prefab.json"),
        serde_json::to_vec(&prefab).unwrap(),
    )
    .unwrap();
    let prefab = f.report("note.prefab.json");
    assert!(prefab.passed && prefab.content_coverage_complete);
    assert!(prefab.assets[0].content_decoded);
    assert_eq!(prefab.assets[0].coverage, "prefab");
    f.has("note.ttf", Rule::InvalidAsset);
    fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/fonts/IBMPlexMono-Regular.ttf"),
        f.dir.join("note.ttf"),
    )
    .unwrap();
    let mut r = f.report("note.ttf");
    assert!(r.passed && r.content_coverage_complete);
    assert!(r.assets[0].content_decoded);
    assert_eq!(r.assets[0].coverage, "font");
    r.issue(&"é".repeat(4096), Rule::InvalidAsset, "😀".repeat(4096));
    assert_eq!(r.issues[0].path.len(), 4096);
    assert_eq!(r.issues[0].details.len(), 4096);
    serde_json::to_vec(&r).unwrap();
    let paths = vec!["x".repeat(4097)];
    let r = check_assets(&f.root(), &paths, "budgets.toml");
    assert!(r.issues.iter().any(|i| i.rule == Rule::ValidationLimit));
}
