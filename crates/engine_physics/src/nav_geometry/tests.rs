use super::*;
use engine_scene::{BodyKind, CollisionProfile, RigidBody, Transform};
fn floor(scene: &mut Scene, y: f32) -> Entity {
    let e = scene.spawn(Transform::default().with_translation([0., y, 0.]));
    scene
        .try_set_collider(e, Some(BoxCollider::new([4., 0.1, 4.]).unwrap()))
        .unwrap();
    e
}
fn snapshot(world: &PhysicsWorld) -> NavGeometrySnapshot {
    world
        .navigation_geometry(Default::default(), Default::default())
        .unwrap()
}
fn surfaces(source: &NavGeometrySnapshot) -> Vec<NavSurface> {
    source
        .surfaces_at(
            0.,
            0.,
            -2.,
            10.,
            16,
            &mut NavWorkBudget::new(10000).unwrap(),
        )
        .unwrap()
}
fn native_mesh_world() -> PhysicsWorld {
    let mut world = PhysicsWorld::from_scene(&Scene::new(), [20.; 3]);
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    for y in [0., 3., 6.] {
        let i = vertices.len() as u32;
        vertices.extend([
            Vector::new(-2., y, -2.),
            Vector::new(2., y, -2.),
            Vector::new(2., y, 2.),
            Vector::new(-2., y, 2.),
        ]);
        indices.extend([[i, i + 2, i + 1], [i, i + 3, i + 2]]);
    }
    world.colliders.insert(
        ColliderBuilder::new(SharedShape::trimesh(vertices, indices).unwrap())
            .user_data(77)
            .build(),
    );
    world
}
#[test]
fn short_tread_standing_samples_require_real_support_clearance_and_counted_work() {
    let mut scene = Scene::new();
    floor(&mut scene, -0.1);
    let step = scene.spawn(Transform::default().with_translation([0.3, 0.1, 0.]));
    scene
        .try_set_collider(step, Some(BoxCollider::new([0.2, 0.1, 1.]).unwrap()))
        .unwrap();
    let wall = scene.spawn(Transform::default().with_translation([2., 1., 0.]));
    scene
        .try_set_collider(wall, Some(BoxCollider::new([0.5, 1., 1.]).unwrap()))
        .unwrap();
    let world = snapshot(&PhysicsWorld::from_scene(&scene, [20.; 3])).prepare();
    let config = CharacterConfig::default();
    let feet = [0., 0., 0.];
    let margin = 0.02;
    let mut work = NavWorkBudget::new(100000).unwrap();
    assert!(
        !world
            .capsule_clear(feet, config, margin, &mut work)
            .unwrap()
    );
    let supported = world
        .standing_feet(feet, config, margin, &mut work)
        .unwrap()
        .unwrap();
    assert_eq!([supported[0], supported[2]], [feet[0], feet[2]]);
    assert!(supported[1] > feet[1] && supported[1] <= config.step_height + 0.05);
    assert!(
        world
            .capsule_clear(supported, config, margin, &mut work)
            .unwrap()
    );
    assert!(
        world
            .walk_connection([-1., 0., 0.], supported, config, margin, &mut work)
            .unwrap()
    );
    assert!(
        world
            .standing_feet(
                feet,
                CharacterConfig {
                    step_height: 0.,
                    ..config
                },
                margin,
                &mut work
            )
            .unwrap()
            .is_none()
    );
    assert!(
        world
            .standing_feet([2., 0., 0.], config, margin, &mut work)
            .unwrap()
            .is_none()
    );
    assert!(matches!(
        world.standing_feet(feet, config, margin, &mut NavWorkBudget::new(1).unwrap()),
        Err(NavGeometryError::Limit(_))
    ));
    assert!(
        world
            .standing_feet([f32::NAN, 0., 0.], config, margin, &mut work)
            .is_err()
    );
    let ceiling = scene.spawn(Transform::default().with_translation([0., 1.9, 0.]));
    scene
        .try_set_collider(ceiling, Some(BoxCollider::new([1., 0.1, 1.]).unwrap()))
        .unwrap();
    let low = snapshot(&PhysicsWorld::from_scene(&scene, [20.; 3])).prepare();
    assert!(
        low.standing_feet(feet, config, margin, &mut work)
            .unwrap()
            .is_none()
    );
}
#[test]
fn one_native_mesh_exposes_every_floor_without_duplicate_triangle_seams() {
    let source = snapshot(&native_mesh_world());
    let found = surfaces(&source);
    assert_eq!(
        found.iter().map(|x| x.point[1]).collect::<Vec<_>>(),
        vec![6., 3., 0.]
    );
    assert!(
        found
            .iter()
            .all(|x| x.entity.id().get() == 77 && x.normal == [0., 1., 0.])
    );
    let queries = source.prepare();
    let first = queries
        .queries()
        .raycast([0., 8., 0.], [0., -1., 0.], 10., Default::default())
        .unwrap()
        .unwrap();
    assert_eq!(first.point[1], 6.);
}
#[test]
fn captured_geometry_is_thread_safe_immutable_and_key_changes_only_with_committed_static_state() {
    fn send_sync<T: Send + Sync>() {}
    send_sync::<NavGeometrySnapshot>();
    send_sync::<NavGeometryKey>();
    let mut scene = Scene::new();
    let e = floor(&mut scene, 1.);
    let mut world = PhysicsWorld::from_scene(&scene, [20.; 3]);
    scene.take_physics_changes();
    let old = snapshot(&world);
    let key = old.key();
    assert_eq!(snapshot(&world).key(), key);
    scene
        .try_set_local_transform(e, Transform::default().with_translation([0., 2., 0.]))
        .unwrap();
    assert_eq!(
        snapshot(&world).key(),
        key,
        "pending scene edits leaked into synchronized snapshot"
    );
    let changes = scene.take_physics_changes();
    world.sync(&scene, changes);
    let changed = snapshot(&world);
    assert_ne!(changed.key(), key);
    let expected = surfaces(&old);
    let thread = std::thread::spawn(move || {
        let worker = old.prepare();
        assert_eq!(worker.source().collider_count(), 1);
        surfaces(worker.source())
    });
    assert_eq!(thread.join().unwrap(), expected);
    assert!((expected[0].point[1] - 1.1).abs() < 0.00001);
    assert!((surfaces(&changed)[0].point[1] - 2.1).abs() < 0.00001);
}
#[test]
fn source_keys_and_worker_queries_retain_real_shape_ownership_after_world_replacement() {
    let mut scene = Scene::new();
    let e = floor(&mut scene, 1.);
    let mut world = PhysicsWorld::from_scene(&scene, [20.; 3]);
    scene.take_physics_changes();
    let h = world.entity_colliders[&e];
    let weak = Arc::downgrade(&world.colliders[h].shared_shape().0);
    let source = snapshot(&world);
    let key = source.key();
    let worker = source.prepare();
    world.replace_scene_collision(&Scene::new());
    assert!(weak.upgrade().is_some());
    drop(key);
    assert!(weak.upgrade().is_some());
    assert!(
        worker
            .queries()
            .raycast([0., 3., 0.], [0., -1., 0.], 5., Default::default())
            .unwrap()
            .is_some()
    );
    drop(worker);
    assert!(weak.upgrade().is_none());
}
#[test]
fn snapshot_excludes_sensors_and_moving_bodies_and_respects_bilateral_layers() {
    let mut scene = Scene::new();
    floor(&mut scene, 0.);
    for (i, kind) in [BodyKind::Dynamic, BodyKind::KinematicPosition]
        .into_iter()
        .enumerate()
    {
        let e = floor(&mut scene, 3. + i as f32);
        scene
            .try_set_rigid_body(
                e,
                Some(RigidBody {
                    kind,
                    ..Default::default()
                }),
            )
            .unwrap();
    }
    let sensor = floor(&mut scene, 5.);
    scene
        .set_collision_profile(
            sensor,
            CollisionProfile {
                sensor: true,
                ..Default::default()
            },
        )
        .unwrap();
    let ignored = floor(&mut scene, 7.);
    scene
        .set_collision_profile(
            ignored,
            CollisionProfile {
                layers: CollisionLayers {
                    member: LayerMask::WORLD,
                    collides_with: LayerMask::PLAYER,
                },
                ..Default::default()
            },
        )
        .unwrap();
    let mut world = PhysicsWorld::from_scene(&scene, [20.; 3]);
    scene.take_physics_changes();
    let first = snapshot(&world);
    assert_eq!(first.collider_count(), 1);
    assert_eq!(surfaces(&first).len(), 1);
    world
        .step_dynamics(&mut scene, Duration::from_nanos(16_666_667))
        .unwrap();
    assert_eq!(
        snapshot(&world).key(),
        first.key(),
        "moving prop changed static geometry identity"
    );
    let player = world
        .navigation_geometry(
            NavGeometryFilter {
                mask: LayerMask::ALL,
                interaction: CollisionLayers {
                    member: LayerMask::PLAYER,
                    collides_with: LayerMask::ALL,
                },
            },
            Default::default(),
        )
        .unwrap();
    assert_eq!(player.collider_count(), 2);
}
#[test]
fn actual_slope_normals_and_capsule_clearance_come_from_geometry_not_bounds() {
    let mut scene = Scene::new();
    floor(&mut scene, -0.1);
    let ramp = scene.spawn(Transform {
        translation: [2., 0.5, 0.],
        rotation: [0., 0., 0.2_f32.sin(), 0.2_f32.cos()],
        scale: [1.; 3],
    });
    scene
        .try_set_collider(ramp, Some(BoxCollider::new([1., 0.1, 1.]).unwrap()))
        .unwrap();
    let wall = scene.spawn(Transform::default().with_translation([-2., 1., 0.]));
    scene
        .try_set_collider(wall, Some(BoxCollider::new([0.1, 1., 1.]).unwrap()))
        .unwrap();
    let world = PhysicsWorld::from_scene(&scene, [20.; 3]);
    let source = snapshot(&world);
    let found = source
        .surfaces_at(2., 0., -1., 3., 8, &mut NavWorkBudget::new(1000).unwrap())
        .unwrap();
    assert!(found[0].normal[0].abs() > 0.3 && found[0].normal[1] > 0.9);
    assert!(
        found[0].point[1]
            < source
                .0
                .colliders
                .iter()
                .find(|x| x.entity.id() == scene.persistent_id(ramp).unwrap())
                .unwrap()
                .bounds
                .maxs
                .y
                - 0.2,
        "ramp sampled its AABB top"
    );
    let queries = source.prepare();
    let shape = QueryShape::Capsule {
        radius: 0.3,
        half_height: 0.6,
    };
    assert!(
        !queries
            .queries()
            .overlap(shape, QueryPose::at([-2., 1., 0.]), Default::default())
            .unwrap()
            .is_empty()
    );
    assert!(
        queries
            .queries()
            .overlap(shape, QueryPose::at([0., 0.92, 0.]), Default::default())
            .unwrap()
            .is_empty()
    );
}
#[test]
fn work_and_surface_limits_fail_explicitly_without_hidden_truncation() {
    let source = snapshot(&native_mesh_world());
    let mut budget = NavWorkBudget::new(1).unwrap();
    assert!(matches!(
        source.surfaces_at(0., 0., -1., 8., 8, &mut budget),
        Err(NavGeometryError::Limit("surface query work"))
    ));
    assert_eq!(budget.stats().used, 1);
    let mut budget = NavWorkBudget::new(1000).unwrap();
    assert!(matches!(
        source.surfaces_at(0., 0., -1., 8., 2, &mut budget),
        Err(NavGeometryError::Limit("column surfaces"))
    ));
    let found = source
        .surfaces_at(0., 0., -1., 8., 3, &mut NavWorkBudget::new(1000).unwrap())
        .unwrap();
    assert_eq!(found.len(), 3);
    for args in [
        (f32::NAN, -1., 8., 8),
        (0., 2., 2., 8),
        (0., -1., 8., 0),
        (0., -1., 8., 65),
        (0., -1., f32::INFINITY, 8),
    ] {
        assert!(
            source
                .surfaces_at(
                    args.0,
                    0.,
                    args.1,
                    args.2,
                    args.3,
                    &mut NavWorkBudget::new(1000).unwrap()
                )
                .is_err()
        );
    }
    assert!(NavWorkBudget::new(0).is_err());
    let mut scene = Scene::new();
    floor(&mut scene, 0.);
    floor(&mut scene, 3.);
    let world = PhysicsWorld::from_scene(&scene, [20.; 3]);
    assert!(matches!(
        world.navigation_geometry(
            Default::default(),
            NavGeometryLimits {
                max_colliders: 1,
                ..Default::default()
            }
        ),
        Err(NavGeometryError::Limit("static colliders"))
    ));
    assert!(matches!(
        native_mesh_world().navigation_geometry(
            Default::default(),
            NavGeometryLimits {
                max_mesh_triangles: 5,
                ..Default::default()
            }
        ),
        Err(NavGeometryError::Limit("mesh triangles"))
    ));
}

#[test]
fn transformed_mesh_floors_keep_actual_plane_heights_and_normals() {
    let mut world = native_mesh_world();
    let old = snapshot(&world).key();
    let h = world.colliders.iter().next().unwrap().0;
    let angle = 0.2_f32;
    let pose = Pose::from_parts(
        Vector::new(5., 1., -3.),
        UnitQuaternion::from_axis_angle(&rapier3d::na::Vector3::x_axis(), angle).into(),
    );
    world.colliders[h].set_position(pose);
    let source = snapshot(&world);
    assert_ne!(source.key(), old);
    let found = source
        .surfaces_at(5., -3., -1., 10., 8, &mut NavWorkBudget::new(1000).unwrap())
        .unwrap();
    assert_eq!(found.len(), 3);
    for (surface, y) in found.iter().zip([6., 3., 0.]) {
        assert!((surface.point[1] - (1. + y / angle.cos())).abs() < 0.00001);
        assert!((surface.normal[1] - angle.cos()).abs() < 0.00001);
        assert!((surface.normal[2] - angle.sin()).abs() < 0.00001);
    }
}

#[test]
fn native_navigation_walk_connections_step_up_and_reject_tall_walls_and_unsupported_floors() {
    let mut scene = Scene::new();
    floor(&mut scene, -0.1);
    let step = scene.spawn(Transform::default().with_translation([1., 0.1, 0.]));
    scene
        .try_set_collider(step, Some(BoxCollider::new([0.5, 0.1, 1.]).unwrap()))
        .unwrap();
    let wall = scene.spawn(Transform::default().with_translation([-1., 1., 0.]));
    scene
        .try_set_collider(wall, Some(BoxCollider::new([0.1, 1., 1.]).unwrap()))
        .unwrap();
    let world = PhysicsWorld::from_scene(&scene, [20.; 3]);
    let queries = snapshot(&world).prepare();
    let config = CharacterConfig::default();
    let mut budget = NavWorkBudget::new(10000).unwrap();
    assert!(
        queries
            .walk_connection([0., 0., 0.], [0.1, 0., 0.], config, 0.02, &mut budget)
            .unwrap()
    );
    assert!(
        queries
            .walk_connection([0., 0., 0.], [1., 0.2, 0.], config, 0.02, &mut budget)
            .unwrap()
    );
    assert!(
        !queries
            .walk_connection([0., 0., 0.], [-2., 0., 0.], config, 0.02, &mut budget)
            .unwrap()
    );
    assert!(
        !queries
            .walk_connection([0., 0., 0.], [0.1, 3., 0.], config, 0.02, &mut budget)
            .unwrap()
    );
    assert!(
        !queries
            .capsule_clear([-1., 0., 0.], config, 0.02, &mut budget)
            .unwrap()
    );
    assert_eq!(
        budget.stats().used,
        budget.stats().collider_visits
            + budget.stats().shape_queries
            + budget.stats().triangle_samples
            + budget.stats().surface_comparisons
            + budget.stats().client_operations
    );
}

#[test]
fn batched_walks_match_independent_controller_results_cost_and_limits() {
    let mut scene = Scene::new();
    floor(&mut scene, -0.1);
    let step = scene.spawn(Transform::default().with_translation([1.5, 0.1, 0.]));
    scene
        .try_set_collider(step, Some(BoxCollider::new([0.5, 0.1, 0.5]).unwrap()))
        .unwrap();
    let wall = scene.spawn(Transform::default().with_translation([-1., 1., 0.]));
    scene
        .try_set_collider(wall, Some(BoxCollider::new([0.1, 1., 0.5]).unwrap()))
        .unwrap();
    let world = snapshot(&PhysicsWorld::from_scene(&scene, [20.; 3])).prepare();
    let config = CharacterConfig::default();
    let targets = [
        [0., 0., 0.5],
        [1.5, 0.2, 0.],
        [-2., 0., 0.],
        [0., 0., 4.5],
        [1., 3., 1.],
    ];
    let links: Vec<_> = targets
        .iter()
        .copied()
        .cycle()
        .take(303)
        .map(|end| ([0.; 3], end))
        .collect();
    let mut fresh = NavWorkBudget::new(5_000_000).unwrap();
    let expected: Vec<_> = links
        .iter()
        .map(|&(start, end)| {
            world
                .walk_connection(start, end, config, 0.02, &mut fresh)
                .unwrap()
        })
        .collect();
    assert!(expected.iter().any(|&ok| ok) && expected.iter().any(|&ok| !ok));
    // The first budget permits parallel lanes. The second fits the work
    // exactly and must still succeed if some links are expensive.
    for limit in [5_000_000, fresh.stats().used] {
        let mut batch = NavWorkBudget::new(limit).unwrap();
        assert_eq!(
            world
                .walk_connections(&links, config, 0.02, &mut batch)
                .unwrap(),
            expected
        );
        assert_eq!(batch.stats(), fresh.stats());
    }
    let mut short = NavWorkBudget::new(fresh.stats().used - 1).unwrap();
    assert!(matches!(
        world.walk_connections(&links, config, 0.02, &mut short),
        Err(NavGeometryError::Limit(_))
    ));
    assert_eq!(short.stats().used, fresh.stats().used - 1);
    let stop = NavCancelToken::default();
    let mut cancelled = NavWorkBudget::new(5_000_000)
        .unwrap()
        .with_cancellation(stop.clone());
    stop.cancel();
    assert_eq!(
        world.walk_connections(&links, config, 0.02, &mut cancelled),
        Err(NavGeometryError::Cancelled)
    );
    assert_eq!(cancelled.stats().used, 0);
    let mut budget = NavWorkBudget::new(5_000_000).unwrap();
    let oversized = vec![links[0]; NavQueryWorld::MAX_WALK_BATCH + 1];
    assert!(matches!(
        world.walk_connections(&oversized, config, 0.02, &mut budget),
        Err(NavGeometryError::Limit(_))
    ));
    assert_eq!(budget.stats().used, 0);
}

#[test]
fn geometry_delta_reports_old_new_and_removed_bounds_under_a_work_budget() {
    let mut scene = Scene::new();
    let e = floor(&mut scene, 0.);
    let mut world = PhysicsWorld::from_scene(&scene, [20.; 3]);
    scene.take_physics_changes();
    let old = snapshot(&world).key();
    assert!(
        snapshot(&world)
            .changed_bounds(&old, &mut NavWorkBudget::new(1000).unwrap())
            .unwrap()
            .is_empty()
    );
    scene
        .try_set_local_transform(e, Transform::default().with_translation([1., 2., 0.]))
        .unwrap();
    let changes = scene.take_physics_changes();
    world.sync(&scene, changes);
    let changed = snapshot(&world);
    let bounds = changed
        .changed_bounds(&old, &mut NavWorkBudget::new(1000).unwrap())
        .unwrap();
    assert_eq!(bounds.len(), 2);
    assert_eq!(bounds[0], [[-4., -0.1, -4.], [4., 0.1, 4.]]);
    assert_eq!(bounds[1], [[-3., 1.9, -4.], [5., 2.1, 4.]]);
    let key = changed.key();
    scene.despawn(e);
    let changes = scene.take_physics_changes();
    world.sync(&scene, changes);
    assert_eq!(
        snapshot(&world)
            .changed_bounds(&key, &mut NavWorkBudget::new(1000).unwrap())
            .unwrap(),
        vec![bounds[1]]
    );
    let mut tiny = NavWorkBudget::new(1).unwrap();
    assert!(changed.changed_bounds(&old, &mut tiny).is_ok());
    assert_eq!(tiny.stats().used, 1);
}

#[test]
fn owner_cancellation_is_checked_before_charged_navigation_work() {
    let source = snapshot(&native_mesh_world());
    let token = NavCancelToken::default();
    let mut budget = NavWorkBudget::new(1000)
        .unwrap()
        .with_cancellation(token.clone());
    token.cancel();
    assert!(matches!(
        source.surfaces_at(0., 0., -1., 8., 8, &mut budget),
        Err(NavGeometryError::Cancelled)
    ));
    assert_eq!(budget.stats().used, 0);
}

#[test]
fn reconstructed_native_primitives_match_only_exact_local_geometry() {
    let mut scene = Scene::new();
    floor(&mut scene, 1.);
    let world = PhysicsWorld::from_scene(&scene, [20.; 3]);
    let source = snapshot(&world);
    let original = &source.0.colliders[0];
    let same = |a: SharedShape, b: SharedShape| {
        let mut first = original.clone();
        let mut second = original.clone();
        first.shape = a;
        second.shape = b;
        first.same_geometry(&second)
    };
    assert!(same(
        SharedShape::cuboid(1., 2., 3.),
        SharedShape::cuboid(1., 2., 3.)
    ));
    assert!(!same(
        SharedShape::cuboid(1., 2., 3.),
        SharedShape::cuboid(1., 3., 2.)
    ));
    assert!(same(SharedShape::ball(1.), SharedShape::ball(1.)));
    assert!(!same(
        SharedShape::ball(1.),
        SharedShape::cuboid(1., 1., 1.)
    ));
    assert!(same(
        SharedShape::capsule_y(1., 0.3),
        SharedShape::capsule_y(1., 0.3)
    ));
    assert!(!same(
        SharedShape::capsule_y(1., 0.3),
        SharedShape::capsule_x(1., 0.3)
    ));
    assert!(!same(
        SharedShape::capsule_y(1., 0.3),
        SharedShape::capsule_y(1., 0.4)
    ));
}
