use super::*;
use crate::pack_builder::{
    build_pack_with_policy, build_pack_with_registry, check_pack, check_pack_with_registry,
};
use crate::validation::{check_assets, check_assets_with_registry};
use engine_scene::{
    Component, ComponentCodec, ComponentInspection, ComponentRegistry, Scene, Transform,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io::Cursor, path::PathBuf};

#[derive(Clone, Serialize, Deserialize)]
struct Inventory(u32);
impl Component for Inventory {
    const TYPE_NAME: &'static str = "test.scene.inventory.v1";
}
fn schema() -> Arc<ComponentRegistry> {
    let mut registry = ComponentRegistry::new();
    registry
        .register_serde::<Inventory>(Default::default(), |value| {
            if value.0 <= 10 {
                Ok(())
            } else {
                Err("inventory exceeds10".into())
            }
        })
        .unwrap();
    Arc::new(registry)
}
struct Fixture {
    dir: PathBuf,
    root: AssetRoot,
    schema: Arc<ComponentRegistry>,
    bytes: Vec<u8>,
}
impl Fixture {
    fn new() -> Self {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/phase-4");
        fs::create_dir_all(&base).unwrap();
        let dir = base.join(format!(
            "scene-tools-unit-{}",
            crate::AssetId::random().unwrap()
        ));
        fs::create_dir(&dir).unwrap();
        let sources = dir.join("source");
        fs::create_dir(&sources).unwrap();
        let schema = schema();
        let mut scene = Scene::with_component_registry(schema.clone());
        let entity = scene.spawn(Transform::default());
        scene.insert_component(entity, Inventory(7)).unwrap();
        engine_scene::save_scene(sources.join("world.scene.json"), &scene).unwrap();
        let bytes = fs::read(sources.join("world.scene.json")).unwrap();
        let meta = AssetMetadata {
            id: crate::AssetId::random().unwrap(),
            importer: "scene".into(),
            settings: BTreeMap::new(),
        };
        fs::write(
            sources.join("world.scene.json.meta"),
            serde_json::to_vec(&meta).unwrap(),
        )
        .unwrap();
        fs::write(
            sources.join("budgets.toml"),
            include_bytes!("../../../../assets/budgets.toml"),
        )
        .unwrap();
        let root = AssetRoot::discover(Some(&sources)).unwrap();
        Self {
            dir,
            root,
            schema,
            bytes,
        }
    }
    fn document(&self) -> serde_json::Value {
        serde_json::from_slice(&self.bytes).unwrap()
    }
    fn write(&self, document: serde_json::Value) {
        fs::write(
            self.dir.join("source/world.scene.json"),
            serde_json::to_vec(&document).unwrap(),
        )
        .unwrap();
    }
    fn build(&self) -> Result<Vec<u8>, String> {
        let assets = AssetRegistry::scan(&self.root).unwrap();
        let mut output = Cursor::new(Vec::new());
        build_pack_with_registry(
            &self.root,
            &assets,
            &self.dir.join("cache"),
            &Default::default(),
            self.schema.clone(),
            &mut output,
        )?;
        Ok(output.into_inner())
    }
}

#[test]
fn custom_scene_check_pack_and_source_free_load_preserve_original_payload() {
    let f = Fixture::new();
    let report = check_assets_with_registry(&f.root, &[], "budgets.toml", f.schema.clone());
    assert!(report.passed, "{:?}", report.issues);
    assert!(report.content_coverage_complete);
    assert_eq!(report.assets[0].coverage, "scene");
    assert!(report.assets[0].content_decoded);
    assert!(!check_assets(&f.root, &[], "budgets.toml").passed);
    let assets = AssetRegistry::scan(&f.root).unwrap();
    let mut rejected = Cursor::new(Vec::new());
    assert!(
        build_pack_with_policy(
            &f.root,
            &assets,
            &f.dir.join("cache"),
            &Default::default(),
            &mut rejected
        )
        .unwrap_err()
        .contains(Inventory::TYPE_NAME)
    );
    let bytes = f.build().unwrap();
    let repeated = f.build().unwrap();
    assert_eq!(bytes, repeated);
    let path = f.dir.join("assets.pak");
    fs::write(&path, &bytes).unwrap();
    let offline = f.dir.join("source-offline");
    assert_eq!(offline.parent(), Some(f.dir.as_path()));
    assert_eq!(f.dir.join("source").parent(), Some(f.dir.as_path()));
    fs::rename(f.dir.join("source"), offline).unwrap();
    let packed = AssetRoot::discover(Some(&path)).unwrap();
    assert!(packed.is_packed());
    assert_eq!(
        check_pack_with_registry(&packed, f.schema.clone()).unwrap(),
        1
    );
    assert!(
        check_pack(&packed)
            .unwrap_err()
            .contains(Inventory::TYPE_NAME)
    );
    let view = packed
        .read_view("world.scene.json", engine_scene::MAX_SCENE_BYTES as u64)
        .unwrap();
    assert_eq!(&*view, f.bytes.as_slice());
    let scene =
        engine_scene::load_scene_bytes_with_registry(&view, "world.scene.json", f.schema).unwrap();
    assert_eq!(
        scene.component::<Inventory>(scene.entities()[0]).unwrap().0,
        7
    );
}

#[test]
fn unknown_duplicate_and_invalid_game_data_are_rejected_by_checks_and_builds() {
    for case in ["unknown", "duplicate", "invalid"] {
        let f = Fixture::new();
        let mut doc = f.document();
        match case {
            "unknown" => {
                doc["entities"][0]["components"][0]["type_name"] =
                    serde_json::json!("test.future.v2")
            }
            "duplicate" => {
                let record = doc["entities"][0]["components"][0].clone();
                doc["entities"][0]["components"]
                    .as_array_mut()
                    .unwrap()
                    .push(record);
            }
            _ => doc["entities"][0]["components"][0]["value"] = serde_json::json!(11),
        }
        f.write(doc);
        let before = fs::read(f.dir.join("source/world.scene.json")).unwrap();
        assert!(!check_assets_with_registry(&f.root, &[], "budgets.toml", f.schema.clone()).passed);
        assert!(f.build().is_err());
        assert_eq!(
            fs::read(f.dir.join("source/world.scene.json")).unwrap(),
            before
        );
    }
}

#[test]
fn missing_and_wrong_kind_scene_references_cannot_pass_selected_scene_validation() {
    for name in ["missing.glb", "world.scene.json"] {
        let f = Fixture::new();
        let mut doc = f.document();
        doc["entities"][0]["model"] = serde_json::json!(name);
        f.write(doc);
        let report = check_assets_with_registry(
            &f.root,
            &["world.scene.json".into()],
            "budgets.toml",
            f.schema.clone(),
        );
        assert!(!report.passed);
        assert!(f.build().is_err());
    }
}

#[test]
fn a_decodable_but_unencodable_component_is_not_a_valid_release_scene() {
    #[derive(Clone)]
    struct Broken;
    impl Component for Broken {
        const TYPE_NAME: &'static str = "test.broken";
    }
    let mut f = Fixture::new();
    let mut registry = ComponentRegistry::new();
    registry
        .register_persistent::<Broken>(
            ComponentInspection::default(),
            ComponentCodec {
                encode: |_| Err("deliberate encoder failure".into()),
                decode: |_| Ok(Broken),
            },
            |_| Ok(()),
        )
        .unwrap();
    f.schema = Arc::new(registry);
    let mut doc = f.document();
    doc["entities"][0]["components"][0]["type_name"] = serde_json::json!(Broken::TYPE_NAME);
    doc["entities"][0]["components"][0]["value"] = serde_json::Value::Null;
    f.write(doc);
    assert!(!check_assets_with_registry(&f.root, &[], "budgets.toml", f.schema.clone()).passed);
    assert!(f.build().unwrap_err().contains("encoding"));
}
