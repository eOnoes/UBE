use super::*;

fn close(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) {
    for (a, b) in a.into_iter().flatten().zip(b.into_iter().flatten()) {
        assert!(
            (a - b).abs() <= 2e-5 * a.abs().max(b.abs()).max(1.),
            "{a} != {b}"
        );
    }
}

#[test]
fn hundred_thousand_cached_reads_and_repeated_branch_edits_only_compute_affected_nodes() {
    let mut scene = Scene::new();
    let a = scene.spawn(Transform::default());
    let b = scene.spawn(Transform::default());
    for n in 0..99998 {
        let child = scene.spawn(Transform::default());
        scene
            .set_parent(child, Some(if n % 2 == 0 { a } else { b }))
            .unwrap();
    }
    let first = scene.update_world_transforms();
    assert_eq!((first.recomputed, first.pending), (100000, 0));
    for entity in scene.entities() {
        assert!(scene.world_matrix(entity).is_some());
    }
    assert_eq!(scene.world_transform_stats(), first);
    for x in [1., 2., 3.] {
        scene.set_local_transform(a, Transform::default().with_translation([x, 0., 0.]));
    }
    assert_eq!(scene.world_transform_stats().pending, 50000);
    assert_eq!(
        scene.world_matrix(b).unwrap(),
        Mat4::IDENTITY.to_cols_array_2d()
    );
    let updated = scene.world_transform_stats();
    assert_eq!(updated.recomputed - first.recomputed, 50000);
    assert_eq!(updated.updates - first.updates, 1);
    assert_eq!(updated.pending, 0);
    scene.set_local_transform(a, scene.local_transform(a).unwrap());
    scene.set_parent(a, None).unwrap();
    assert_eq!(scene.update_world_transforms(), updated);
}

#[test]
fn keep_world_reparents_and_detaches_rotated_scaled_branches_with_physics_notifications() {
    let mut scene = Scene::new();
    let a = scene.spawn(
        Transform::default()
            .with_scale(2.)
            .with_rotation_y(0.3)
            .with_translation([10., 2., -4.]),
    );
    let b = scene.spawn(
        Transform::default()
            .with_scale(0.5)
            .with_rotation_y(-0.7)
            .with_translation([-5., 1., 6.]),
    );
    let child = scene.spawn(
        Transform::default()
            .with_scale(1.1)
            .rotated_x(0.2)
            .with_translation([2., 1., 3.]),
    );
    let leaf = scene.spawn(Transform::default().with_translation([1., 2., 3.]));
    scene.set_parent(child, Some(a)).unwrap();
    scene.set_parent(leaf, Some(child)).unwrap();
    scene.set_collider(leaf, Some(BoxCollider::new([0.5; 3]).unwrap()));
    scene.take_physics_changes();
    let worlds = [
        scene.world_matrix(child).unwrap(),
        scene.world_matrix(leaf).unwrap(),
    ];
    let old = scene.local_transform(child).unwrap();
    scene
        .set_parent_with_mode(child, Some(b), KeepTransform::World)
        .unwrap();
    assert_ne!(old, scene.local_transform(child).unwrap());
    close(scene.world_matrix(child).unwrap(), worlds[0]);
    close(scene.world_matrix(leaf).unwrap(), worlds[1]);
    assert_eq!(scene.hierarchy_depth(leaf), Some(2));
    assert_eq!(
        scene.take_physics_changes().entities().collect::<Vec<_>>(),
        [leaf]
    );
    scene
        .set_parent_with_mode(child, None, KeepTransform::World)
        .unwrap();
    close(scene.world_matrix(child).unwrap(), worlds[0]);
    close(scene.world_matrix(leaf).unwrap(), worlds[1]);
    assert_eq!(scene.hierarchy_depth(leaf), Some(1));
    let local = scene.local_transform(child).unwrap();
    scene
        .set_parent_with_mode(child, Some(a), KeepTransform::Local)
        .unwrap();
    assert_eq!(local, scene.local_transform(child).unwrap());
    assert_ne!(scene.world_matrix(child).unwrap(), worlds[0]);
}

#[test]
fn failed_world_detach_stages_all_children_and_recursive_removal_still_works() {
    let mut scene = Scene::new();
    let parent = scene.spawn(Transform::default().with_scale(MAX_SCALE));
    let good = scene.spawn(Transform::default());
    let invalid = scene.spawn(Transform::default().with_scale(MAX_SCALE));
    scene.set_parent(good, Some(parent)).unwrap();
    scene.set_parent(invalid, Some(parent)).unwrap();
    scene.set_collider(invalid, Some(BoxCollider::new([0.5; 3]).unwrap()));
    scene.take_physics_changes();
    let before = scene.to_document().unwrap();
    assert_eq!(
        scene.despawn_with_mode(parent, KeepTransform::World),
        Err(SceneError::UnrepresentableTransform)
    );
    assert_eq!(scene.to_document().unwrap(), before);
    assert!(scene.take_physics_changes().is_empty());
    assert_eq!(scene.children(parent).unwrap(), [good, invalid]);
    assert_eq!(scene.despawn_recursive(parent), 3);
    assert!(scene.entities().is_empty());
    assert_eq!(scene.world_transform_stats().pending, 0);
    assert_eq!(
        scene.take_physics_changes().entities().collect::<Vec<_>>(),
        [invalid]
    );
}

#[test]
fn depth_limit_checks_the_whole_moved_subtree_before_any_publication() {
    let mut scene = Scene::new();
    let root = scene.spawn(Transform::default());
    let mut tail = root;
    for _ in 0..MAX_HIERARCHY_DEPTH {
        let child = scene.spawn(Transform::default());
        scene.set_parent(child, Some(tail)).unwrap();
        tail = child;
    }
    let extra = scene.spawn(Transform::default());
    scene.update_world_transforms();
    scene.take_physics_changes();
    let before = scene.to_document().unwrap();
    let stats = scene.world_transform_stats();
    assert_eq!(
        scene.set_parent(root, Some(extra)),
        Err(SceneError::DepthLimit)
    );
    assert_eq!(
        scene.set_parent(extra, Some(tail)),
        Err(SceneError::DepthLimit)
    );
    assert_eq!(scene.set_parent(root, Some(tail)), Err(SceneError::Cycle));
    assert_eq!(scene.to_document().unwrap(), before);
    assert_eq!(scene.world_transform_stats(), stats);
    assert!(scene.take_physics_changes().is_empty());
    assert_eq!(scene.hierarchy_depth(tail), Some(MAX_HIERARCHY_DEPTH));
    let mut doc = scene.to_document().unwrap();
    doc.entities.reverse();
    assert_eq!(
        Scene::from_document(&doc)
            .unwrap()
            .to_document()
            .unwrap()
            .entities
            .len(),
        MAX_HIERARCHY_DEPTH + 2
    );
}

#[derive(Clone)]
struct Marker;
impl Component for Marker {
    const TYPE_NAME: &'static str = "test.hierarchy.marker";
}
#[test]
fn recursive_removal_cleans_components_generations_cache_and_surviving_siblings() {
    let mut scene = Scene::new();
    let root = scene.spawn(Transform::default());
    let sibling = scene.spawn(Transform::default());
    let branch = scene.spawn(Transform::default());
    let child = scene.spawn(Transform::default());
    let leaf = scene.spawn(Transform::default());
    for (entity, parent) in [
        (sibling, root),
        (branch, root),
        (child, branch),
        (leaf, child),
    ] {
        scene.set_parent(entity, Some(parent)).unwrap();
    }
    for entity in [branch, child, leaf] {
        scene.insert_runtime_component(entity, Marker).unwrap();
        scene.set_collider(entity, Some(BoxCollider::new([1.; 3]).unwrap()));
    }
    scene.mark_teleported(branch);
    scene.update_world_transforms();
    scene.take_physics_changes();
    assert_eq!(scene.despawn_recursive(branch), 3);
    assert_eq!(scene.despawn_recursive(branch), 0);
    assert_eq!(scene.children(root).unwrap(), [sibling]);
    assert_eq!(scene.parent(sibling), Some(root));
    assert_eq!(
        scene.take_physics_changes().entities().collect::<Vec<_>>(),
        [branch, child, leaf]
    );
    assert!(scene.take_teleported_entities().is_empty());
    assert_eq!(scene.world_transform_stats().pending, 0);
    for entity in [branch, child, leaf] {
        assert!(!scene.contains(entity));
        assert!(scene.component::<Marker>(entity).is_none());
        assert!(scene.world_matrix(entity).is_none());
    }
    let reused = scene.spawn(Transform::default().with_translation([7., 0., 0.]));
    assert_eq!(reused.index(), branch.index());
    assert_ne!(reused.generation(), branch.generation());
    assert_eq!(scene.world_matrix(reused).unwrap()[3][0], 7.);
}

#[test]
fn cloned_scenes_own_independent_caches_and_concurrent_reads_compute_only_once() {
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default());
    let mut clone = scene.clone();
    clone.set_local_transform(entity, Transform::default().with_translation([4., 0., 0.]));
    assert_eq!(clone.world_matrix(entity).unwrap()[3][0], 4.);
    assert_eq!(scene.world_transform_stats().recomputed, 0);
    let scene = std::sync::Arc::new(scene);
    let threads = (0..8)
        .map(|_| {
            let scene = scene.clone();
            std::thread::spawn(move || {
                for _ in 0..1000 {
                    assert_eq!(
                        scene.world_matrix(entity).unwrap(),
                        Mat4::IDENTITY.to_cols_array_2d()
                    );
                }
            })
        })
        .collect::<Vec<_>>();
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(scene.world_transform_stats().recomputed, 1);
    assert_eq!(scene.world_transform_stats().updates, 1);
}

#[test]
fn unrepresentable_and_singular_local_matrices_are_rejected_without_panics() {
    for matrix in [
        Mat4::from_scale(Vec3::splat(1e-30)),
        Mat4::from_scale(Vec3::splat(f32::MAX)),
    ] {
        assert_eq!(
            Transform::from_trs_matrix(matrix),
            Err(SceneError::UnrepresentableTransform)
        );
    }
    let mut scene = Scene::new();
    let parent = scene.spawn(Transform::default().with_scale(1e-30));
    let child = scene.spawn(Transform::default());
    let before = scene.to_document().unwrap();
    assert_eq!(
        scene.set_parent_with_mode(child, Some(parent), KeepTransform::World),
        Err(SceneError::UnrepresentableTransform)
    );
    assert_eq!(scene.to_document().unwrap(), before);
}

#[test]
fn deleting_with_keep_world_detaches_children_and_rebases_their_whole_branches() {
    let mut scene = Scene::new();
    let parent = scene.spawn(
        Transform::default()
            .with_translation([8., 2., 0.])
            .with_scale(2.),
    );
    let child = scene.spawn(Transform::default().with_translation([1., 0., 0.]));
    let leaf = scene.spawn(Transform::default().with_translation([0., 1., 0.]));
    scene.set_parent(child, Some(parent)).unwrap();
    scene.set_parent(leaf, Some(child)).unwrap();
    let before = [
        scene.world_matrix(child).unwrap(),
        scene.world_matrix(leaf).unwrap(),
    ];
    assert!(
        scene
            .despawn_with_mode(parent, KeepTransform::World)
            .unwrap()
    );
    assert_eq!(scene.parent(child), None);
    assert_eq!(scene.parent(leaf), Some(child));
    assert_eq!(scene.hierarchy_depth(child), Some(0));
    assert_eq!(scene.hierarchy_depth(leaf), Some(1));
    close(scene.world_matrix(child).unwrap(), before[0]);
    close(scene.world_matrix(leaf).unwrap(), before[1]);
    let restored = Scene::from_document(&scene.to_document().unwrap()).unwrap();
    assert_eq!(restored.entities().len(), 2);
}

#[test]
fn unflushed_spawn_remove_churn_does_not_accumulate_pending_dead_generations() {
    let mut scene = Scene::new();
    for _ in 0..10000 {
        let entity = scene.spawn(Transform::default());
        assert_eq!(scene.world_transform_stats().pending, 1);
        assert!(scene.despawn(entity));
    }
    assert_eq!(scene.world_transform_stats().pending, 0);
    let state = scene.world_cache.read();
    assert_eq!(state.entries.len(), 1);
    assert!(state.scratch.is_empty());
}
