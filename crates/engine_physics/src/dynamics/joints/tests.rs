use super::*;
use engine_scene::{HingeMotor, RigidBody as Definition, Transform};
const STEP: Duration = Duration::from_nanos(16_666_667);
fn fixture() -> (Scene, Entity, Entity, Entity, PhysicsWorld) {
    let mut scene = Scene::new();
    let fixed = scene.spawn(Transform::default().with_translation([0., 4., 0.]));
    let moving = scene.spawn(Transform::default().with_translation([1., 4., 0.]));
    for (entity, kind, size) in [
        (fixed, BodyKind::Static, 0.1),
        (moving, BodyKind::Dynamic, 0.5),
    ] {
        scene
            .try_set_collider(entity, Some(BoxCollider::new([size; 3]).unwrap()))
            .unwrap();
        scene
            .try_set_rigid_body(
                entity,
                Some(Definition {
                    kind,
                    gravity_scale: 0.,
                    ..Default::default()
                }),
            )
            .unwrap();
    }
    let owner = scene.spawn(Transform::default());
    let world = PhysicsWorld::from_scene(&scene, [20., 10., 20.]);
    scene.take_physics_changes();
    (scene, fixed, moving, owner, world)
}
fn sync(world: &mut PhysicsWorld, scene: &mut Scene) {
    let changes = scene.take_physics_changes();
    world.sync(scene, changes);
}
fn fixed(scene: &Scene, a: Entity, b: Entity) -> JointDefinition {
    let mut joint =
        JointDefinition::fixed(scene.entity_ref(a).unwrap(), scene.entity_ref(b).unwrap());
    joint.frame_a.anchor = [1., 0., 0.];
    joint
}
fn tick(world: &mut PhysicsWorld, scene: &mut Scene) {
    sync(world, scene);
    let result = world.step_dynamics(scene, STEP).unwrap();
    assert_eq!(result.rejected, 0);
}
fn yaw(scene: &Scene, entity: Entity) -> f32 {
    let m = scene.world_matrix(entity).unwrap();
    m[2][0].atan2(m[0][0])
}
#[test]
fn fixed_joint_holds_real_dynamic_motion_and_reuses_its_native_constraint() {
    let (mut s, a, b, owner, mut w) = fixture();
    s.try_set_joint(owner, Some(fixed(&s, a, b))).unwrap();
    sync(&mut w, &mut s);
    assert_eq!(
        w.joint_stats(),
        JointStats {
            active: 1,
            suspended: 0
        }
    );
    assert_eq!(w.moving_body_count(), 1);
    let handle = w.dynamics.joints.active[&owner].handle;
    let target = s.entity_ref(b).unwrap();
    w.apply_body_command(
        &mut s,
        &target,
        BodyCommand::Impulse {
            vector: [5., 3., 0.],
            point: None,
        },
    )
    .unwrap();
    for _ in 0..240 {
        tick(&mut w, &mut s);
    }
    let p = s.world_matrix(b).unwrap()[3];
    assert!((p[0] - 1.).abs() < 0.02 && (p[1] - 4.).abs() < 0.02);
    assert_eq!(w.dynamics.joints.active[&owner].handle, handle);
    assert_eq!(
        w.joint_status(&s, &s.entity_ref(owner).unwrap()),
        Some(JointStatus::Active)
    );
}
#[test]
fn hinge_motor_reaches_its_angle_and_both_real_limits_resist_impulses() {
    let (mut s, a, b, owner, mut w) = fixture();
    let mut joint = JointDefinition::fixed(s.entity_ref(a).unwrap(), s.entity_ref(b).unwrap());
    let axis = glam::Quat::from_rotation_z(std::f32::consts::FRAC_PI_2).to_array();
    joint.frame_a.rotation = axis;
    joint.frame_b.rotation = axis;
    joint.frame_b.anchor = [-1., 0., 0.];
    joint.kind = JointKind::Hinge {
        limits: Some([-0.8, 0.8]),
        motor: Some(HingeMotor {
            target_angle: 0.6,
            stiffness: 40.,
            damping: 10.,
            max_torque: 20.,
            ..Default::default()
        }),
    };
    s.try_set_joint(owner, Some(joint.clone())).unwrap();
    for _ in 0..240 {
        tick(&mut w, &mut s);
        assert!(yaw(&s, b).abs() < 0.86);
    }
    assert!(
        (yaw(&s, b) - 0.6).abs() < 0.05,
        "motor angle {}",
        yaw(&s, b)
    );
    let p = s.world_matrix(b).unwrap()[3];
    assert!((p[0] - 0.6f32.cos()).abs() < 0.05 && (p[2] + 0.6f32.sin()).abs() < 0.05);
    joint.kind = JointKind::Hinge {
        limits: Some([-0.8, 0.8]),
        motor: None,
    };
    s.try_set_joint(owner, Some(joint)).unwrap();
    sync(&mut w, &mut s);
    let target = s.entity_ref(b).unwrap();
    for direction in [3., -6.] {
        w.apply_body_command(
            &mut s,
            &target,
            BodyCommand::TorqueImpulse([0., direction, 0.]),
        )
        .unwrap();
        for _ in 0..180 {
            tick(&mut w, &mut s);
            assert!(yaw(&s, b).abs() < 0.86, "limit angle {}", yaw(&s, b));
        }
    }
}
#[test]
fn endpoint_despawn_slot_reuse_and_saved_orphan_intent_never_retarget_a_joint() {
    let (mut s, a, b, owner, mut w) = fixture();
    s.try_set_joint(owner, Some(fixed(&s, a, b))).unwrap();
    sync(&mut w, &mut s);
    let old = s.entity_ref(b).unwrap();
    s.despawn_recursive(b);
    sync(&mut w, &mut s);
    assert_eq!(
        w.joint_stats(),
        JointStats {
            active: 0,
            suspended: 1
        }
    );
    let replacement = s.spawn(Transform::default().with_translation([1., 4., 0.]));
    assert_eq!(replacement.index(), b.index());
    s.try_set_collider(replacement, Some(BoxCollider::new([0.5; 3]).unwrap()))
        .unwrap();
    s.try_set_rigid_body(replacement, Some(Definition::default()))
        .unwrap();
    sync(&mut w, &mut s);
    assert!(old.resolved(&s).is_none());
    assert_eq!(w.joint_stats().active, 0);
    let document = s.to_document().unwrap();
    let restored = Scene::from_document(&document).unwrap();
    let cold = PhysicsWorld::from_scene(&restored, [20., 10., 20.]);
    assert_eq!(
        cold.joint_stats(),
        JointStats {
            active: 0,
            suspended: 1
        }
    );
    assert!(matches!(
        cold.joint_status(&restored, &s.entity_ref(owner).unwrap()),
        Some(JointStatus::Suspended { .. })
    ));
}
#[test]
fn body_mode_changes_joint_removal_and_fresh_scene_restore_own_native_lifetimes() {
    let (mut s, a, b, owner, mut w) = fixture();
    let definition = fixed(&s, a, b);
    s.try_set_joint(owner, Some(definition.clone())).unwrap();
    sync(&mut w, &mut s);
    s.try_set_rigid_body(
        b,
        Some(Definition {
            kind: BodyKind::Static,
            ..Default::default()
        }),
    )
    .unwrap();
    sync(&mut w, &mut s);
    assert_eq!(
        w.joint_stats(),
        JointStats {
            active: 0,
            suspended: 1
        }
    );
    assert_eq!(w.moving_body_count(), 0);
    s.try_set_rigid_body(
        b,
        Some(Definition {
            gravity_scale: 0.,
            ..Default::default()
        }),
    )
    .unwrap();
    sync(&mut w, &mut s);
    assert_eq!(
        w.joint_stats(),
        JointStats {
            active: 1,
            suspended: 0
        }
    );
    let snapshot = s.to_document().unwrap();
    let restored = Scene::from_document(&snapshot).unwrap();
    let mut cold = PhysicsWorld::from_scene(&restored, [20., 10., 20.]);
    assert_eq!(cold.joint_stats().active, 1);
    assert_eq!(restored.to_document().unwrap(), snapshot);
    cold.replace_scene_collision(&restored);
    assert_eq!(cold.joint_stats().active, 1);
    s.try_set_joint(owner, None).unwrap();
    sync(&mut w, &mut s);
    assert_eq!(w.joint_stats(), JointStats::default());
    let target = s.entity_ref(b).unwrap();
    w.apply_body_command(
        &mut s,
        &target,
        BodyCommand::Impulse {
            vector: [2., 0., 0.],
            point: None,
        },
    )
    .unwrap();
    for _ in 0..30 {
        tick(&mut w, &mut s);
    }
    assert!(s.world_matrix(b).unwrap()[3][0] > 1.5);
}

#[test]
fn mode_changes_cancel_pending_forces_before_a_later_dynamic_step() {
    let (mut scene, _, moving, _, mut world) = fixture();
    let target = scene.entity_ref(moving).unwrap();
    world
        .apply_body_command(
            &mut scene,
            &target,
            BodyCommand::Force {
                vector: [12., 0., 0.],
                point: None,
            },
        )
        .unwrap();
    scene
        .try_set_rigid_body(
            moving,
            Some(Definition {
                kind: BodyKind::Static,
                gravity_scale: 0.,
                ..Default::default()
            }),
        )
        .unwrap();
    sync(&mut world, &mut scene);
    world.step_dynamics(&mut scene, STEP).unwrap();
    scene
        .try_set_rigid_body(
            moving,
            Some(Definition {
                gravity_scale: 0.,
                ..Default::default()
            }),
        )
        .unwrap();
    sync(&mut world, &mut scene);
    world.step_dynamics(&mut scene, STEP).unwrap();
    assert_eq!(
        scene.body_motion(moving).unwrap().linear_velocity,
        [0.; 3],
        "a force from the previous body mode resurfaced"
    );
}

#[test]
fn kinematic_anchor_motion_and_static_teleport_keep_the_fixed_constraint_attached() {
    let (mut scene, a, b, owner, mut world) = fixture();
    scene
        .try_set_joint(owner, Some(fixed(&scene, a, b)))
        .unwrap();
    scene
        .try_set_rigid_body(
            a,
            Some(Definition {
                kind: BodyKind::KinematicPosition,
                gravity_scale: 0.,
                ..Default::default()
            }),
        )
        .unwrap();
    for i in 1..=120 {
        scene
            .try_set_local_transform(
                a,
                Transform::default().with_translation([i as f32 / 60., 4., 0.]),
            )
            .unwrap();
        tick(&mut world, &mut scene);
    }
    assert!((scene.world_matrix(b).unwrap()[3][0] - 3.).abs() < 0.03);
    assert_eq!(world.moving_body_count(), 2);
    scene
        .try_set_rigid_body(
            a,
            Some(Definition {
                kind: BodyKind::Static,
                ..Default::default()
            }),
        )
        .unwrap();
    sync(&mut world, &mut scene);
    let anchor = scene.entity_ref(a).unwrap();
    world
        .apply_body_command(
            &mut scene,
            &anchor,
            BodyCommand::Teleport {
                position: [4., 4., 0.],
                rotation: [0., 0., 0., 1.],
                reset_velocity: true,
            },
        )
        .unwrap();
    for _ in 0..180 {
        tick(&mut world, &mut scene);
    }
    assert!((scene.world_matrix(b).unwrap()[3][0] - 5.).abs() < 0.03);
    assert_eq!(world.joint_stats().active, 1);
    assert_eq!(world.moving_body_count(), 1);
}

#[test]
fn rotated_static_cooked_geometry_keeps_joint_frames_in_scene_body_orientation() {
    use engine_assets::{
        CollisionCookMode,
        model_codec::{ModelCookOptions, decode_model, encode_model},
    };
    use engine_scene::{
        CookedMeshKind, MeshColliderReference, MeshColliderSelection, ModelNodeSelector,
    };
    let (mut scene, a, b, owner, mut world) = fixture();
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/models/BoxTextured.glb");
    let model = engine_assets::load_static_gltf(source).unwrap();
    let bytes = encode_model(
        model,
        ModelCookOptions {
            collision: CollisionCookMode::Both,
            ..Default::default()
        },
        4 * 1024 * 1024,
    )
    .unwrap();
    let model = decode_model(&bytes, 4 * 1024 * 1024).unwrap().model;
    let selection = MeshColliderSelection {
        node: ModelNodeSelector::SourceIndex(1),
        primitive: 0,
        kind: CookedMeshKind::TriangleMesh,
    };
    let prepared =
        std::sync::Arc::new(PreparedMeshCollider::from_model(&model, &selection).unwrap());
    scene
        .try_set_resolved_mesh_collider(
            a,
            MeshColliderReference::new("cooked.ubem", selection).unwrap(),
            prepared,
        )
        .unwrap();
    scene
        .try_set_local_transform(
            a,
            Transform::default()
                .with_translation([0., 4., 0.])
                .with_rotation_y(0.5),
        )
        .unwrap();
    scene
        .try_set_local_transform(
            b,
            Transform::default()
                .with_translation([0.5f32.cos(), 4., -0.5f32.sin()])
                .with_rotation_y(0.5),
        )
        .unwrap();
    scene
        .try_set_joint(owner, Some(fixed(&scene, a, b)))
        .unwrap();
    sync(&mut world, &mut scene);
    let target = scene.entity_ref(b).unwrap();
    world
        .apply_body_command(
            &mut scene,
            &target,
            BodyCommand::Impulse {
                vector: [3., 2., 1.],
                point: None,
            },
        )
        .unwrap();
    for _ in 0..120 {
        tick(&mut world, &mut scene);
    }
    let p = scene.world_matrix(b).unwrap()[3];
    assert!((p[0] - 0.5f32.cos()).abs() < 0.02 && (p[2] + 0.5f32.sin()).abs() < 0.02);
    assert!((yaw(&scene, b) - 0.5).abs() < 0.02);
}
