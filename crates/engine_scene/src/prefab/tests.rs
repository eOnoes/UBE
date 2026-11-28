use super::*;
use crate::{Component, ComponentError, ComponentInspection, SceneError};
use serde_json::json;

fn id(value: u32) -> AssetId {
    format!("{value:032x}").parse().unwrap()
}
fn node(key: &str, parent: Option<&str>) -> PrefabNode {
    PrefabNode {
        key: key.into(),
        name: key.into(),
        parent: parent.map(str::to_owned),
        data: PrefabNodeData::default(),
    }
}
fn document(value: u32) -> PrefabDocument {
    PrefabDocument {
        version: PREFAB_FORMAT_VERSION,
        id: id(value),
        nodes: vec![node("wall", None), node("door", Some("wall"))],
        mounts: Vec::new(),
    }
}
fn library() -> PrefabLibrary {
    PrefabLibrary::new(Arc::default())
}

#[test]
fn scaled_prefab_body_override_survives_three_sessions_in_its_actual_world() {
    let mut lib = library();
    let mut source = document(9401);
    source.nodes[0].data.transform = Transform::default().with_scale(10_000.);
    source.nodes[0].data.collider = Some(BoxCollider::new([5.; 3]).unwrap());
    lib.insert(&source).unwrap();
    let blueprint = lib.prepare(id(9401)).unwrap();
    let mut scene = Scene::new();
    let root = scene
        .instantiate_prefab(&blueprint, Transform::default().with_scale(0.1), None)
        .unwrap();
    let target = scene.prefab_member(root, "nodes/wall").unwrap();
    let wall = target.resolved(&scene).unwrap();
    scene
        .try_set_rigid_body(wall, Some(crate::RigidBody::default()))
        .unwrap();
    let motion = crate::BodyMotion {
        linear_velocity: [1., 2., 3.],
        ..Default::default()
    };
    scene.try_set_body_motion(wall, motion).unwrap();
    let document = scene.to_document().unwrap();
    for _ in 0..3 {
        scene = Scene::from_document_with_prefabs(
            &scene.to_document().unwrap(),
            lib.component_registry().clone(),
            &lib,
        )
        .unwrap();
        assert_eq!(scene.to_document().unwrap(), document);
        assert_eq!(
            scene.body_motion(target.resolved(&scene).unwrap()),
            Some(motion)
        );
    }
    source.nodes[1].name = "updated door".into();
    let mut revised = library();
    revised.insert(&source).unwrap();
    scene
        .update_prefab_instances(&revised.prepare(id(9401)).unwrap())
        .unwrap();
    assert_eq!(
        scene.body_motion(target.resolved(&scene).unwrap()),
        Some(motion)
    );
}

#[test]
fn scaled_prefab_authored_body_defers_spatial_checks_but_bad_final_world_is_atomic() {
    let mut lib = library();
    let mut source = document(9402);
    source.nodes[0].data.transform = Transform::default().with_scale(10_000.);
    source.nodes[0].data.collider = Some(BoxCollider::new([5.; 3]).unwrap());
    source.nodes[0].data.components = vec![crate::ComponentRecord {
        type_name: crate::RigidBody::TYPE_NAME.into(),
        value: serde_json::to_value(crate::RigidBody::default()).unwrap(),
    }];
    lib.insert(&source).unwrap();
    let blueprint = lib.prepare(id(9402)).unwrap();
    let mut scene = Scene::new();
    let before = scene.to_document().unwrap();
    scene.take_physics_changes();
    assert!(
        scene
            .instantiate_prefab(&blueprint, Transform::default(), None)
            .is_err()
    );
    assert_eq!(scene.to_document().unwrap(), before);
    assert!(scene.take_physics_changes().is_empty());
    let root = scene
        .instantiate_prefab(&blueprint, Transform::default().with_scale(0.1), None)
        .unwrap();
    let wall = scene
        .prefab_member(root, "nodes/wall")
        .unwrap()
        .resolved(&scene)
        .unwrap();
    assert!(scene.rigid_body(wall).is_some());
    let doc = scene.to_document().unwrap();
    let restored =
        Scene::from_document_with_prefabs(&doc, lib.component_registry().clone(), &lib).unwrap();
    assert_eq!(restored.to_document().unwrap(), doc);
    let mut with_added = doc.clone();
    with_added.prefabs[0].added.insert(
        "prop".into(),
        crate::PrefabAddedNode {
            name: "scaled prop".into(),
            parent: None,
            data: PrefabNodeData {
                transform: Transform::default().with_scale(10_000.),
                collider: Some(BoxCollider::new([5.; 3]).unwrap()),
                components: source.nodes[0].data.components.clone(),
                ..Default::default()
            },
        },
    );
    let added =
        Scene::from_document_with_prefabs(&with_added, lib.component_registry().clone(), &lib)
            .unwrap();
    assert_eq!(added.to_document().unwrap(), with_added);
    let unavailable = Scene::from_document_with_prefab_fallbacks(
        &with_added,
        lib.component_registry().clone(),
        &lib,
        &BTreeMap::from([(id(9402), "temporarily unavailable".into())]),
    )
    .unwrap();
    assert_eq!(unavailable.to_document().unwrap(), with_added);
    let recovered = Scene::from_document_with_prefabs(
        &unavailable.to_document().unwrap(),
        lib.component_registry().clone(),
        &lib,
    )
    .unwrap();
    assert_eq!(recovered.to_document().unwrap(), with_added);
    source.nodes[0].data.components[0].value["mass"] = json!({"mass":-1.});
    assert!(lib.insert(&source).is_err());
}
fn mount(key: &str, value: u32) -> PrefabMount {
    PrefabMount {
        key: key.into(),
        asset: id(value),
        parent: Some("wall".into()),
        transform: Transform::default(),
    }
}

#[test]
fn json_round_trip_nested_tree_and_namespaced_keys_are_portable() {
    let mut lib = library();
    let mut building = document(1);
    building.nodes[1].data.model = Some("models/door.glb".into());
    building.nodes[1].data.collider = Some(BoxCollider::new([0.5, 1., 0.1]).unwrap());
    building.mounts.push(mount("door", 2));
    building.mounts[0].transform = Transform::default().with_translation([2., 0., 0.]);
    let bytes = serde_json::to_vec(&building).unwrap();
    assert_eq!(lib.insert_json(&bytes).unwrap(), id(1));
    assert!(matches!(lib.prepare(id(1)), Err(PrefabError::MissingAsset(value)) if value == id(2)));
    assert_eq!(lib.len(), 1);
    lib.insert(&document(2)).unwrap();
    let plan = lib.prepare(id(1)).unwrap();
    assert_eq!(plan.asset(), id(1));
    assert_eq!(plan.nodes().len(), 5);
    assert_eq!(
        plan.node("nodes/door").unwrap().parent(),
        Some("nodes/wall")
    );
    let child = plan.node("mounts/door/nodes/door").unwrap();
    assert_eq!(child.parent(), Some("mounts/door/nodes/wall"));
    assert_eq!(child.source_asset(), id(2));
    assert_eq!(child.name(), "door");
    assert_eq!(
        plan.node("mounts/door/nodes/wall").unwrap().parent(),
        Some("mounts/door")
    );
    assert_eq!(
        plan.node("mounts/door")
            .unwrap()
            .data()
            .transform
            .translation,
        [2., 0., 0.]
    );
    assert!(plan.node("nodes/door").unwrap().data().collider.is_some());
    assert_eq!(
        serde_json::from_slice::<PrefabDocument>(&bytes).unwrap(),
        building
    );
    assert!(Arc::ptr_eq(
        lib.component_registry(),
        &lib.clone().component_registry().clone()
    ));
}

#[test]
fn ids_ignore_array_order_display_names_and_parent_changes_but_separate_instances() {
    let mut source = document(1);
    source.mounts = vec![mount("a", 2), mount("b", 2)];
    let compile = |source: &PrefabDocument| {
        let mut lib = library();
        lib.insert(&document(2)).unwrap();
        lib.insert(source).unwrap();
        lib.prepare(id(1)).unwrap()
    };
    let first = compile(&source);
    source.nodes.reverse();
    source.mounts.reverse();
    for node in &mut source.nodes {
        node.name = "renamed friendly display label".into();
        node.parent = None;
    }
    let second = compile(&source);
    let instance = PersistentId::new(17).unwrap();
    let a = first.persistent_ids(instance).unwrap();
    assert_eq!(a, second.persistent_ids(instance).unwrap());
    assert_eq!(a.len(), 8);
    assert!(a.values().all(|id| id.is_prefab()));
    assert_ne!(a["mounts/a/nodes/wall"], a["mounts/b/nodes/wall"]);
    let b = first
        .persistent_ids(PersistentId::new(18).unwrap())
        .unwrap();
    assert!(a.values().all(|id| !b.values().any(|other| id == other)));
    assert_eq!(
        a["nodes/door"],
        PersistentId::prefab_child(instance, "nodes/door").unwrap()
    );
}

#[test]
fn malformed_definitions_and_duplicate_assets_leave_the_library_unchanged() {
    let mut lib = library();
    lib.insert(&document(1)).unwrap();
    let before = lib
        .prepare(id(1))
        .unwrap()
        .persistent_ids(PersistentId::new(1).unwrap())
        .unwrap();
    for case in 0..10 {
        let mut bad = document(2);
        match case {
            0 => bad.version = 2,
            1 => bad.nodes[1].key = "wall".into(),
            2 => bad.nodes[1].key = "../door".into(),
            3 => bad.nodes[1].key = "é".into(),
            4 => bad.nodes[1].parent = Some("missing".into()),
            5 => bad.nodes[0].parent = Some("door".into()),
            6 => bad.nodes[1].data.transform.scale = [0.; 3],
            7 => bad.nodes[1].data.material = Some("paint.material.json".into()),
            8 => bad.nodes[1].data.model_id = Some(id(99)),
            9 => bad.mounts = vec![mount("same", 1), mount("same", 1)],
            _ => unreachable!(),
        }
        assert!(lib.insert(&bad).is_err(), "case {case}");
        assert_eq!(lib.len(), 1);
        assert!(matches!(
            lib.prepare(id(2)),
            Err(PrefabError::MissingAsset(_))
        ));
    }
    assert!(matches!(
        lib.insert(&document(1)),
        Err(PrefabError::DuplicateAsset(_))
    ));
    assert_eq!(
        lib.prepare(id(1))
            .unwrap()
            .persistent_ids(PersistentId::new(1).unwrap())
            .unwrap(),
        before
    );
    let mut json = serde_json::to_value(document(2)).unwrap();
    json["unrecognized"] = json!(true);
    assert!(
        lib.insert_json(&serde_json::to_vec(&json).unwrap())
            .is_err()
    );
    assert!(lib.insert_json(&vec![b' '; MAX_PREFAB_BYTES + 1]).is_err());
    assert_eq!(lib.len(), 1);
}

#[test]
fn missing_cycles_nesting_and_combined_hierarchy_depth_are_checked() {
    let mut lib = library();
    let mut a = document(1);
    a.mounts.push(mount("inner", 2));
    lib.insert(&a).unwrap();
    let mut b = document(2);
    b.mounts.push(mount("outer", 1));
    lib.insert(&b).unwrap();
    assert!(matches!(lib.prepare(id(1)), Err(PrefabError::Cycle(_))));
    let mut chain = library();
    for value in (1..=MAX_PREFAB_NESTING as u32 + 1).rev() {
        let mut source = document(value);
        if value <= MAX_PREFAB_NESTING as u32 {
            source.mounts.push(mount("next", value + 1));
        }
        chain.insert(&source).unwrap();
    }
    assert!(chain.prepare(id(2)).is_ok());
    assert!(matches!(
        chain.prepare(id(1)),
        Err(PrefabError::Limit("nested assets"))
    ));
    let mut deep = document(100);
    deep.nodes = (0usize..40)
        .map(|n| {
            node(
                &format!("n{n}"),
                n.checked_sub(1).map(|n| format!("n{n}")).as_deref(),
            )
        })
        .collect();
    let mut root = deep.clone();
    root.id = id(101);
    root.mounts = vec![PrefabMount {
        key: "deep".into(),
        asset: id(100),
        parent: Some("n39".into()),
        transform: Transform::default(),
    }];
    let mut lib = library();
    lib.insert(&deep).unwrap();
    lib.insert(&root).unwrap();
    assert!(matches!(
        lib.prepare(id(101)),
        Err(PrefabError::Data(SceneDataError::Hierarchy(
            SceneError::DepthLimit
        )))
    ));
}

#[test]
fn expansion_counts_repeated_dependencies_before_allocating_unbounded_trees() {
    let mut lib = library();
    for value in 1..=6 {
        let mut source = document(value);
        if value < 6 {
            source.mounts = (0..8)
                .map(|n| mount(&format!("copy{n}"), value + 1))
                .collect();
        }
        lib.insert(&source).unwrap();
    }
    assert!(matches!(
        lib.prepare(id(1)),
        Err(PrefabError::Limit("expanded nodes"))
    ));
    assert_eq!(lib.prepare(id(6)).unwrap().nodes().len(), 2);
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Counter(u32);
impl Component for Counter {
    const TYPE_NAME: &'static str = "prefab.counter";
}
fn valid(value: &Counter) -> Result<(), String> {
    if value.0 < 20 {
        Ok(())
    } else {
        Err("counter too high".into())
    }
}
#[test]
fn registered_components_validate_and_normalize_before_becoming_blueprint_data() {
    let mut schema = ComponentRegistry::new();
    schema
        .register_serde::<Counter>(ComponentInspection::default(), valid)
        .unwrap();
    let mut lib = PrefabLibrary::new(Arc::new(schema));
    let mut source = document(1);
    source.nodes[1].data.components = vec![ComponentRecord {
        type_name: Counter::TYPE_NAME.into(),
        value: json!(4),
    }];
    lib.insert(&source).unwrap();
    assert_eq!(
        lib.prepare(id(1))
            .unwrap()
            .node("nodes/door")
            .unwrap()
            .data()
            .components[0]
            .value,
        json!(4)
    );
    source.id = id(2);
    source.nodes[1].data.components[0].value = json!(100);
    assert!(matches!(
        lib.insert(&source),
        Err(PrefabError::Component(_))
    ));
    source.nodes[1].data.components[0].type_name = "missing".into();
    assert!(matches!(
        lib.insert(&source),
        Err(PrefabError::Component(ComponentError::UnknownType(_)))
    ));
    assert_eq!(lib.len(), 1);
}

#[test]
fn source_size_asset_count_and_local_depth_limits_have_explicit_boundaries() {
    let mut source = document(1);
    source.nodes[0].data.model = Some("a".repeat(MAX_PREFAB_BYTES));
    assert!(matches!(
        library().insert(&source),
        Err(PrefabError::Limit("definition bytes"))
    ));
    source.nodes = vec![node("duplicate", None); MAX_PREFAB_NODES + 1];
    assert!(matches!(
        library().insert(&source),
        Err(PrefabError::Limit("definition nodes"))
    ));
    for count in [crate::MAX_HIERARCHY_DEPTH, crate::MAX_HIERARCHY_DEPTH + 1] {
        source.nodes = (0..count)
            .map(|n| {
                node(
                    &format!("n{n}"),
                    n.checked_sub(1).map(|n| format!("n{n}")).as_deref(),
                )
            })
            .collect();
        let mut lib = library();
        let result = lib.insert(&source);
        if count == crate::MAX_HIERARCHY_DEPTH {
            result.unwrap();
            assert_eq!(lib.prepare(id(1)).unwrap().nodes().len(), count);
        } else {
            assert!(matches!(
                result,
                Err(PrefabError::Data(SceneDataError::Hierarchy(
                    SceneError::DepthLimit
                )))
            ));
        }
    }
    let mut lib = library();
    for value in 1..=MAX_LIBRARY_ASSETS as u32 {
        lib.insert(&PrefabDocument {
            version: PREFAB_FORMAT_VERSION,
            id: id(value),
            nodes: Vec::new(),
            mounts: Vec::new(),
        })
        .unwrap();
    }
    assert_eq!(lib.len(), MAX_LIBRARY_ASSETS);
    assert!(matches!(
        lib.insert(&document(MAX_LIBRARY_ASSETS as u32 + 1)),
        Err(PrefabError::Limit("library assets"))
    ));
}

#[test]
fn deep_borrowed_component_rejection_and_nested_preparation_fit_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(|| {
            let mut source = document(1);
            let mut value = json!(null);
            for _ in 0..10000 {
                value = serde_json::Value::Array(vec![value]);
            }
            source.nodes[0].data.components.push(ComponentRecord {
                type_name: "deep".into(),
                value,
            });
            assert!(matches!(
                library().insert(&source),
                Err(PrefabError::Component(ComponentError::Limit("JSON depth")))
            ));
            let mut value = source.nodes[0].data.components.pop().unwrap().value;
            while let serde_json::Value::Array(mut values) = value {
                value = values.pop().unwrap();
            }
            let mut lib = library();
            for value in 1..=MAX_PREFAB_NESTING as u32 {
                let mut source = document(value);
                if value < MAX_PREFAB_NESTING as u32 {
                    source.mounts.push(mount("next", value + 1));
                }
                lib.insert(&source).unwrap();
            }
            assert_eq!(
                lib.prepare(id(1)).unwrap().nodes().len(),
                MAX_PREFAB_NESTING * 3 - 1
            );
        })
        .unwrap()
        .join()
        .unwrap();
}
