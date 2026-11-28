use super::*;

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn authored_grip_interpolates_with_the_mesh_and_survives_a_cold_scene_load() {
    use engine_assets::rig::playback::AttachToJoint;
    use glam::{Mat4, Vec3};
    let folder = std::env::temp_dir().join(format!(
        "ube-joint-binding-{}",
        engine_assets::AssetId::random().unwrap()
    ));
    let mut scene = Scene::new();
    let worker = scene.spawn(Transform::default());
    // Keep the unattached prop clearly outside the camera. The renderer must apply the binding.
    let original = Transform::default().with_translation([40., 0., 0.]);
    let prop = scene.spawn(original);
    for (entity, model) in [
        (worker, "models/StreetWorker.glb"),
        (prop, "models/BoxTextured.glb"),
    ] {
        scene.set_model(
            entity,
            Some(engine_scene::ModelReference::new(model).unwrap()),
        );
    }
    let mut state = Animator::new(Playback::clip("Walk", PlaybackMode::Loop));
    state.hide_in_owner_first_person = true;
    scene.try_set_animator(worker, Some(state.clone())).unwrap();
    let grip = Mat4::from_scale_rotation_translation(
        Vec3::splat(0.25),
        glam::Quat::IDENTITY,
        Vec3::new(0.1, 0.15, 0.),
    );
    let binding = AttachToJoint {
        entity: scene.entity_ref(worker).unwrap(),
        joint: "Hand.R".into(),
        offset: engine_core::AffineTransform::new(grip.to_cols_array_2d()).unwrap(),
    };
    scene
        .try_set_joint_attachment(prop, Some(binding.clone()))
        .unwrap();
    let prop_id = scene.entity_ref(prop).unwrap();
    let replay_scene = scene.to_document().unwrap();
    let saves = SaveHandle::new();
    let mut host = open(scene, &folder, &saves);
    let root = engine_assets::AssetRoot::discover(Some(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets"),
    ))
    .unwrap();
    let rig = engine_assets::rig::load_animated_gltf(&root, "models/StreetWorker.glb").unwrap();
    let hand = rig.geometry().graph.node_named("Hand.R").unwrap();
    let step = crate::simulation::SIMULATION_STEP;
    let frame = rig.step_animator(&mut state, step.as_secs_f64()).unwrap();
    let sim = host.app.simulation.as_mut().unwrap();
    let outcome = sim.advance_with(step + step / 3, |dt, scene| {
        host.app.assets.step_characters(scene, dt, 1, true).unwrap();
        scene
            .try_set_local_transform(worker, Transform::default().with_translation([0.6, 0., 0.]))
            .unwrap();
    });
    assert_eq!(outcome.steps, 1);
    let alpha = sim.interpolation_alpha();
    assert!((alpha - 1. / 3.).abs() < 0.0001);
    host.app
        .assets
        .present_characters(sim.scene(), alpha, &mut host.gpu, true)
        .unwrap();
    let visible = host
        .app
        .assets
        .attached_models(sim.render_model_transforms(None, 0.));
    let actual =
        Mat4::from_cols_array_2d(&visible.iter().find(|m| m.entity == prop).unwrap().transform);
    let expected = Mat4::from_translation(Vec3::X * 0.6 * alpha)
        * frame.pose(&rig, alpha).unwrap().node_world(hand).unwrap()
        * grip;
    assert!(
        actual.abs_diff_eq(expected, 0.0001),
        "expected {expected:?}, got {actual:?}"
    );
    assert!(
        host.app
            .assets
            .attached_models(sim.render_model_transforms(Some(worker), 1.))
            .is_empty()
    );
    assert_eq!(sim.scene().local_transform(prop), Some(original));

    let id = saves.save("binding").unwrap();
    host.tick().unwrap();
    assert!(matches!(
        finish(&mut host, &saves, id),
        SaveOutcome::Saved { generation: 1, .. }
    ));
    let held = image(&mut host);
    host.app
        .simulation
        .as_mut()
        .unwrap()
        .scene_mut()
        .try_set_joint_attachment(prop, None)
        .unwrap();
    let hidden = image(&mut host);
    assert!(held != hidden);
    let scene = host.app.simulation.as_mut().unwrap().scene_mut();
    let mut bad = binding.clone();
    bad.joint = "missing-joint".into();
    scene.try_set_joint_attachment(prop, Some(bad)).unwrap();
    assert!(image(&mut host) == hidden);
    let scene = host.app.simulation.as_mut().unwrap().scene_mut();
    let absent = scene.spawn(Transform::default());
    let mut missing_owner = binding.clone();
    missing_owner.entity = scene.entity_ref(absent).unwrap();
    scene.despawn(absent);
    scene
        .try_set_joint_attachment(prop, Some(missing_owner))
        .unwrap();
    assert!(image(&mut host) == hidden);
    host.app
        .simulation
        .as_mut()
        .unwrap()
        .scene_mut()
        .try_set_joint_attachment(prop, Some(binding.clone()))
        .unwrap();
    assert!(image(&mut host) == held);
    host.shutdown().unwrap();
    let saves = SaveHandle::new();
    let mut cold = open(Scene::new(), &folder, &saves);
    let id = saves.load("binding").unwrap();
    cold.tick().unwrap();
    assert!(matches!(
        finish(&mut cold, &saves, id),
        SaveOutcome::Loaded { generation: 1, .. }
    ));
    let restored = prop_id.resolved(cold.scene()).unwrap();
    let (_, loaded) = cold
        .scene()
        .joint_attachments()
        .find(|(e, _)| *e == restored)
        .unwrap();
    assert_eq!(loaded, &binding);
    assert_eq!(cold.scene().local_transform(restored), Some(original));
    assert!(image(&mut cold) == held);
    // Nested animated equipment may itself have a socket. Create the intermediate
    // mesh last so entity iteration encounters the dependent prop first.
    let scene = cold.app.simulation.as_mut().unwrap().scene_mut();
    let second = scene.spawn(Transform::default());
    scene.set_model(
        second,
        Some(engine_scene::ModelReference::new("models/StreetWorker.glb").unwrap()),
    );
    let idle = Animator::new(Playback::clip("Idle", PlaybackMode::Loop));
    scene.try_set_animator(second, Some(idle.clone())).unwrap();
    scene
        .try_set_joint_attachment(second, Some(binding.clone()))
        .unwrap();
    let nested = AttachToJoint {
        entity: scene.entity_ref(second).unwrap(),
        ..binding.clone()
    };
    scene
        .try_set_joint_attachment(restored, Some(nested.clone()))
        .unwrap();
    cold.wait_ready(Duration::from_secs(30)).unwrap();
    image(&mut cold);
    let scene = cold.scene();
    let owner = binding.entity.resolved(scene).unwrap();
    let parent_pose = rig.animator_pose(scene.animator(owner).unwrap()).unwrap();
    let expected = Mat4::from_cols_array_2d(&scene.world_matrix(owner).unwrap())
        * parent_pose.node_world(hand).unwrap()
        * grip
        * rig.animator_pose(&idle).unwrap().node_world(hand).unwrap()
        * grip;
    let items = cold
        .app
        .assets
        .attached_models(cold.app.simulation.as_ref().unwrap().model_transforms());
    assert!(
        Mat4::from_cols_array_2d(
            &items
                .iter()
                .find(|m| m.entity == restored)
                .unwrap()
                .transform
        )
        .abs_diff_eq(expected, 0.0001)
    );
    cold.app
        .simulation
        .as_mut()
        .unwrap()
        .scene_mut()
        .try_set_joint_attachment(owner, Some(nested))
        .unwrap();
    let sim = cold.app.simulation.as_ref().unwrap();
    cold.app
        .assets
        .present_characters(sim.scene(), 1., &mut cold.gpu, true)
        .unwrap();
    assert!(
        cold.app
            .assets
            .attached_models(sim.model_transforms())
            .is_empty()
    );
    cold.shutdown().unwrap();
    attachment_replay::compare(&folder, &replay_scene, &prop_id);
    std::fs::remove_dir_all(folder).unwrap();
}
