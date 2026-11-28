use super::*;

fn links(scene: &Scene) {
    for parent in scene.entities() {
        for (index, child) in scene.children(parent).unwrap().iter().copied().enumerate() {
            let node = scene.node(child).expect("live child");
            assert_eq!(node.parent, Some(parent));
            assert_eq!(node.parent_index, index);
        }
        if let Some(owner) = scene.parent(parent) {
            let node = scene.node(parent).unwrap();
            assert_eq!(scene.children(owner).unwrap()[node.parent_index], parent);
        }
    }
}

fn missing(scene: &mut Scene) -> Entity {
    let root = scene.spawn(Transform::default());
    scene
        .install_unavailable_prefab(
            &PrefabInstanceRecord {
                root: scene.persistent_id(root).unwrap(),
                asset: "00000000000000000000000000000999".parse().unwrap(),
                added: Default::default(),
                overrides: Default::default(),
                component_patches: Default::default(),
                removed: Default::default(),
            },
            "source unavailable in test",
        )
        .unwrap();
    root
}

#[test]
fn counted_small_branch_removal_ignores_large_sibling_prefab_and_deferred_populations() {
    for siblings in [32, 100_000] {
        let (source, library) = fixture();
        let blueprint = library.prepare(source.id).unwrap();
        let mut scene = Scene::with_component_registry(library.component_registry().clone());
        for _ in 0..if siblings == 32 { 2 } else { 512 } {
            scene
                .instantiate_prefab(&blueprint, Transform::default(), None)
                .unwrap();
        }
        let missing = missing(&mut scene);
        let target =
            PersistentId::prefab_child(scene.persistent_id(missing).unwrap(), "nodes/lost")
                .unwrap();
        for _ in 0..if siblings == 32 { 2 } else { 1024 } {
            let child = scene.spawn(Transform::default());
            let id = scene.persistent_id(child).unwrap();
            scene.prefab_instances.deferred_parents.insert(id, target);
        }
        let owner = scene.spawn(Transform::default());
        let branch = scene.spawn(Transform::default());
        scene.set_parent(branch, Some(owner)).unwrap();
        for _ in 0..2 {
            let child = scene.spawn(Transform::default());
            scene.set_parent(child, Some(branch)).unwrap();
            scene.insert_component(child, Health(80)).unwrap();
        }
        let mut last = branch;
        for _ in 0..siblings {
            last = scene.spawn(Transform::default());
            scene.set_parent(last, Some(owner)).unwrap();
        }
        let instance_count = scene.prefab_instances.len();
        let deferred_count = scene.prefab_instances.deferred_parents.len();
        let before = scene.removal_stats();
        assert_eq!(scene.despawn_recursive(branch), 3);
        let after = scene.removal_stats();
        println!(
            "REMOVAL_LOCALITY {}",
            json!({
                "siblings": siblings, "prefab_instances": instance_count, "deferred_links": deferred_count,
                "visited": after.visited - before.visited, "child_edges": after.child_edges - before.child_edges,
                "removed": after.removed - before.removed,
                "sibling_unlinks": after.sibling_unlinks - before.sibling_unlinks,
                "sibling_moves": after.sibling_moves - before.sibling_moves,
                "component_stores": after.component_stores - before.component_stores,
                "prefab_lookups": after.prefab_lookups - before.prefab_lookups,
                "prefab_members": after.prefab_members - before.prefab_members,
                "prefab_instances_removed": after.prefab_instances - before.prefab_instances,
                "deferred_lookups": after.deferred_lookups - before.deferred_lookups,
            })
        );
        assert_eq!(after.visited - before.visited, 3);
        assert_eq!(after.child_edges - before.child_edges, 2);
        assert_eq!(after.removed - before.removed, 3);
        assert_eq!(after.sibling_unlinks - before.sibling_unlinks, 1);
        assert_eq!(after.sibling_moves - before.sibling_moves, 1);
        assert_eq!(after.component_stores - before.component_stores, 6);
        assert_eq!(after.prefab_lookups - before.prefab_lookups, 3);
        assert_eq!(after.prefab_members, before.prefab_members);
        assert_eq!(after.prefab_instances, before.prefab_instances);
        assert_eq!(after.deferred_lookups - before.deferred_lookups, 3);
        assert_eq!(scene.prefab_instances.len(), instance_count);
        assert_eq!(
            scene.prefab_instances.deferred_parents.len(),
            deferred_count
        );
        assert_eq!(scene.children(owner).unwrap().len(), siblings);
        assert_eq!(scene.children(owner).unwrap()[0], last);
        links(&scene);
        assert_eq!(scene.despawn_recursive(branch), 0);
        assert_eq!(scene.removal_stats(), after);
    }
}

#[test]
fn indexed_links_survive_reparent_detach_reuse_clone_and_failed_edits() {
    let mut scene = Scene::new();
    let roots = [
        scene.spawn(Transform::default()),
        scene.spawn(Transform::default()),
    ];
    let mut children: Vec<_> = (0..64).map(|_| scene.spawn(Transform::default())).collect();
    let mut seed = 72_u64;
    for step in 0..2000 {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        let index = (seed >> 32) as usize % children.len();
        let child = children[index];
        let parent = roots[step % 2];
        match step % 4 {
            0 => scene.set_parent(child, Some(parent)).unwrap(),
            1 => scene
                .set_parent_with_mode(child, None, crate::KeepTransform::World)
                .unwrap(),
            2 => {
                assert_eq!(scene.despawn_recursive(child), 1);
                let replacement = scene.spawn(Transform::default());
                assert_eq!(replacement.index(), child.index());
                assert_ne!(replacement.generation(), child.generation());
                children[index] = replacement;
                scene.set_parent(replacement, Some(parent)).unwrap();
            }
            _ => {
                scene.set_parent(child, Some(parent)).unwrap();
                let before = scene.to_document().unwrap();
                let stats = scene.removal_stats();
                assert_eq!(
                    scene.set_parent(parent, Some(child)),
                    Err(SceneError::Cycle)
                );
                assert_eq!(scene.to_document().unwrap(), before);
                assert_eq!(scene.removal_stats(), stats);
            }
        }
        links(&scene);
    }
    let mut clone = scene.clone();
    clone.despawn_recursive(roots[0]);
    links(&clone);
    links(&scene);
    assert!(scene.contains(roots[0]));
}

#[test]
fn ownership_indexes_survive_addition_source_merge_clone_and_saved_restore() {
    let (mut source, library) = fixture();
    let blueprint = library.prepare(source.id).unwrap();
    let mut scene = Scene::with_component_registry(library.component_registry().clone());
    let a = scene
        .instantiate_prefab(&blueprint, Transform::default(), None)
        .unwrap();
    let b = scene
        .instantiate_prefab(&blueprint, Transform::default(), None)
        .unwrap();
    let b_id = scene.persistent_id(b).unwrap();
    let added = scene
        .add_prefab_children(
            a,
            &BTreeMap::from([(
                "extra".into(),
                PrefabAddedNode {
                    name: "Extra".into(),
                    parent: Some("nodes/wall".into()),
                    data: Default::default(),
                },
            )]),
        )
        .unwrap()["extra"]
        .clone();
    let before = scene.to_document().unwrap();
    let mut invalid = source.clone();
    invalid.nodes.retain(|n| n.key != "wall");
    invalid.nodes[0].parent = None;
    let mut rejected = PrefabLibrary::new(library.component_registry().clone());
    rejected.insert(&invalid).unwrap();
    assert!(
        scene
            .update_prefab_instances(&rejected.prepare(source.id).unwrap())
            .is_err()
    );
    assert_eq!(scene.to_document().unwrap(), before);
    source.nodes[0].name = "Friendly rename".into();
    source.nodes[1].parent = None;
    source.nodes.reverse();
    source.nodes.push(PrefabNode {
        key: "post".into(),
        name: "Post".into(),
        parent: Some("wall".into()),
        data: Default::default(),
    });
    let mut next = PrefabLibrary::new(library.component_registry().clone());
    next.insert(&source).unwrap();
    scene
        .update_prefab_instances(&next.prepare(source.id).unwrap())
        .unwrap();
    links(&scene);
    let document = scene.to_document().unwrap();
    let mut restored =
        Scene::from_document_with_prefabs(&document, next.component_registry().clone(), &next)
            .unwrap();
    let second = document
        .prefabs
        .iter()
        .find(|p| p.root == b_id)
        .unwrap()
        .clone();
    for candidate in [&mut scene.clone(), &mut restored] {
        let root = candidate
            .find_persistent(scene.persistent_id(a).unwrap())
            .unwrap();
        let before = candidate.removal_stats();
        assert_eq!(candidate.despawn_recursive(root), 5);
        let after = candidate.removal_stats();
        assert_eq!(after.prefab_members - before.prefab_members, 5);
        assert_eq!(after.prefab_instances - before.prefab_instances, 1);
        assert!(added.resolved(candidate).is_none());
        assert_eq!(
            candidate.to_document().unwrap().prefabs.as_slice(),
            std::slice::from_ref(&second)
        );
        links(candidate);
    }
}

#[test]
fn partial_anchors_added_only_survivors_and_missing_deferrals_clean_up_locally() {
    let (source, library) = fixture();
    let mut scene = Scene::with_component_registry(library.component_registry().clone());
    let root = scene
        .instantiate_prefab(
            &library.prepare(source.id).unwrap(),
            Transform::default(),
            None,
        )
        .unwrap();
    let added = scene
        .add_prefab_children(
            root,
            &BTreeMap::from([(
                "extra".into(),
                PrefabAddedNode {
                    name: "Extra".into(),
                    parent: None,
                    data: Default::default(),
                },
            )]),
        )
        .unwrap()["extra"]
        .resolved(&scene)
        .unwrap();
    let wall = scene
        .prefab_member(root, "nodes/wall")
        .unwrap()
        .resolved(&scene)
        .unwrap();
    assert_eq!(scene.despawn_recursive(wall), 2);
    assert!(scene.despawn(root));
    assert!(scene.to_document().is_err());
    assert_eq!(scene.prefab_instances.len(), 1);
    let mut clone = scene.clone();
    assert_eq!(clone.despawn_recursive(added), 1);
    assert!(clone.prefab_instances.is_empty());
    assert!(clone.to_document().unwrap().prefabs.is_empty());
    assert_eq!(scene.prefab_instances.len(), 1);
    let missing = missing(&mut clone);
    let root_id = clone.persistent_id(missing).unwrap();
    let child = clone.spawn(Transform::default());
    clone.prefab_instances.deferred_parents.insert(
        clone.persistent_id(child).unwrap(),
        PersistentId::prefab_child(root_id, "nodes/lost").unwrap(),
    );
    clone.despawn_recursive(child);
    assert!(clone.prefab_instances.deferred_parents.is_empty());
    clone.despawn_recursive(missing);
    assert!(clone.prefab_instances.is_empty());
    links(&clone);
}

#[test]
fn wide_keep_world_removal_unlinks_each_surviving_child_once() {
    let mut scene = Scene::new();
    let parent = scene.spawn(Transform::default().with_translation([2., 3., 4.]));
    let children: Vec<_> = (0..1024)
        .map(|_| {
            let child = scene.spawn(Transform::default());
            scene.set_parent(child, Some(parent)).unwrap();
            child
        })
        .collect();
    let before = scene.removal_stats();
    assert!(
        scene
            .despawn_with_mode(parent, crate::KeepTransform::World)
            .unwrap()
    );
    let after = scene.removal_stats();
    assert_eq!(after.sibling_unlinks - before.sibling_unlinks, 1024);
    assert_eq!(after.removed - before.removed, 1);
    for child in children {
        assert_eq!(scene.parent(child), None);
        assert_eq!(scene.world_matrix(child).unwrap()[3], [2., 3., 4., 1.]);
    }
    links(&scene);
}
