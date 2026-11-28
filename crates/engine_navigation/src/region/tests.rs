use super::*;
use engine_physics::PhysicsWorld;
use engine_scene::{BoxCollider, Entity, Scene, Transform};
fn box_at(scene: &mut Scene, pos: [f32; 3], half: [f32; 3]) -> Entity {
    let e = scene.spawn(Transform::default().with_translation(pos));
    scene
        .try_set_collider(e, Some(BoxCollider::new(half).unwrap()))
        .unwrap();
    e
}
fn setup() -> (Scene, PhysicsWorld, LayeredNavMesh) {
    let mut scene = Scene::new();
    box_at(&mut scene, [0., -0.1, 0.], [4., 0.1, 4.]);
    let world = PhysicsWorld::from_scene(&scene, [20.; 3]);
    scene.take_physics_changes();
    let nav = NavProvider::build(
        world
            .navigation_geometry(Default::default(), Default::default())
            .unwrap(),
        NavSettings {
            bounds: [[-3., -1., -3.], [3., 4., 3.]],
            ..Default::default()
        },
        &mut NavWorkBudget::new(10000000).unwrap(),
    )
    .unwrap();
    (scene, world, nav)
}
fn snapshot(world: &PhysicsWorld) -> NavGeometrySnapshot {
    world
        .navigation_geometry(Default::default(), Default::default())
        .unwrap()
}
fn path(nav: &LayeredNavMesh) -> NavPath {
    nav.find_path(
        [-2., 0., 0.],
        [2., 0., 0.],
        &mut NavSearchBudget::new(100000).unwrap(),
        &mut NavWorkBudget::new(1000000).unwrap(),
    )
    .unwrap()
}
#[test]
fn regional_add_remove_and_noop_preserve_outside_samples_and_replan_a_real_wall() {
    let (mut scene, mut world, mut nav) = setup();
    let original = path(&nav);
    let outside = nav
        .nodes()
        .filter(|n| n.surface.point[0] < -1.5)
        .map(|n| n.surface.clone())
        .collect::<Vec<_>>();
    let wall = box_at(&mut scene, [0., 1., 0.], [0.12, 1., 1.5]);
    let changes = scene.take_physics_changes();
    world.sync(&scene, changes);
    let region = NavRegion {
        bounds: [[-0.12, 0., -1.5], [0.12, 2., 1.5]],
    };
    let stats = NavProvider::update_region(
        &mut nav,
        snapshot(&world),
        region,
        &mut NavWorkBudget::new(10000000).unwrap(),
    )
    .unwrap();
    assert!(stats.sampled_columns > 0 && stats.sampled_columns < stats.build.columns);
    assert_eq!(
        stats.sampled_columns + stats.reused_columns,
        stats.build.columns
    );
    assert_eq!(
        outside,
        nav.nodes()
            .filter(|n| n.surface.point[0] < -1.5)
            .map(|n| n.surface.clone())
            .collect::<Vec<_>>()
    );
    assert!(!nav.path_is_current(&original));
    let detour = path(&nav);
    assert!(detour.points().iter().any(|p| p[2].abs() > 1.6));
    let stats = nav
        .update_region(
            snapshot(&world),
            region,
            &mut NavWorkBudget::new(10000000).unwrap(),
        )
        .unwrap();
    assert_eq!(stats.sampled_columns, 0);
    assert!(nav.path_is_current(&detour));
    scene.despawn(wall);
    let changes = scene.take_physics_changes();
    world.sync(&scene, changes);
    nav.update_region(
        snapshot(&world),
        region,
        &mut NavWorkBudget::new(10000000).unwrap(),
    )
    .unwrap();
    let clear = path(&nav);
    assert!(clear.points().iter().all(|p| p[2].abs() < 0.6));
}
#[test]
fn incomplete_moved_shape_coverage_and_failed_work_leave_graph_and_paths_exact() {
    let (mut scene, mut world, mut nav) = setup();
    let wall = box_at(&mut scene, [0., 1., 0.], [0.12, 1., 0.5]);
    let changes = scene.take_physics_changes();
    world.sync(&scene, changes);
    let region = NavRegion {
        bounds: [[-0.12, 0., -0.5], [0.12, 2., 0.5]],
    };
    nav.update_region(
        snapshot(&world),
        region,
        &mut NavWorkBudget::new(10000000).unwrap(),
    )
    .unwrap();
    let key = nav.geometry_key();
    let old = path(&nav);
    let before = nav.nodes().map(|x| x.surface.clone()).collect::<Vec<_>>();
    scene
        .try_set_local_transform(wall, Transform::default().with_translation([1., 1., 0.]))
        .unwrap();
    let changes = scene.take_physics_changes();
    world.sync(&scene, changes);
    assert!(matches!(
        nav.update_region(
            snapshot(&world),
            NavRegion {
                bounds: [[0.88, 0., -0.5], [1.12, 2., 0.5]]
            },
            &mut NavWorkBudget::new(10000000).unwrap()
        ),
        Err(NavError::Invalid(_))
    ));
    let complete = NavRegion {
        bounds: [[-0.12, 0., -0.5], [1.12, 2., 0.5]],
    };
    let mut tiny = NavWorkBudget::new(1).unwrap();
    assert!(
        nav.update_region(snapshot(&world), complete, &mut tiny)
            .is_err()
    );
    assert_eq!(tiny.stats().used, 1);
    assert_eq!(nav.geometry_key(), key);
    assert!(nav.path_is_current(&old));
    assert_eq!(
        before,
        nav.nodes().map(|x| x.surface.clone()).collect::<Vec<_>>()
    );
    let stats = nav
        .update_region(
            snapshot(&world),
            complete,
            &mut NavWorkBudget::new(10000000).unwrap(),
        )
        .unwrap();
    assert_eq!(stats.changed_bounds.len(), 2);
    assert!(!nav.path_is_current(&old));
}
#[test]
fn changed_filter_and_invalid_region_require_explicit_rebuild_without_mutation() {
    let (_, world, mut nav) = setup();
    let key = nav.geometry_key();
    let changed = world
        .navigation_geometry(
            engine_physics::NavGeometryFilter {
                mask: engine_scene::LayerMask::NONE,
                ..Default::default()
            },
            Default::default(),
        )
        .unwrap();
    assert!(
        nav.update_region(
            changed,
            NavRegion {
                bounds: [[-4., -1., -4.], [4., 4., 4.]]
            },
            &mut NavWorkBudget::new(1000).unwrap()
        )
        .is_err()
    );
    assert!(
        nav.update_region(
            snapshot(&world),
            NavRegion {
                bounds: [[f32::NAN, 0., 0.], [1., 1., 1.]]
            },
            &mut NavWorkBudget::new(1000).unwrap()
        )
        .is_err()
    );
    assert_eq!(nav.geometry_key(), key);
}

#[test]
fn authored_door_volume_closes_reroutes_and_reopens_independently_of_dynamic_body_jitter() {
    use engine_scene::{NavObstacle, RigidBody};
    let (mut scene, mut world, mut nav) = setup();
    let original = path(&nav);
    let anchor = scene.spawn(Transform::default());
    let value = NavObstacle {
        center: [0., 1., 0.],
        half_extents: [0.12, 1., 1.5],
        ..Default::default()
    };
    scene.try_set_nav_obstacle(anchor, Some(value)).unwrap();
    let door = box_at(&mut scene, [0., 1., 0.], [0.12, 1., 1.5]);
    scene
        .try_set_rigid_body(door, Some(RigidBody::default()))
        .unwrap();
    let changes = scene.take_physics_changes();
    world.sync(&scene, changes);
    let closed = snapshot(&world)
        .with_scene_obstacles(&scene, &mut NavWorkBudget::new(1000).unwrap())
        .unwrap();
    let key = closed.key();
    let region = NavRegion {
        bounds: [[-0.12, 0., -1.5], [0.12, 2., 1.5]],
    };
    nav.update_region(closed, region, &mut NavWorkBudget::new(10000000).unwrap())
        .unwrap();
    assert!(!nav.path_is_current(&original));
    let detour = path(&nav);
    assert!(detour.points().iter().any(|p| p[2].abs() > 1.6));
    scene
        .try_set_local_transform(
            door,
            Transform::default()
                .with_translation([0.00001, 1., 0.])
                .with_rotation_y(0.00001),
        )
        .unwrap();
    let changes = scene.take_physics_changes();
    world.sync(&scene, changes);
    let unchanged = snapshot(&world)
        .with_scene_obstacles(&scene, &mut NavWorkBudget::new(1000).unwrap())
        .unwrap();
    assert_eq!(unchanged.key(), key);
    assert_eq!(
        nav.update_region(
            unchanged,
            region,
            &mut NavWorkBudget::new(10000000).unwrap()
        )
        .unwrap()
        .sampled_columns,
        0
    );
    assert!(nav.path_is_current(&detour));
    scene
        .try_set_nav_obstacle(
            anchor,
            Some(NavObstacle {
                enabled: false,
                ..value
            }),
        )
        .unwrap();
    // Round-trip authored intent through real scene persistence before reopening.
    let restored = Scene::from_document(&scene.to_document().unwrap()).unwrap();
    let reopened = snapshot(&world)
        .with_scene_obstacles(&restored, &mut NavWorkBudget::new(1000).unwrap())
        .unwrap();
    nav.update_region(reopened, region, &mut NavWorkBudget::new(10000000).unwrap())
        .unwrap();
    assert!(!nav.path_is_current(&detour));
    assert!(path(&nav).points().iter().all(|p| p[2].abs() < 0.6));
}
