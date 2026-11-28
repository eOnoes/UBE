use super::*;
use engine_scene::Transform;

#[test]
fn parented_world_writeback_reaches_real_queries_after_sync_and_scene_reload() {
    let mut scene = Scene::new();
    let parent = scene.spawn(
        Transform::default()
            .with_translation([3., 0., -4.])
            .with_rotation_y(0.7)
            .with_scale(2.),
    );
    let child = scene.spawn(Transform::default());
    scene.set_parent(child, Some(parent)).unwrap();
    scene.set_collider(child, Some(BoxCollider::new([0.5; 3]).unwrap()));
    let target = scene.entity_ref(child).unwrap();
    let mut physics = PhysicsWorld::from_scene(&scene, [0., 10., 10.]);
    scene.take_physics_changes();
    let requested = Transform::default().with_translation([8., 1., 0.]);
    scene
        .try_set_world_matrix(
            child,
            Mat4::from_translation(glam::Vec3::from(requested.translation)).to_cols_array_2d(),
        )
        .unwrap();
    let changes = scene.take_physics_changes();
    assert_eq!(physics.sync(&scene, changes).updated, 1);
    let hit = physics
        .queries()
        .raycast([0., 1., 0.], [1., 0., 0.], 10., Default::default())
        .unwrap()
        .unwrap();
    assert_eq!(hit.entity, target);
    assert!((hit.distance - 7.5).abs() < 0.001);
    let restored = Scene::from_document(&scene.to_document().unwrap()).unwrap();
    physics.replace_scene_collision(&restored);
    assert_eq!(
        physics
            .queries()
            .raycast([0., 1., 0.], [1., 0., 0.], 10., Default::default())
            .unwrap(),
        Some(hit)
    );
}

#[test]
fn axis_scaled_cuboids_keep_their_pose_and_independent_extents() {
    let mut scene = Scene::new();
    let entity = scene.spawn(
        Transform::default()
            .with_scale_xyz([2., 3., 4.])
            .with_rotation_y(0.4)
            .with_translation([3., 2., 1.]),
    );
    let (pose, shape) =
        collider_pose(&scene, entity, BoxCollider::new([0.5, 1., 1.5]).unwrap()).unwrap();
    let half = shape.as_cuboid().unwrap().half_extents;
    for (actual, expected) in half.to_array().into_iter().zip([1., 3., 6.]) {
        assert!((actual - expected).abs() < 1e-5);
    }
    let point = Vector::new(3., 2., 1.);
    assert!(shape.contains_point(&pose, point));
}

#[test]
fn sheared_collision_is_the_actual_affine_box_and_sync_preserves_handles_across_shape_kinds() {
    let mut scene = Scene::new();
    let parent = scene.spawn(
        Transform::default()
            .with_scale_xyz([2., 1., 1.])
            .with_rotation_y(0.3)
            .with_translation([2., 0.5, -1.]),
    );
    let child = scene.spawn(
        Transform::default()
            .with_rotation_y(0.7)
            .with_scale_xyz([1., 0.75, 0.9])
            .with_translation([0.2, 0.3, 0.4]),
    );
    scene.set_parent(child, Some(parent)).unwrap();
    let half = [0.6, 0.8, 0.4];
    scene.set_collider(child, Some(BoxCollider::new(half).unwrap()));
    let matrix = Mat4::from_cols_array_2d(&scene.world_matrix(child).unwrap());
    let (pose, shape) = collider_pose(&scene, child, scene.collider(child).unwrap()).unwrap();
    assert!(shape.as_convex_polyhedron().is_some());
    for x in [-0.9, 0., 0.9] {
        for y in [-0.9, 0., 0.9] {
            for z in [-0.9, 0., 0.9] {
                let p =
                    matrix.transform_point3(glam::Vec3::new(x * half[0], y * half[1], z * half[2]));
                assert!(
                    shape.contains_point(&pose, Vector::new(p.x, p.y, p.z)),
                    "inside {x} {y} {z}"
                );
            }
        }
    }
    for axis in 0..3 {
        for direction in [-1.2, 1.2] {
            let mut local = [0.; 3];
            local[axis] = half[axis] * direction;
            let p = matrix.transform_point3(glam::Vec3::from(local));
            assert!(
                !shape.contains_point(&pose, Vector::new(p.x, p.y, p.z)),
                "outside {axis} {direction}"
            );
        }
    }
    let mut physics = PhysicsWorld::from_scene(&scene, [0., 10., 0.]);
    assert_eq!(physics.static_collider_count(), 1);
    let handle = physics.entity_colliders[&child];
    scene.take_physics_changes();
    scene.set_local_transform(child, Transform::default().with_scale_xyz([1., 0.75, 0.9]));
    let changes = scene.take_physics_changes();
    let report = physics.sync(&scene, changes);
    assert_eq!(report.updated, 1);
    assert_eq!(report.invalid, 0);
    assert_eq!(physics.entity_colliders[&child], handle);
    assert!(physics.colliders[handle].shape().as_cuboid().is_some());
    assert_eq!(scene.despawn_recursive(parent), 2);
    let changes = scene.take_physics_changes();
    assert_eq!(physics.sync(&scene, changes).removed, 1);
    assert!(physics.colliders.get(handle).is_none());
    assert_eq!(physics.static_collider_count(), 0);
}

#[test]
fn extreme_uneven_transforms_fail_safely_before_or_during_bounded_shape_construction() {
    for x in [1e-30, 1e-16, 1., MAX_SCALE] {
        for y in [1e-30, 1e-6, 1., MAX_SCALE] {
            for half in [1e-20, 1e-4, 1., 1e8] {
                let mut scene = Scene::new();
                let parent = scene.spawn(Transform::default().with_scale_xyz([x, y, 1.]));
                let child = scene.spawn(Transform::default().with_rotation_y(0.8).rotated_x(0.3));
                scene.set_parent(child, Some(parent)).unwrap();
                scene.set_collider(child, Some(BoxCollider::new([half; 3]).unwrap()));
                let _ = collider_pose(&scene, child, scene.collider(child).unwrap());
                let _ = PhysicsWorld::from_scene(&scene, [0., 10., 0.]);
            }
        }
    }
}

#[test]
fn character_is_blocked_by_a_sheared_wall_and_passes_after_branch_removal() {
    let mut scene = Scene::new();
    let floor = scene.spawn(Transform::default().with_translation([0., -0.1, 0.]));
    scene.set_collider(floor, Some(BoxCollider::new([10., 0.1, 10.]).unwrap()));
    let parent = scene.spawn(Transform::default().with_scale_xyz([2., 1., 1.]));
    let wall = scene.spawn(
        Transform::default()
            .with_rotation_y(0.7)
            .with_translation([0., 1.2, 0.]),
    );
    scene.set_parent(wall, Some(parent)).unwrap();
    scene.set_collider(wall, Some(BoxCollider::new([1., 1.2, 0.1]).unwrap()));
    let mut physics = PhysicsWorld::from_scene(&scene, [0., 0.92, 3.]);
    scene.take_physics_changes();
    let step = Duration::from_nanos(16_666_667);
    for _ in 0..25 {
        physics.move_character([0., 0., -7.2], step);
    }
    let blocked = physics.position();
    assert!(blocked[2] > 0.2 && blocked[2] < 1., "{blocked:?}");
    assert_eq!(scene.despawn_recursive(parent), 2);
    let changes = scene.take_physics_changes();
    assert_eq!(physics.sync(&scene, changes).removed, 1);
    for _ in 0..25 {
        physics.move_character([0., 0., -7.2], step);
    }
    assert!(physics.position()[2] < -1., "{:?}", physics.position());
    assert_eq!(physics.static_collider_count(), 1);
}
