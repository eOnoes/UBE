use super::*;
use crate::{Component, ComponentInspection, SceneError};
use serde_json::json;
mod addition_tests;
mod patch_tests;
mod removal_tests;
mod unavailable_tests;
mod update_tests;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Health(u32);
impl Component for Health {
    const TYPE_NAME: &'static str = "instance.health";
}
fn fixture() -> (PrefabDocument, PrefabLibrary) {
    let mut registry = ComponentRegistry::new();
    registry
        .register_serde::<Health>(ComponentInspection::default(), |health| {
            if health.0 <= 100 {
                Ok(())
            } else {
                Err("health exceeds100".into())
            }
        })
        .unwrap();
    let mut library = PrefabLibrary::new(Arc::new(registry));
    let document = PrefabDocument {
        version: PREFAB_FORMAT_VERSION,
        id: "00000000000000000000000000000017".parse().unwrap(),
        nodes: vec![
            PrefabNode {
                key: "wall".into(),
                name: "Wall".into(),
                parent: None,
                data: PrefabNodeData {
                    collider: Some(BoxCollider::new([1.; 3]).unwrap()),
                    ..Default::default()
                },
            },
            PrefabNode {
                key: "door".into(),
                name: "Door".into(),
                parent: Some("wall".into()),
                data: PrefabNodeData {
                    transform: Transform::default().with_translation([2., 0., 0.]),
                    components: vec![ComponentRecord {
                        type_name: Health::TYPE_NAME.into(),
                        value: json!(100),
                    }],
                    ..Default::default()
                },
            },
        ],
        mounts: Vec::new(),
    };
    library.insert(&document).unwrap();
    (document, library)
}

#[test]
fn two_live_instances_save_as_references_with_edits_removals_and_external_children() {
    let (source, library) = fixture();
    let blueprint = library.prepare(source.id).unwrap();
    let mut scene = Scene::with_component_registry(library.component_registry().clone());
    let a = scene
        .instantiate_prefab(
            &blueprint,
            Transform::default().with_translation([10., 0., 0.]),
            None,
        )
        .unwrap();
    let b = scene
        .instantiate_prefab(&blueprint, Transform::default(), None)
        .unwrap();
    let door = scene.prefab_member(a, "nodes/door").unwrap();
    let door_entity = door.resolved(&scene).unwrap();
    scene
        .try_set_local_transform(
            door_entity,
            Transform::default().with_translation([4., 0., 0.]),
        )
        .unwrap();
    scene.insert_component(door_entity, Health(75)).unwrap();
    let removed = scene.prefab_member(b, "nodes/door").unwrap();
    scene.despawn_recursive(removed.resolved(&scene).unwrap());
    let item = scene.spawn(Transform::default().with_translation([0., 3., 0.]));
    scene.set_parent(item, Some(door_entity)).unwrap();
    let item_ref = scene.entity_ref(item).unwrap();
    let saved = scene.to_document().unwrap();
    assert_eq!(saved.entities.len(), 3);
    assert_eq!(saved.prefabs.len(), 2);
    assert_eq!(
        saved
            .entities
            .iter()
            .find(|e| e.persistent_id == Some(item_ref.id()))
            .unwrap()
            .parent_persistent,
        Some(door.id())
    );
    assert!(saved.prefabs[0].overrides["nodes/door"].contains_key("translation"));
    assert!(saved.prefabs[1].removed.contains("nodes/door"));
    let bytes = serde_json::to_vec(&saved).unwrap();
    let parsed: SceneDocument = serde_json::from_slice(&bytes).unwrap();
    assert!(
        Scene::from_document_with_registry(&parsed, library.component_registry().clone()).is_err()
    );
    let loaded =
        Scene::from_document_with_prefabs(&parsed, library.component_registry().clone(), &library)
            .unwrap();
    let live = door.resolved(&loaded).unwrap();
    assert_eq!(loaded.component::<Health>(live), Some(&Health(75)));
    assert_eq!(loaded.world_matrix(live).unwrap()[3][0], 14.);
    assert!(removed.resolved(&loaded).is_none());
    assert_eq!(
        loaded.parent(item_ref.resolved(&loaded).unwrap()),
        Some(live)
    );
    assert_eq!(loaded.to_document().unwrap(), saved);
}

#[test]
fn allocation_parent_depth_and_world_id_collisions_leave_the_active_scene_unchanged() {
    let (source, library) = fixture();
    let blueprint = library.prepare(source.id).unwrap();
    let mut unregistered = Scene::new();
    let empty = unregistered.to_document().unwrap();
    assert!(
        unregistered
            .instantiate_prefab(&blueprint, Transform::default(), None)
            .is_err()
    );
    assert_eq!(unregistered.to_document().unwrap(), empty);
    let mut scene = Scene::with_component_registry(library.component_registry().clone());
    let before = scene.to_document().unwrap();
    assert!(
        scene
            .instantiate_prefab(&blueprint, Transform::default(), Some(Entity::INVALID))
            .is_err()
    );
    assert_eq!(scene.to_document().unwrap(), before);
    let collision =
        PersistentId::prefab_child(scene.next_persistent_id().unwrap(), "nodes/wall").unwrap();
    scene
        .spawn_with_identity(Transform::default(), collision)
        .unwrap();
    let before = scene.to_document().unwrap();
    let handles = scene.entities();
    let dirty = scene.physics_dirty.clone();
    assert!(
        scene
            .instantiate_prefab(&blueprint, Transform::default(), None)
            .is_err()
    );
    assert_eq!(scene.to_document().unwrap(), before);
    assert_eq!(scene.entities(), handles);
    assert_eq!(scene.physics_dirty, dirty);
    let mut deep = Scene::with_component_registry(library.component_registry().clone());
    let mut parent = None;
    for _ in 0..crate::MAX_HIERARCHY_DEPTH {
        let entity = deep.spawn(Transform::default());
        deep.set_parent(entity, parent).unwrap();
        parent = Some(entity);
    }
    let before = deep.to_document().unwrap();
    assert_eq!(
        deep.instantiate_prefab(&blueprint, Transform::default(), parent)
            .unwrap_err(),
        SceneDataError::Hierarchy(SceneError::DepthLimit)
    );
    assert_eq!(deep.to_document().unwrap(), before);
}

#[test]
fn deep_borrowed_override_rejects_without_recursive_clone_on_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(|| {
            let (source, library) = fixture();
            let mut scene = Scene::with_component_registry(library.component_registry().clone());
            scene
                .instantiate_prefab(
                    &library.prepare(source.id).unwrap(),
                    Transform::default(),
                    None,
                )
                .unwrap();
            let mut saved = scene.to_document().unwrap();
            let mut value = json!(null);
            for _ in 0..10000 {
                value = Value::Array(vec![value]);
            }
            saved.prefabs[0].overrides.insert(
                "nodes/door".into(),
                BTreeMap::from([("translation".into(), value)]),
            );
            assert!(matches!(
                Scene::from_document_with_prefabs(
                    &saved,
                    library.component_registry().clone(),
                    &library
                ),
                Err(SceneDataError::Component(crate::ComponentError::Limit(
                    "JSON depth"
                )))
            ));
            let mut value = saved.prefabs[0]
                .overrides
                .get_mut("nodes/door")
                .unwrap()
                .remove("translation")
                .unwrap();
            while let Value::Array(mut values) = value {
                value = values.pop().unwrap();
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn unoverridden_base_fields_update_and_explicit_edits_survive_matching_new_defaults() {
    let (mut source, library) = fixture();
    let blueprint = library.prepare(source.id).unwrap();
    let mut scene = Scene::with_component_registry(library.component_registry().clone());
    let root = scene
        .instantiate_prefab(&blueprint, Transform::default(), None)
        .unwrap();
    let door = scene.prefab_member(root, "nodes/door").unwrap();
    scene.set_local_transform(
        door.resolved(&scene).unwrap(),
        Transform::default().with_translation([4., 0., 0.]),
    );
    let mut saved = scene.to_document().unwrap();
    for x in [4., 9.] {
        source.nodes[0].data.transform = Transform::default().with_translation([0., 5., 0.]);
        source.nodes[1].data.transform = Transform::default()
            .with_translation([x, 0., 0.])
            .with_rotation_y(x * 0.1);
        let mut next = PrefabLibrary::new(library.component_registry().clone());
        next.insert(&source).unwrap();
        let loaded =
            Scene::from_document_with_prefabs(&saved, next.component_registry().clone(), &next)
                .unwrap();
        let entity = door.resolved(&loaded).unwrap();
        assert_eq!(
            loaded.local_transform(entity).unwrap().translation,
            [4., 0., 0.]
        );
        assert_eq!(loaded.world_matrix(entity).unwrap()[3][1], 5.);
        assert_eq!(
            loaded.local_transform(entity).unwrap().rotation,
            source.nodes[1].data.transform.rotation
        );
        saved = loaded.to_document().unwrap();
        assert!(saved.prefabs[0].overrides["nodes/door"].contains_key("translation"));
    }
}

#[test]
fn malformed_or_orphaned_diffs_and_ambiguous_cross_boundary_parents_are_rejected() {
    let (source, library) = fixture();
    let mut scene = Scene::with_component_registry(library.component_registry().clone());
    scene
        .instantiate_prefab(
            &library.prepare(source.id).unwrap(),
            Transform::default(),
            None,
        )
        .unwrap();
    let saved = scene.to_document().unwrap();
    for case in 0..6 {
        let mut bad = saved.clone();
        match case {
            0 => {
                bad.prefabs[0]
                    .overrides
                    .insert("nodes/missing".into(), BTreeMap::new());
            }
            1 => {
                bad.prefabs[0].overrides.insert(
                    "nodes/door".into(),
                    BTreeMap::from([("unknown".into(), json!(1))]),
                );
            }
            2 => {
                bad.prefabs[0].removed.insert("nodes/wall".into());
            }
            3 => {
                bad.prefabs.push(bad.prefabs[0].clone());
            }
            4 => {
                bad.version = 4;
            }
            5 => {
                bad.entities[0].parent = Some(0);
                bad.entities[0].parent_persistent = Some(bad.prefabs[0].root);
            }
            _ => unreachable!(),
        }
        assert!(
            Scene::from_document_with_prefabs(&bad, library.component_registry().clone(), &library)
                .is_err(),
            "{case}"
        );
    }
    assert_eq!(scene.to_document().unwrap(), saved);
}

#[test]
fn recursive_removal_cleans_provenance_and_partial_anchor_removal_never_silently_bakes_children() {
    let (source, library) = fixture();
    let mut scene = Scene::with_component_registry(library.component_registry().clone());
    let root = scene
        .instantiate_prefab(
            &library.prepare(source.id).unwrap(),
            Transform::default(),
            None,
        )
        .unwrap();
    let wall = scene.prefab_member(root, "nodes/wall").unwrap();
    let mut other = scene.clone();
    assert_eq!(other.despawn_recursive(root), 3);
    assert!(other.to_document().unwrap().prefabs.is_empty());
    assert!(other.prefab_instances.is_empty());
    scene.despawn(root);
    assert!(scene.to_document().is_err());
    scene.despawn_recursive(wall.resolved(&scene).unwrap());
    assert!(scene.to_document().unwrap().prefabs.is_empty());
    assert!(scene.prefab_instances.is_empty());
}

#[test]
fn reversible_prefab_edits_keep_member_ids_parent_overrides_and_latest_transient_state() {
    #[derive(Clone, PartialEq, Debug)]
    struct SessionCounter(u32);
    impl Component for SessionCounter {
        const TYPE_NAME: &'static str = "game.session-counter";
    }
    let (doc, library) = fixture();
    let blueprint = library.prepare(doc.id).unwrap();
    let mut scene = Scene::with_component_registry(library.component_registry().clone());
    let neighbor = scene.spawn(Transform::default());
    let district = scene.spawn(Transform::default().with_translation([5., 0., 0.]));
    let root = scene
        .instantiate_prefab(&blueprint, Transform::default(), Some(district))
        .unwrap();
    let door_ref = scene.prefab_member(root, "nodes/door").unwrap();
    let door = door_ref.resolved(&scene).unwrap();
    scene.insert_component(door, Health(23)).unwrap();
    let snapshot = scene.capture_prefab_edit(root).unwrap();
    let outsider = scene.spawn(Transform::default());
    scene.set_parent(outsider, Some(door)).unwrap();
    assert!(scene.remove_prefab_edit(&snapshot).is_err());
    assert_eq!(scene.parent(outsider), Some(door));
    scene.set_parent(outsider, None).unwrap();
    scene.insert_component(door, Health(24)).unwrap();
    assert!(scene.remove_prefab_edit(&snapshot).is_err());
    scene.insert_component(door, Health(23)).unwrap();
    scene
        .insert_runtime_component(door, SessionCounter(42))
        .unwrap();
    assert!(scene.despawn(neighbor));
    let removed = scene.remove_prefab_edit(&snapshot).unwrap();
    assert!(door_ref.resolved(&scene).is_none());
    let unrelated = scene.spawn(Transform::default());
    let restored = scene.restore_prefab_edit(&removed, &blueprint).unwrap();
    let new_door = door_ref.resolved(&scene).unwrap();
    assert_eq!(scene.parent(restored), Some(district));
    assert_eq!(scene.prefab_anchor(new_door), Some(restored));
    assert_eq!(
        scene.runtime_component::<SessionCounter>(new_door),
        Some(&SessionCounter(42))
    );
    assert_eq!(scene.component::<Health>(new_door), Some(&Health(23)));
    assert!(scene.contains(unrelated));
    assert!(snapshot.matches(&scene.capture_prefab_edit(restored).unwrap()));
    let previous = scene.to_document().unwrap();
    assert!(scene.restore_prefab_edit(&removed, &blueprint).is_err());
    assert_eq!(scene.to_document().unwrap(), previous);
}
