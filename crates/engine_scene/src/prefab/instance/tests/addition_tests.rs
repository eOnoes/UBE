use super::*;
use crate::PrefabAddedNode;

fn child(parent: Option<&str>) -> PrefabAddedNode {
    PrefabAddedNode {
        name: "Barricade".into(),
        parent: parent.map(str::to_owned),
        data: PrefabNodeData {
            transform: Transform::default().with_translation([0., 1., 0.]),
            collider: Some(BoxCollider::new([0.5; 3]).unwrap()),
            components: vec![ComponentRecord {
                type_name: Health::TYPE_NAME.into(),
                value: json!(80),
            }],
            ..Default::default()
        },
    }
}

#[test]
fn keyed_additions_survive_three_sessions_base_changes_reparent_and_removal() {
    let (mut source, library) = fixture();
    let schema = library.component_registry().clone();
    let mut scene = Scene::with_component_registry(schema.clone());
    let root = scene
        .instantiate_prefab(
            &library.prepare(source.id).unwrap(),
            Transform::default(),
            None,
        )
        .unwrap();
    let root_ref = scene.entity_ref(root).unwrap();
    let next = scene.next_persistent_id();
    let added = scene
        .add_prefab_children(
            root,
            &BTreeMap::from([
                ("lamp".into(), child(Some("added/support"))),
                ("support".into(), child(Some("nodes/door"))),
            ]),
        )
        .unwrap();
    assert_eq!(scene.next_persistent_id(), next);
    let lamp = added["lamp"].clone();
    let support = added["support"].clone();
    assert_eq!(
        lamp.id(),
        PersistentId::prefab_child(root_ref.id(), "added/lamp").unwrap()
    );
    assert_eq!(
        scene.prefab_member(root, "added/lamp").unwrap().id(),
        lamp.id()
    );
    scene
        .insert_component(lamp.resolved(&scene).unwrap(), Health(65))
        .unwrap();
    let ordinary = scene.spawn(Transform::default());
    scene
        .set_parent(ordinary, Some(lamp.resolved(&scene).unwrap()))
        .unwrap();
    let ordinary_ref = scene.entity_ref(ordinary).unwrap();
    let saved = scene.to_document().unwrap();
    assert_eq!(saved.entities.len(), 2);
    assert_eq!(
        saved.prefabs[0].added["lamp"].data.components[0].value,
        json!(65)
    );
    assert!(saved.prefabs[0].overrides.is_empty());
    source.nodes.reverse();
    source
        .nodes
        .iter_mut()
        .for_each(|node| node.name = "Friendly rename".into());
    source
        .nodes
        .iter_mut()
        .find(|node| node.key == "door")
        .unwrap()
        .data
        .transform
        .translation = [7., 0., 0.];
    let mut newer = PrefabLibrary::new(schema.clone());
    newer.insert(&source).unwrap();
    let mut restored = Scene::from_document_with_prefabs(&saved, schema.clone(), &newer).unwrap();
    let root = root_ref.resolved(&restored).unwrap();
    assert_eq!(
        restored
            .world_matrix(lamp.resolved(&restored).unwrap())
            .unwrap()[3][0],
        7.
    );
    assert_eq!(
        restored.component::<Health>(lamp.resolved(&restored).unwrap()),
        Some(&Health(65))
    );
    assert_eq!(
        restored.parent(ordinary_ref.resolved(&restored).unwrap()),
        lamp.resolved(&restored)
    );
    restored
        .set_parent(lamp.resolved(&restored).unwrap(), Some(root))
        .unwrap();
    restored
        .set_parent(
            restored
                .prefab_member(root, "nodes/door")
                .unwrap()
                .resolved(&restored)
                .unwrap(),
            support.resolved(&restored),
        )
        .unwrap_err(); // would cycle
    restored.despawn_recursive(support.resolved(&restored).unwrap());
    let second = restored.to_document().unwrap();
    assert!(second.prefabs[0].removed.contains("added/support"));
    assert!(second.prefabs[0].added["lamp"].parent.is_none());
    let mut third = Scene::from_document_with_prefabs(&second, schema, &newer).unwrap();
    assert!(support.resolved(&third).is_none());
    assert!(lamp.resolved(&third).is_some());
    assert_eq!(third.to_document().unwrap(), second);
    let root = root_ref.resolved(&third).unwrap();
    assert!(
        third
            .add_prefab_children(root, &BTreeMap::from([("support".into(), child(None))]))
            .is_err()
    );
    assert_eq!(third.to_document().unwrap(), second);
    third.despawn(root);
    assert!(third.to_document().is_err()); // added children are still owned
    third.despawn_recursive(lamp.resolved(&third).unwrap());
}

#[test]
fn addition_batch_rejection_preserves_handles_counter_dirty_flags_and_transient_data() {
    #[derive(Clone, Debug, PartialEq)]
    struct Transient(u32);
    impl Component for Transient {
        const TYPE_NAME: &'static str = "test.add.transient";
    }
    let (source, library) = fixture();
    let mut schema = library.component_registry().as_ref().clone();
    schema
        .register_runtime::<Transient>(Default::default(), |_| Ok(()))
        .unwrap();
    let mut scene = Scene::with_component_registry(Arc::new(schema));
    let root = scene
        .instantiate_prefab(
            &library.prepare(source.id).unwrap(),
            Transform::default(),
            None,
        )
        .unwrap();
    scene.insert_component(root, Transient(42)).unwrap();
    let before = scene.to_document().unwrap();
    let handles = scene.entities();
    let dirty = scene.physics_dirty.clone();
    let cases = [
        BTreeMap::from([("bad/key".into(), child(None))]),
        BTreeMap::from([("a".into(), child(Some("nodes/missing")))]),
        BTreeMap::from([
            ("a".into(), child(Some("added/b"))),
            ("b".into(), child(Some("added/a"))),
        ]),
        BTreeMap::from([("a".into(), {
            let mut n = child(None);
            n.data.components[0].value = json!(101);
            n
        })]),
        BTreeMap::from([("a".into(), {
            let mut n = child(None);
            n.data.components[0].type_name = Transient::TYPE_NAME.into();
            n
        })]),
    ];
    for case in cases {
        assert!(scene.add_prefab_children(root, &case).is_err());
        assert_eq!(scene.to_document().unwrap(), before);
        assert_eq!(scene.entities(), handles);
        assert_eq!(scene.physics_dirty, dirty);
        assert_eq!(scene.component::<Transient>(root), Some(&Transient(42)));
    }
    scene
        .add_prefab_children(root, &BTreeMap::from([("door".into(), child(None))]))
        .unwrap();
    assert!(scene.contains(handles[0]));
    assert_eq!(scene.component::<Transient>(root), Some(&Transient(42)));
    assert_ne!(
        scene.prefab_member(root, "nodes/door").unwrap().id(),
        scene.prefab_member(root, "added/door").unwrap().id()
    );
}

#[test]
fn saved_additions_validate_deleted_payloads_parent_graphs_and_conflicting_diffs() {
    let (source, library) = fixture();
    let schema = library.component_registry().clone();
    let mut scene = Scene::with_component_registry(schema.clone());
    let root = scene
        .instantiate_prefab(
            &library.prepare(source.id).unwrap(),
            Transform::default(),
            None,
        )
        .unwrap();
    scene
        .add_prefab_children(root, &BTreeMap::from([("x".into(), child(None))]))
        .unwrap();
    let saved = scene.to_document().unwrap();
    for bad in 0..5 {
        let mut doc = saved.clone();
        match bad {
            0 => {
                doc.prefabs[0].added.get_mut("x").unwrap().parent = Some("added/x".into());
            }
            1 => {
                doc.prefabs[0].overrides.insert(
                    "added/x".into(),
                    BTreeMap::from([("translation".into(), json!([0, 0, 0]))]),
                );
            }
            2 => {
                doc.prefabs[0].removed.insert("added/nope".into());
            }
            3 => {
                doc.prefabs[0].removed.insert("added/x".into());
                doc.prefabs[0].added.get_mut("x").unwrap().data.components[0].type_name =
                    "unknown.type".into();
            }
            _ => {
                doc.prefabs[0].added.get_mut("x").unwrap().parent = Some("nodes/door".into());
                doc.prefabs[0].removed.insert("nodes/door".into());
            }
        }
        assert!(
            Scene::from_document_with_prefabs(&doc, schema.clone(), &library).is_err(),
            "case {bad}"
        );
    }
    // A base child may explicitly parent to an instance-owned added member.
    let door = scene
        .prefab_member(root, "nodes/door")
        .unwrap()
        .resolved(&scene)
        .unwrap();
    let x = scene
        .prefab_member(root, "added/x")
        .unwrap()
        .resolved(&scene)
        .unwrap();
    scene.set_parent(door, Some(x)).unwrap();
    let doc = scene.to_document().unwrap();
    let restored = Scene::from_document_with_prefabs(&doc, schema, &library).unwrap();
    assert_eq!(restored.to_document().unwrap(), doc);
}

#[test]
fn added_borrowed_json_is_bounded_before_clone_on_a_small_stack() {
    std::thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(|| {
            let (source, library) = fixture();
            let mut scene = Scene::with_component_registry(library.component_registry().clone());
            let root = scene
                .instantiate_prefab(
                    &library.prepare(source.id).unwrap(),
                    Transform::default(),
                    None,
                )
                .unwrap();
            let mut value = json!(0);
            for _ in 0..10000 {
                value = Value::Array(vec![value]);
            }
            let mut added = BTreeMap::from([("x".into(), child(None))]);
            added.get_mut("x").unwrap().data.components[0].value = value;
            assert!(matches!(
                scene.add_prefab_children(root, &added),
                Err(SceneDataError::Component(crate::ComponentError::Limit(
                    "JSON depth"
                )))
            ));
            let mut doc = scene.to_document().unwrap();
            doc.prefabs[0].added = added;
            assert!(matches!(
                Scene::from_document_with_prefabs(
                    &doc,
                    library.component_registry().clone(),
                    &library
                ),
                Err(SceneDataError::Component(crate::ComponentError::Limit(
                    "JSON depth"
                )))
            ));
            let mut added = std::mem::take(&mut doc.prefabs[0].added);
            let mut value = added
                .get_mut("x")
                .unwrap()
                .data
                .components
                .pop()
                .unwrap()
                .value;
            while let Value::Array(mut array) = value {
                value = array.pop().unwrap();
            }
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn additions_check_combined_counts_depth_payload_budget_and_live_id_collisions() {
    let (source, library) = fixture();
    let mut scene = Scene::with_component_registry(library.component_registry().clone());
    let root = scene
        .instantiate_prefab(
            &library.prepare(source.id).unwrap(),
            Transform::default(),
            None,
        )
        .unwrap();
    let before = scene.to_document().unwrap();
    let too_many = (0..MAX_PREFAB_NODES - 1)
        .map(|i| (format!("k{i}"), child(None)))
        .collect();
    assert!(
        scene
            .add_prefab_children(root, &too_many)
            .unwrap_err()
            .to_string()
            .contains("combined node")
    );
    let mut huge = BTreeMap::new();
    for i in 0..18 {
        let mut node = child(None);
        node.data.components[0].value = json!("a".repeat(500_000));
        huge.insert(format!("huge{i}"), node);
    }
    assert!(
        scene
            .add_prefab_children(root, &huge)
            .unwrap_err()
            .to_string()
            .contains("byte limit")
    );
    assert_eq!(scene.to_document().unwrap(), before);
    let collision =
        PersistentId::prefab_child(scene.persistent_id(root).unwrap(), "added/x").unwrap();
    let foreign = scene
        .spawn_with_identity(Transform::default(), collision)
        .unwrap();
    let before = scene.to_document().unwrap();
    assert!(
        matches!(scene.add_prefab_children(root, &BTreeMap::from([("x".into(), child(None))])), Err(SceneDataError::Identity(crate::IdentityError::Collision(id))) if id==collision)
    );
    assert_eq!(scene.to_document().unwrap(), before);
    scene.despawn(foreign);
    let chain = (0..crate::MAX_HIERARCHY_DEPTH)
        .map(|i| {
            let parent = (i > 0).then(|| format!("added/k{}", i - 1));
            (format!("k{i}"), child(parent.as_deref()))
        })
        .collect();
    let refs = scene.add_prefab_children(root, &chain).unwrap();
    assert_eq!(refs.len(), crate::MAX_HIERARCHY_DEPTH);
    let before = scene.to_document().unwrap();
    let parent = format!("added/k{}", crate::MAX_HIERARCHY_DEPTH - 1);
    assert_eq!(
        scene
            .add_prefab_children(
                root,
                &BTreeMap::from([("too-deep".into(), child(Some(&parent)))])
            )
            .unwrap_err(),
        SceneDataError::Hierarchy(SceneError::DepthLimit)
    );
    assert_eq!(scene.to_document().unwrap(), before);
    let restored =
        Scene::from_document_with_prefabs(&before, library.component_registry().clone(), &library)
            .unwrap();
    assert_eq!(restored.to_document().unwrap(), before);
}
