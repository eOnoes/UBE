use super::*;
use crate::{
    AssetMetadata,
    pack_builder::{build_pack_with_registry, check_pack_with_registry},
    validation::check_assets_with_registry,
};
use engine_scene::{
    Component, ComponentRecord, PersistentId, PrefabMount, PrefabNode, PrefabNodeData, Transform,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, io::Cursor, path::PathBuf};

#[derive(Clone, Serialize, Deserialize)]
struct Health(u32);
impl Component for Health {
    const TYPE_NAME: &'static str = "prefab.health";
}
fn id(value: u32) -> crate::AssetId {
    format!("{value:032x}").parse().unwrap()
}
struct Fixture {
    dir: PathBuf,
    root: AssetRoot,
    schema: Arc<ComponentRegistry>,
}
impl Fixture {
    fn new() -> Self {
        let base = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/phase-4");
        fs::create_dir_all(&base).unwrap();
        let dir = base.join(format!(
            "prefab-tools-{}",
            crate::AssetId::random().unwrap()
        ));
        fs::create_dir(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let sources = dir.join("source");
        fs::create_dir(&sources).unwrap();
        let mut schema = ComponentRegistry::new();
        schema
            .register_serde::<Health>(Default::default(), |value| {
                if value.0 <= 100 {
                    Ok(())
                } else {
                    Err("health too high".into())
                }
            })
            .unwrap();
        let f = Self {
            root: AssetRoot::discover(Some(&sources)).unwrap(),
            dir,
            schema: Arc::new(schema),
        };
        for value in 1..=3 {
            let mut doc = PrefabDocument {
                version: engine_scene::PREFAB_FORMAT_VERSION,
                id: id(value),
                nodes: vec![PrefabNode {
                    key: "wall".into(),
                    name: "Wall".into(),
                    parent: None,
                    data: PrefabNodeData {
                        model: Some("renamed-old.glb".into()),
                        model_id: Some(id(4)),
                        components: vec![ComponentRecord {
                            type_name: Health::TYPE_NAME.into(),
                            value: serde_json::json!(75),
                        }],
                        ..Default::default()
                    },
                }],
                mounts: Vec::new(),
            };
            if value < 3 {
                doc.mounts = (0..2)
                    .map(|n| PrefabMount {
                        key: format!("copy{n}"),
                        asset: id(value + 1),
                        parent: Some("wall".into()),
                        transform: Transform::default(),
                    })
                    .collect();
            }
            f.write(value, &doc);
            f.meta(&format!("{value}.prefab.json"), value, "prefab");
        }
        fs::write(
            sources.join("actual.glb"),
            include_bytes!("../../../../assets/models/BoxTextured.glb"),
        )
        .unwrap();
        f.meta("actual.glb", 4, "gltf");
        fs::write(
            sources.join("budgets.toml"),
            include_bytes!("../../../../assets/budgets.toml"),
        )
        .unwrap();
        f
    }
    fn meta(&self, path: &str, value: u32, importer: &str) {
        fs::write(
            self.root.path().join(format!("{path}.meta")),
            serde_json::to_vec(&AssetMetadata {
                id: id(value),
                importer: importer.into(),
                settings: BTreeMap::new(),
            })
            .unwrap(),
        )
        .unwrap();
    }
    fn document(&self, value: u32) -> PrefabDocument {
        serde_json::from_slice(
            &fs::read(self.root.path().join(format!("{value}.prefab.json"))).unwrap(),
        )
        .unwrap()
    }
    fn write(&self, value: u32, doc: &PrefabDocument) {
        fs::write(
            self.root.path().join(format!("{value}.prefab.json")),
            serde_json::to_vec_pretty(doc).unwrap(),
        )
        .unwrap();
    }
    fn load(&self) -> Result<PrefabBlueprint, String> {
        load_prefab_blueprint(
            &self.root,
            &ResourceReference {
                path: "1.prefab.json".into(),
                id: None,
            },
            self.schema.clone(),
        )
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
fn nested_prefabs_check_and_pack_with_original_bytes_and_no_source_directory() {
    let f = Fixture::new();
    let plan = f.load().unwrap();
    assert_eq!(plan.nodes().len(), 13);
    let ids = plan.persistent_ids(PersistentId::new(17).unwrap()).unwrap();
    let report = check_assets_with_registry(
        &f.root,
        &["1.prefab.json".into()],
        "budgets.toml",
        f.schema.clone(),
    );
    assert!(
        report.passed && report.content_coverage_complete,
        "{:?}",
        report.issues
    );
    assert_eq!(report.assets[0].coverage, "prefab");
    let source = fs::read(f.root.path().join("1.prefab.json")).unwrap();
    let bytes = f.build().unwrap();
    assert_eq!(bytes, f.build().unwrap());
    let pak = f.dir.join("assets.pak");
    fs::write(&pak, bytes).unwrap();
    let offline = f.dir.join("source-offline");
    assert_eq!(
        f.root.path().canonicalize().unwrap().parent(),
        Some(f.dir.as_path())
    );
    assert_eq!(offline.parent().unwrap().canonicalize().unwrap(), f.dir);
    assert!(!offline.exists());
    fs::rename(f.root.path(), &offline).unwrap();
    assert!(!f.root.path().exists());
    let root = AssetRoot::discover(Some(&pak)).unwrap();
    assert!(root.is_packed());
    assert_eq!(
        check_pack_with_registry(&root, f.schema.clone()).unwrap(),
        4
    );
    assert_eq!(
        &*root
            .read_view("1.prefab.json", MAX_PREFAB_BYTES as u64)
            .unwrap(),
        source.as_slice()
    );
    let packed = load_prefab_blueprint(
        &root,
        &ResourceReference {
            path: "stale.prefab.json".into(),
            id: Some(id(1)),
        },
        f.schema.clone(),
    )
    .unwrap();
    assert_eq!(
        packed
            .persistent_ids(PersistentId::new(17).unwrap())
            .unwrap(),
        ids
    );
    assert_eq!(
        packed.node("nodes/wall").unwrap().data().components[0].value,
        serde_json::json!(75)
    );
    assert!(
        load_prefab_blueprint(
            &root,
            &ResourceReference {
                path: "1.prefab.json".into(),
                id: None
            },
            Arc::default()
        )
        .unwrap_err()
        .contains(Health::TYPE_NAME)
    );
    println!("PREFAB_PACK_ACCEPTANCE {}", f.dir.display());
}

#[test]
#[cfg(windows)]
fn captured_root_prepares_the_same_registered_dependency_tree() {
    let f = Fixture::new();
    let expected = f
        .load()
        .unwrap()
        .persistent_ids(PersistentId::new(17).unwrap())
        .unwrap();
    let pinned = f.root.pin_for_replay(Default::default()).unwrap();
    assert!(pinned.root().is_captured());
    let tree = load_prefab_blueprint(
        pinned.root(),
        &ResourceReference {
            path: "1.prefab.json".into(),
            id: None,
        },
        f.schema.clone(),
    )
    .unwrap();
    assert_eq!(
        tree.persistent_ids(PersistentId::new(17).unwrap()).unwrap(),
        expected
    );
}

#[test]
fn metadata_ids_dependency_kinds_cycles_and_unknown_components_are_not_ignored() {
    for case in 0..5 {
        let f = Fixture::new();
        let mut doc = f.document(1);
        match case {
            0 => doc.id = id(99),
            1 => doc.mounts[0].asset = id(99),
            2 => doc.mounts[0].asset = id(4),
            3 => doc.mounts[0].asset = id(1),
            4 => doc.nodes[0].data.components[0].type_name = "unknown.component".into(),
            _ => unreachable!(),
        }
        f.write(1, &doc);
        let error = f.load().unwrap_err();
        let expected = [
            "ID differs",
            "missing prefab",
            "wrong type",
            "cycle",
            "unknown.component",
        ][case];
        assert!(error.contains(expected), "{case}: {error}");
        let report = check_assets_with_registry(
            &f.root,
            &["1.prefab.json".into()],
            "budgets.toml",
            f.schema.clone(),
        );
        assert!(!report.passed);
        assert!(f.build().is_err());
        assert_eq!(
            serde_json::to_value(f.document(1)).unwrap(),
            serde_json::to_value(doc).unwrap()
        );
    }
}

#[test]
fn invalid_material_dependency_and_legacy_scene_shaped_prefab_are_explicit_errors() {
    let f = Fixture::new();
    let mut doc = f.document(1);
    doc.nodes[0].data.material = Some("actual.glb".into());
    doc.nodes[0].data.material_id = Some(id(4));
    f.write(1, &doc);
    assert!(f.load().unwrap_err().contains("wrong type"));
    fs::write(
        f.root.path().join("1.prefab.json"),
        serde_json::to_vec(&engine_scene::Scene::new().to_document().unwrap()).unwrap(),
    )
    .unwrap();
    assert!(f.load().is_err());
    assert!(f.build().is_err());
}

#[test]
fn instance_scene_preserves_edits_removed_branches_and_links_in_source_capture_and_pack() {
    let f = Fixture::new();
    let tree = f.load().unwrap();
    let mut scene = engine_scene::Scene::with_component_registry(f.schema.clone());
    let a = scene
        .instantiate_prefab(
            &tree,
            Transform::default().with_translation([10., 0., 0.]),
            None,
        )
        .unwrap();
    let child = scene.prefab_member(a, "nodes/wall").unwrap();
    scene
        .insert_component(child.resolved(&scene).unwrap(), Health(55))
        .unwrap();
    let removed = scene.prefab_member(a, "mounts/copy0/nodes/wall").unwrap();
    assert_eq!(
        scene.despawn_recursive(removed.resolved(&scene).unwrap()),
        5
    );
    scene
        .instantiate_prefab(&tree, Transform::default(), None)
        .unwrap();
    let item = scene.spawn(Transform::default());
    scene.set_parent(item, child.resolved(&scene)).unwrap();
    let item_ref = scene.entity_ref(item).unwrap();
    assert_eq!(scene.entities().len(), 24);
    engine_scene::save_scene(f.root.path().join("world.scene.json"), &scene).unwrap();
    f.meta("world.scene.json", 5, "scene");
    let original = fs::read(f.root.path().join("world.scene.json")).unwrap();
    let saved = scene.to_document().unwrap();
    assert_eq!(saved.entities.len(), 3);
    let verify = |root: &AssetRoot| {
        let loaded =
            load_scene_bytes_from_root(root, &original, "world.scene.json", f.schema.clone())
                .unwrap();
        assert_eq!(loaded.to_document().unwrap(), saved);
        assert_eq!(loaded.entities().len(), 24);
        let target = child.resolved(&loaded).unwrap();
        assert_eq!(loaded.component::<Health>(target).unwrap().0, 55);
        assert_eq!(
            loaded.parent(item_ref.resolved(&loaded).unwrap()),
            Some(target)
        );
        assert!(removed.resolved(&loaded).is_none());
    };
    verify(&f.root);
    #[cfg(windows)]
    {
        let captured = f.root.pin_for_replay(Default::default()).unwrap();
        verify(captured.root());
        drop(captured);
    }
    let report = check_assets_with_registry(
        &f.root,
        &["world.scene.json".into()],
        "budgets.toml",
        f.schema.clone(),
    );
    assert!(
        report.passed && report.content_coverage_complete,
        "{:?}",
        report.issues
    );
    assert!(
        load_scene_bytes_from_root(&f.root, &original, "world.scene.json", Arc::default()).is_err()
    );
    let bytes = f.build().unwrap();
    assert_eq!(bytes, f.build().unwrap());
    let pack = f.dir.join("instance-assets.pak");
    fs::write(&pack, bytes).unwrap();
    let offline = f.dir.join("source-offline");
    assert_eq!(
        f.root.path().canonicalize().unwrap().parent(),
        Some(f.dir.as_path())
    );
    assert_eq!(offline.parent().unwrap().canonicalize().unwrap(), f.dir);
    assert!(!offline.exists());
    fs::rename(f.root.path(), &offline).unwrap();
    let packed = AssetRoot::discover(Some(&pack)).unwrap();
    assert_eq!(
        check_pack_with_registry(&packed, f.schema.clone()).unwrap(),
        5
    );
    verify(&packed);
    assert_eq!(
        &*packed
            .read_view("world.scene.json", engine_scene::MAX_SCENE_BYTES as u64)
            .unwrap(),
        original.as_slice()
    );
    println!("PREFAB_INSTANCE_PACK_ACCEPTANCE {}", f.dir.display());
}

#[test]
fn instance_scene_checks_overridden_reference_types_and_missing_prefab_ids_before_packaging() {
    let f = Fixture::new();
    let mut scene = engine_scene::Scene::with_component_registry(f.schema.clone());
    scene
        .instantiate_prefab(&f.load().unwrap(), Transform::default(), None)
        .unwrap();
    let saved = scene.to_document().unwrap();
    f.meta("world.scene.json", 5, "scene");
    for case in 0..5 {
        let mut bad = saved.clone();
        if case == 0 {
            bad.prefabs[0].asset = id(99);
        } else if case < 3 {
            bad.prefabs[0].overrides.insert(
                "nodes/wall".into(),
                BTreeMap::from([
                    (
                        "model_id".into(),
                        serde_json::json!(if case == 1 { id(1) } else { id(99) }),
                    ),
                    ("model".into(), serde_json::json!("missing.glb")),
                ]),
            );
        } else {
            bad.prefabs[0].added.insert(
                "barricade".into(),
                engine_scene::PrefabAddedNode {
                    name: "Added prop".into(),
                    parent: Some("nodes/wall".into()),
                    data: engine_scene::PrefabNodeData {
                        model: Some("missing.glb".into()),
                        model_id: Some(if case == 3 { id(1) } else { id(99) }),
                        ..Default::default()
                    },
                },
            );
        }
        let bytes = serde_json::to_vec(&bad).unwrap();
        fs::write(f.root.path().join("world.scene.json"), &bytes).unwrap();
        assert!(
            load_scene_bytes_from_root(&f.root, &bytes, "world.scene.json", f.schema.clone())
                .is_err()
        );
        assert!(
            !check_assets_with_registry(
                &f.root,
                &["world.scene.json".into()],
                "budgets.toml",
                f.schema.clone()
            )
            .passed
        );
        assert!(f.build().is_err());
    }
    assert_eq!(scene.to_document().unwrap(), saved);
}

#[test]
fn prefab_runtime_loading_preserves_unrelated_and_ordinary_legacy_model_paths() {
    let f = Fixture::new();
    fs::copy(
        f.root.path().join("actual.glb"),
        f.root.path().join("legacy.glb"),
    )
    .unwrap();
    assert!(AssetRegistry::scan(&f.root).is_err());
    let tree = f.load().unwrap();
    let mut scene = engine_scene::Scene::with_component_registry(f.schema.clone());
    let root = scene
        .instantiate_prefab(&tree, Transform::default(), None)
        .unwrap();
    scene.set_model(
        root,
        Some(engine_scene::ModelReference::new("legacy.glb").unwrap()),
    );
    let saved = scene.to_document().unwrap();
    let bytes = serde_json::to_vec(&saved).unwrap();
    let loaded =
        load_scene_bytes_from_root(&f.root, &bytes, "developer.scene.json", f.schema.clone())
            .unwrap();
    assert_eq!(loaded.to_document().unwrap(), saved);
    // Release tooling still requires metadata for every packaged reference.
    fs::write(f.root.path().join("world.scene.json"), &bytes).unwrap();
    f.meta("world.scene.json", 5, "scene");
    assert!(
        !check_assets_with_registry(
            &f.root,
            &["world.scene.json".into()],
            "budgets.toml",
            f.schema.clone()
        )
        .passed
    );
    let assets = AssetRegistry::scan_legacy(&f.root).unwrap();
    let mut output = Cursor::new(Vec::new());
    assert!(
        build_pack_with_registry(
            &f.root,
            &assets,
            &f.dir.join("legacy-cache"),
            &Default::default(),
            f.schema.clone(),
            &mut output
        )
        .is_err()
    );
}
