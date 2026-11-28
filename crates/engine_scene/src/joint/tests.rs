use super::*;
use crate::{BodyKind, BoxCollider, RigidBody};
fn fixture() -> (Scene, Entity, JointDefinition) {
    let mut scene = Scene::new();
    let owner = scene.spawn(Transform::default());
    let a = scene.spawn(Transform::default());
    let b = scene.spawn(Transform::default());
    for (e, kind) in [(a, BodyKind::Static), (b, BodyKind::Dynamic)] {
        scene
            .try_set_collider(e, Some(BoxCollider::new([0.5; 3]).unwrap()))
            .unwrap();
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
    let definition =
        JointDefinition::fixed(scene.entity_ref(a).unwrap(), scene.entity_ref(b).unwrap());
    (scene, owner, definition)
}
#[test]
fn joint_components_are_protected_persistent_intent_with_stable_endpoint_references() {
    let (mut scene, owner, joint) = fixture();
    scene.try_set_joint(owner, Some(joint.clone())).unwrap();
    assert!(scene.insert_component(owner, joint.clone()).is_err());
    assert!(scene.component_mut::<JointDefinition>(owner).is_none());
    let saved = scene.to_document().unwrap();
    let restored = Scene::from_document(&saved).unwrap();
    let target = scene
        .entity_ref(owner)
        .unwrap()
        .resolved(&restored)
        .unwrap();
    assert_eq!(restored.joint(target), Some(&joint));
    assert!(
        restored
            .joint(target)
            .unwrap()
            .body_b
            .resolved(&restored)
            .is_some()
    );
    assert_eq!(restored.to_document().unwrap(), saved);
}
#[test]
fn invalid_live_joint_edits_preserve_old_definition_and_missing_target_intent_can_be_saved() {
    let (mut scene, owner, mut joint) = fixture();
    scene.try_set_joint(owner, Some(joint.clone())).unwrap();
    let before = scene.to_document().unwrap();
    joint.kind = JointKind::Hinge {
        limits: Some([1., -1.]),
        motor: None,
    };
    assert!(scene.try_set_joint(owner, Some(joint)).is_err());
    assert_eq!(scene.to_document().unwrap(), before);
    let definition = scene.joint(owner).unwrap().clone();
    let body = definition.body_b.resolved(&scene).unwrap();
    scene.despawn_recursive(body);
    assert!(
        scene
            .try_set_joint(owner, Some(definition.clone()))
            .is_err()
    );
    let saved = scene.to_document().unwrap();
    let restored = Scene::from_document(&saved).unwrap();
    let owner = scene
        .entity_ref(owner)
        .unwrap()
        .resolved(&restored)
        .unwrap();
    assert!(
        restored
            .joint(owner)
            .unwrap()
            .body_b
            .resolved(&restored)
            .is_none()
    );
    assert_eq!(restored.joint(owner), Some(&definition));
}
#[test]
fn motor_limits_frames_and_target_modes_are_checked_before_live_publication() {
    let (mut scene, owner, mut joint) = fixture();
    joint.kind = JointKind::Hinge {
        limits: Some([-0.5, 0.5]),
        motor: Some(HingeMotor {
            target_angle: 1.,
            ..Default::default()
        }),
    };
    assert!(scene.try_set_joint(owner, Some(joint.clone())).is_err());
    joint.kind = JointKind::Fixed;
    joint.frame_a.rotation = [0.; 4];
    assert!(scene.try_set_joint(owner, Some(joint.clone())).is_err());
    joint.frame_a = JointFrame::default();
    joint.body_b = joint.body_a.clone();
    assert!(scene.try_set_joint(owner, Some(joint)).is_err());
    assert!(scene.joint(owner).is_none());
}

#[test]
fn registered_joint_replacements_mark_physics_and_cannot_bypass_the_definition_budget() {
    let (mut scene, owner, joint) = fixture();
    scene.try_set_joint(owner, Some(joint.clone())).unwrap();
    scene.take_physics_changes();
    let registry = scene.component_registry().clone();
    let mut changed = joint.clone();
    changed.contacts_enabled = true;
    let record = || crate::ComponentRecord {
        type_name: JointDefinition::TYPE_NAME.into(),
        value: serde_json::to_value(&changed).unwrap(),
    };
    registry
        .prepare_records(vec![record()])
        .unwrap()
        .apply(&mut scene, owner)
        .unwrap();
    assert!(
        scene
            .take_physics_changes()
            .entities()
            .into_iter()
            .any(|e| e == owner)
    );
    for _ in 1..MAX_PHYSICS_JOINTS {
        let e = scene.spawn(Transform::default());
        scene.try_set_joint(e, Some(joint.clone())).unwrap();
    }
    let extra = scene.spawn(Transform::default());
    let before = scene.to_document().unwrap();
    assert!(
        registry
            .prepare_records(vec![record()])
            .unwrap()
            .apply(&mut scene, extra)
            .is_err()
    );
    assert_eq!(scene.to_document().unwrap(), before);
    assert_eq!(scene.joint_definitions().count(), MAX_PHYSICS_JOINTS);
    registry
        .prepare_records(vec![])
        .unwrap()
        .apply(&mut scene, owner)
        .unwrap();
    assert!(
        scene
            .take_physics_changes()
            .entities()
            .into_iter()
            .any(|e| e == owner)
    );
    assert!(scene.joint(owner).is_none());
}
