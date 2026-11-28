use super::*;
#[derive(Clone, Debug, PartialEq)]
struct RuntimeTag(u32);
impl Component for RuntimeTag {
    const TYPE_NAME: &'static str = "unavailable.runtime";
}
#[test]
fn unavailable_instances_roundtrip_without_fake_ids_and_restore_edits_additions_and_attachments() {
    let (mut source, mut library) = fixture();
    let mut healthy = source.clone();
    healthy.id = "00000000000000000000000000000018".parse().unwrap();
    library.insert(&healthy).unwrap();
    let mut scene = Scene::with_component_registry(library.component_registry().clone());
    let blueprint = library.prepare(source.id).unwrap();
    let first = scene
        .instantiate_prefab(&blueprint, Transform::default(), None)
        .unwrap();
    let second = scene
        .instantiate_prefab(&blueprint, Transform::default(), None)
        .unwrap();
    let good = scene
        .instantiate_prefab(
            &library.prepare(healthy.id).unwrap(),
            Transform::default(),
            None,
        )
        .unwrap();
    let door = scene
        .prefab_member(first, "nodes/door")
        .unwrap()
        .resolved(&scene)
        .unwrap();
    scene.insert_component(door, Health(40)).unwrap();
    let added = BTreeMap::from([(
        "loot".into(),
        PrefabAddedNode {
            name: "Loot".into(),
            parent: Some("nodes/door".into()),
            data: PrefabNodeData {
                model: Some("props/loot.glb".into()),
                ..Default::default()
            },
        },
    )]);
    scene.add_prefab_children(first, &added).unwrap();
    let external = scene.spawn(Transform::default().with_translation([0., 1., 0.]));
    scene.set_parent(external, Some(door)).unwrap();
    let external_id = scene.persistent_id(external).unwrap();
    let door_id = scene.persistent_id(door).unwrap();
    let roots = [first, second, good].map(|e| scene.persistent_id(e).unwrap());
    let document = scene.to_document().unwrap();
    let mut available = PrefabLibrary::new(library.component_registry().clone());
    available.insert(&healthy).unwrap();
    let errors = BTreeMap::from([(source.id, "missing definition".into())]);
    assert!(
        Scene::from_document_with_prefabs(
            &document,
            library.component_registry().clone(),
            &available
        )
        .is_err()
    );
    for _ in 0..3 {
        scene = Scene::from_document_with_prefab_fallbacks(
            &scene.to_document().unwrap(),
            library.component_registry().clone(),
            &available,
            &errors,
        )
        .unwrap();
        assert_eq!(scene.unavailable_prefabs().count(), 2);
        assert_eq!(scene.to_document().unwrap(), document);
        assert!(
            scene
                .prefab_member(scene.find_persistent(roots[0]).unwrap(), "nodes/door")
                .is_none()
        );
        assert_eq!(
            scene.deferred_prefab_parent(scene.find_persistent(external_id).unwrap()),
            Some(door_id)
        );
    }
    let first = scene.find_persistent(roots[0]).unwrap();
    let good = scene.find_persistent(roots[2]).unwrap();
    let external = scene.find_persistent(external_id).unwrap();
    let good_child = scene
        .prefab_member(good, "nodes/door")
        .unwrap()
        .resolved(&scene)
        .unwrap();
    assert!(scene.add_prefab_children(first, &added).is_err());
    assert_eq!(scene.to_document().unwrap(), document);
    scene
        .insert_runtime_component(first, RuntimeTag(37))
        .unwrap();
    scene.set_local_transform(first, Transform::default().with_translation([3., 0., 0.]));
    source.nodes[1].data.components[0].value = json!(75);
    let mut repaired = PrefabLibrary::new(library.component_registry().clone());
    repaired.insert(&source).unwrap();
    let update = scene
        .update_prefab_instances(&repaired.prepare(source.id).unwrap())
        .unwrap();
    assert_eq!(update.instances, 2);
    assert_eq!(scene.unavailable_prefabs().count(), 0);
    assert_eq!(scene.find_persistent(roots[0]), Some(first));
    assert_eq!(scene.component::<RuntimeTag>(first), Some(&RuntimeTag(37)));
    assert_eq!(
        scene.local_transform(first).unwrap().translation,
        [3., 0., 0.]
    );
    let door = scene
        .prefab_member(first, "nodes/door")
        .unwrap()
        .resolved(&scene)
        .unwrap();
    assert_eq!(scene.persistent_id(door), Some(door_id));
    assert_eq!(scene.component::<Health>(door), Some(&Health(40)));
    assert_eq!(scene.parent(external), Some(door));
    assert!(scene.deferred_prefab_parent(external).is_none());
    assert!(scene.prefab_member(first, "added/loot").is_some());
    assert!(scene.contains(good_child));
    assert_eq!(scene.component::<Health>(good_child), Some(&Health(100)));
}
#[test]
fn unavailable_intent_is_bounded_schema_checked_and_orphan_attachments_reject_without_loss() {
    let (source, library) = fixture();
    let mut scene = Scene::with_component_registry(library.component_registry().clone());
    let root = scene
        .instantiate_prefab(
            &library.prepare(source.id).unwrap(),
            Transform::default(),
            None,
        )
        .unwrap();
    let door = scene
        .prefab_member(root, "nodes/door")
        .unwrap()
        .resolved(&scene)
        .unwrap();
    let child = scene.spawn(Transform::default());
    scene.set_parent(child, Some(door)).unwrap();
    let child_id = scene.persistent_id(child).unwrap();
    let document = scene.to_document().unwrap();
    let unavailable = BTreeMap::from([(source.id, "missing".into())]);
    let empty = PrefabLibrary::new(library.component_registry().clone());
    for case in 0..5 {
        let mut bad = document.clone();
        match case {
            0 => {
                bad.version = 99;
            }
            1 => {
                bad.prefabs[0]
                    .overrides
                    .entry("nodes/door".into())
                    .or_default()
                    .insert("scale".into(), json!([-1., 1., 1.]));
            }
            2 => {
                bad.prefabs[0].component_patches.insert(
                    "nodes/door".into(),
                    vec![PrefabComponentPatch {
                        type_name: "unregistered".into(),
                        pointer: String::new(),
                        change: PrefabComponentEdit::Remove,
                    }],
                );
            }
            3 => bad.prefabs.push(bad.prefabs[0].clone()),
            4 => {
                bad.entities.last_mut().unwrap().parent_persistent =
                    Some(PersistentId::new(999).unwrap());
            }
            _ => unreachable!(),
        }
        assert!(
            Scene::from_document_with_prefab_fallbacks(
                &bad,
                library.component_registry().clone(),
                &empty,
                &unavailable
            )
            .is_err(),
            "{case}"
        );
    }
    let mut deep = document.clone();
    let mut value = Value::Null;
    for _ in 0..10_000 {
        value = Value::Array(vec![value]);
    }
    deep.prefabs[0]
        .overrides
        .entry("nodes/door".into())
        .or_default()
        .insert("translation".into(), value);
    assert!(
        Scene::from_document_with_prefab_fallbacks(
            &deep,
            library.component_registry().clone(),
            &empty,
            &unavailable
        )
        .is_err()
    );
    let value = deep.prefabs[0]
        .overrides
        .get_mut("nodes/door")
        .unwrap()
        .remove("translation")
        .unwrap();
    let mut stack = vec![value];
    while let Some(value) = stack.pop() {
        match value {
            Value::Array(values) => stack.extend(values),
            Value::Object(values) => stack.extend(values.into_values()),
            _ => {}
        }
    }
    let mut recovered = Scene::from_document_with_prefab_fallbacks(
        &document,
        library.component_registry().clone(),
        &empty,
        &unavailable,
    )
    .unwrap();
    let mut changed = source.clone();
    changed.nodes.retain(|node| node.key != "door");
    let mut changed_lib = PrefabLibrary::new(library.component_registry().clone());
    changed_lib.insert(&changed).unwrap();
    let before = recovered.to_document().unwrap();
    assert!(
        recovered
            .update_prefab_instances(&changed_lib.prepare(source.id).unwrap())
            .is_err()
    );
    assert_eq!(recovered.to_document().unwrap(), before);
    let child = recovered.find_persistent(child_id).unwrap();
    recovered.set_parent(child, None).unwrap();
    assert!(recovered.deferred_prefab_parent(child).is_none());
    recovered
        .update_prefab_instances(&changed_lib.prepare(source.id).unwrap())
        .unwrap();
    assert_eq!(recovered.parent(child), None);
    assert_eq!(recovered.unavailable_prefabs().count(), 0);
}
