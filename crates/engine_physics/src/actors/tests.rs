use super::*;
use engine_scene::{
    ActorDefinition, ActorMotorState, BodyMass, BodyMotion, RigidBody as Definition, Transform,
};
const STEP: Duration = Duration::from_nanos(16_666_667);
fn floor(scene: &mut Scene) {
    let e = scene.spawn(Transform::default().with_translation([0., -0.5, 0.]));
    scene
        .try_set_collider(e, Some(BoxCollider::new([50., 0.5, 50.]).unwrap()))
        .unwrap();
}
fn actor(scene: &mut Scene, position: [f32; 3], push: f32) -> EntityRef {
    let e = scene.spawn(Transform::default().with_translation(position));
    let definition = ActorDefinition {
        push_impulse_limit: push,
        ..Default::default()
    };
    scene
        .try_set_collider_shape(e, Some(definition.collider(PlayerStance::Standing)))
        .unwrap();
    scene
        .try_set_rigid_body(
            e,
            Some(Definition {
                kind: BodyKind::KinematicPosition,
                gravity_scale: 0.,
                ..Default::default()
            }),
        )
        .unwrap();
    scene.try_set_actor(e, Some(definition)).unwrap();
    scene.entity_ref(e).unwrap()
}
fn world(scene: &mut Scene) -> PhysicsWorld {
    let w = PhysicsWorld::from_scene(scene, [100., 100., 100.]);
    scene.take_physics_changes();
    w
}
fn tick(w: &mut PhysicsWorld, s: &mut Scene) {
    assert_eq!(w.step_dynamics(s, STEP).unwrap().rejected, 0);
    w.take_events();
}
fn position(s: &Scene, r: &EntityRef) -> [f32; 3] {
    let m = s.world_matrix(r.resolved(s).unwrap()).unwrap();
    [m[3][0], m[3][1], m[3][2]]
}

#[test]
fn selected_actor_settles_and_walks_level_on_a_flat_floor() {
    check_level_floor(None);
    check_level_floor(Some(Definition {
        kind: BodyKind::Static,
        ..Default::default()
    }));
}

fn check_level_floor(body: Option<Definition>) {
    let mut scene = Scene::new();
    let ground = scene.spawn(Transform::default().with_translation([0., -0.5, 0.]));
    scene
        .try_set_collider(ground, Some(BoxCollider::new([10., 0.5, 10.]).unwrap()))
        .unwrap();
    scene.try_set_rigid_body(ground, body).unwrap();
    let player = actor(&mut scene, [0., 1., 0.], 0.);
    let mut physics = world(&mut scene);
    physics
        .select_player_actor(&scene, Some(player.clone()))
        .unwrap();
    for _ in 0..120 {
        tick(&mut physics, &mut scene);
    }
    let mut low = f32::INFINITY;
    let mut high = f32::NEG_INFINITY;
    for _ in 0..120 {
        tick(&mut physics, &mut scene);
        let y = physics
            .actor_snapshot(&scene, &player)
            .unwrap()
            .state
            .position[1];
        low = low.min(y);
        high = high.max(y);
    }
    assert!(
        (0.89..0.925).contains(&low) && high - low < 0.0005,
        "idle capsule oscillated between {low} and {high}"
    );
    let rest = low;
    let mut deviation = 0.0f32;
    for _ in 0..90 {
        physics
            .drive_actor(
                &scene,
                &player,
                ActorDrive {
                    horizontal_velocity: [2., 0., 0.],
                    ..Default::default()
                },
            )
            .unwrap();
        tick(&mut physics, &mut scene);
        let y = physics
            .actor_snapshot(&scene, &player)
            .unwrap()
            .state
            .position[1];
        deviation = deviation.max((y - rest).abs());
    }
    assert!(
        deviation < 0.003,
        "level walk deviated from {rest} by {deviation}"
    );
    assert!(
        (position(&scene, &player)[0] - 3.).abs() < 0.01,
        "endpoint {:?}",
        position(&scene, &player)
    );
    scene.despawn(ground);
    for _ in 0..30 {
        tick(&mut physics, &mut scene);
    }
    assert!(
        position(&scene, &player)[1] < rest - 0.5,
        "removed support must allow a fall"
    );
}

#[test]
fn level_patrol_keeps_its_capsule_above_a_broad_floor_face() {
    // The native district patrol encountered this pose just before a grounded
    // worker descended 19 cm in one fixed tick and could no longer find a path.
    let mut scene = Scene::new();
    let floor = scene.spawn(
        Transform::default()
            .with_translation([0., -0.15, 0.])
            .with_scale_xyz([40., 0.3, 80.]),
    );
    scene
        .try_set_collider(floor, Some(BoxCollider::new([0.5; 3]).unwrap()))
        .unwrap();
    let start = [-6.750001, 0.9178624, -13.542017];
    let mut physics = PhysicsWorld::from_scene(&scene, start);
    physics.grounded = true;
    for _ in 0..60 {
        let movement = physics.move_character([0., 0., 2.], STEP);
        assert!(
            (movement.position[1] - start[1]).abs() < 0.003,
            "level patrol left its support at {:?}",
            movement.position
        );
    }
    assert!((physics.position()[2] - start[2] - 2.).abs() < 0.01);
}

#[test]
fn grounded_walk_follows_a_lower_tread_and_falls_off_its_edge() {
    let mut scene = Scene::new();
    for (x, y) in [(-2., -0.5), (2., -0.7)] {
        let floor = scene.spawn(Transform::default().with_translation([x, y, 0.]));
        scene
            .try_set_collider(floor, Some(BoxCollider::new([2., 0.5, 2.]).unwrap()))
            .unwrap();
    }
    let player = actor(&mut scene, [-1., 1., 0.], 0.);
    let mut physics = world(&mut scene);
    for _ in 0..60 {
        tick(&mut physics, &mut scene);
    }
    let mut crossed = false;
    for _ in 0..220 {
        physics
            .drive_actor(
                &scene,
                &player,
                ActorDrive {
                    horizontal_velocity: [2., 0., 0.],
                    ..Default::default()
                },
            )
            .unwrap();
        tick(&mut physics, &mut scene);
        let state = physics.actor_snapshot(&scene, &player).unwrap().state;
        if (0.5..1.5).contains(&state.position[0]) {
            assert!(
                state.grounded && (0.69..0.74).contains(&state.position[1]),
                "{state:?}"
            );
            crossed = true;
        }
    }
    assert!(crossed && position(&scene, &player)[1] < -0.5);
}

#[test]
fn actor_snapshot_uses_native_capsule_pose_and_rejects_stale_authored_state() {
    let mut s = Scene::new();
    floor(&mut s);
    let r = actor(&mut s, [0., 3., 0.], 0.);
    let mut w = world(&mut s);
    let snapshot = w.actor_snapshot(&s, &r).unwrap();
    assert_eq!(snapshot.state.position, [0., 3., 0.]);
    assert_eq!(
        snapshot.feet()[1],
        3. - snapshot
            .character
            .capsule_center_height(PlayerStance::Standing)
    );
    let e = r.resolved(&s).unwrap();
    s.try_set_local_transform(e, Transform::default().with_translation([2., 3., 0.]))
        .unwrap();
    assert!(w.actor_snapshot(&s, &r).is_err());
    tick(&mut w, &mut s);
    assert_eq!(
        w.actor_snapshot(&s, &r).unwrap().state.position,
        position(&s, &r)
    );
    s.despawn(e);
    let _ = actor(&mut s, [5., 3., 0.], 0.);
    assert!(matches!(w.actor_snapshot(&s, &r), Err(ActorError::Missing)));
}

#[test]
fn parented_actor_snapshot_retains_native_pose_through_hierarchy_recomposition() {
    let mut s = Scene::new();
    floor(&mut s);
    let parent = s.spawn(
        Transform::default()
            .with_translation([0.1, 0., 0.2])
            .with_rotation_y(0.7),
    );
    let r = actor(&mut s, [0., 3., 0.], 0.);
    let e = r.resolved(&s).unwrap();
    s.set_parent(e, Some(parent)).unwrap();
    let mut w = world(&mut s);
    for _ in 0..120 {
        w.drive_actor(
            &s,
            &r,
            ActorDrive {
                horizontal_velocity: [1., 0., 0.],
                ..Default::default()
            },
        )
        .unwrap();
        tick(&mut w, &mut s);
        let actual = w.actor_snapshot(&s, &r).unwrap().state.position;
        let scene = position(&s, &r);
        for axis in 0..3 {
            assert!((actual[axis] - scene[axis]).abs() <= 0.0001);
        }
    }
}

#[test]
fn real_actor_falls_grounds_walks_jumps_and_consumes_drive_once() {
    let mut s = Scene::new();
    floor(&mut s);
    let r = actor(&mut s, [0., 3., 0.], 0.);
    let mut w = world(&mut s);
    assert_eq!(w.actor_status(&s, &r), Some(ActorStatus::Active));
    for _ in 0..120 {
        tick(&mut w, &mut s);
    }
    let e = r.resolved(&s).unwrap();
    assert!(s.actor_motor(e).unwrap().grounded);
    let start = position(&s, &r);
    w.drive_actor(
        &s,
        &r,
        ActorDrive {
            horizontal_velocity: [3., 0., 0.],
            jump: true,
            stance: None,
        },
    )
    .unwrap();
    tick(&mut w, &mut s);
    let after = position(&s, &r);
    assert!((after[0] - start[0] - 0.05).abs() < 0.001);
    assert!(after[1] > start[1]);
    let velocity = s.actor_motor(e).unwrap().vertical_velocity;
    assert!(velocity > 0.);
    tick(&mut w, &mut s);
    let next = position(&s, &r);
    assert!((next[0] - after[0]).abs() < 0.0001);
    assert!(s.actor_motor(e).unwrap().vertical_velocity < velocity);
    assert_eq!(w.actor_stats().active, 1);
    assert_eq!(w.actor_stats().advanced, 1);
    let before = s.to_document().unwrap();
    assert!(
        w.drive_actor(
            &s,
            &r,
            ActorDrive {
                horizontal_velocity: [f32::NAN, 0., 0.],
                ..Default::default()
            }
        )
        .is_err()
    );
    assert_eq!(s.to_document().unwrap(), before);
}
#[test]
fn fifty_approaching_actor_capsules_remain_geometrically_disjoint() {
    let mut s = Scene::new();
    floor(&mut s);
    let mut pairs = Vec::new();
    for row in 0..25 {
        let z = row as f32 * 1.5 - 18.;
        pairs.push((
            actor(&mut s, [-1., 1., z], 0.),
            actor(&mut s, [1., 1., z], 0.),
        ));
    }
    let mut w = world(&mut s);
    for _ in 0..90 {
        for (a, b) in &pairs {
            w.drive_actor(
                &s,
                a,
                ActorDrive {
                    horizontal_velocity: [3., 0., 0.],
                    ..Default::default()
                },
            )
            .unwrap();
            w.drive_actor(
                &s,
                b,
                ActorDrive {
                    horizontal_velocity: [-3., 0., 0.],
                    ..Default::default()
                },
            )
            .unwrap();
        }
        tick(&mut w, &mut s);
        let actors = pairs.iter().flat_map(|(a, b)| [a, b]).collect::<Vec<_>>();
        for (i, a) in actors.iter().enumerate() {
            let ah = w.entity_colliders[&a.resolved(&s).unwrap()];
            let ac = &w.colliders[ah];
            for b in &actors[i + 1..] {
                let bc = &w.colliders[w.entity_colliders[&b.resolved(&s).unwrap()]];
                let intersecting = rapier3d::parry::query::intersection_test(
                    ac.position(),
                    ac.shape(),
                    bc.position(),
                    bc.shape(),
                )
                .unwrap();
                assert!(
                    !intersecting.intersecting,
                    "real actor overlap: {:?} {:?}",
                    position(&s, a),
                    position(&s, b)
                );
            }
        }
    }
    assert_eq!(w.actor_stats().active, 50);
    assert_eq!(w.actor_stats().advanced, 50);
}
#[test]
fn actor_stance_preserves_feet_and_standing_rejects_a_low_ceiling() {
    let mut s = Scene::new();
    floor(&mut s);
    let r = actor(&mut s, [0., 2., 0.], 0.);
    let mut w = world(&mut s);
    for _ in 0..90 {
        tick(&mut w, &mut s);
    }
    let mut legacy_scene = Scene::new();
    floor(&mut legacy_scene);
    let mut legacy = PhysicsWorld::from_scene(&legacy_scene, [0., 2., 0.]);
    for _ in 0..90 {
        legacy.move_character([0.; 3], STEP);
    }
    let standing = position(&s, &r)[1];
    assert!((standing - legacy.position()[1]).abs() < 0.0001);
    assert!(legacy.set_stance(PlayerStance::Crouching));
    assert!((standing - legacy.position()[1] - 0.25).abs() < 0.0001);
    legacy.move_character([0.; 3], STEP);
    w.drive_actor(
        &s,
        &r,
        ActorDrive {
            stance: Some(PlayerStance::Crouching),
            ..Default::default()
        },
    )
    .unwrap();
    tick(&mut w, &mut s);
    let e = r.resolved(&s).unwrap();
    assert_eq!(s.actor_motor(e).unwrap().stance, PlayerStance::Crouching);
    assert!(
        (position(&s, &r)[1] - legacy.position()[1]).abs() < 0.0001,
        "actor/legacy crouch: {:?} {:?}",
        position(&s, &r),
        legacy.position()
    );
    let roof = s.spawn(Transform::default().with_translation([0., 1.6, 0.]));
    s.try_set_collider(roof, Some(BoxCollider::new([2., 0.1, 2.]).unwrap()))
        .unwrap();
    let legacy_roof = legacy_scene.spawn(Transform::default().with_translation([0., 1.6, 0.]));
    legacy_scene
        .try_set_collider(legacy_roof, Some(BoxCollider::new([2., 0.1, 2.]).unwrap()))
        .unwrap();
    let changes = legacy_scene.take_physics_changes();
    legacy.sync(&legacy_scene, changes);
    assert!(!legacy.set_stance(PlayerStance::Standing));
    legacy.move_character([0.; 3], STEP);
    let changes = s.take_physics_changes();
    w.sync(&s, changes);
    w.drive_actor(
        &s,
        &r,
        ActorDrive {
            stance: Some(PlayerStance::Standing),
            ..Default::default()
        },
    )
    .unwrap();
    tick(&mut w, &mut s);
    assert_eq!(s.actor_motor(e).unwrap().stance, PlayerStance::Crouching);
    assert_eq!(w.actor_stats().blocked_stances, 1);
    assert!(
        (position(&s, &r)[1] - legacy.position()[1]).abs() < 0.0001,
        "actor/legacy ceiling: {:?} {:?}",
        position(&s, &r),
        legacy.position()
    );
    legacy_scene.despawn(legacy_roof);
    let changes = legacy_scene.take_physics_changes();
    legacy.sync(&legacy_scene, changes);
    s.despawn(roof);
    let changes = s.take_physics_changes();
    w.sync(&s, changes);
    w.drive_actor(
        &s,
        &r,
        ActorDrive {
            stance: Some(PlayerStance::Standing),
            ..Default::default()
        },
    )
    .unwrap();
    tick(&mut w, &mut s);
    assert_eq!(s.actor_motor(e).unwrap().stance, PlayerStance::Standing);
    assert!(legacy.set_stance(PlayerStance::Standing));
    legacy.move_character([0.; 3], STEP);
    assert!(
        (position(&s, &r)[1] - legacy.position()[1]).abs() < 0.0001,
        "actor/legacy stand: {:?} {:?}",
        position(&s, &r),
        legacy.position()
    );
}
#[test]
fn actor_removal_reused_identity_and_incompatible_body_modes_do_not_keep_old_drives() {
    let mut s = Scene::new();
    let r = actor(&mut s, [0., 3., 0.], 0.);
    let mut w = world(&mut s);
    w.drive_actor(
        &s,
        &r,
        ActorDrive {
            horizontal_velocity: [3., 0., 0.],
            ..Default::default()
        },
    )
    .unwrap();
    s.despawn(r.resolved(&s).unwrap());
    let replacement = actor(&mut s, [0., 3., 0.], 0.);
    let changes = s.take_physics_changes();
    w.sync(&s, changes);
    assert!(w.drive_actor(&s, &r, Default::default()).is_err());
    tick(&mut w, &mut s);
    assert_eq!(position(&s, &replacement)[0], 0.);
    let e = replacement.resolved(&s).unwrap();
    s.try_set_rigid_body(
        e,
        Some(Definition {
            kind: BodyKind::Static,
            ..Default::default()
        }),
    )
    .unwrap();
    let changes = s.take_physics_changes();
    w.sync(&s, changes);
    assert!(matches!(
        w.actor_status(&s, &replacement),
        Some(ActorStatus::Suspended { .. })
    ));
    assert!(w.drive_actor(&s, &replacement, Default::default()).is_err());
    s.try_set_rigid_body(
        e,
        Some(Definition {
            kind: BodyKind::KinematicPosition,
            gravity_scale: 0.,
            ..Default::default()
        }),
    )
    .unwrap();
    let changes = s.take_physics_changes();
    w.sync(&s, changes);
    assert_eq!(w.actor_status(&s, &replacement), Some(ActorStatus::Active));
}
#[test]
fn moving_actor_generates_real_sensor_enter_and_exit_once() {
    let mut s = Scene::new();
    floor(&mut s);
    let r = actor(&mut s, [-2., 1., 0.], 0.);
    let trigger = s.spawn(Transform::default().with_translation([0., 1., 0.]));
    s.try_set_collider(trigger, Some(BoxCollider::new([0.5, 1., 1.]).unwrap()))
        .unwrap();
    s.set_collision_profile(
        trigger,
        engine_scene::CollisionProfile {
            sensor: true,
            ..Default::default()
        },
    )
    .unwrap();
    let mut w = world(&mut s);
    let (mut enters, mut exits) = (0, 0);
    for _ in 0..150 {
        w.drive_actor(
            &s,
            &r,
            ActorDrive {
                horizontal_velocity: [2., 0., 0.],
                ..Default::default()
            },
        )
        .unwrap();
        w.step_dynamics(&mut s, STEP).unwrap();
        for event in w.take_events() {
            if event.pair.a != r && event.pair.b != r {
                continue;
            }
            if !matches!(
                event.kind,
                PhysicsEventKind::TriggerEntered | PhysicsEventKind::TriggerExited
            ) {
                continue;
            }
            assert!(
                event.pair.a == s.entity_ref(trigger).unwrap()
                    || event.pair.b == s.entity_ref(trigger).unwrap()
            );
            match event.kind {
                PhysicsEventKind::TriggerEntered => enters += 1,
                PhysicsEventKind::TriggerExited => exits += 1,
                _ => {}
            }
        }
    }
    assert_eq!((enters, exits), (1, 1));
}
fn push_fixture(limit: f32) -> (Scene, EntityRef, EntityRef, PhysicsWorld) {
    let mut s = Scene::new();
    floor(&mut s);
    let r = actor(&mut s, [0., 1., 0.], limit);
    let prop = s.spawn(Transform::default().with_translation([1., 0.9, 0.]));
    s.try_set_collider(prop, Some(BoxCollider::new([0.3; 3]).unwrap()))
        .unwrap();
    s.try_set_rigid_body(
        prop,
        Some(Definition {
            mass: BodyMass::Mass(1.),
            gravity_scale: 0.,
            friction: 0.,
            ..Default::default()
        }),
    )
    .unwrap();
    let prop = s.entity_ref(prop).unwrap();
    let w = world(&mut s);
    (s, r, prop, w)
}
#[test]
fn actor_prop_push_is_opt_in_and_its_direct_impulse_obeys_the_configured_limit() {
    for limit in [0., 0.1] {
        let (mut s, r, prop, mut w) = push_fixture(limit);
        let mut pushes = 0;
        for _ in 0..60 {
            let e = prop.resolved(&s).unwrap();
            let before = s.body_motion(e).unwrap().linear_velocity[0];
            w.drive_actor(
                &s,
                &r,
                ActorDrive {
                    horizontal_velocity: [3., 0., 0.],
                    ..Default::default()
                },
            )
            .unwrap();
            tick(&mut w, &mut s);
            let after = s.body_motion(e).unwrap().linear_velocity[0];
            assert!(
                after - before <= limit + 0.001,
                "push exceeded {limit}: {before} -> {after}"
            );
            pushes += w.actor_stats().applied_pushes;
        }
        if limit == 0. {
            assert_eq!(pushes, 0);
            assert!((position(&s, &prop)[0] - 1.).abs() < 0.001);
        } else {
            assert!(pushes > 0);
            assert!(position(&s, &prop)[0] > 1.1);
        }
    }
}
#[test]
fn rejected_global_publication_restores_actor_capsule_pose_and_saved_motor() {
    let mut s = Scene::new();
    let r = actor(&mut s, [MAX_COORDINATE - 3., 3., 0.], 0.);
    let e = r.resolved(&s).unwrap();
    let child = s.spawn(Transform::default().with_translation([2., 0., 0.]));
    s.try_set_collider(child, Some(BoxCollider::new([0.1; 3]).unwrap()))
        .unwrap();
    s.set_parent(child, Some(e)).unwrap();
    s.try_set_rigid_body(
        child,
        Some(Definition {
            gravity_scale: 0.,
            ..Default::default()
        }),
    )
    .unwrap();
    s.try_set_body_motion(
        child,
        BodyMotion {
            linear_velocity: [200., 0., 0.],
            ..Default::default()
        },
    )
    .unwrap();
    let before = s.to_document().unwrap();
    let mut w = world(&mut s);
    w.drive_actor(
        &s,
        &r,
        ActorDrive {
            stance: Some(PlayerStance::Crouching),
            ..Default::default()
        },
    )
    .unwrap();
    let report = w.step_dynamics(&mut s, STEP).unwrap();
    assert_eq!(report.rejected, 2);
    assert_eq!(s.to_document().unwrap(), before);
    assert_eq!(s.actor_motor(e), Some(ActorMotorState::default()));
    assert_eq!(w.actor_stats().rejected_publications, 1);
    let h = w.entity_colliders[&e];
    assert_eq!(
        w.colliders[h].shape().as_capsule().unwrap().half_height(),
        0.6
    );
}

#[test]
fn npc_climbs_four_authored_steps_to_the_higher_surface() {
    let mut s = Scene::new();
    floor(&mut s);
    for i in 0..4 {
        let height = (i + 1) as f32 * 0.2;
        let step =
            s.spawn(Transform::default().with_translation([1.3 + i as f32 * 0.6, height / 2., 0.]));
        s.try_set_collider(
            step,
            Some(BoxCollider::new([0.3, height / 2., 2.]).unwrap()),
        )
        .unwrap();
    }
    let landing = s.spawn(Transform::default().with_translation([4.6, 0.4, 0.]));
    s.try_set_collider(landing, Some(BoxCollider::new([1.2, 0.4, 2.]).unwrap()))
        .unwrap();
    let legacy_scene = Scene::from_document(&s.to_document().unwrap()).unwrap();
    let mut legacy = PhysicsWorld::from_scene(&legacy_scene, [0., 1., 0.]);
    let r = actor(&mut s, [0., 1., 0.], 0.);
    let mut w = world(&mut s);
    for _ in 0..30 {
        tick(&mut w, &mut s);
        legacy.move_character([0.; 3], STEP);
    }
    for _ in 0..180 {
        w.drive_actor(
            &s,
            &r,
            ActorDrive {
                horizontal_velocity: [2., 0., 0.],
                ..Default::default()
            },
        )
        .unwrap();
        tick(&mut w, &mut s);
        legacy.move_character([2., 0., 0.], STEP);
        for (a, b) in position(&s, &r).into_iter().zip(legacy.position()) {
            assert!(
                (a - b).abs() < 0.001,
                "actor/legacy stair trajectory diverged: {a} {b}"
            );
        }
    }
    let p = position(&s, &r);
    assert!(p[0] > 3.4 && p[1] > 1.6, "failed NPC stairs: {p:?}");
    assert!(s.actor_motor(r.resolved(&s).unwrap()).unwrap().grounded);
}
#[test]
fn cold_saved_actor_continues_airborne_motion_and_held_drive_is_not_serialized() {
    let mut s = Scene::new();
    floor(&mut s);
    let r = actor(&mut s, [0., 1., 0.], 0.);
    let mut w = world(&mut s);
    for t in 0..35 {
        w.drive_actor(
            &s,
            &r,
            ActorDrive {
                horizontal_velocity: [3., 0., 0.],
                jump: t == 20,
                stance: None,
            },
        )
        .unwrap();
        tick(&mut w, &mut s);
    }
    assert!(!s.actor_motor(r.resolved(&s).unwrap()).unwrap().grounded);
    let saved = s.to_document().unwrap();
    let events = w.event_state();
    w.drive_actor(
        &s,
        &r,
        ActorDrive {
            horizontal_velocity: [100., 0., 0.],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(s.to_document().unwrap(), saved);
    let mut idle_scene = Scene::from_document(&saved).unwrap();
    let mut idle_world = world(&mut idle_scene);
    idle_world.restore_event_state(events.clone()).unwrap();
    let x = position(&idle_scene, &r)[0];
    tick(&mut idle_world, &mut idle_scene);
    assert_eq!(position(&idle_scene, &r)[0], x);
    let mut cold_scene = Scene::from_document(&saved).unwrap();
    let mut cold = world(&mut cold_scene);
    cold.restore_event_state(events).unwrap();
    for _ in 0..45 {
        let drive = ActorDrive {
            horizontal_velocity: [3., 0., 0.],
            ..Default::default()
        };
        w.drive_actor(&s, &r, drive).unwrap();
        cold.drive_actor(&cold_scene, &r, drive).unwrap();
        tick(&mut w, &mut s);
        tick(&mut cold, &mut cold_scene);
        assert_eq!(s.to_document().unwrap(), cold_scene.to_document().unwrap());
    }
}

#[test]
fn unchanged_actor_motion_reuses_native_capsule_ownership_and_only_posture_replaces_it() {
    let mut s = Scene::new();
    floor(&mut s);
    let r = actor(&mut s, [0., 2., 0.], 0.);
    let mut w = world(&mut s);
    let e = r.resolved(&s).unwrap();
    let handle = w.entity_colliders[&e];
    let original = w.colliders[handle].shared_shape().clone();
    for _ in 0..20 {
        w.drive_actor(
            &s,
            &r,
            ActorDrive {
                horizontal_velocity: [1., 0., 0.],
                ..Default::default()
            },
        )
        .unwrap();
        tick(&mut w, &mut s);
        assert_eq!(w.entity_colliders[&e], handle);
        assert!(
            std::sync::Arc::ptr_eq(&original.0, &w.colliders[handle].shared_shape().0),
            "unchanged actor rebuilt its native capsule"
        );
    }
    w.drive_actor(
        &s,
        &r,
        ActorDrive {
            stance: Some(PlayerStance::Crouching),
            ..Default::default()
        },
    )
    .unwrap();
    tick(&mut w, &mut s);
    let crouched = w.colliders[handle].shared_shape().clone();
    assert!(!std::sync::Arc::ptr_eq(&original.0, &crouched.0));
    tick(&mut w, &mut s);
    assert!(std::sync::Arc::ptr_eq(
        &crouched.0,
        &w.colliders[handle].shared_shape().0
    ));
}

#[test]
fn authored_actor_pose_and_yaw_reach_native_motion_instead_of_being_overwritten() {
    let mut s = Scene::new();
    let r = actor(&mut s, [0., 3., 0.], 0.);
    let mut w = world(&mut s);
    tick(&mut w, &mut s);
    let e = r.resolved(&s).unwrap();
    let q = glam::Quat::from_rotation_y(0.7);
    let mut transform = Transform::default().with_translation([5., 5., 0.]);
    transform.rotation = q.to_array();
    s.try_set_local_transform(e, transform).unwrap();
    tick(&mut w, &mut s);
    let p = position(&s, &r);
    assert!(
        (p[0] - 5.).abs() < 0.001 && p[1] > 4.9,
        "authored actor pose was lost: {p:?}"
    );
    let (_, actual, _) =
        glam::Mat4::from_cols_array_2d(&s.world_matrix(e).unwrap()).to_scale_rotation_translation();
    assert!(actual.dot(q).abs() > 0.99999);
}
#[test]
fn actor_teleport_resets_motor_and_rejects_non_upright_frames_atomically() {
    let mut s = Scene::new();
    let r = actor(&mut s, [0., 3., 0.], 0.);
    let mut w = world(&mut s);
    for _ in 0..10 {
        tick(&mut w, &mut s);
    }
    let e = r.resolved(&s).unwrap();
    assert!(s.actor_motor(e).unwrap().vertical_velocity < 0.);
    w.apply_body_command(
        &mut s,
        &r,
        BodyCommand::Teleport {
            position: [5., 5., 0.],
            rotation: [0., 0., 0., 1.],
            reset_velocity: true,
        },
    )
    .unwrap();
    assert_eq!(s.actor_motor(e), Some(ActorMotorState::default()));
    tick(&mut w, &mut s);
    assert!((position(&s, &r)[1] - (5. - 20. * STEP.as_secs_f32().powi(2))).abs() < 0.001);
    let before = s.to_document().unwrap();
    assert!(
        w.apply_body_command(
            &mut s,
            &r,
            BodyCommand::Teleport {
                position: [5., 6., 0.],
                rotation: glam::Quat::from_rotation_x(0.2).to_array(),
                reset_velocity: true
            }
        )
        .is_err()
    );
    assert_eq!(s.to_document().unwrap(), before);
}

#[test]
fn selected_player_mirrors_one_real_actor_and_never_runs_a_second_motor() {
    let mut s = Scene::new();
    floor(&mut s);
    let a = actor(&mut s, [3., 3., -3.], 0.);
    let mut w = world(&mut s);
    w.select_player_actor(&s, Some(a.clone())).unwrap();
    assert_eq!(w.player_actor(), Some(&a));
    for i in 0..140 {
        w.drive_actor(
            &s,
            &a,
            ActorDrive {
                horizontal_velocity: [2., 0., 0.],
                stance: (i == 100).then_some(PlayerStance::Crouching),
                ..Default::default()
            },
        )
        .unwrap();
        tick(&mut w, &mut s);
        let e = a.resolved(&s).unwrap();
        let state = s.actor_motor(e).unwrap();
        assert_eq!(w.position(), position(&s, &a));
        assert_eq!(w.stance(), state.stance);
        assert_eq!(
            w.character_state().vertical_velocity,
            state.vertical_velocity
        );
        assert_eq!(w.grounded(), state.grounded);
        let before = w.character_state();
        w.move_character([100., 0., 0.], STEP);
        assert!(!w.jump(8.));
        assert!(!w.set_stance(PlayerStance::Prone));
        assert!(!w.respawn([0., 100., 0.]));
        assert_eq!(w.character_state(), before);
    }
    assert_eq!(w.stance(), PlayerStance::Crouching);
    let before = w.character_state();
    let plain = s.spawn(Transform::default());
    assert!(
        w.select_player_actor(&s, Some(s.entity_ref(plain).unwrap()))
            .is_err()
    );
    assert_eq!(w.character_state(), before);
    assert_eq!(w.player_actor(), Some(&a));
    w.select_player_actor(&s, None).unwrap();
    assert!(w.player_actor().is_none());
    assert!(w.respawn([0., 10., 0.]));
    let old = w.position();
    w.move_character([2., 0., 0.], STEP);
    assert!(w.position()[0] > old[0]);
}

#[test]
fn selected_player_missing_or_suspended_stops_before_solver_without_slot_fallback() {
    let mut s = Scene::new();
    floor(&mut s);
    let a = actor(&mut s, [3., 3., -3.], 0.);
    let b = actor(&mut s, [-3., 3., -3.], 0.);
    let mut w = world(&mut s);
    w.select_player_actor(&s, Some(a.clone())).unwrap();
    let e = a.resolved(&s).unwrap();
    s.try_set_rigid_body(e, None).unwrap();
    let before = s.to_document().unwrap();
    assert!(matches!(
        w.step_dynamics(&mut s, STEP),
        Err(DynamicsError::Actor(_))
    ));
    assert_eq!(s.to_document().unwrap(), before);
    assert_eq!(w.player_actor(), Some(&a));
    s.despawn(e);
    let replacement = actor(&mut s, [3., 3., -3.], 0.);
    assert_ne!(a, replacement);
    let before = position(&s, &b);
    assert!(matches!(
        w.step_dynamics(&mut s, STEP),
        Err(DynamicsError::Actor(ActorError::Missing))
    ));
    assert_eq!(position(&s, &b), before);
    assert_eq!(w.player_actor(), Some(&a));
    w.select_player_actor(&s, Some(replacement.clone()))
        .unwrap();
    tick(&mut w, &mut s);
    assert_eq!(w.position(), position(&s, &replacement));
    w.replace_scene_collision(&s);
    assert!(w.player_actor().is_none());
}

#[test]
fn selected_player_candidate_excludes_only_self_and_rejects_incoherent_saved_motors() {
    let mut s = Scene::new();
    floor(&mut s);
    let a = actor(&mut s, [3., 3., -3.], 0.);
    let e = a.resolved(&s).unwrap();
    s.set_collision_profile(
        e,
        engine_scene::CollisionProfile {
            layers: engine_scene::CollisionLayers {
                member: engine_scene::LayerMask::PLAYER,
                collides_with: engine_scene::LayerMask::ALL,
            },
            ..Default::default()
        },
    )
    .unwrap();
    let motor = ActorMotorState {
        vertical_velocity: 2.,
        ..Default::default()
    };
    s.try_set_actor_motor(e, motor).unwrap();
    let state = CharacterState {
        position: position(&s, &a),
        stance: motor.stance,
        vertical_velocity: motor.vertical_velocity,
        grounded: motor.grounded,
    };
    let config = CharacterConfig::default();
    let before = s.to_document().unwrap();
    assert!(matches!(
        PhysicsWorld::from_character_state(&s, state, config),
        Err(CharacterStateError::Occupied)
    ));
    let candidate = PhysicsWorld::from_player_actor_state(&s, a.clone(), state, config).unwrap();
    assert_eq!(candidate.player_actor(), Some(&a));
    assert_eq!(candidate.character_state(), state);
    assert_eq!(s.to_document().unwrap(), before);
    let bad = CharacterState {
        vertical_velocity: 1.,
        ..state
    };
    assert!(matches!(
        PhysicsWorld::from_player_actor_state(&s, a.clone(), bad, config),
        Err(CharacterStateError::Invalid)
    ));
    let mut wrong_config = config;
    wrong_config.walk_speed += 1.;
    assert!(matches!(
        PhysicsWorld::from_player_actor_state(&s, a.clone(), state, wrong_config),
        Err(CharacterStateError::Invalid)
    ));
    let other = actor(&mut s, state.position, 0.);
    s.set_collision_profile(
        other.resolved(&s).unwrap(),
        engine_scene::CollisionProfile {
            layers: engine_scene::CollisionLayers {
                member: engine_scene::LayerMask::NPC,
                collides_with: engine_scene::LayerMask::ALL,
            },
            ..Default::default()
        },
    )
    .unwrap();
    let before = s.to_document().unwrap();
    let result = PhysicsWorld::from_player_actor_state(&s, a, state, config);
    assert!(matches!(result, Err(CharacterStateError::Occupied)));
    assert_eq!(s.to_document().unwrap(), before);
    let other_e = other.resolved(&s).unwrap();
    s.try_set_local_transform(
        other_e,
        Transform::default().with_translation([
            state.position[0] + 2. * config.capsule_radius,
            state.position[1],
            state.position[2],
        ]),
    )
    .unwrap();
    assert!(
        PhysicsWorld::from_player_actor_state(
            &s,
            candidate.player_actor().unwrap().clone(),
            state,
            config
        )
        .is_ok()
    );
}
