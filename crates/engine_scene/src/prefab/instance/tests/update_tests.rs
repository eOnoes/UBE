use super::*;
use crate::{PrefabAddedNode, PrefabUpdateReport};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Stats {
    current: u32,
    maximum: u32,
}
impl Component for Stats {
    const TYPE_NAME: &'static str = "test.live.stats";
}
#[derive(Clone, Debug, PartialEq)]
struct Transient {
    ticks: u32,
    target: Entity,
}
impl Component for Transient {
    const TYPE_NAME: &'static str = "test.live.transient";
}
fn source() -> (PrefabDocument, Arc<ComponentRegistry>) {
    let mut schema = ComponentRegistry::new();
    schema
        .register_serde::<Stats>(Default::default(), |value| {
            if value.current <= value.maximum && value.maximum <= 200 {
                Ok(())
            } else {
                Err("invalid health".into())
            }
        })
        .unwrap();
    schema
        .register_runtime::<Transient>(Default::default(), |_| Ok(()))
        .unwrap();
    let (mut doc, _) = fixture();
    doc.nodes
        .iter_mut()
        .find(|node| node.key == "door")
        .unwrap()
        .data = PrefabNodeData {
        model: Some("old.glb".into()),
        components: vec![ComponentRecord {
            type_name: Stats::TYPE_NAME.into(),
            value: json!({"current":100,"maximum":100}),
        }],
        ..Default::default()
    };
    (doc, Arc::new(schema))
}
fn tree(doc: &PrefabDocument, schema: &Arc<ComponentRegistry>) -> PrefabBlueprint {
    let mut library = PrefabLibrary::new(schema.clone());
    library.insert(doc).unwrap();
    library.prepare(doc.id).unwrap()
}
fn member(scene: &Scene, root: Entity, path: &str) -> Entity {
    scene
        .prefab_member(root, path)
        .unwrap()
        .resolved(scene)
        .unwrap()
}

#[test]
fn live_updates_merge_all_instances_preserve_handles_transients_additions_and_external_links() {
    let (mut doc, schema) = source();
    let initial = tree(&doc, &schema);
    let mut scene = Scene::with_component_registry(schema.clone());
    let a = scene
        .instantiate_prefab(
            &initial,
            Transform::default().with_translation([10., 0., 0.]),
            None,
        )
        .unwrap();
    let b = scene
        .instantiate_prefab(&initial, Transform::default(), None)
        .unwrap();
    let da = member(&scene, a, "nodes/door");
    let db = member(&scene, b, "nodes/door");
    scene
        .insert_component(
            da,
            Stats {
                current: 75,
                maximum: 100,
            },
        )
        .unwrap();
    scene
        .insert_component(
            da,
            Transient {
                ticks: 42,
                target: db,
            },
        )
        .unwrap();
    scene
        .insert_component(
            db,
            Transient {
                ticks: 7,
                target: da,
            },
        )
        .unwrap();
    let added = scene
        .add_prefab_children(
            a,
            &BTreeMap::from([(
                "brace".into(),
                PrefabAddedNode {
                    name: "Brace".into(),
                    parent: Some("nodes/door".into()),
                    data: PrefabNodeData {
                        collider: Some(BoxCollider::new([0.25; 3]).unwrap()),
                        ..Default::default()
                    },
                },
            )]),
        )
        .unwrap()["brace"]
        .clone();
    let brace = added.resolved(&scene).unwrap();
    scene
        .insert_component(
            brace,
            Transient {
                ticks: 99,
                target: da,
            },
        )
        .unwrap();
    let external = scene.spawn(Transform::default());
    scene.set_parent(external, Some(brace)).unwrap();
    let counter = scene.next_persistent_id();
    let ids = [
        scene.persistent_id(da),
        scene.persistent_id(db),
        scene.persistent_id(brace),
    ];
    doc.nodes.reverse();
    let door = doc
        .nodes
        .iter_mut()
        .find(|node| node.key == "door")
        .unwrap();
    door.name = "Friendly rename".into();
    door.data.model = Some("new.glb".into());
    door.data.transform.translation = [0., 2., 0.];
    door.data.components[0].value["maximum"] = json!(150);
    doc.nodes.push(PrefabNode {
        key: "new".into(),
        name: "New part".into(),
        parent: Some("door".into()),
        data: PrefabNodeData::default(),
    });
    let updated = tree(&doc, &schema);
    let report = scene.update_prefab_instances(&updated).unwrap();
    assert_eq!(
        report,
        PrefabUpdateReport {
            instances: 2,
            retained: 5,
            spawned: 2,
            removed: 0
        }
    );
    assert_eq!(scene.next_persistent_id(), counter);
    assert_eq!(member(&scene, a, "nodes/door"), da);
    assert_eq!(member(&scene, b, "nodes/door"), db);
    assert_eq!(added.resolved(&scene), Some(brace));
    assert_eq!(
        [
            scene.persistent_id(da),
            scene.persistent_id(db),
            scene.persistent_id(brace)
        ],
        ids
    );
    assert_eq!(
        scene.component::<Stats>(da),
        Some(&Stats {
            current: 75,
            maximum: 150
        })
    );
    assert_eq!(
        scene.component::<Stats>(db),
        Some(&Stats {
            current: 100,
            maximum: 150
        })
    );
    assert_eq!(
        scene.component::<Transient>(da),
        Some(&Transient {
            ticks: 42,
            target: db
        })
    );
    assert_eq!(
        scene.component::<Transient>(db),
        Some(&Transient {
            ticks: 7,
            target: da
        })
    );
    assert_eq!(
        scene.component::<Transient>(brace),
        Some(&Transient {
            ticks: 99,
            target: da
        })
    );
    assert_eq!(scene.parent(external), Some(brace));
    assert_eq!(scene.parent(brace), Some(da));
    assert_eq!(scene.world_matrix(da).unwrap()[3], [10., 2., 0., 1.]);
    assert_eq!(scene.model(da).unwrap().as_str(), "new.glb");
    // A second update observes the latest game edits, retaining explicit intent
    // even when the preceding source happened to match the edited field.
    scene
        .insert_component(
            da,
            Stats {
                current: 65,
                maximum: 150,
            },
        )
        .unwrap();
    let door = doc
        .nodes
        .iter_mut()
        .find(|node| node.key == "door")
        .unwrap();
    door.data.components[0].value = json!({"current":65,"maximum":180});
    scene.update_prefab_instances(&tree(&doc, &schema)).unwrap();
    assert_eq!(
        scene.component::<Stats>(da),
        Some(&Stats {
            current: 65,
            maximum: 180
        })
    );
    doc.nodes
        .iter_mut()
        .find(|node| node.key == "door")
        .unwrap()
        .data
        .components[0]
        .value = json!({"current":100,"maximum":200});
    scene.update_prefab_instances(&tree(&doc, &schema)).unwrap();
    assert_eq!(
        scene.component::<Stats>(da),
        Some(&Stats {
            current: 65,
            maximum: 200
        })
    );
    let saved = scene.to_document().unwrap();
    assert_eq!(
        saved.prefabs[0].component_patches["nodes/door"][0].pointer,
        "/current"
    );
    let mut library = PrefabLibrary::new(schema.clone());
    library.insert(&doc).unwrap();
    let restored = Scene::from_document_with_prefabs(&saved, schema, &library).unwrap();
    assert_eq!(restored.to_document().unwrap(), saved);
}

#[test]
fn source_reparent_reversal_and_builtin_component_removal_keep_survivors_in_place() {
    let (mut doc, schema) = source();
    let door = doc
        .nodes
        .iter_mut()
        .find(|node| node.key == "door")
        .unwrap();
    door.data.material = Some("old.material.json".into());
    door.data
        .model_pose
        .set_local("door", glam::Mat4::IDENTITY.to_cols_array_2d())
        .unwrap();
    let mut scene = Scene::with_component_registry(schema.clone());
    let root = scene
        .instantiate_prefab(&tree(&doc, &schema), Transform::default(), None)
        .unwrap();
    let wall = member(&scene, root, "nodes/wall");
    let door = member(&scene, root, "nodes/door");
    scene
        .insert_component(
            door,
            Transient {
                ticks: 3,
                target: wall,
            },
        )
        .unwrap();
    for node in &mut doc.nodes {
        if node.key == "wall" {
            node.parent = Some("door".into());
            node.data.collider = None;
        } else {
            node.parent = None;
            node.data.model = None;
            node.data.material = None;
            node.data.model_pose = Default::default();
            node.data.components.clear();
        }
    }
    scene.update_prefab_instances(&tree(&doc, &schema)).unwrap();
    assert_eq!(member(&scene, root, "nodes/wall"), wall);
    assert_eq!(member(&scene, root, "nodes/door"), door);
    assert_eq!(scene.parent(wall), Some(door));
    assert_eq!(scene.parent(door), Some(root));
    assert!(scene.model(door).is_none() && scene.material(door).is_none());
    assert!(scene.model_pose_handle(door).is_none());
    assert!(scene.collider(wall).is_none() && scene.component::<Stats>(door).is_none());
    assert_eq!(
        scene.component::<Transient>(door),
        Some(&Transient {
            ticks: 3,
            target: wall
        })
    );
    let report = scene.update_prefab_instances(&tree(&doc, &schema)).unwrap();
    assert_eq!(report.retained, 2);
    assert_eq!(report.removed, 0);
}

#[test]
fn source_removal_rejects_external_children_and_orphaned_edits_without_partial_publication() {
    let (doc, schema) = source();
    let initial = tree(&doc, &schema);
    let mut scene = Scene::with_component_registry(schema.clone());
    let a = scene
        .instantiate_prefab(&initial, Transform::default(), None)
        .unwrap();
    let b = scene
        .instantiate_prefab(&initial, Transform::default(), None)
        .unwrap();
    let door = member(&scene, b, "nodes/door");
    let ordinary = scene.spawn(Transform::default());
    scene.set_parent(ordinary, Some(door)).unwrap();
    let mut changed = doc.clone();
    changed.nodes.retain(|node| node.key != "door");
    let replacement = tree(&changed, &schema);
    let before = scene.to_document().unwrap();
    let handles = scene.entities();
    let dirty = scene.physics_dirty.clone();
    assert!(
        scene
            .update_prefab_instances(&replacement)
            .unwrap_err()
            .to_string()
            .contains("external children")
    );
    assert_eq!(scene.to_document().unwrap(), before);
    assert_eq!(scene.entities(), handles);
    assert_eq!(scene.physics_dirty, dirty);
    // The first instance was staged before the second failed; it is still live.
    assert!(scene.contains(member(&scene, a, "nodes/door")));
    scene.set_parent(ordinary, Some(b)).unwrap();
    scene
        .insert_component(
            door,
            Stats {
                current: 75,
                maximum: 100,
            },
        )
        .unwrap();
    let before = scene.to_document().unwrap();
    assert!(
        scene
            .update_prefab_instances(&replacement)
            .unwrap_err()
            .to_string()
            .contains("orphaned")
    );
    assert_eq!(scene.to_document().unwrap(), before);
    scene
        .insert_component(
            door,
            Stats {
                current: 100,
                maximum: 100,
            },
        )
        .unwrap();
    let report = scene.update_prefab_instances(&replacement).unwrap();
    assert_eq!(report.removed, 2);
    assert_eq!(report.retained, 2);
    assert!(!scene.contains(door));
    assert_eq!(scene.parent(ordinary), Some(b));
}

#[test]
fn unchanged_update_and_absent_asset_do_not_dirty_physics_or_reallocate_members() {
    let (doc, schema) = source();
    let initial = tree(&doc, &schema);
    let mut scene = Scene::with_component_registry(schema.clone());
    scene
        .instantiate_prefab(&initial, Transform::default(), None)
        .unwrap();
    scene.take_physics_changes();
    scene.update_world_transforms();
    let before = scene.to_document().unwrap();
    let handles = scene.entities();
    let stats = scene.world_transform_stats();
    assert_eq!(
        scene.update_prefab_instances(&initial).unwrap(),
        PrefabUpdateReport {
            instances: 1,
            retained: 2,
            spawned: 0,
            removed: 0
        }
    );
    assert_eq!(scene.to_document().unwrap(), before);
    assert_eq!(scene.entities(), handles);
    assert!(scene.physics_dirty.is_empty());
    assert_eq!(scene.world_transform_stats(), stats);
    let mut other = doc.clone();
    other.id = "00000000000000000000000000000099".parse().unwrap();
    assert_eq!(
        scene
            .update_prefab_instances(&tree(&other, &schema))
            .unwrap(),
        PrefabUpdateReport::default()
    );
    assert_eq!(scene.to_document().unwrap(), before);
}

#[test]
fn update_checks_world_collisions_outer_depth_and_added_parent_orphans_before_commit() {
    let (mut doc, schema) = source();
    let initial = tree(&doc, &schema);
    let mut scene = Scene::with_component_registry(schema.clone());
    let mut outer = None;
    for _ in 0..crate::MAX_HIERARCHY_DEPTH - 2 {
        let entity = scene.spawn(Transform::default());
        scene.set_parent(entity, outer).unwrap();
        outer = Some(entity);
    }
    let root = scene
        .instantiate_prefab(&initial, Transform::default(), outer)
        .unwrap();
    doc.nodes.push(PrefabNode {
        key: "extra".into(),
        name: String::new(),
        parent: Some("door".into()),
        data: PrefabNodeData::default(),
    });
    let before = scene.to_document().unwrap();
    let handles = scene.entities();
    let dirty = scene.physics_dirty.clone();
    assert!(
        scene
            .update_prefab_instances(&tree(&doc, &schema))
            .unwrap_err()
            .to_string()
            .contains("depth")
    );
    assert_eq!(scene.to_document().unwrap(), before);
    assert_eq!(scene.entities(), handles);
    assert_eq!(scene.physics_dirty, dirty);
    scene.set_parent(root, None).unwrap();
    let collision =
        PersistentId::prefab_child(scene.persistent_id(root).unwrap(), "nodes/extra").unwrap();
    let foreign = scene
        .spawn_with_identity(Transform::default(), collision)
        .unwrap();
    let before = scene.to_document().unwrap();
    assert!(
        scene
            .update_prefab_instances(&tree(&doc, &schema))
            .unwrap_err()
            .to_string()
            .contains("already present")
    );
    assert_eq!(scene.to_document().unwrap(), before);
    scene.despawn(foreign);
    scene
        .add_prefab_children(
            root,
            &BTreeMap::from([(
                "brace".into(),
                PrefabAddedNode {
                    name: String::new(),
                    parent: Some("nodes/door".into()),
                    data: PrefabNodeData::default(),
                },
            )]),
        )
        .unwrap();
    doc.nodes.retain(|node| node.key == "wall");
    let before = scene.to_document().unwrap();
    assert!(
        scene
            .update_prefab_instances(&tree(&doc, &schema))
            .unwrap_err()
            .to_string()
            .contains("missing or removed parent")
    );
    assert_eq!(scene.to_document().unwrap(), before);
}
