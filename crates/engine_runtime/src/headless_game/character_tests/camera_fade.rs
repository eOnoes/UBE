use super::*;
use engine_assets::rig::playback::AttachToJoint;
use engine_scene::{BoxCollider, ModelReference};
use glam::{Mat4, Quat, Vec3};

const W: u32 = 480;
const H: u32 = 320;
const BAYER: [usize; 16] = [0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5];
fn threshold_index(i: usize) -> usize {
    let [x, y] = [i % W as usize, i / W as usize];
    BAYER[(y % 4) * 4 + x % 4]
}
fn pixels(
    host: &mut GameHost,
    camera: engine_render::Camera,
    owner: engine_scene::Entity,
) -> Vec<u8> {
    host.capture_camera_with_lines(&camera, W, H, &[], Some(owner))
        .unwrap()
        .rgba8
}
fn different(a: &[u8], b: &[u8]) -> usize {
    a.as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .filter(|(a, b)| a != b)
        .count()
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn wall_fades_the_camera_subject_and_grip_at_the_same_screen_pixels() {
    let data = std::env::temp_dir().join(format!(
        "ube-subject-fade-{}",
        engine_assets::AssetId::random().unwrap()
    ));
    let mut scene = Scene::new();
    let actor = spawn_test_actor(&mut scene);
    let id = scene.entity_ref(actor).unwrap();
    let floor = scene.spawn(Transform::default().with_translation([0., -0.5, 0.]));
    scene
        .try_set_collider(floor, Some(BoxCollider::new([10., 0.5, 10.]).unwrap()))
        .unwrap();
    let wall = scene.spawn(Transform::default().with_translation([0., 2., 2.]));
    scene
        .try_set_collider(wall, Some(BoxCollider::new([4., 2., 0.1]).unwrap()))
        .unwrap();
    let mesh = scene.spawn(Transform::default().with_translation([0., -0.9, 0.]));
    scene.set_parent(mesh, Some(actor)).unwrap();
    let npc = scene.spawn(Transform::default().with_translation([0.84, 0., -2.]));
    for e in [mesh, npc] {
        scene.set_model(
            e,
            Some(ModelReference::new("models/StreetWorker.glb").unwrap()),
        );
        let mut animator = Animator::new(Playback::clip("Idle", PlaybackMode::Loop));
        animator.hide_in_owner_first_person = true;
        scene.try_set_animator(e, Some(animator)).unwrap();
    }
    let prop = scene.spawn(Transform::default().with_translation([40., 0., 0.]));
    scene.set_model(
        prop,
        Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
    );
    let grip = AttachToJoint {
        entity: scene.entity_ref(mesh).unwrap(),
        joint: "Hand.R".into(),
        offset: engine_core::AffineTransform::new(
            Mat4::from_scale_rotation_translation(
                Vec3::splat(0.4),
                Quat::IDENTITY,
                Vec3::new(0.1, 0.15, 0.),
            )
            .to_cols_array_2d(),
        )
        .unwrap(),
    };
    scene.try_set_joint_attachment(prop, Some(grip)).unwrap();
    let baseline = scene.to_document().unwrap();
    let saves = SaveHandle::new();
    let mut host = open_with(scene, &data, &saves, |c| {
        c.with_camera_mode(CameraMode::ThirdPerson)
            .with_camera_config(engine_core::CameraConfig {
                collision: engine_core::CameraCollisionConfig {
                    fade_start: 3.2,
                    fade_end: 0.4,
                    ..Default::default()
                },
                ..Default::default()
            })
    });
    host.tick().unwrap();
    let world = host.app.simulation.as_ref().unwrap().scene();
    host.app
        .physics
        .as_mut()
        .unwrap()
        .select_player_actor(world, Some(id.clone()))
        .unwrap();
    for _ in 0..8 {
        host.tick().unwrap();
    }
    let aspect = W as f32 / H as f32;
    let camera = host
        .app
        .camera_controller
        .authoritative_camera_obstructed(host.app.physics.as_ref().unwrap(), aspect)
        .unwrap();
    let coverage = 1. - camera.subject_fade();
    assert!(
        (0.1..0.9).contains(&coverage),
        "wall must cause partial fade: {coverage}"
    );
    let actual = host.capture(W, H).unwrap().rgba8;
    let solid = pixels(&mut host, camera.with_subject_fade(0.), actor);
    let hidden = pixels(&mut host, camera.with_subject_fade(1.), actor);
    let changed = different(&solid, &hidden);
    assert!(changed > 1000, "expected visible owner and grip: {changed}");
    for (i, px) in actual.as_chunks::<4>().0.iter().enumerate() {
        let threshold = (threshold_index(i) as f32 + 0.5) / 16.;
        let expected = if coverage >= threshold {
            &solid
        } else {
            &hidden
        };
        assert_eq!(px, &expected.as_chunks::<4>().0[i], "coverage at pixel {i}");
    }
    let sim = host.app.simulation.as_mut().unwrap();
    sim.scene_mut()
        .try_set_joint_attachment(prop, None)
        .unwrap();
    let no_grip = pixels(&mut host, camera.with_subject_fade(0.), actor);
    let partial_no_grip = host.capture(W, H).unwrap().rgba8;
    let grip_pixels = different(&solid, &no_grip);
    let partial_grip = different(&actual, &partial_no_grip);
    assert!(
        partial_grip > 10 && partial_grip < grip_pixels,
        "grip {partial_grip}/{grip_pixels}"
    );
    assert_eq!(
        different(
            &hidden,
            &pixels(&mut host, camera.with_subject_fade(1.), actor)
        ),
        0
    );
    host.app
        .simulation
        .as_mut()
        .unwrap()
        .scene_mut()
        .despawn(npc);
    host.wait_ready(Duration::from_secs(30)).unwrap();
    let no_npc = pixels(&mut host, camera.with_subject_fade(1.), actor);
    let npc_pixels = different(&hidden, &no_npc);
    assert!(npc_pixels > 250, "NPC must remain visible: {npc_pixels}");
    if let Some(dir) = std::env::var_os("UBE_CAMERA_FADE_EVIDENCE") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, image) in [
            ("solid", solid),
            ("obstructed", actual),
            ("hidden", hidden),
            ("obstructed-without-grip", partial_no_grip),
        ] {
            image::save_buffer(
                dir.join(format!("{name}.png")),
                &image,
                W,
                H,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
    }
    eprintln!(
        "coverage={coverage} subject_pixels={changed} grip_pixels={grip_pixels} partial_grip_pixels={partial_grip} npc_pixels={npc_pixels}"
    );
    host.shutdown().unwrap();
    verify_replay(&data, &baseline, &id);
    std::fs::remove_dir_all(&data).unwrap();
}

fn verify_replay(
    dir: &Path,
    baseline: &engine_scene::SceneDocument,
    actor: &engine_scene::EntityRef,
) {
    use crate::playtest::{
        ReplayInput,
        headless::{self, HeadlessScript},
        live::LiveSessionConfig,
        screenshots::{ImageTolerance, ScreenshotRequest},
    };
    struct Select(engine_scene::EntityRef);
    impl GamePlugin for Select {
        fn playtest_state(&self) -> Option<String> {
            Some(serde_json::to_string(&self.0).unwrap())
        }
        fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
            if ctx.clock().tick().number() == 1 {
                ctx.request_player_actor(Some(self.0.clone())).unwrap();
            } else {
                assert_eq!(ctx.player_actor(), Some(&self.0));
            }
            Some(GameFeedback::default())
        }
    }
    let trace = dir.join("record.jsonl");
    for (label, fade_start, fade_end) in [
        ("record", 3.2, 0.4),
        ("replay", 3.2, 0.4),
        ("solid", 0.2, 0.),
        ("hidden", 8., 7.),
    ] {
        let ticks = 9;
        let report = dir.join(format!("{label}.json"));
        let shot = ScreenshotRequest::new(ticks as u64, dir.join(format!("{label}.png")), W, H);
        let (session, shot, inputs) = if label == "replay" {
            (
                LiveSessionConfig::replay(&trace, report),
                shot.compare_to(dir.join("record.png"), ImageTolerance::default()),
                vec![],
            )
        } else {
            let mut input = crate::input::InputSystem::new(Default::default()).unwrap();
            let inputs = (0..ticks)
                .map(|_| ReplayInput::capture(&input.consume(), [0., 0.]).unwrap())
                .collect();
            (
                LiveSessionConfig::record(dir.join(format!("{label}.jsonl")), report, ticks),
                shot,
                inputs,
            )
        };
        let config = AppConfig::new("Camera obstruction replay")
            .with_identity("UBEAcceptance", "ObstructionReplay")
            .unwrap()
            .with_asset_root(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets"))
            .with_asset_server_config(engine_assets::AssetServerConfig {
                development_cook_cache: cfg!(feature = "development-cook")
                    .then(|| dir.join("cook-cache")),
                ..Default::default()
            })
            .with_camera_mode(CameraMode::ThirdPerson)
            .with_user_data_base(dir)
            .with_scene(Scene::from_document(baseline).unwrap())
            .with_game_plugin(Select(actor.clone()))
            .with_camera_config(engine_core::CameraConfig {
                collision: engine_core::CameraCollisionConfig {
                    fade_start,
                    fade_end,
                    ..Default::default()
                },
                ..Default::default()
            })
            .without_audio()
            .with_playtest_session(session.with_screenshots(vec![shot]));
        let report = headless::run(config, HeadlessScript::new([0., 0.9, 0.], inputs)).unwrap();
        assert!(
            report.passed && report.screenshots.len() == 1 && report.screenshots[0].passed,
            "{report:?}"
        );
    }
    let read = |name: &str| {
        image::open(dir.join(format!("{name}.png")))
            .unwrap()
            .to_rgba8()
    };
    let partial = read("record");
    assert_eq!(partial, read("replay"));
    let solid = read("solid");
    let hidden = read("hidden");
    let mut pattern = [None; 16];
    for (i, ((pixel, opaque), absent)) in partial
        .pixels()
        .zip(solid.pixels())
        .zip(hidden.pixels())
        .enumerate()
    {
        if opaque == absent {
            assert_eq!(pixel, opaque);
            continue;
        }
        assert!(pixel == opaque || pixel == absent);
        let visible = pixel == opaque;
        if let Some(previous) = pattern[threshold_index(i)].replace(visible) {
            assert_eq!(previous, visible);
        }
    }
    let count = pattern.iter().take_while(|v| **v == Some(true)).count();
    assert!(
        (1..16).contains(&count) && pattern[count..].iter().all(|v| *v == Some(false)),
        "{pattern:?}"
    );
    println!("Recording and replay matched, with {count}/16 screen samples retained.");
}
