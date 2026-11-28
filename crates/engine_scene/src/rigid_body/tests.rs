use super::*;
use crate::{BoxCollider, ComponentInspection, ComponentRecord, ComponentRegistry, Transform};
fn fixture() -> (Scene, Entity) {
    let mut s = Scene::new();
    let e = s.spawn(Transform::default());
    s.set_collider(e, Some(BoxCollider::new([0.5; 3]).unwrap()));
    (s, e)
}

#[test]
fn body_frame_batch_is_atomic_and_validates_the_prospective_parent_pose() {
    let (mut s, parent) = fixture();
    s.try_set_rigid_body(parent, Some(RigidBody::default()))
        .unwrap();
    let child = s.spawn(Transform::default().with_translation([3., 0., 0.]));
    s.set_collider(child, Some(BoxCollider::new([0.5; 3]).unwrap()));
    s.set_parent(child, Some(parent)).unwrap();
    s.try_set_rigid_body(child, Some(RigidBody::default()))
        .unwrap();
    let frame = |entity, x| crate::BodyFrame {
        entity,
        world: Mat4::from_translation(glam::Vec3::new(x, 0., 0.)).to_cols_array_2d(),
        motion: BodyMotion::default(),
    };
    let before = s.to_document().unwrap();
    s.take_physics_changes();
    assert!(
        s.try_publish_body_frames(&[frame(parent, 1.), frame(parent, 2.)])
            .is_err()
    );
    assert_eq!(s.to_document().unwrap(), before);
    assert!(s.take_physics_changes().is_empty());
    let mut bad = frame(child, 3.);
    bad.world[3][0] = f32::NAN;
    assert!(
        s.try_publish_body_frames(&[frame(parent, 1.), bad])
            .is_err()
    );
    assert_eq!(s.to_document().unwrap(), before);
    assert!(s.take_physics_changes().is_empty());
    s.try_publish_body_frames(&[frame(child, 3.), frame(parent, 1.)])
        .unwrap();
    assert_eq!(s.world_matrix(parent).unwrap()[3][0], 1.);
    assert_eq!(s.world_matrix(child).unwrap()[3][0], 3.);
    assert_eq!(s.local_transform(child).unwrap().translation[0], 2.);
}
#[test]
fn body_intent_and_motion_are_guarded_persistent_and_dirty_only_on_change() {
    let (mut s, e) = fixture();
    s.try_set_rigid_body(e, Some(RigidBody::default())).unwrap();
    s.take_physics_changes();
    s.try_set_rigid_body(e, Some(RigidBody::default())).unwrap();
    assert!(s.take_physics_changes().is_empty());
    let motion = BodyMotion {
        linear_velocity: [1., 2., 3.],
        angular_velocity: [0., 0.2, 0.],
        sleeping: false,
    };
    s.try_set_body_motion(e, motion).unwrap();
    assert_eq!(s.take_physics_changes().len(), 1);
    assert!(s.insert_component(e, RigidBody::default()).is_err());
    assert!(s.runtime_component_mut::<BodyMotion>(e).is_none());
    assert!(s.remove_runtime_component::<RigidBody>(e).is_none());
    assert!(
        ComponentRegistry::new()
            .register_serde::<RigidBody>(ComponentInspection::default(), RigidBody::validate)
            .is_err()
    );
    let document = s.to_document().unwrap();
    let restored = Scene::from_document(&document).unwrap();
    let r = s.entity_ref(e).unwrap().resolved(&restored).unwrap();
    assert_eq!(restored.body_motion(r), Some(motion));
    assert_eq!(restored.to_document().unwrap(), document);
    s.try_set_rigid_body(e, None).unwrap();
    assert!(s.body_motion(e).is_none());
    assert!(s.runtime_component::<BodyMotion>(e).is_none());
    assert!(s.set_collider(e, None));
}
#[test]
fn invalid_body_motion_shape_and_ancestor_changes_reject_without_partial_edits() {
    let (mut s, e) = fixture();
    let parent = s.spawn(Transform::default().with_scale(2.));
    s.set_parent(e, Some(parent)).unwrap();
    s.try_set_rigid_body(e, Some(RigidBody::default())).unwrap();
    s.take_physics_changes();
    let before = s.to_document().unwrap();
    assert!(
        s.try_set_body_motion(
            e,
            BodyMotion {
                linear_velocity: [1., 0., 0.],
                sleeping: true,
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(
        s.try_set_body_motion(
            e,
            BodyMotion {
                linear_velocity: [f32::NAN, 0., 0.],
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(
        s.try_set_rigid_body(
            e,
            Some(RigidBody {
                mass: BodyMass::Mass(-1.),
                ..Default::default()
            })
        )
        .is_err()
    );
    assert!(!s.set_collider(e, None));
    assert!(
        s.try_set_local_transform(parent, Transform::default().with_scale_xyz([2., 1., 1.]))
            .is_err()
    );
    let other = s.spawn(Transform::default().with_scale_xyz([2., 1., 1.]));
    let with_other = s.to_document().unwrap();
    s.take_physics_changes();
    assert!(s.set_parent(e, Some(other)).is_err());
    assert_eq!(s.to_document().unwrap(), with_other);
    assert!(s.take_physics_changes().is_empty());
    s.despawn(other);
    assert_eq!(
        s.to_document().unwrap().entities.len(),
        before.entities.len()
    );
    assert_eq!(s.body_motion(e), Some(BodyMotion::default()));
}
#[test]
fn prepared_body_records_validate_coupled_geometry_before_live_replacement() {
    let (mut s, e) = fixture();
    let registry = ComponentRegistry::new();
    let empty = s.spawn(Transform::default());
    let records = vec![ComponentRecord {
        type_name: RigidBody::TYPE_NAME.into(),
        value: serde_json::to_value(RigidBody::default()).unwrap(),
    }];
    assert!(
        registry
            .prepare_records(records.clone())
            .unwrap()
            .apply(&mut s, empty)
            .is_err()
    );
    assert!(s.rigid_body(empty).is_none());
    registry
        .prepare_records(records)
        .unwrap()
        .apply(&mut s, e)
        .unwrap();
    assert!(s.rigid_body(e).is_some());
    let document = s.to_document().unwrap();
    s.take_physics_changes();
    let bad = vec![ComponentRecord {
        type_name: BodyMotion::TYPE_NAME.into(),
        value: serde_json::to_value(BodyMotion::default()).unwrap(),
    }];
    assert!(
        registry
            .prepare_records(bad)
            .unwrap()
            .apply(&mut s, e)
            .is_err()
    );
    assert_eq!(s.to_document().unwrap(), document);
    assert!(s.take_physics_changes().is_empty());
    registry
        .prepare_records(vec![])
        .unwrap()
        .apply(&mut s, e)
        .unwrap();
    assert!(s.rigid_body(e).is_none());
    assert_eq!(s.take_physics_changes().len(), 1);
}
