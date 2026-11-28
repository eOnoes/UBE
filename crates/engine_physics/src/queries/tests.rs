use super::*;
use engine_scene::{CollisionProfile, Scene};

fn box_at(scene: &mut Scene, x: f32, profile: CollisionProfile) -> EntityRef {
    let entity = scene.spawn(Transform::default().with_translation([x, 0., 0.]));
    scene.set_collider(entity, Some(BoxCollider::new([0.5; 3]).unwrap()));
    scene.set_collision_profile(entity, profile).unwrap();
    scene.entity_ref(entity).unwrap()
}
fn world(scene: &Scene) -> PhysicsWorld {
    PhysicsWorld::from_scene(scene, [0., 10., 10.])
}
fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 0.002, "{a} != {b}");
}

#[test]
fn ray_queries_return_ordered_stable_entities_and_world_geometry() {
    let mut scene = Scene::new();
    let far = box_at(&mut scene, 5., Default::default());
    let near_target = box_at(&mut scene, 2., Default::default());
    let tied = box_at(&mut scene, 2., Default::default());
    let world = world(&scene);
    let queries = world.queries();
    let hits = queries
        .raycast_all([0.; 3], [f32::MAX, 0., 0.], 10., Default::default())
        .unwrap();
    assert_eq!(
        hits.iter().map(|h| &h.entity).collect::<Vec<_>>(),
        vec![&near_target, &tied, &far]
    );
    near(hits[0].distance, 1.5);
    near(hits[0].point[0], 1.5);
    near(hits[0].normal[0], -1.);
    assert!(!hits[0].initial_overlap);
    assert_eq!(
        queries
            .raycast(
                [0.; 3],
                [f32::MIN_POSITIVE, 0., 0.],
                10.,
                Default::default()
            )
            .unwrap(),
        Some(hits[0].clone())
    );
    assert!(
        queries
            .raycast([0.; 3], [0., 0., 1.], 10., Default::default())
            .unwrap()
            .is_none()
    );
    let inside = queries
        .raycast([2., 0., 0.], [1., 0., 0.], 1., Default::default())
        .unwrap()
        .unwrap();
    assert_eq!(inside.distance, 0.);
    assert!(inside.initial_overlap);
    assert!(inside.normal.iter().all(|v| *v == 0.));
}

#[test]
fn masks_sensors_exclusions_and_optional_bilateral_groups_are_distinct() {
    let mut scene = Scene::new();
    let solid = box_at(
        &mut scene,
        2.,
        CollisionProfile {
            layers: CollisionLayers {
                member: LayerMask::PROP,
                collides_with: LayerMask::NPC,
            },
            sensor: false,
        },
    );
    let sensor = box_at(
        &mut scene,
        5.,
        CollisionProfile {
            layers: CollisionLayers {
                member: LayerMask::TRIGGER,
                collides_with: LayerMask::NONE,
            },
            sensor: true,
        },
    );
    let world = world(&scene);
    let queries = world.queries();
    let cast = |filter| {
        queries
            .raycast_all([0.; 3], [1., 0., 0.], 10., filter)
            .unwrap()
            .into_iter()
            .map(|h| h.entity)
            .collect::<Vec<_>>()
    };
    assert_eq!(cast(Default::default()), vec![solid.clone()]);
    assert_eq!(
        cast(PhysicsQueryFilter {
            sensors: SensorSelection::Include,
            ..Default::default()
        }),
        vec![solid.clone(), sensor.clone()]
    );
    assert_eq!(
        cast(PhysicsQueryFilter {
            sensors: SensorSelection::Only,
            ..Default::default()
        }),
        vec![sensor]
    );
    assert!(
        cast(PhysicsQueryFilter {
            mask: LayerMask::WORLD,
            ..Default::default()
        })
        .is_empty()
    );
    assert!(
        cast(PhysicsQueryFilter {
            excluded: std::slice::from_ref(&solid),
            ..Default::default()
        })
        .is_empty()
    );
    assert!(
        cast(PhysicsQueryFilter {
            interaction: Some(CollisionLayers {
                member: LayerMask::PLAYER,
                collides_with: LayerMask::ALL
            }),
            ..Default::default()
        })
        .is_empty()
    );
    assert_eq!(
        cast(PhysicsQueryFilter {
            interaction: Some(CollisionLayers {
                member: LayerMask::NPC,
                collides_with: LayerMask::PROP
            }),
            ..Default::default()
        }),
        vec![solid]
    );
}

#[test]
fn sphere_capsule_overlap_and_sweeps_use_exact_geometry_and_target_normals() {
    let mut scene = Scene::new();
    let target = box_at(&mut scene, 2., Default::default());
    let world = world(&scene);
    let queries = world.queries();
    for shape in [
        QueryShape::Sphere { radius: 0.25 },
        QueryShape::Capsule {
            radius: 0.25,
            half_height: 0.5,
        },
    ] {
        let hit = queries
            .shape_cast(
                shape,
                QueryPose::at([0.; 3]),
                [5., 0., 0.],
                Default::default(),
            )
            .unwrap()
            .unwrap();
        assert_eq!(hit.entity, target);
        near(hit.distance, 1.25);
        near(hit.point[0], 1.5);
        near(hit.normal[0], -1.);
        assert!(!hit.initial_overlap);
        assert_eq!(
            queries
                .overlap(shape, QueryPose::at([1.4, 0., 0.]), Default::default())
                .unwrap(),
            vec![target.clone()]
        );
        assert!(
            queries
                .overlap(shape, QueryPose::at([1., 0., 0.]), Default::default())
                .unwrap()
                .is_empty()
        );
        let inside = queries
            .shape_cast(
                shape,
                QueryPose::at([2., 0., 0.]),
                [3., 0., 0.],
                Default::default(),
            )
            .unwrap()
            .unwrap();
        assert!(inside.initial_overlap);
        assert_eq!(inside.distance, 0.);
        let stationary = queries
            .shape_cast(shape, QueryPose::at([0.; 3]), [0.; 3], Default::default())
            .unwrap();
        assert!(stationary.is_none());
    }
    // A rotated capsule reaches horizontally; the unrotated one does not.
    let shape = QueryShape::Capsule {
        radius: 0.25,
        half_height: 2.,
    };
    assert!(
        queries
            .overlap(shape, QueryPose::at([0.; 3]), Default::default())
            .unwrap()
            .is_empty()
    );
    let q = std::f32::consts::FRAC_1_SQRT_2;
    assert_eq!(
        queries
            .overlap(
                shape,
                QueryPose {
                    position: [0.; 3],
                    rotation: [0., 0., q, q]
                },
                Default::default()
            )
            .unwrap(),
        vec![target]
    );
}

#[test]
fn sweep_ties_use_persistent_identity_and_filters_apply_to_every_query() {
    let mut scene = Scene::new();
    let a = box_at(&mut scene, 2., Default::default());
    let b = box_at(&mut scene, 2., Default::default());
    let world = world(&scene);
    let queries = world.queries();
    let shape = QueryShape::Sphere { radius: 0.25 };
    assert_eq!(
        queries
            .shape_cast(
                shape,
                QueryPose::at([0.; 3]),
                [5., 0., 0.],
                Default::default()
            )
            .unwrap()
            .unwrap()
            .entity,
        a
    );
    let filter = PhysicsQueryFilter {
        excluded: std::slice::from_ref(&a),
        ..Default::default()
    };
    assert_eq!(
        queries
            .shape_cast(shape, QueryPose::at([0.; 3]), [5., 0., 0.], filter)
            .unwrap()
            .unwrap()
            .entity,
        b
    );
    assert_eq!(
        queries
            .overlap(shape, QueryPose::at([2., 0., 0.]), filter)
            .unwrap(),
        vec![b]
    );
}

#[test]
fn profile_changes_reach_queries_on_sync_and_survive_scene_reload() {
    let mut scene = Scene::new();
    let target = box_at(&mut scene, 2., Default::default());
    let entity = target.resolved(&scene).unwrap();
    let mut world = world(&scene);
    scene.take_physics_changes();
    scene
        .set_collision_profile(
            entity,
            CollisionProfile {
                layers: CollisionLayers {
                    member: LayerMask::game(15).unwrap(),
                    collides_with: LayerMask::ALL,
                },
                sensor: true,
            },
        )
        .unwrap();
    let cast = |world: &PhysicsWorld| {
        world
            .queries()
            .raycast([0.; 3], [1., 0., 0.], 5., Default::default())
            .unwrap()
    };
    assert!(cast(&world).is_some());
    let changes = scene.take_physics_changes();
    assert_eq!(world.sync(&scene, changes).updated, 1);
    assert!(cast(&world).is_none());
    let restored = Scene::from_document(&scene.to_document().unwrap()).unwrap();
    world.replace_scene_collision(&restored);
    let hit = world
        .queries()
        .raycast(
            [0.; 3],
            [1., 0., 0.],
            5.,
            PhysicsQueryFilter {
                mask: LayerMask::game(15).unwrap(),
                sensors: SensorSelection::Only,
                ..Default::default()
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(hit.entity, target);
    assert!(hit.entity.resolved(&restored).is_some());
    scene.despawn(entity);
    let changes = scene.take_physics_changes();
    world.sync(&scene, changes);
    assert!(
        world
            .queries()
            .raycast(
                [0.; 3],
                [1., 0., 0.],
                5.,
                PhysicsQueryFilter {
                    sensors: SensorSelection::Include,
                    ..Default::default()
                }
            )
            .unwrap()
            .is_none()
    );
}

#[test]
fn malformed_queries_fail_before_touching_backend_and_lists_are_bounded() {
    let world = world(&Scene::new());
    let q = world.queries();
    for (origin, direction, distance) in [
        ([f32::NAN, 0., 0.], [1., 0., 0.], 1.),
        ([0.; 3], [0.; 3], 1.),
        ([0.; 3], [f32::INFINITY, 0., 0.], 1.),
        ([0.; 3], [1., 0., 0.], -1.),
        ([0.; 3], [1., 0., 0.], f32::INFINITY),
        ([MAX_COORDINATE, 0., 0.], [1., 0., 0.], 1.),
    ] {
        assert!(
            q.raycast(origin, direction, distance, Default::default())
                .is_err()
        );
    }
    for shape in [
        QueryShape::Sphere { radius: 0. },
        QueryShape::Sphere { radius: f32::NAN },
        QueryShape::Capsule {
            radius: 1.,
            half_height: -1.,
        },
    ] {
        assert!(
            q.overlap(shape, QueryPose::at([0.; 3]), Default::default())
                .is_err()
        );
        assert!(
            q.shape_cast(shape, QueryPose::at([0.; 3]), [1.; 3], Default::default())
                .is_err()
        );
    }
    let shape = QueryShape::Sphere { radius: 1. };
    assert!(
        q.overlap(
            shape,
            QueryPose {
                position: [0.; 3],
                rotation: [0.; 4]
            },
            Default::default()
        )
        .is_err()
    );
    assert!(
        q.overlap(
            shape,
            QueryPose::at([MAX_COORDINATE; 3]),
            Default::default()
        )
        .is_err()
    );
    let exclusions = vec![EntityRef::new(PersistentId::new(1).unwrap()); MAX_QUERY_EXCLUSIONS + 1];
    let filter = PhysicsQueryFilter {
        excluded: &exclusions,
        ..Default::default()
    };
    assert!(q.raycast([0.; 3], [1., 0., 0.], 1., filter).is_err());
    assert!(q.overlap(shape, QueryPose::at([0.; 3]), filter).is_err());
    assert!(
        q.shape_cast(shape, QueryPose::at([0.; 3]), [1.; 3], filter)
            .is_err()
    );
}

#[test]
fn excessive_hits_fail_instead_of_returning_a_partial_answer() {
    let mut scene = Scene::new();
    for _ in 0..=MAX_QUERY_HITS {
        box_at(&mut scene, 2., Default::default());
    }
    let world = world(&scene);
    let q = world.queries();
    assert_eq!(
        q.raycast_all([0.; 3], [1., 0., 0.], 5., Default::default()),
        Err(PhysicsQueryError::Limit("ray hits"))
    );
    assert_eq!(
        q.overlap(
            QueryShape::Sphere { radius: 1. },
            QueryPose::at([2., 0., 0.]),
            Default::default()
        ),
        Err(PhysicsQueryError::Limit("overlap hits"))
    );
}

#[test]
fn character_does_not_block_on_sensors_or_noninteracting_layers() {
    for (sensor, collides_with, should_block) in [
        (false, LayerMask::ALL, true),
        (true, LayerMask::ALL, false),
        (false, LayerMask::NPC, false),
    ] {
        let mut scene = Scene::new();
        let floor = scene.spawn(Transform::default().with_translation([0., -0.5, 0.]));
        scene.set_collider(floor, Some(BoxCollider::new([20., 0.5, 20.]).unwrap()));
        let wall = scene.spawn(Transform::default().with_translation([2., 1., 0.]));
        scene.set_collider(wall, Some(BoxCollider::new([0.2, 2., 2.]).unwrap()));
        scene
            .set_collision_profile(
                wall,
                CollisionProfile {
                    layers: CollisionLayers {
                        member: LayerMask::WORLD,
                        collides_with,
                    },
                    sensor,
                },
            )
            .unwrap();
        let mut world = PhysicsWorld::from_scene(&scene, [0., 1.5, 0.]);
        for _ in 0..120 {
            world.move_character([3., 0., 0.], Duration::from_secs_f32(1. / 60.));
        }
        if should_block {
            assert!(world.position.x < 1.8);
        } else {
            assert!(world.position.x > 4.);
        }
    }
}
