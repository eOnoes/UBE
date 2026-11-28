use super::*;
use engine_physics::PhysicsWorld;
use engine_scene::{BoxCollider, CollisionProfile, Scene, Transform};
fn box_at(
    scene: &mut Scene,
    point: [f32; 3],
    half: [f32; 3],
    profile: CollisionProfile,
) -> EntityRef {
    let e = scene.spawn(Transform::default().with_translation(point));
    scene
        .try_set_collider(e, Some(BoxCollider::new(half).unwrap()))
        .unwrap();
    scene.set_collision_profile(e, profile).unwrap();
    scene.entity_ref(e).unwrap()
}
fn physics(scene: &Scene) -> PhysicsWorld {
    PhysicsWorld::from_scene(scene, [50.; 3])
}
fn probe(desired: [f32; 3]) -> CameraProbe {
    CameraProbe {
        head: [0.; 3],
        desired,
        near_plane: 0.1,
        vertical_fov_degrees: 60.,
        aspect_ratio: 16. / 9.,
    }
}
#[test]
fn camera_collision_config_migrates_older_camera_payload_and_rejects_invalid_policy() {
    let original = engine_core::CameraConfig::default();
    let mut old = serde_json::to_value(original).unwrap();
    old.as_object_mut().unwrap().remove("collision");
    let migrated: engine_core::CameraConfig = serde_json::from_value(old).unwrap();
    assert_eq!(migrated, original);
    assert_eq!(
        original.collision.mask,
        (LayerMask::WORLD | LayerMask::PROP).bits()
    );
    for radius in [f32::NAN, 0., -1., 11.] {
        assert!(
            CameraCollisionConfig {
                radius,
                ..Default::default()
            }
            .validate()
            .is_err()
        );
    }
    for margin in [f32::NAN, -1., 11.] {
        assert!(
            CameraCollisionConfig {
                margin,
                ..Default::default()
            }
            .validate()
            .is_err()
        );
    }
    for recovery_seconds in [f32::NAN, 0., 11.] {
        assert!(
            CameraCollisionConfig {
                recovery_seconds,
                ..Default::default()
            }
            .validate()
            .is_err()
        );
    }
    assert!(
        CameraCollisionConfig {
            fade_end: 1.,
            fade_start: 1.,
            ..Default::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        CameraCollisionConfig {
            mask: 1 << 30,
            ..Default::default()
        }
        .validate()
        .is_err()
    );
    let mut value = serde_json::to_value(original).unwrap();
    value["collision"]["surprise"] = true.into();
    assert!(serde_json::from_value::<engine_core::CameraConfig>(value).is_err());
}
#[test]
fn camera_sweep_uses_actual_walls_exclusions_sensor_and_layer_policy() {
    let mut scene = Scene::new();
    let owner = box_at(&mut scene, [0.; 3], [0.2; 3], Default::default());
    box_at(
        &mut scene,
        [0., 0., 1.],
        [0.1; 3],
        CollisionProfile {
            sensor: true,
            ..Default::default()
        },
    );
    box_at(
        &mut scene,
        [0., 0., 2.],
        [0.1; 3],
        CollisionProfile {
            layers: engine_scene::CollisionLayers {
                member: LayerMask::NPC,
                ..Default::default()
            },
            sensor: false,
        },
    );
    let wall = box_at(&mut scene, [0., 0., 3.], [3., 3., 0.1], Default::default());
    let world = physics(&scene);
    let settings = CameraCollisionConfig::default();
    let p = probe([0., 0., 4.5]);
    let unsafe_origin = resolve(&world.queries(), p, settings, &[]).unwrap();
    assert!(unsafe_origin.initial_overlap && !unsafe_origin.resolved);
    assert_eq!(unsafe_origin.distance, 0.);
    assert_eq!(unsafe_origin.player_fade, 1.);
    let safe = resolve(&world.queries(), p, settings, std::slice::from_ref(&owner)).unwrap();
    assert!(safe.resolved && safe.obstructed && !safe.initial_overlap);
    assert_eq!(safe.hit, Some(wall));
    assert!((safe.distance - (2.9 - safe.probe_radius - settings.margin)).abs() < 0.002);
    assert!(
        world
            .queries()
            .overlap(
                QueryShape::Sphere {
                    radius: safe.probe_radius
                },
                QueryPose::at(safe.position),
                PhysicsQueryFilter {
                    excluded: std::slice::from_ref(&owner),
                    mask: LayerMask::WORLD | LayerMask::PROP,
                    ..Default::default()
                }
            )
            .unwrap()
            .is_empty()
    );
    let npc = resolve(
        &world.queries(),
        p,
        CameraCollisionConfig {
            mask: LayerMask::NPC.bits(),
            ..settings
        },
        std::slice::from_ref(&owner),
    )
    .unwrap();
    assert!(npc.distance < safe.distance);
    let disabled = resolve(
        &world.queries(),
        p,
        CameraCollisionConfig {
            enabled: false,
            ..settings
        },
        &[owner],
    )
    .unwrap();
    assert!(!disabled.obstructed);
    assert_eq!(disabled.position, p.desired);
}
#[test]
fn camera_near_plane_corners_remain_clear_for_wide_views_and_real_corridor_grid() {
    let mut scene = Scene::new();
    box_at(
        &mut scene,
        [0., 0., 3.],
        [10., 10., 0.1],
        Default::default(),
    );
    let world = physics(&scene);
    let settings = CameraCollisionConfig {
        radius: 0.001,
        margin: 0.02,
        ..Default::default()
    };
    let narrow = resolve(
        &world.queries(),
        CameraProbe {
            vertical_fov_degrees: 90.,
            aspect_ratio: 0.5,
            ..probe([0., 0., 4.5])
        },
        settings,
        &[],
    )
    .unwrap();
    let wide = resolve(
        &world.queries(),
        CameraProbe {
            vertical_fov_degrees: 90.,
            aspect_ratio: 3.,
            ..probe([0., 0., 4.5])
        },
        settings,
        &[],
    )
    .unwrap();
    assert!(wide.probe_radius > narrow.probe_radius && wide.distance < narrow.distance);
    for x in [-0.3, 0.3] {
        for y in [-0.1, 0.1] {
            assert!(
                world
                    .queries()
                    .overlap(
                        QueryShape::Sphere { radius: 0.001 },
                        QueryPose::at([
                            wide.position[0] + x,
                            wide.position[1] + y,
                            wide.position[2] - 0.1
                        ]),
                        Default::default()
                    )
                    .unwrap()
                    .is_empty()
            );
        }
    }
    let mut scene = Scene::new();
    for x in [-1.2, 1.2] {
        box_at(&mut scene, [x, 1.5, 0.], [0.2, 1.5, 8.], Default::default());
    }
    box_at(
        &mut scene,
        [0., 2.6, 0.],
        [1.4, 0.1, 8.],
        Default::default(),
    );
    box_at(
        &mut scene,
        [0., 1.5, 3.],
        [1., 1.5, 0.1],
        Default::default(),
    );
    let world = physics(&scene);
    let mut checked = 0;
    for x in [-0.5, 0., 0.5] {
        for z in [-0.5, 0., 0.5] {
            for offset in [
                [3., 0., 4.5],
                [-3., 0., 4.5],
                [0., 2., 4.5],
                [0., -1., 4.5],
                [0., 0., 4.5],
            ] {
                let head = [x, 1.5, z];
                let desired = std::array::from_fn(|i| head[i] + offset[i]);
                let safe = resolve(
                    &world.queries(),
                    CameraProbe {
                        head,
                        desired,
                        aspect_ratio: 3.,
                        ..probe(desired)
                    },
                    settings,
                    &[],
                )
                .unwrap();
                assert!(safe.resolved && safe.obstructed);
                assert!(safe.distance < safe.desired_distance);
                assert!(
                    world
                        .queries()
                        .overlap(
                            QueryShape::Sphere {
                                radius: safe.probe_radius
                            },
                            QueryPose::at(safe.position),
                            Default::default()
                        )
                        .unwrap()
                        .is_empty()
                );
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 45);
}
#[test]
fn camera_recovery_is_immediate_inward_time_based_outward_and_resettable() {
    let mut scene = Scene::new();
    let wall = box_at(&mut scene, [0., 0., 1.], [3., 3., 0.1], Default::default());
    let mut world = physics(&scene);
    let settings = CameraCollisionConfig::default();
    let p = probe([0., 0., 4.5]);
    let blocked = resolve(&world.queries(), p, settings, &[]).unwrap();
    assert!(scene.despawn(wall.resolved(&scene).unwrap()));
    scene.update_world_transforms();
    let changes = scene.take_physics_changes();
    world.sync(&scene, changes);
    let free = resolve(&world.queries(), p, settings, &[]).unwrap();
    assert!(!free.obstructed);
    let simulate = |hz: u32| {
        let mut boom = CameraBoom::default();
        boom.update(blocked.clone(), Duration::ZERO, settings)
            .unwrap();
        let mut state = free.clone();
        for _ in 0..hz {
            state = boom
                .update(
                    free.clone(),
                    Duration::from_secs_f64(1. / f64::from(hz)),
                    settings,
                )
                .unwrap();
        }
        assert!(state.recovering);
        (boom, state)
    };
    let (mut boom, a) = simulate(30);
    let (_, b) = simulate(120);
    assert!((a.distance - b.distance).abs() < 0.0001);
    assert!(a.distance > blocked.distance && a.distance < free.distance);
    let inward = boom
        .update(blocked.clone(), Duration::ZERO, settings)
        .unwrap();
    assert_eq!(inward.distance, blocked.distance);
    let mut invalid = free.clone();
    invalid.clear_distance = f32::NAN;
    assert!(
        boom.update(invalid, Duration::from_secs(1), settings)
            .is_err()
    );
    assert_eq!(
        boom.update(free.clone(), Duration::ZERO, settings)
            .unwrap()
            .distance,
        blocked.distance
    );
    boom.reset();
    assert_eq!(
        boom.update(free.clone(), Duration::ZERO, settings)
            .unwrap()
            .distance,
        free.distance
    );
}
#[test]
fn camera_probe_rejects_nonfinite_projection_and_out_of_world_endpoints() {
    let scene = Scene::new();
    let world = physics(&scene);
    let settings = CameraCollisionConfig::default();
    let p = probe([0., 0., 4.5]);
    for aspect_ratio in [f32::NAN, 0., 5000.] {
        assert!(
            resolve(
                &world.queries(),
                CameraProbe { aspect_ratio, ..p },
                settings,
                &[]
            )
            .is_err()
        );
    }
    for near_plane in [f32::INFINITY, 0., -1.] {
        assert!(
            resolve(
                &world.queries(),
                CameraProbe { near_plane, ..p },
                settings,
                &[]
            )
            .is_err()
        );
    }
    assert!(
        resolve(
            &world.queries(),
            CameraProbe {
                head: [f32::NAN; 3],
                ..p
            },
            settings,
            &[]
        )
        .is_err()
    );
    assert!(
        resolve(
            &world.queries(),
            CameraProbe {
                desired: [MAX_COORDINATE + 1., 0., 0.],
                ..p
            },
            settings,
            &[]
        )
        .is_err()
    );
    let zero = resolve(
        &world.queries(),
        CameraProbe {
            desired: [0.; 3],
            ..p
        },
        settings,
        &[],
    )
    .unwrap();
    assert_eq!(zero.distance, 0.);
    assert!(zero.position.iter().all(|v| v.is_finite()));
}

#[test]
fn camera_rechecks_a_moved_kinematic_prop_after_native_synchronization() {
    let mut scene = Scene::new();
    let target = box_at(
        &mut scene,
        [0., 0., 3.],
        [3., 3., 0.1],
        CollisionProfile {
            layers: engine_scene::CollisionLayers {
                member: LayerMask::PROP,
                ..Default::default()
            },
            ..Default::default()
        },
    );
    let e = target.resolved(&scene).unwrap();
    scene
        .try_set_rigid_body(
            e,
            Some(engine_scene::RigidBody {
                kind: engine_scene::BodyKind::KinematicPosition,
                gravity_scale: 0.,
                ..Default::default()
            }),
        )
        .unwrap();
    let mut world = physics(&scene);
    scene.take_physics_changes();
    let settings = CameraCollisionConfig::default();
    let p = probe([0., 0., 4.5]);
    let before = resolve(&world.queries(), p, settings, &[]).unwrap();
    assert_eq!(before.hit, Some(target));
    scene
        .try_set_local_transform(e, Transform::default().with_translation([0., 0., 1.]))
        .unwrap();
    scene.update_world_transforms();
    let changes = scene.take_physics_changes();
    world.sync(&scene, changes);
    let queued = resolve(&world.queries(), p, settings, &[]).unwrap();
    assert_eq!(
        queued.distance, before.distance,
        "kinematic targets publish only after the native step"
    );
    world
        .step_dynamics(&mut scene, Duration::from_nanos(16666667))
        .unwrap();
    let after = resolve(&world.queries(), p, settings, &[]).unwrap();
    assert!(after.distance < before.distance - 1.9);
}
