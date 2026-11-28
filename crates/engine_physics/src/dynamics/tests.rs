use super::*;
use engine_scene::{RigidBody as Definition, Transform};
const STEP: Duration = Duration::from_nanos(16_666_667);

#[test]
fn rejected_nested_body_publication_preserves_scene_motion_and_real_query_geometry() {
    let (mut s, parent) = fixture();
    s.try_set_local_transform(
        parent,
        Transform::default().with_translation([MAX_COORDINATE - 5., 3., 0.]),
    )
    .unwrap();
    s.try_set_rigid_body(
        parent,
        Some(Definition {
            gravity_scale: 0.,
            ..Default::default()
        }),
    )
    .unwrap();
    s.try_set_body_motion(
        parent,
        BodyMotion {
            linear_velocity: [20., 0., 0.],
            ..Default::default()
        },
    )
    .unwrap();
    let child = s.spawn(Transform::default().with_translation([4., 0., 0.]));
    s.set_collider(child, Some(BoxCollider::new([0.25; 3]).unwrap()));
    s.set_parent(child, Some(parent)).unwrap();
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
    let target = s.entity_ref(child).unwrap();
    let mut w = world(&mut s);
    for _ in 0..3 {
        let report = w.step_dynamics(&mut s, STEP).unwrap();
        assert_eq!(report.rejected, 2);
        assert_eq!(report.advanced, 0);
        assert_eq!(s.to_document().unwrap(), before);
        let hit = w
            .queries()
            .raycast(
                [MAX_COORDINATE - 1., 8., 0.],
                [0., -1., 0.],
                10.,
                Default::default(),
            )
            .unwrap()
            .unwrap();
        assert_eq!(hit.entity, target);
        assert!((hit.point[1] - 3.25).abs() < 0.01);
    }
    // Recovery changes only the intended velocity; there are no stale handles.
    s.try_set_body_motion(child, BodyMotion::default()).unwrap();
    let changes = s.take_physics_changes();
    w.sync(&s, changes);
    assert_eq!(w.step_dynamics(&mut s, STEP).unwrap().rejected, 0);
    assert!((s.world_matrix(child).unwrap()[3][0] - (MAX_COORDINATE - 1.)).abs() < 0.01);
}
fn fixture() -> (Scene, Entity) {
    let mut s = Scene::new();
    let floor = s.spawn(Transform::default().with_translation([0., -0.5, 0.]));
    s.set_collider(floor, Some(BoxCollider::new([30., 0.5, 30.]).unwrap()));
    let e = s.spawn(Transform::default().with_translation([0., 4., 0.]));
    s.set_collider(e, Some(BoxCollider::new([0.5; 3]).unwrap()));
    s.try_set_rigid_body(e, Some(Definition::default()))
        .unwrap();
    (s, e)
}
fn world(s: &mut Scene) -> PhysicsWorld {
    let w = PhysicsWorld::from_scene(s, [20., 2., 20.]);
    s.take_physics_changes();
    w
}
fn tick(w: &mut PhysicsWorld, s: &mut Scene) {
    let c = s.take_physics_changes();
    w.sync(s, c);
    assert_eq!(w.step_dynamics(s, STEP).unwrap().rejected, 0);
}
#[test]
fn real_dynamic_box_falls_rests_and_updates_scene_queries_and_sleep_state() {
    let (mut s, e) = fixture();
    let mut w = world(&mut s);
    let target = s.entity_ref(e).unwrap();
    assert_eq!(w.dynamic_body_count(), 1);
    for _ in 0..180 {
        tick(&mut w, &mut s);
    }
    let pos = s.world_matrix(e).unwrap()[3];
    assert!((pos[1] - 0.5).abs() < 0.02, "{pos:?}");
    assert!(s.body_motion(e).unwrap().linear_velocity[1].abs() < 0.05);
    let hit = w
        .queries()
        .raycast([0., 3., 0.], [0., -1., 0.], 5., Default::default())
        .unwrap()
        .unwrap();
    assert_eq!(hit.entity, target);
    assert!((hit.distance - 2.).abs() < 0.03);
    for _ in 0..180 {
        tick(&mut w, &mut s);
    }
    assert!(s.body_motion(e).unwrap().sleeping);
}
#[test]
fn mid_fall_saved_motion_restores_and_fresh_runs_are_deterministic() {
    let (mut a, e) = fixture();
    let target = a.entity_ref(e).unwrap();
    let mut wa = world(&mut a);
    for _ in 0..12 {
        tick(&mut wa, &mut a);
    }
    let saved = a.to_document().unwrap();
    let mut b = Scene::from_document(&saved).unwrap();
    let mut wb = world(&mut b);
    assert_eq!(b.to_document().unwrap(), saved);
    for _ in 0..12 {
        tick(&mut wa, &mut a);
        tick(&mut wb, &mut b);
        assert_eq!(a.to_document().unwrap(), b.to_document().unwrap());
    }
    assert_eq!(
        a.body_motion(e),
        b.body_motion(target.resolved(&b).unwrap())
    );
    let mut c = Scene::from_document(&saved).unwrap();
    let mut wc = world(&mut c);
    let mut d = Scene::from_document(&saved).unwrap();
    let mut wd = world(&mut d);
    for _ in 0..180 {
        tick(&mut wc, &mut c);
        tick(&mut wd, &mut d);
        assert_eq!(c.to_document().unwrap(), d.to_document().unwrap());
    }
}
#[test]
fn ten_body_stack_settles_without_losing_contact_pairs() {
    let (mut s, e) = fixture();
    s.try_set_local_transform(e, Transform::default().with_translation([0., 0.51, 0.]))
        .unwrap();
    let mut refs = vec![s.entity_ref(e).unwrap()];
    for i in 1..10 {
        let e = s.spawn(Transform::default().with_translation([0., 0.51 + i as f32 * 1.01, 0.]));
        s.set_collider(e, Some(BoxCollider::new([0.5; 3]).unwrap()));
        s.try_set_rigid_body(e, Some(Definition::default()))
            .unwrap();
        refs.push(s.entity_ref(e).unwrap());
    }
    let mut w = world(&mut s);
    for _ in 0..600 {
        tick(&mut w, &mut s);
    }
    for (i, r) in refs.iter().enumerate() {
        let e = r.resolved(&s).unwrap();
        let y = s.world_matrix(e).unwrap()[3][1];
        assert!((y - (0.5 + i as f32)).abs() < 0.2, "body {i}: {y}");
    }
}
#[test]
fn parented_body_writes_world_motion_to_local_and_kinematic_targets_are_real() {
    let (mut s, e) = fixture();
    let parent = s.spawn(
        Transform::default()
            .with_translation([2., 0., 3.])
            .with_scale(2.)
            .with_rotation_y(0.4),
    );
    s.set_parent_with_mode(e, Some(parent), engine_scene::KeepTransform::World)
        .unwrap();
    let mut w = world(&mut s);
    for _ in 0..30 {
        tick(&mut w, &mut s);
    }
    let world = s.world_matrix(e).unwrap();
    assert!(world[3][1] < 2.);
    assert!(s.local_transform(e).unwrap().translation[1] < 1.);
    s.try_set_rigid_body(
        e,
        Some(Definition {
            kind: BodyKind::KinematicPosition,
            ..Default::default()
        }),
    )
    .unwrap();
    s.try_set_world_matrix(
        e,
        Mat4::from_translation(glam::Vec3::new(4., 2., 0.)).to_cols_array_2d(),
    )
    .unwrap();
    tick(&mut w, &mut s);
    assert!((s.world_matrix(e).unwrap()[3][0] - 4.).abs() < 0.001);
    assert!((s.world_matrix(e).unwrap()[3][1] - 2.).abs() < 0.001);
    s.try_set_rigid_body(e, None).unwrap();
    let changes = s.take_physics_changes();
    w.sync(&s, changes);
    assert_eq!(w.dynamic_body_count(), 0);
    assert_eq!(w.bodies.len(), 0);
    assert_eq!(w.narrow_phase.contact_pairs().count(), 0);
    s.despawn(e);
    let changes = s.take_physics_changes();
    w.sync(&s, changes);
    assert_eq!(w.colliders.len(), 1);
}
#[test]
fn ccd_fast_box_does_not_cross_a_five_centimeter_wall() {
    let (mut s, e) = fixture();
    s.try_set_local_transform(e, Transform::default().with_translation([-2., 2., 0.]))
        .unwrap();
    s.try_set_rigid_body(
        e,
        Some(Definition {
            gravity_scale: 0.,
            ccd: true,
            ..Default::default()
        }),
    )
    .unwrap();
    s.try_set_body_motion(
        e,
        BodyMotion {
            linear_velocity: [300., 0., 0.],
            ..Default::default()
        },
    )
    .unwrap();
    let wall = s.spawn(Transform::default().with_translation([0., 2., 0.]));
    s.set_collider(wall, Some(BoxCollider::new([0.025, 3., 3.]).unwrap()));
    let mut w = world(&mut s);
    for _ in 0..8 {
        tick(&mut w, &mut s);
    }
    let x = s.world_matrix(e).unwrap()[3][0];
    assert!(x < 0., "tunneled through wall: {x}");
}
