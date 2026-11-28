use super::*;
use engine_scene::{NavObstacle, Transform};
fn capture(world: &PhysicsWorld, scene: &Scene) -> NavGeometrySnapshot {
    world
        .navigation_geometry(Default::default(), Default::default())
        .unwrap()
        .with_scene_obstacles(scene, &mut NavWorkBudget::new(10000).unwrap())
        .unwrap()
}
#[test]
fn authored_obstacles_are_value_stable_non_walkable_and_never_mutate_physics() {
    let mut scene = Scene::new();
    let floor = scene.spawn(Transform::default().with_translation([0., -0.1, 0.]));
    scene
        .try_set_collider(floor, Some(BoxCollider::new([4., 0.1, 4.]).unwrap()))
        .unwrap();
    // The same entity can own native geometry and a separate logical volume.
    scene
        .try_set_nav_obstacle(
            floor,
            Some(NavObstacle {
                center: [0., 1.1, 0.],
                ..Default::default()
            }),
        )
        .unwrap();
    let world = PhysicsWorld::from_scene(&scene, [20.; 3]);
    let physical_count = world.colliders.len();
    let base = world
        .navigation_geometry(Default::default(), Default::default())
        .unwrap();
    let blocked = capture(&world, &scene);
    assert_eq!(blocked.collider_count(), 2);
    assert_eq!(blocked.key(), capture(&world, &scene).key());
    let repeated = blocked
        .with_scene_obstacles(&scene, &mut NavWorkBudget::new(1000).unwrap())
        .unwrap();
    assert_eq!(repeated.key(), blocked.key());
    assert_eq!(repeated.collider_count(), 2);
    assert!(
        repeated
            .changed_bounds(&blocked.key(), &mut NavWorkBudget::new(10).unwrap())
            .unwrap()
            .is_empty()
    );
    let surfaces = blocked
        .surfaces_at(0., 0., -1., 5., 16, &mut NavWorkBudget::new(100).unwrap())
        .unwrap();
    assert_eq!(surfaces.len(), 1);
    assert!(surfaces[0].point[1].abs() < 0.00001);
    assert!(
        !blocked
            .clone()
            .prepare()
            .capsule_clear(
                [0.; 3],
                Default::default(),
                0.02,
                &mut NavWorkBudget::new(10).unwrap()
            )
            .unwrap()
    );
    assert!(
        base.clone()
            .prepare()
            .capsule_clear(
                [0.; 3],
                Default::default(),
                0.02,
                &mut NavWorkBudget::new(10).unwrap()
            )
            .unwrap()
    );
    scene
        .try_set_nav_obstacle(
            floor,
            Some(NavObstacle {
                enabled: false,
                center: [0., 1.1, 0.],
                ..Default::default()
            }),
        )
        .unwrap();
    let cleared = blocked
        .with_scene_obstacles(&scene, &mut NavWorkBudget::new(1000).unwrap())
        .unwrap();
    assert_eq!(cleared.key(), base.key());
    assert_eq!(
        cleared
            .changed_bounds(&blocked.key(), &mut NavWorkBudget::new(10).unwrap())
            .unwrap()
            .len(),
        1
    );
    assert_ne!(blocked.key(), cleared.key());
    assert_eq!(world.colliders.len(), physical_count);
}
#[test]
fn obstacle_layers_limits_work_and_far_coordinate_bounds_fail_explicitly() {
    let mut scene = Scene::new();
    let e = scene.spawn(Transform::default());
    scene
        .try_set_nav_obstacle(
            e,
            Some(NavObstacle {
                layers: CollisionLayers {
                    member: LayerMask::PROP,
                    collides_with: LayerMask::PLAYER,
                },
                ..Default::default()
            }),
        )
        .unwrap();
    let world = PhysicsWorld::from_scene(&scene, [20.; 3]);
    assert_eq!(capture(&world, &scene).collider_count(), 0);
    scene
        .try_set_nav_obstacle(e, Some(Default::default()))
        .unwrap();
    let base = world
        .navigation_geometry(
            Default::default(),
            NavGeometryLimits {
                max_colliders: 1,
                ..Default::default()
            },
        )
        .unwrap();
    let extra = scene.spawn(Transform::default());
    scene
        .try_set_nav_obstacle(extra, Some(Default::default()))
        .unwrap();
    assert!(matches!(
        base.with_scene_obstacles(&scene, &mut NavWorkBudget::new(100).unwrap()),
        Err(NavGeometryError::Limit(_))
    ));
    assert_eq!(base.collider_count(), 0);
    assert!(
        base.with_scene_obstacles(&scene, &mut NavWorkBudget::new(1).unwrap())
            .is_err()
    );
    scene.despawn(extra);
    scene
        .try_set_local_transform(e, Transform::default().with_translation([999_999., 0., 0.]))
        .unwrap();
    let value = NavObstacle {
        half_extents: [0.1, 1., 0.1],
        ..Default::default()
    };
    scene.try_set_nav_obstacle(e, Some(value)).unwrap();
    let source = capture(&world, &scene);
    let bounds = value.world_bounds(scene.world_matrix(e).unwrap()).unwrap();
    let actual = &source.0.colliders[0].bounds;
    assert!(actual.mins.x <= bounds[0][0] && actual.maxs.x >= bounds[1][0]);
    // A later transform can invalidate derived intent; capture must reject it.
    scene
        .try_set_local_transform(
            e,
            Transform::default().with_translation([1_000_000., 0., 0.]),
        )
        .unwrap();
    assert!(
        base.with_scene_obstacles(&scene, &mut NavWorkBudget::new(100).unwrap())
            .is_err()
    );
}
