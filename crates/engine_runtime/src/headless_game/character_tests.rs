use super::*;
use crate::save_control::{SaveHandle, SaveOutcome};
use engine_assets::rig::playback::{Animator, Playback, PlaybackMode};
use std::path::{Path, PathBuf};
mod attachment_replay;
mod camera_fade;
#[cfg(feature = "asset-tools")]
mod clip_markers;
mod joint_binding;
mod root_motion;

fn spawn_test_actor(scene: &mut Scene) -> engine_scene::Entity {
    use engine_scene::{
        ActorDefinition, BodyKind, CollisionLayers, CollisionProfile, LayerMask, RigidBody,
    };
    let actor = scene.spawn(Transform::default().with_translation([0., 1., 0.]));
    let definition = ActorDefinition::default();
    scene
        .try_set_collider_shape(actor, Some(definition.collider(PlayerStance::Standing)))
        .unwrap();
    scene
        .try_set_rigid_body(
            actor,
            Some(RigidBody {
                kind: BodyKind::KinematicPosition,
                gravity_scale: 0.,
                ..Default::default()
            }),
        )
        .unwrap();
    scene
        .set_collision_profile(
            actor,
            CollisionProfile {
                layers: CollisionLayers {
                    member: LayerMask::PLAYER,
                    collides_with: LayerMask::ALL,
                },
                ..Default::default()
            },
        )
        .unwrap();
    scene.try_set_actor(actor, Some(definition)).unwrap();
    actor
}

fn open(scene: Scene, folder: &Path, saves: &SaveHandle) -> GameHost {
    open_with(scene, folder, saves, |config| config)
}

fn open_with(
    scene: Scene,
    folder: &Path,
    saves: &SaveHandle,
    configure: impl FnOnce(AppConfig) -> AppConfig,
) -> GameHost {
    std::fs::create_dir_all(folder).unwrap();
    let config = AppConfig::new("Street worker session")
        .with_identity("UBEAcceptance", "AnimatedSession")
        .unwrap()
        .with_asset_root(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets"))
        .with_user_data_base(folder)
        .with_asset_server_config(engine_assets::AssetServerConfig {
            development_cook_cache: cfg!(feature = "development-cook")
                .then(|| folder.join("cook-cache")),
            ..Default::default()
        })
        .without_audio()
        .with_scene(scene)
        .with_save_control(saves.clone(), "1");
    let mut host = GameHost::new(configure(config), [0., 3., 4.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    host
}

fn image(host: &mut GameHost) -> Vec<u8> {
    let frame = host
        .capture_view([0., 1.1, 3.4], [0., 0.85, 0.], 320, 200)
        .unwrap();
    assert!(frame.triangles > 100);
    frame.rgba8
}

fn finish(host: &mut GameHost, saves: &SaveHandle, id: u64) -> SaveOutcome {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        host.poll().unwrap();
        if let Some(event) = saves.poll().unwrap().pop() {
            assert_eq!(event.request_id, id);
            return event.result.unwrap();
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct HeldProp {
    worker: engine_scene::EntityRef,
    prop: engine_scene::EntityRef,
    grip: engine_core::AffineTransform,
}

impl GamePlugin for HeldProp {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        let worker = self.worker.resolved(ctx.scene()).unwrap();
        let matrix = ctx
            .assets()
            .attachment_world(ctx.scene(), worker, "Hand.R", self.grip)
            .unwrap();
        ctx.set_world_matrix(&self.prop, matrix).unwrap();
        Some(GameFeedback::default())
    }
    fn save_state(&self) -> Result<save_runtime::GameSaveState, String> {
        Ok(save_runtime::GameSaveState {
            version: 1,
            bytes: serde_json::to_vec(self).map_err(|e| e.to_string())?,
        })
    }
}

struct HeldPropFactory;
impl save_runtime::GameSaveFactory for HeldPropFactory {
    fn prepare(
        &self,
        state: &save_runtime::GameSaveState,
        scene: &Scene,
        _: &SessionState,
    ) -> Result<Box<dyn GamePlugin>, String> {
        let game: HeldProp = serde_json::from_slice(&state.bytes).map_err(|e| e.to_string())?;
        if state.version != 1
            || game.worker.resolved(scene).is_none()
            || game.prop.resolved(scene).is_none()
        {
            return Err("invalid held prop binding".into());
        }
        Ok(Box::new(game))
    }
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn hand_held_prop_moves_with_the_animated_joint_and_restores_its_rendered_pose() {
    use glam::{Mat4, Quat, Vec3};
    let folder = std::env::temp_dir().join(format!(
        "ube-held-prop-{}",
        engine_assets::AssetId::random().unwrap()
    ));
    let mut scene = Scene::new();
    let worker = scene.spawn(Transform::default().with_rotation_y(0.35));
    let prop = scene.spawn(Transform::default());
    for (entity, path) in [
        (worker, "models/StreetWorker.glb"),
        (prop, "models/BoxTextured.glb"),
    ] {
        scene.set_model(
            entity,
            Some(engine_scene::ModelReference::new(path).unwrap()),
        );
    }
    scene
        .try_set_animator(
            worker,
            Some(Animator::new(Playback::clip("Walk", PlaybackMode::Loop))),
        )
        .unwrap();
    let worker = scene.entity_ref(worker).unwrap();
    let prop = scene.entity_ref(prop).unwrap();
    // The shipped rig has metre-scale joints. Place the prop to one side of the palm.
    let grip = Mat4::from_scale_rotation_translation(
        Vec3::new(0.2, 0.3, 0.2),
        Quat::from_rotation_z(0.3),
        Vec3::new(0.1, 0.15, 0.),
    );
    let game = HeldProp {
        worker: worker.clone(),
        prop: prop.clone(),
        grip: engine_core::AffineTransform::new(grip.to_cols_array_2d()).unwrap(),
    };
    let saves = SaveHandle::new();
    let mut host = open_with(scene, &folder, &saves, |c| {
        c.with_game_plugin(game).with_save_factory(HeldPropFactory)
    });
    let root = engine_assets::AssetRoot::discover(Some(
        &PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets"),
    ))
    .unwrap();
    let rig = engine_assets::rig::load_animated_gltf(&root, "models/StreetWorker.glb").unwrap();
    let hand = rig.geometry().graph.node_named("Hand.R").unwrap();
    let verify = |host: &GameHost| {
        let scene = host.scene();
        let entity = worker.resolved(scene).unwrap();
        let rig_pose = rig.animator_pose(scene.animator(entity).unwrap()).unwrap();
        let world = Mat4::from_cols_array_2d(&scene.world_matrix(entity).unwrap())
            * rig_pose.node_world(hand).unwrap()
            * grip;
        let prop_world =
            Mat4::from_cols_array_2d(&scene.world_matrix(prop.resolved(scene).unwrap()).unwrap());
        assert!(
            world.abs_diff_eq(prop_world, 0.0001),
            "expected {world:?}, got {prop_world:?}"
        );
        prop_world
    };
    host.tick().unwrap();
    let first = verify(&host);
    for _ in 0..10 {
        host.tick().unwrap();
    }
    let id = saves.save("held-prop").unwrap();
    host.tick().unwrap();
    assert!(matches!(
        finish(&mut host, &saves, id),
        SaveOutcome::Saved { generation: 1, .. }
    ));
    let saved = verify(&host);
    assert!(!saved.abs_diff_eq(first, 0.001));
    let saved_image = image(&mut host);
    // Hide only the prop for a frame to prove the attachment actually contributed pixels.
    let prop_entity = prop.resolved(host.scene()).unwrap();
    let scene = host.app.simulation.as_mut().unwrap().scene_mut();
    let attached = scene.local_transform(prop_entity).unwrap();
    scene
        .try_set_local_transform(prop_entity, attached.with_translation([50., 2., 0.]))
        .unwrap();
    let without_prop = image(&mut host);
    assert!(
        without_prop != saved_image,
        "held prop did not appear in the capture"
    );
    host.app
        .simulation
        .as_mut()
        .unwrap()
        .scene_mut()
        .try_set_local_transform(prop_entity, attached)
        .unwrap();
    for _ in 0..10 {
        host.tick().unwrap();
    }
    let later = verify(&host);
    let later_image = image(&mut host);
    if let Some(dir) = std::env::var_os("UBE_ATTACHMENT_EVIDENCE") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, pixels) in [
            ("held", &saved_image),
            ("without-prop", &without_prop),
            ("later", &later_image),
        ] {
            image::save_buffer(
                dir.join(format!("{name}.png")),
                pixels,
                320,
                200,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }
    host.shutdown().unwrap();
    let saves = SaveHandle::new();
    struct Bootstrap;
    impl GamePlugin for Bootstrap {}
    let mut fresh = open_with(Scene::new(), &folder, &saves, |c| {
        c.with_game_plugin(Bootstrap)
            .with_save_factory(HeldPropFactory)
    });
    let id = saves.load("held-prop").unwrap();
    fresh.tick().unwrap();
    assert!(matches!(
        finish(&mut fresh, &saves, id),
        SaveOutcome::Loaded { generation: 1, .. }
    ));
    assert_eq!(verify(&fresh), saved);
    assert!(image(&mut fresh) == saved_image);
    for _ in 0..10 {
        fresh.tick().unwrap();
    }
    assert_eq!(verify(&fresh), later);
    assert!(image(&mut fresh) == later_image);
    fresh.shutdown().unwrap();
    std::fs::remove_dir_all(folder).unwrap();
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn two_scene_animators_tick_and_restore_exact_pixels_through_the_game_host() {
    let folder = std::env::temp_dir().join(format!(
        "ube-animated-session-{}",
        engine_assets::AssetId::random().unwrap()
    ));
    let mut scene = Scene::new();
    let mut ids = Vec::new();
    for (x, clip) in [(-0.65, "Walk"), (0.65, "Idle")] {
        let entity = scene.spawn(Transform::default().with_translation([x, 0., 0.]));
        scene.set_model(
            entity,
            Some(engine_scene::ModelReference::new("models/StreetWorker.glb").unwrap()),
        );
        let mut state = Animator::new(Playback::clip(clip, PlaybackMode::Loop));
        if clip == "Walk" {
            state
                .crossfade(Playback::clip("Run", PlaybackMode::Loop), 0.65)
                .unwrap();
        } else {
            state.current.rate = 0.;
        }
        scene.try_set_animator(entity, Some(state)).unwrap();
        ids.push(scene.entity_ref(entity).unwrap());
    }
    let saves = SaveHandle::new();
    let mut host = open(scene, &folder, &saves);
    let original = image(&mut host);
    for _ in 0..10 {
        host.tick().unwrap();
    }
    let id = saves.save("actors").unwrap();
    host.tick().unwrap();
    assert!(matches!(
        finish(&mut host, &saves, id),
        SaveOutcome::Saved { generation: 1, .. }
    ));
    let saved = image(&mut host);
    assert!(original != saved);
    let after = |host: &GameHost| {
        ids.iter()
            .map(|id| {
                host.scene()
                    .animator(id.resolved(host.scene()).unwrap())
                    .unwrap()
                    .clone()
            })
            .collect::<Vec<_>>()
    };
    let saved_state = after(&host);
    assert!(saved_state[0].fade.is_some() && saved_state[0].current.phase > 0.);
    assert_eq!(saved_state[1].current.phase, 0.);
    for _ in 0..12 {
        host.tick().unwrap();
    }
    let later = image(&mut host);
    let later_state = after(&host);
    assert!(later != saved);
    host.shutdown().unwrap();
    let saves = SaveHandle::new();
    let mut restored = open(Scene::new(), &folder, &saves);
    let id = saves.load("actors").unwrap();
    restored.tick().unwrap();
    assert!(matches!(
        finish(&mut restored, &saves, id),
        SaveOutcome::Loaded { generation: 1, .. }
    ));
    assert_eq!(after(&restored), saved_state);
    assert!(image(&mut restored) == saved);
    for _ in 0..12 {
        restored.tick().unwrap();
    }
    assert_eq!(after(&restored), later_state);
    assert!(image(&mut restored) == later);
    // A bad clip introduced during ordinary live gameplay preserves the last
    // pose on that actor. A sibling still advances and can signal completion.
    let a = ids[0].resolved(restored.scene()).unwrap();
    let b = ids[1].resolved(restored.scene()).unwrap();
    let old_index = restored.app.assets.render_index(b);
    let sim = restored.app.simulation.as_mut().unwrap();
    let mut terminal = Playback::clip("Attack", PlaybackMode::Once);
    terminal.phase = 0.999;
    sim.scene_mut()
        .try_set_animator(a, Some(Animator::new(terminal)))
        .unwrap();
    sim.scene_mut()
        .try_set_animator(
            b,
            Some(Animator::new(Playback::clip("Absent", PlaybackMode::Loop))),
        )
        .unwrap();
    let events = restored
        .app
        .assets
        .step_characters(
            sim.scene_mut(),
            Duration::from_secs_f64(1. / 60.),
            50,
            false,
        )
        .unwrap();
    assert!(
        matches!(events.as_slice(), [GameEvent::AnimationCompleted {entity,tick:50,..}] if entity == &ids[0])
    );
    assert!(
        restored
            .app
            .assets
            .step_characters(
                sim.scene_mut(),
                Duration::from_secs_f64(1. / 60.),
                51,
                false
            )
            .unwrap()
            .is_empty()
    );
    restored
        .app
        .assets
        .present_characters(sim.scene(), 1., &mut restored.gpu, false)
        .unwrap();
    assert_eq!(old_index, restored.app.assets.render_index(b));
    assert_eq!(sim.scene().animator(b).unwrap().current.phase, 0.);
    assert!(
        restored
            .app
            .assets
            .live
            .scene_ready(sim.scene(), &restored.app.assets.server)
            .is_err()
    );
    restored.shutdown().unwrap();
    std::fs::remove_dir_all(folder).unwrap();
}
