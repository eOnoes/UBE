use super::*;
use crate::{BodyKind, RigidBody};
fn capsule(scene: &mut Scene) -> Entity {
    let e = scene.spawn(Transform::default().with_translation([0., 2., 0.]));
    scene
        .try_set_collider_shape(
            e,
            Some(ActorDefinition::default().collider(PlayerStance::Standing)),
        )
        .unwrap();
    scene
        .try_set_rigid_body(
            e,
            Some(RigidBody {
                kind: BodyKind::KinematicPosition,
                gravity_scale: 0.,
                ..Default::default()
            }),
        )
        .unwrap();
    e
}
#[test]
fn actor_intent_and_motor_state_are_protected_and_roundtrip_with_stable_identity() {
    let mut scene = Scene::new();
    let e = capsule(&mut scene);
    let target = scene.entity_ref(e).unwrap();
    let definition = ActorDefinition::default();
    scene.try_set_actor(e, Some(definition)).unwrap();
    let state = ActorMotorState {
        vertical_velocity: 2.,
        ..Default::default()
    };
    scene.try_set_actor_motor(e, state).unwrap();
    assert!(scene.insert_component(e, definition).is_err());
    assert!(scene.component_mut::<ActorDefinition>(e).is_none());
    assert!(scene.insert_component(e, state).is_err());
    assert!(scene.component_mut::<ActorMotorState>(e).is_none());
    let saved = scene.to_document().unwrap();
    let restored = Scene::from_document(&saved).unwrap();
    let entity = target.resolved(&restored).unwrap();
    assert_eq!(restored.actor(entity), Some(&definition));
    assert_eq!(restored.actor_motor(entity), Some(state));
    assert_eq!(restored.to_document().unwrap(), saved);
    scene.try_set_actor(e, None).unwrap();
    assert!(scene.actor_motor(e).is_none());
    assert!(scene.rigid_body(e).is_some());
    assert!(scene.collider_shape(e).is_some());
}
#[test]
fn invalid_actor_live_edits_and_posture_mismatches_preserve_previous_document() {
    let mut scene = Scene::new();
    let e = capsule(&mut scene);
    scene.try_set_actor(e, Some(Default::default())).unwrap();
    let before = scene.to_document().unwrap();
    for mass in [f32::NAN, 0., -1., f32::INFINITY] {
        assert!(
            scene
                .try_set_actor(
                    e,
                    Some(ActorDefinition {
                        mass,
                        ..Default::default()
                    })
                )
                .is_err()
        );
        assert_eq!(scene.to_document().unwrap(), before);
    }
    for state in [
        ActorMotorState {
            stance: PlayerStance::Crouching,
            ..Default::default()
        },
        ActorMotorState {
            vertical_velocity: 100.,
            ..Default::default()
        },
        ActorMotorState {
            vertical_velocity: 1.,
            grounded: true,
            ..Default::default()
        },
    ] {
        assert!(scene.try_set_actor_motor(e, state).is_err());
        assert_eq!(scene.to_document().unwrap(), before);
    }
    let plain = scene.spawn(Transform::default());
    assert!(
        scene
            .try_set_actor(plain, Some(Default::default()))
            .is_err()
    );
    scene.despawn(e);
    let replacement = capsule(&mut scene);
    assert!(scene.try_set_actor(e, Some(Default::default())).is_err());
    assert!(scene.actor(replacement).is_none());
}
#[test]
fn unsupported_future_body_edits_keep_saved_actor_intent_for_explicit_native_status() {
    let mut scene = Scene::new();
    let e = capsule(&mut scene);
    let definition = ActorDefinition::default();
    scene.try_set_actor(e, Some(definition)).unwrap();
    scene.try_set_rigid_body(e, None).unwrap();
    assert!(
        definition
            .validate_target(&scene, e, Default::default())
            .is_err()
    );
    let saved = scene.to_document().unwrap();
    let restored = Scene::from_document(&saved).unwrap();
    assert_eq!(restored.actor(e), Some(&definition));
    assert_eq!(restored.to_document().unwrap(), saved);
}
#[test]
fn actor_descriptor_budget_cannot_be_bypassed_by_live_attachment() {
    let mut scene = Scene::new();
    for _ in 0..MAX_ACTORS {
        let e = capsule(&mut scene);
        scene.try_set_actor(e, Some(Default::default())).unwrap();
    }
    let e = capsule(&mut scene);
    let before = scene.to_document().unwrap();
    assert!(scene.try_set_actor(e, Some(Default::default())).is_err());
    assert_eq!(scene.to_document().unwrap(), before);
}

#[test]
fn registered_actor_edits_preflight_budget_orphans_motion_and_mark_physics_dirty() {
    let mut scene = Scene::new();
    let entity = capsule(&mut scene);
    scene
        .try_set_actor(entity, Some(Default::default()))
        .unwrap();
    let registry = scene.component_registry().clone();
    let mut records = registry.capture_entity(&scene, entity).unwrap();
    let changed = ActorDefinition {
        mass: 120.,
        ..Default::default()
    };
    records
        .iter_mut()
        .find(|r| r.type_name == ActorDefinition::TYPE_NAME)
        .unwrap()
        .value = serde_json::to_value(changed).unwrap();
    scene.take_physics_changes();
    registry
        .prepare_records(records.clone())
        .unwrap()
        .apply(&mut scene, entity)
        .unwrap();
    assert_eq!(scene.actor(entity), Some(&changed));
    assert!(
        scene
            .take_physics_changes()
            .entities()
            .into_iter()
            .any(|e| e == entity)
    );
    let before = scene.to_document().unwrap();
    let motor = crate::ComponentRecord {
        type_name: ActorMotorState::TYPE_NAME.into(),
        value: serde_json::to_value(ActorMotorState {
            vertical_velocity: 20.,
            ..Default::default()
        })
        .unwrap(),
    };
    assert!(
        registry
            .prepare_records(vec![motor.clone()])
            .unwrap()
            .apply(&mut scene, entity)
            .is_err()
    );
    let mut bad = records.clone();
    bad.push(motor);
    assert!(
        registry
            .prepare_records(bad)
            .unwrap()
            .apply(&mut scene, entity)
            .is_err()
    );
    assert_eq!(scene.to_document().unwrap(), before);
    for _ in 1..MAX_ACTORS {
        let e = capsule(&mut scene);
        scene.try_set_actor(e, Some(Default::default())).unwrap();
    }
    let extra = capsule(&mut scene);
    let before = scene.to_document().unwrap();
    assert!(
        registry
            .prepare_records(records)
            .unwrap()
            .apply(&mut scene, extra)
            .is_err()
    );
    assert_eq!(scene.to_document().unwrap(), before);
    assert_eq!(scene.actor_definitions().count(), MAX_ACTORS);
}

#[test]
fn actor_posture_capsule_pose_and_motion_publish_atomically_and_roundtrip() {
    let mut scene = Scene::new();
    let entity = capsule(&mut scene);
    let definition = ActorDefinition::default();
    scene.try_set_actor(entity, Some(definition)).unwrap();
    let frame = crate::BodyFrame {
        entity,
        world: Transform::default()
            .with_translation([0., 1.75, 0.])
            .matrix()
            .to_cols_array_2d(),
        motion: crate::BodyMotion {
            linear_velocity: [0., -1., 0.],
            ..Default::default()
        },
    };
    let motor = crate::ActorMotorFrame {
        entity,
        state: ActorMotorState {
            stance: PlayerStance::Crouching,
            vertical_velocity: -1.,
            grounded: false,
        },
    };
    scene
        .try_publish_body_actor_frames(&[frame], &[motor])
        .unwrap();
    assert_eq!(scene.actor_motor(entity), Some(motor.state));
    assert_eq!(scene.body_motion(entity), Some(frame.motion));
    assert_eq!(
        scene.collider_shape(entity),
        Some(definition.collider(PlayerStance::Crouching))
    );
    assert_eq!(scene.world_matrix(entity).unwrap(), frame.world);
    let saved = scene.to_document().unwrap();
    assert_eq!(
        Scene::from_document(&saved).unwrap().to_document().unwrap(),
        saved
    );
    assert!(scene.try_publish_body_actor_frames(&[], &[motor]).is_err());
    assert_eq!(scene.to_document().unwrap(), saved);
    assert!(
        scene
            .try_publish_body_actor_frames(&[frame], &[motor, motor])
            .is_err()
    );
    assert_eq!(scene.to_document().unwrap(), saved);
}

#[test]
fn rejected_multi_actor_publication_preserves_all_poses_capsules_and_postures() {
    let mut scene = Scene::new();
    let a = capsule(&mut scene);
    let b = capsule(&mut scene);
    for entity in [a, b] {
        scene
            .try_set_actor(entity, Some(Default::default()))
            .unwrap();
    }
    let before = scene.to_document().unwrap();
    let frame = |entity, scale| crate::BodyFrame {
        entity,
        world: Transform::default()
            .with_translation([2., 1.75, 0.])
            .with_scale(scale)
            .matrix()
            .to_cols_array_2d(),
        motion: Default::default(),
    };
    let motor = |entity| crate::ActorMotorFrame {
        entity,
        state: ActorMotorState {
            stance: PlayerStance::Crouching,
            ..Default::default()
        },
    };
    assert!(
        scene
            .try_publish_body_actor_frames(&[frame(a, 1.), frame(b, 2.)], &[motor(a), motor(b)])
            .is_err()
    );
    assert_eq!(scene.to_document().unwrap(), before);
}
