use super::*;
use engine_scene::{RigidBody as Body, Transform};
fn rounded(shape: ColliderShape) -> (Scene, Entity) {
    let mut s = Scene::new();
    let e = s.spawn(Transform::default().with_translation([2., 0., 0.]));
    s.try_set_collider_shape(e, Some(shape)).unwrap();
    (s, e)
}
#[test]
fn sphere_queries_use_a_ball_rather_than_its_bounding_box() {
    let (s, e) = rounded(ColliderShape::Sphere { radius: 0.5 });
    let w = PhysicsWorld::from_scene(&s, [0., 10., 10.]);
    let hit = w
        .queries()
        .raycast([0.; 3], [1., 0., 0.], 5., Default::default())
        .unwrap()
        .unwrap();
    assert_eq!(hit.entity, s.entity_ref(e).unwrap());
    assert!((hit.distance - 1.5).abs() < 0.001);
    assert!(
        w.queries()
            .raycast([0., 0.49, 0.49], [1., 0., 0.], 5., Default::default())
            .unwrap()
            .is_none()
    );
    assert!(
        w.colliders[w.entity_colliders[&e]]
            .shape()
            .as_ball()
            .is_some()
    );
}
#[test]
fn rotated_capsule_has_actual_caps_and_survives_live_shape_changes_and_removal() {
    let (mut s, e) = rounded(ColliderShape::Capsule {
        radius: 0.25,
        half_height: 0.5,
    });
    s.try_set_local_transform(
        e,
        Transform::default()
            .with_translation([2., 0., 0.])
            .rotated_x(std::f32::consts::FRAC_PI_2),
    )
    .unwrap();
    let mut w = PhysicsWorld::from_scene(&s, [0., 10., 10.]);
    s.take_physics_changes();
    let handle = w.entity_colliders[&e];
    let hit = w
        .queries()
        .raycast([0., 0., 0.6], [1., 0., 0.], 5., Default::default())
        .unwrap()
        .unwrap();
    assert!((hit.distance - (2. - (0.25f32.powi(2) - 0.1f32.powi(2)).sqrt())).abs() < 0.001);
    assert!(w.colliders[handle].shape().as_capsule().is_some());
    s.try_set_collider_shape(e, Some(ColliderShape::Sphere { radius: 0.75 }))
        .unwrap();
    let changes = s.take_physics_changes();
    assert_eq!(w.sync(&s, changes).updated, 1);
    assert_eq!(w.entity_colliders[&e], handle);
    assert!(w.colliders[handle].shape().as_ball().is_some());
    s.set_collider(e, None);
    let changes = s.take_physics_changes();
    assert_eq!(w.sync(&s, changes).removed, 1);
    assert!(w.colliders.get(handle).is_none());
}
#[test]
fn sphere_and_capsule_bodies_fall_rest_reload_and_keep_real_geometry() {
    for (shape, height) in [
        (ColliderShape::Sphere { radius: 0.5 }, 0.5),
        (
            ColliderShape::Capsule {
                radius: 0.25,
                half_height: 0.5,
            },
            0.75,
        ),
    ] {
        let (mut s, e) = rounded(shape.clone());
        s.try_set_local_transform(e, Transform::default().with_translation([0., 3., 0.]))
            .unwrap();
        let floor = s.spawn(Transform::default().with_translation([0., -0.5, 0.]));
        s.set_collider(floor, Some(BoxCollider::new([10., 0.5, 10.]).unwrap()));
        s.try_set_rigid_body(e, Some(Body::default())).unwrap();
        let target = s.entity_ref(e).unwrap();
        let mut w = PhysicsWorld::from_scene(&s, [8., 2., 8.]);
        s.take_physics_changes();
        for _ in 0..240 {
            assert_eq!(
                w.step_dynamics(&mut s, Duration::from_nanos(16_666_667))
                    .unwrap()
                    .rejected,
                0
            );
        }
        assert!(
            (s.world_matrix(e).unwrap()[3][1] - height).abs() < 0.03,
            "{:?}",
            s.world_matrix(e)
        );
        let doc = s.to_document().unwrap();
        let restored = Scene::from_document(&doc).unwrap();
        let other = target.resolved(&restored).unwrap();
        assert_eq!(restored.collider_shape(other), Some(shape));
        let cold = PhysicsWorld::from_scene(&restored, [8., 2., 8.]);
        assert_eq!(cold.dynamic_body_count(), 1);
        assert_eq!(
            cold.queries()
                .raycast([0., 5., 0.], [0., -1., 0.], 10., Default::default())
                .unwrap()
                .unwrap()
                .entity,
            target
        );
    }
}
#[test]
fn compensating_box_scale_is_valid_when_physical_extents_are_safe() {
    let mut s = Scene::new();
    let parent = s.spawn(Transform::default().with_scale(10_000.));
    let e = s.spawn(Transform::default().with_scale(10_000.));
    s.set_parent(e, Some(parent)).unwrap();
    s.set_collider(e, Some(BoxCollider::new([0.000001; 3]).unwrap()));
    s.try_set_rigid_body(e, Some(Body::default())).unwrap();
    let w = PhysicsWorld::from_scene(&s, [200., 2., 200.]);
    assert_eq!(w.dynamic_body_count(), 1);
    assert!(
        w.colliders[w.entity_colliders[&e]]
            .shape()
            .as_cuboid()
            .is_some()
    );
}
