use super::*;
use engine_scene::{RigidBody as Definition, Transform};
const STEP: Duration = Duration::from_nanos(16_666_667);
fn fixture() -> (Scene, Entity, EntityRef, PhysicsWorld) {
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default().with_translation([0., 3., 0.]));
    scene
        .try_set_collider(entity, Some(BoxCollider::new([0.5; 3]).unwrap()))
        .unwrap();
    scene
        .try_set_rigid_body(
            entity,
            Some(Definition {
                mass: BodyMass::Mass(2.),
                gravity_scale: 0.,
                ..Default::default()
            }),
        )
        .unwrap();
    let reference = scene.entity_ref(entity).unwrap();
    let world = PhysicsWorld::from_scene(&scene, [20., 10., 20.]);
    scene.take_physics_changes();
    (scene, entity, reference, world)
}
fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 0.001, "{actual} != {expected}");
}
#[test]
fn real_mass_scaled_impulses_and_off_center_angular_motion_publish_to_scene() {
    let (mut s, e, r, mut w) = fixture();
    w.apply_body_command(
        &mut s,
        &r,
        BodyCommand::Impulse {
            vector: [4., 0., 0.],
            point: Some([0., 4., 0.]),
        },
    )
    .unwrap();
    let motion = s.body_motion(e).unwrap();
    close(motion.linear_velocity[0], 2.);
    assert!(motion.angular_velocity[2] < -1.);
    let old = s.world_matrix(e).unwrap();
    w.step_dynamics(&mut s, STEP).unwrap();
    assert!(s.world_matrix(e).unwrap()[3][0] > old[3][0]);
    assert_ne!(s.world_matrix(e).unwrap()[0], old[0]);
}
#[test]
fn accumulated_forces_last_one_step_and_saved_motion_continues_in_a_fresh_world() {
    let (mut s, e, r, mut w) = fixture();
    for _ in 0..2 {
        w.apply_body_command(
            &mut s,
            &r,
            BodyCommand::Force {
                vector: [6., 0., 0.],
                point: None,
            },
        )
        .unwrap();
    }
    close(s.body_motion(e).unwrap().linear_velocity[0], 0.);
    w.step_dynamics(&mut s, STEP).unwrap();
    close(s.body_motion(e).unwrap().linear_velocity[0], 0.1);
    let snapshot = s.to_document().unwrap();
    let mut restored = Scene::from_document(&snapshot).unwrap();
    let mut other = PhysicsWorld::from_scene(&restored, [20., 10., 20.]);
    restored.take_physics_changes();
    for _ in 0..12 {
        w.step_dynamics(&mut s, STEP).unwrap();
        other.step_dynamics(&mut restored, STEP).unwrap();
        close(s.body_motion(e).unwrap().linear_velocity[0], 0.1);
        assert_eq!(s.to_document().unwrap(), restored.to_document().unwrap());
    }
}
#[test]
fn torque_commands_use_real_inertia_and_do_not_keep_accelerating() {
    let (mut s, e, r, mut w) = fixture();
    w.apply_body_command(&mut s, &r, BodyCommand::Torque([0., 0., 2.]))
        .unwrap();
    w.step_dynamics(&mut s, STEP).unwrap();
    let first = s.body_motion(e).unwrap().angular_velocity[2];
    assert!(first > 0.);
    w.step_dynamics(&mut s, STEP).unwrap();
    close(s.body_motion(e).unwrap().angular_velocity[2], first);
    w.apply_body_command(&mut s, &r, BodyCommand::TorqueImpulse([0., 0., 2.]))
        .unwrap();
    assert!(s.body_motion(e).unwrap().angular_velocity[2] > first + 1.);
}
#[test]
fn sleep_wake_and_velocity_are_authoritative_and_sleep_discards_pending_force() {
    let (mut s, e, r, mut w) = fixture();
    w.apply_body_command(
        &mut s,
        &r,
        BodyCommand::Velocity {
            linear: [2., 0., 0.],
            angular: [0., 0., 1.],
        },
    )
    .unwrap();
    w.apply_body_command(
        &mut s,
        &r,
        BodyCommand::Force {
            vector: [20., 0., 0.],
            point: None,
        },
    )
    .unwrap();
    w.apply_body_command(&mut s, &r, BodyCommand::Sleep)
        .unwrap();
    assert!(s.body_motion(e).unwrap().sleeping);
    let document = s.to_document().unwrap();
    w.step_dynamics(&mut s, STEP).unwrap();
    assert_eq!(s.to_document().unwrap(), document);
    w.apply_body_command(&mut s, &r, BodyCommand::Wake).unwrap();
    assert!(!s.body_motion(e).unwrap().sleeping);
    w.step_dynamics(&mut s, STEP).unwrap();
    close(s.body_motion(e).unwrap().linear_velocity[0], 0.);
}
#[test]
fn teleport_updates_real_queries_marks_descendants_and_can_clear_velocity() {
    let (mut s, e, r, mut w) = fixture();
    let child = s.spawn(Transform::default());
    s.set_parent(child, Some(e)).unwrap();
    w.apply_body_command(
        &mut s,
        &r,
        BodyCommand::Velocity {
            linear: [2., 0., 0.],
            angular: [0.; 3],
        },
    )
    .unwrap();
    w.apply_body_command(
        &mut s,
        &r,
        BodyCommand::Teleport {
            position: [6., 3., 0.],
            rotation: [0., 0., 0., 1.],
            reset_velocity: false,
        },
    )
    .unwrap();
    close(s.body_motion(e).unwrap().linear_velocity[0], 2.);
    let hit = w
        .queries()
        .raycast([6., 8., 0.], [0., -1., 0.], 10., Default::default())
        .unwrap()
        .unwrap();
    assert_eq!(hit.entity, r);
    close(hit.distance, 4.5);
    assert!(
        w.queries()
            .raycast([0., 8., 0.], [0., -1., 0.], 10., Default::default())
            .unwrap()
            .is_none()
    );
    let marked = s.take_teleported_entities();
    assert!(marked.contains(&e) && marked.contains(&child));
    w.apply_body_command(
        &mut s,
        &r,
        BodyCommand::Teleport {
            position: [7., 3., 0.],
            rotation: [0., 0., 0., 1.],
            reset_velocity: true,
        },
    )
    .unwrap();
    close(s.body_motion(e).unwrap().linear_velocity[0], 0.);
}
#[test]
fn static_and_kinematic_teleports_do_not_move_back_to_an_old_target() {
    for kind in [BodyKind::Static, BodyKind::KinematicPosition] {
        let (mut s, e, r, mut w) = fixture();
        s.try_set_rigid_body(
            e,
            Some(Definition {
                kind,
                ..Default::default()
            }),
        )
        .unwrap();
        w.apply_body_command(
            &mut s,
            &r,
            BodyCommand::Teleport {
                position: [5., 3., 0.],
                rotation: [0., 0., 0., 1.],
                reset_velocity: true,
            },
        )
        .unwrap();
        for _ in 0..3 {
            w.step_dynamics(&mut s, STEP).unwrap();
            close(s.world_matrix(e).unwrap()[3][0], 5.);
        }
        assert!(
            w.queries()
                .raycast([5., 8., 0.], [0., -1., 0.], 10., Default::default())
                .unwrap()
                .is_some()
        );
        assert!(
            w.apply_body_command(
                &mut s,
                &r,
                BodyCommand::Force {
                    vector: [1., 0., 0.],
                    point: None
                }
            )
            .is_err()
        );
    }
}
#[test]
fn invalid_input_mass_scaled_overflow_and_parented_teleports_preserve_working_state() {
    let (mut s, e, r, mut w) = fixture();
    for command in [
        BodyCommand::Impulse {
            vector: [f32::NAN, 0., 0.],
            point: None,
        },
        BodyCommand::Teleport {
            position: [1., 3., 0.],
            rotation: [0.; 4],
            reset_velocity: true,
        },
        BodyCommand::TorqueImpulse([0., 0., 1_000_000.]),
        BodyCommand::Force {
            vector: [0., 1_000_000., 0.],
            point: Some([1_000_000., 0., 0.]),
        },
    ] {
        let before = s.to_document().unwrap();
        assert!(w.apply_body_command(&mut s, &r, command).is_err());
        assert_eq!(s.to_document().unwrap(), before);
        assert!(
            w.queries()
                .raycast([0., 8., 0.], [0., -1., 0.], 10., Default::default())
                .unwrap()
                .is_some()
        );
    }
    let parent = s.spawn(Transform::default().with_translation([MAX_COORDINATE * 0.75, 0., 0.]));
    s.set_parent_with_mode(e, Some(parent), engine_scene::KeepTransform::World)
        .unwrap();
    let before = s.to_document().unwrap();
    let q = glam::Quat::from_rotation_y(0.7).to_array();
    assert!(
        w.apply_body_command(
            &mut s,
            &r,
            BodyCommand::Teleport {
                position: [-MAX_COORDINATE * 0.75, 3., 0.],
                rotation: q,
                reset_velocity: true
            }
        )
        .is_err()
    );
    assert_eq!(s.to_document().unwrap(), before);
    s.despawn_recursive(e);
    let recycled = s.spawn(Transform::default());
    assert_ne!(r.resolved(&s), Some(recycled));
    assert!(w.apply_body_command(&mut s, &r, BodyCommand::Wake).is_err());
}

#[test]
fn rejected_sheared_static_parent_teleport_preserves_real_geometry_and_interpolation_flags() {
    let (mut s, e, r, mut w) = fixture();
    s.try_set_rigid_body(e, None).unwrap();
    let parent = s.spawn(Transform::default().with_scale_xyz([2., 1., 1.]));
    s.set_parent_with_mode(e, Some(parent), engine_scene::KeepTransform::World)
        .unwrap();
    let changes = s.take_physics_changes();
    w.sync(&s, changes);
    let before = s.to_document().unwrap();
    let q = glam::Quat::from_rotation_y(0.7).to_array();
    assert!(
        w.apply_body_command(
            &mut s,
            &r,
            BodyCommand::Teleport {
                position: [0., 3., 0.],
                rotation: q,
                reset_velocity: true
            }
        )
        .is_err()
    );
    assert_eq!(s.to_document().unwrap(), before);
    assert!(s.take_teleported_entities().is_empty());
    let hit = w
        .queries()
        .raycast([0., 8., 0.], [0., -1., 0.], 10., Default::default())
        .unwrap()
        .unwrap();
    assert_eq!(hit.entity, r);
    close(hit.distance, 4.5);
}
