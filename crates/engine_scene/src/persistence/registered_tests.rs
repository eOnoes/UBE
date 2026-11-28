use super::*;
use crate::Entity;
use crate::{
    Component, ComponentCodec, ComponentError, ComponentInspection, ComponentRegistry,
    ComponentValue,
};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    items: u32,
}
impl Component for Inventory {
    const TYPE_NAME: &'static str = "test.inventory.v1";
}
#[derive(Clone)]
struct Cache;
impl Component for Cache {
    const TYPE_NAME: &'static str = "test.cache";
}
fn schema(limit: u32) -> Arc<ComponentRegistry> {
    let mut registry = ComponentRegistry::new();
    // Two concrete validators permit atomic schema-rebinding coverage.
    let validate: fn(&Inventory) -> Result<(), String> = if limit == 10 {
        |value| {
            if value.items <= 10 {
                Ok(())
            } else {
                Err("items exceed10".into())
            }
        }
    } else {
        |value| {
            if value.items <= 2 {
                Ok(())
            } else {
                Err("items exceed2".into())
            }
        }
    };
    registry
        .register_serde::<Inventory>(Default::default(), validate)
        .unwrap();
    registry
        .register_runtime::<Cache>(Default::default(), |_| Ok(()))
        .unwrap();
    Arc::new(registry)
}
fn fixture() -> (Scene, Entity) {
    let mut scene = Scene::with_component_registry(schema(10));
    let entity = scene.spawn(Transform::default());
    scene
        .insert_component(entity, Inventory { items: 7 })
        .unwrap();
    scene.insert_component(entity, Cache).unwrap();
    (scene, entity)
}
fn output(name: &str) -> PathBuf {
    let root =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/phase-4/scene-codec-unit");
    fs::create_dir_all(&root).unwrap();
    root.join(format!(
        "{}-{}-{}.scene.json",
        name,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ))
}

#[test]
fn document_capture_matches_individual_records_after_slot_reuse() {
    let (mut scene, first) = fixture();
    let second = scene.spawn(Transform::default());
    scene
        .insert_component(second, Inventory { items: 2 })
        .unwrap();
    assert_eq!(scene.despawn_recursive(first), 1);
    let reused = scene.spawn(Transform::default());
    scene.insert_component(reused, Cache).unwrap();
    let document = scene.to_document().unwrap();
    assert_eq!(document.entities.len(), 2);
    for row in document.entities {
        let live = scene.find_persistent(row.persistent_id.unwrap()).unwrap();
        let records = scene
            .component_registry()
            .capture_entity(&scene, live)
            .unwrap();
        assert_eq!(row.components, records);
        assert_eq!(row.components.is_empty(), live == reused);
    }
    scene.component_mut::<Inventory>(second).unwrap().items = 11;
    let single = scene
        .component_registry()
        .capture_entity(&scene, second)
        .unwrap_err();
    assert!(
        matches!(scene.to_document(), Err(SceneDataError::Component(error)) if error == single)
    );
}

#[test]
fn cell_export_matches_filtered_whole_scene_with_slot_reuse_and_neighbor_errors() {
    let (mut scene, neighbor) = fixture();
    let root = scene.spawn(Default::default());
    let hole = scene.spawn(Default::default());
    let child = scene.spawn(Default::default());
    scene.set_parent(child, Some(root)).unwrap();
    scene.set_model(child, Some(ModelReference::new("props/sign.glb").unwrap()));
    scene
        .try_set_material(child, Some(MaterialReference::new("street.mat").unwrap()))
        .unwrap();
    scene.set_collider(child, Some(BoxCollider::new([0.5; 3]).unwrap()));
    assert!(scene.despawn(hole));
    let replacement = scene.spawn(Default::default());
    scene.set_parent(replacement, Some(root)).unwrap();
    let root_id = scene.persistent_id(root).unwrap();
    let ids = [root, child, replacement].map(|e| scene.persistent_id(e).unwrap());
    let mut expected = scene.to_document().unwrap();
    expected
        .entities
        .retain(|r| ids.contains(&r.persistent_id.unwrap()));
    let mut copy = scene.clone();
    assert_eq!(copy.unload_cell(root_id).unwrap(), expected);
    assert!(copy.contains(neighbor));
    scene.component_mut::<Inventory>(neighbor).unwrap().items = 11;
    assert!(matches!(
        scene.unload_cell(root_id),
        Err(SceneDataError::Component(_))
    ));
    assert!(scene.contains(root) && scene.contains(child) && scene.contains(replacement));
}

#[test]
fn cell_parent_ids_follow_live_slot_order_across_holes_and_interleaved_families() {
    let mut scene = Scene::new();
    let hole = scene.spawn(Default::default());
    let west = scene.spawn(Default::default());
    let east = scene.spawn(Default::default());
    let children: Vec<_> = [west, east, west, east]
        .into_iter()
        .map(|parent| {
            let child = scene.spawn(Default::default());
            scene.set_parent(child, Some(parent)).unwrap();
            child
        })
        .collect();
    assert!(scene.despawn(hole));
    let document = scene.to_document().unwrap();
    let parents: Vec<_> = document.entities.iter().map(|row| row.parent).collect();
    assert_eq!(parents, [None, None, Some(0), Some(1), Some(0), Some(1)]);
    let east_id = scene.persistent_id(east).unwrap();
    let east_doc = scene.unload_cell(east_id).unwrap();
    let rows: Vec<_> = east_doc
        .entities
        .iter()
        .map(|row| (row.id, row.parent))
        .collect();
    assert_eq!(rows, [(1, None), (3, Some(1)), (5, Some(1))]);
    assert!(scene.contains(children[0]) && scene.contains(children[2]));
}

#[test]
fn repeated_asset_hints_preserve_each_rows_explicit_or_missing_id() {
    let mut scene = Scene::new();
    let a = "00000000000000000000000000000001"
        .parse::<AssetId>()
        .unwrap();
    let b = "00000000000000000000000000000002"
        .parse::<AssetId>()
        .unwrap();
    for (model_id, material_id) in [(Some(a), Some(b)), (None, None), (Some(b), Some(a))] {
        let e = scene.spawn(Default::default());
        let mut model = ModelReference::new("shared.glb").unwrap();
        let mut material = MaterialReference::new("shared.mat").unwrap();
        if let Some(id) = model_id {
            model = model.with_id(id);
        }
        if let Some(id) = material_id {
            material = material.with_id(id);
        }
        scene.set_model(e, Some(model));
        scene.try_set_material(e, Some(material)).unwrap();
    }
    let mut document = scene.to_document().unwrap();
    let imported = Scene::from_document(&document).unwrap();
    assert_eq!(imported.to_document().unwrap(), document);
    document.entities[2].material = Some("../other.mat".into());
    assert!(Scene::from_document(&document).is_err());
}

#[test]
fn custom_data_round_trips_in_the_normal_scene_file_with_explicit_schema() {
    let (scene, entity) = fixture();
    let path = output("round-trip");
    save_scene(&path, &scene).unwrap();
    let bytes = fs::read(&path).unwrap();
    let document: SceneDocument = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(document.version, 5);
    assert_eq!(document.entities[0].components.len(), 1);
    let loaded = load_scene_with_registry(&path, schema(10)).unwrap();
    let restored = loaded.entities()[0];
    assert_eq!(
        loaded.component::<Inventory>(restored),
        Some(&Inventory { items: 7 })
    );
    assert!(!loaded.has_component::<Cache>(restored));
    assert_eq!(scene.to_document().unwrap(), loaded.to_document().unwrap());
    assert!(
        load_scene(&path)
            .unwrap_err()
            .to_string()
            .contains(Inventory::TYPE_NAME)
    );
    assert_eq!(
        scene.component::<Inventory>(entity),
        Some(&Inventory { items: 7 })
    );
}

#[test]
fn invalid_registered_data_rejects_before_overwriting_the_existing_file() {
    let (mut scene, entity) = fixture();
    let path = output("validation");
    save_scene(&path, &scene).unwrap();
    let before = fs::read(&path).unwrap();
    scene.component_mut::<Inventory>(entity).unwrap().items = 11;
    assert!(matches!(
        scene.to_document(),
        Err(SceneDataError::Component(ComponentError::InvalidValue {
            stage: "validation",
            ..
        }))
    ));
    assert!(save_scene(&path, &scene).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn encoder_error_rejects_save_without_wrapping_a_result_as_json() {
    #[derive(Clone)]
    struct Fragile(bool);
    impl Component for Fragile {
        const TYPE_NAME: &'static str = "test.fragile";
    }
    let mut registry = ComponentRegistry::new();
    registry
        .register_persistent::<Fragile>(
            ComponentInspection::default(),
            ComponentCodec {
                encode: |value| {
                    if value.0 {
                        Err("deliberate encoder failure".into())
                    } else {
                        Ok(ComponentValue::Bool(false))
                    }
                },
                decode: |_| Ok(Fragile(false)),
            },
            |_| Ok(()),
        )
        .unwrap();
    let mut scene = Scene::with_component_registry(Arc::new(registry));
    let entity = scene.spawn(Transform::default());
    scene.insert_component(entity, Fragile(false)).unwrap();
    let path = output("encoder");
    save_scene(&path, &scene).unwrap();
    let before = fs::read(&path).unwrap();
    scene.component_mut::<Fragile>(entity).unwrap().0 = true;
    assert!(
        save_scene(&path, &scene)
            .unwrap_err()
            .to_string()
            .contains("encoding")
    );
    assert_eq!(fs::read(&path).unwrap(), before);
    assert!(serde_json::from_slice::<SceneDocument>(&before).is_ok());
}

#[test]
fn schema_rebinding_and_runtime_only_insertion_cannot_silently_change_policy() {
    let (mut scene, entity) = fixture();
    let original = scene.component_registry().clone();
    assert!(scene.bind_component_registry(schema(2)).is_err());
    assert!(Arc::ptr_eq(scene.component_registry(), &original));
    assert_eq!(
        scene.component::<Inventory>(entity),
        Some(&Inventory { items: 7 })
    );
    assert!(scene.bind_component_registry(Arc::default()).is_err());
    assert_eq!(
        scene.insert_runtime_component(entity, Inventory { items: 1 }),
        Err(ComponentError::PolicyConflict(Inventory::TYPE_NAME))
    );
    let mut runtime = Scene::new();
    let runtime_entity = runtime.spawn(Transform::default());
    runtime
        .insert_runtime_component(runtime_entity, Inventory { items: 1 })
        .unwrap();
    assert_eq!(
        runtime.bind_component_registry(schema(10)),
        Err(ComponentError::PolicyConflict(Inventory::TYPE_NAME))
    );
    assert!(
        runtime.to_document().unwrap().entities[0]
            .components
            .is_empty()
    );
}

#[test]
fn versions_one_through_four_migrate_and_new_components_require_version_five() {
    let (scene, _) = fixture();
    let mut document = scene.to_document().unwrap();
    for version in 1..=4 {
        document.version = version;
        assert!(Scene::from_document_with_registry(&document, schema(10)).is_err());
        let mut legacy = document.clone();
        legacy.identity = None;
        for entity in &mut legacy.entities {
            entity.persistent_id = None;
        }
        legacy.entities[0].components.clear();
        assert_eq!(
            Scene::from_document(&legacy)
                .unwrap()
                .to_document()
                .unwrap()
                .version,
            5
        );
    }
    for version in [0, 6, 99] {
        document.version = version;
        assert_eq!(
            Scene::from_document(&document).unwrap_err(),
            SceneDataError::UnsupportedVersion(version)
        );
    }
}

#[test]
fn oversized_scene_bytes_reject_before_parsing() {
    let bytes = vec![b' '; MAX_SCENE_BYTES + 1];
    assert!(
        load_scene_bytes(&bytes, "oversized.scene.json")
            .unwrap_err()
            .to_string()
            .contains("exceeds16MiB")
    );
}

#[test]
fn configured_type_names_cannot_be_shadowed_by_runtime_only_aliases() {
    #[derive(Clone, Debug)]
    struct Alias;
    impl Component for Alias {
        const TYPE_NAME: &'static str = Inventory::TYPE_NAME;
    }
    let mut scene = Scene::with_component_registry(schema(10));
    let entity = scene.spawn(Transform::default());
    assert_eq!(
        scene.insert_runtime_component(entity, Alias).err(),
        Some(ComponentError::DuplicateTypeName(Inventory::TYPE_NAME))
    );
    assert!(!scene.has_component::<Alias>(entity));
    assert!(
        scene.to_document().unwrap().entities[0]
            .components
            .is_empty()
    );
}
