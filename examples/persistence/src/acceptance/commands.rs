use super::*;

fn config(root: &AssetRoot, out: &Path) -> AppConfig {
    let (scene, game) = crate::commands::CommandExample::create(root).unwrap();
    let data = out.join("data");
    fs::create_dir_all(&data).unwrap();
    AppConfig::new("Public context commands")
        .with_asset_root(root.path())
        .with_scene(scene)
        .with_identity("tests", "public-commands")
        .unwrap()
        .with_user_data_base(data)
        .with_input_map(crate::commands::input_map().unwrap())
        .with_game_plugin(game)
        .with_camera_mode(CameraMode::ThirdPerson)
        .without_audio()
}

#[test]
#[ignore = "explicit context-first public prefab command and production GPU acceptance"]
fn context_commands_place_remove_once_through_actual_game_host_and_gpu() {
    let out = output();
    let root = source(&out);
    let mut host = GameHost::new(config(&root, &out), [0., 1., 6.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    let before = frame(&mut host, &out, "commands-before");
    host.key(InputKey::E, true).unwrap();
    host.tick().unwrap();
    assert_eq!(host.scene().prefab_assets().count(), 1);
    host.wait_ready(Duration::from_secs(30)).unwrap();
    let placed = frame(&mut host, &out, "commands-placed");
    assert_ne!(before, placed);
    let saved = host.scene().to_document().unwrap();
    fs::write(
        out.join("placed-scene.json"),
        serde_json::to_vec_pretty(&saved).unwrap(),
    )
    .unwrap();
    host.tick().unwrap(); // Held E must not place a second instance; deliver the first result.
    assert_eq!(host.scene().prefab_assets().count(), 1);
    host.key(InputKey::E, false).unwrap();
    host.key(InputKey::R, true).unwrap();
    host.tick().unwrap();
    assert_eq!(host.scene().prefab_assets().count(), 0);
    host.wait_ready(Duration::from_secs(30)).unwrap();
    assert_eq!(frame(&mut host, &out, "commands-removed"), before);
    host.tick().unwrap();
    host.tick().unwrap();
    assert_eq!(host.scene().entities().len(), 1);
    assert_eq!(host.completed_tick(), 5);
    let stats = host.shutdown().unwrap();
    assert_eq!(
        (
            stats.live,
            stats.cpu_bytes,
            stats.gpu_bytes,
            stats.outstanding_jobs
        ),
        (0, 0, 0, 0)
    );
    fs::write(
        out.join("commands-report.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "passed":true,"actual_public_context_command_path":true,"placed_prefab_instances":1,
            "held_input_no_duplicate":true,"event_receipt_enabled_remove_next_tick":true,
            "removed_pixels_exact":true,"managed_shutdown_zero":true,"completed_tick":5,
            "window_created":false,"physical_audio_input_opened":false,"game_save_certified":false
        }))
        .unwrap(),
    )
    .unwrap();
    println!("PUBLIC_COMMANDS_ACCEPTANCE {}", out.display());
}

#[test]
#[ignore = "explicit modern command/event game observations and exact production GPU replay"]
fn context_commands_record_and_replay_events_ids_and_pixels_identically() {
    use engine::playtest::{
        ReplayInput,
        headless::{self, HeadlessScript},
        live::LiveSessionConfig,
        scene_assertions::{SceneAssertion, SceneCheck},
        screenshots::{ImageTolerance, ScreenshotRequest},
    };
    let out = output();
    let root = source(&out);
    let trace = out.join("commands.jsonl");
    let mut input = InputSystem::new(crate::commands::input_map().unwrap()).unwrap();
    input.key(InputKey::E, true, false);
    let first = ReplayInput::capture(&input.consume(), [0., 0.]).unwrap();
    let second = ReplayInput::capture(&input.consume(), [0., 0.]).unwrap();
    input.key(InputKey::E, false, false);
    input.key(InputKey::R, true, false);
    let third = ReplayInput::capture(&input.consume(), [0., 0.]).unwrap();
    let fourth = ReplayInput::capture(&input.consume(), [0., 0.]).unwrap();
    for replay in [false, true] {
        let label = if replay { "replay" } else { "record" };
        let shots = (1..=4)
            .map(|tick| {
                let shot =
                    ScreenshotRequest::new(tick, out.join(format!("{label}-{tick}.png")), 256, 192);
                if replay {
                    shot.compare_to(
                        out.join(format!("record-{tick}.png")),
                        ImageTolerance::default(),
                    )
                } else {
                    shot
                }
            })
            .collect();
        let assertions = [
            (0, 1, true),
            (1, 2, true),
            (2, 2, true),
            (3, 2, false),
            (4, 2, false),
        ]
        .into_iter()
        .map(|(tick, id, exists)| SceneAssertion {
            label: format!("entity-{id}-tick-{tick}"),
            tick,
            check: SceneCheck::Entity {
                id: PersistentId::new(id).unwrap(),
                exists,
            },
        })
        .collect();
        let session = if replay {
            LiveSessionConfig::replay(&trace, out.join("replay-report.json"))
        } else {
            LiveSessionConfig::record(&trace, out.join("record-report.json"), 4)
        }
        .with_screenshots(shots)
        .with_scene_assertions(assertions);
        let report = headless::run(
            config(&root, &out).with_playtest_session(session),
            HeadlessScript::new(
                [0., 1., 6.],
                if replay {
                    vec![]
                } else {
                    vec![first.clone(), second.clone(), third.clone(), fourth.clone()]
                },
            ),
        )
        .unwrap();
        assert!(report.passed, "{report:?}");
        assert_eq!(report.completed_ticks, 4);
        assert!(report.screenshots.iter().all(|s| s.passed));
        assert!(
            report
                .scene_assertions
                .iter()
                .all(|s| s.checked && s.passed)
        );
        assert!(!report.window_created && !report.physical_device_opened);
    }
    for tick in 1..=4 {
        assert_eq!(
            fs::read(out.join(format!("record-{tick}.png"))).unwrap(),
            fs::read(out.join(format!("replay-{tick}.png"))).unwrap()
        );
    }
    println!("PUBLIC_COMMANDS_REPLAY_ACCEPTANCE {}", out.display());
}
