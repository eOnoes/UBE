use super::*;
use engine_scene::{BodyKind, CollisionProfile, RigidBody, Transform};
const STEP: Duration = Duration::from_nanos(16_666_667);

fn collider(scene: &mut Scene, position: [f32; 3], sensor: bool) -> Entity {
    let e = scene.spawn(Transform::default().with_translation(position));
    scene
        .try_set_collider(e, Some(BoxCollider::new([0.5; 3]).unwrap()))
        .unwrap();
    scene
        .set_collision_profile(
            e,
            CollisionProfile {
                sensor,
                ..Default::default()
            },
        )
        .unwrap();
    e
}
fn world(scene: &mut Scene) -> PhysicsWorld {
    let w = PhysicsWorld::from_scene(scene, [100., 100., 100.]);
    scene.take_physics_changes();
    w
}
fn tick(w: &mut PhysicsWorld, s: &mut Scene) -> Vec<PhysicsEvent> {
    let changes = s.take_physics_changes();
    w.sync(s, changes);
    assert_eq!(w.step_dynamics(s, STEP).unwrap().rejected, 0);
    w.take_events()
}

#[test]
fn real_static_sensor_crossing_has_one_enter_exit_and_no_repeats_without_moving_bodies() {
    let mut s = Scene::new();
    let a = collider(&mut s, [0.; 3], true);
    let b = collider(&mut s, [3., 0., 0.], false);
    let mut w = world(&mut s);
    assert!(tick(&mut w, &mut s).is_empty());
    s.try_set_local_transform(b, Transform::default()).unwrap();
    let events = tick(&mut w, &mut s);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, PhysicsEventKind::TriggerEntered);
    assert_eq!(events[0].pair.a, s.entity_ref(a).unwrap());
    assert_eq!(events[0].pair.b, s.entity_ref(b).unwrap());
    for _ in 0..5 {
        assert!(tick(&mut w, &mut s).is_empty());
    }
    s.try_set_local_transform(b, Transform::default().with_translation([3., 0., 0.]))
        .unwrap();
    let events = tick(&mut w, &mut s);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, PhysicsEventKind::TriggerExited);
    assert!(tick(&mut w, &mut s).is_empty());
}

#[test]
fn sensor_despawn_keeps_deleted_identity_and_never_retargets_a_recycled_slot() {
    let mut s = Scene::new();
    collider(&mut s, [0.; 3], true);
    let b = collider(&mut s, [0.; 3], false);
    let old = s.entity_ref(b).unwrap();
    let mut w = world(&mut s);
    assert_eq!(tick(&mut w, &mut s).len(), 1);
    s.despawn(b);
    let replacement = collider(&mut s, [0.; 3], false);
    let events = tick(&mut w, &mut s);
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].kind, PhysicsEventKind::TriggerExited);
    assert_eq!(events[0].pair.b, old);
    assert!(old.resolved(&s).is_none());
    assert_eq!(events[1].kind, PhysicsEventKind::TriggerEntered);
    assert_eq!(events[1].pair.b, s.entity_ref(replacement).unwrap());
}

#[test]
fn sensor_filter_and_mode_changes_reconcile_real_pairs() {
    let mut s = Scene::new();
    let a = collider(&mut s, [0.; 3], true);
    let b = collider(&mut s, [0.; 3], false);
    s.try_set_rigid_body(
        b,
        Some(RigidBody {
            gravity_scale: 0.,
            ..Default::default()
        }),
    )
    .unwrap();
    let mut w = world(&mut s);
    assert_eq!(
        tick(&mut w, &mut s)[0].kind,
        PhysicsEventKind::TriggerEntered
    );
    s.set_collision_profile(a, CollisionProfile::default())
        .unwrap();
    let events = tick(&mut w, &mut s);
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].kind, PhysicsEventKind::TriggerExited);
    assert_eq!(events[1].kind, PhysicsEventKind::CollisionStarted);
    s.try_set_rigid_body(
        b,
        Some(RigidBody {
            kind: BodyKind::Static,
            ..Default::default()
        }),
    )
    .unwrap();
    assert_eq!(
        tick(&mut w, &mut s)[0].kind,
        PhysicsEventKind::CollisionEnded
    );
    s.set_collision_profile(
        a,
        CollisionProfile {
            sensor: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        tick(&mut w, &mut s)[0].kind,
        PhysicsEventKind::TriggerEntered
    );
    let mut p = s.collision_profile(a).unwrap();
    p.layers.collides_with = engine_scene::LayerMask::NONE;
    s.set_collision_profile(a, p).unwrap();
    assert_eq!(
        tick(&mut w, &mut s)[0].kind,
        PhysicsEventKind::TriggerExited
    );
}

#[test]
fn restored_pending_history_delivers_once_and_cold_overlap_does_not_reenter() {
    let mut s = Scene::new();
    collider(&mut s, [0.; 3], true);
    let b = collider(&mut s, [0.; 3], false);
    let mut w = world(&mut s);
    w.step_dynamics(&mut s, STEP).unwrap();
    let saved = w.event_state();
    assert_eq!(saved.pending().len(), 1);
    assert_eq!(saved.tracked_pairs().len(), 1);
    let mut cold = world(&mut s);
    cold.restore_event_state(saved.clone()).unwrap();
    assert_eq!(cold.take_events(), saved.pending());
    assert!(tick(&mut cold, &mut s).is_empty());
    s.despawn(b);
    assert_eq!(
        tick(&mut cold, &mut s)[0].kind,
        PhysicsEventKind::TriggerExited
    );
    let prior = cold.event_state();
    assert!(
        cold.set_event_config(PhysicsEventConfig {
            contact_force_threshold: Some(f32::NAN)
        })
        .is_err()
    );
    let mut invalid = saved.clone();
    invalid.pairs.push(invalid.pairs[0].clone());
    assert!(cold.restore_event_state(invalid).is_err());
    let mut invalid = saved;
    invalid.pending[0].kind = PhysicsEventKind::CollisionStarted;
    assert!(cold.restore_event_state(invalid).is_err());
    assert_eq!(cold.event_state(), prior);
}

#[test]
fn real_falling_body_reports_force_threshold_and_teleport_end() {
    let mut s = Scene::new();
    let floor = collider(&mut s, [0., -0.5, 0.], false);
    let b = collider(&mut s, [0., 1.5, 0.], false);
    s.try_set_rigid_body(b, Some(RigidBody::default())).unwrap();
    let mut w = world(&mut s);
    w.set_event_config(PhysicsEventConfig {
        contact_force_threshold: Some(0.),
    })
    .unwrap();
    let mut starts = 0;
    let mut forces = 0;
    for _ in 0..120 {
        for event in tick(&mut w, &mut s) {
            assert_eq!(event.pair.a, s.entity_ref(floor).unwrap());
            match event.kind {
                PhysicsEventKind::CollisionStarted => starts += 1,
                PhysicsEventKind::ContactForce { magnitude, vector } => {
                    assert!(magnitude > 0. && vector.iter().all(|v| v.is_finite()));
                    forces += 1;
                }
                other => panic!("unexpected {other:?}"),
            }
        }
    }
    assert_eq!(starts, 1);
    assert!(forces > 0);
    w.set_event_config(PhysicsEventConfig {
        contact_force_threshold: Some(1.0e12),
    })
    .unwrap();
    assert!(tick(&mut w, &mut s).is_empty());
    let target = s.entity_ref(b).unwrap();
    w.apply_body_command(
        &mut s,
        &target,
        BodyCommand::Teleport {
            position: [3., 3., 0.],
            rotation: [0., 0., 0., 1.],
            reset_velocity: true,
        },
    )
    .unwrap();
    let events = tick(&mut w, &mut s);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].kind, PhysicsEventKind::CollisionEnded);
}

#[test]
fn dense_sensor_pairs_fail_explicitly_without_publishing_partial_history() {
    let mut s = Scene::new();
    for _ in 0..92 {
        collider(&mut s, [0.; 3], true);
    }
    let mut w = world(&mut s);
    let before = w.event_state();
    assert!(matches!(
        w.step_dynamics(&mut s, STEP),
        Err(DynamicsError::Events(PhysicsEventError::Capacity))
    ));
    assert_eq!(w.event_state(), before);
}
