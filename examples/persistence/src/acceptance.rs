mod actors;
mod backend;
mod commands;
mod coordinator;
mod district;
mod dynamics;
mod events;
mod joints;
mod meshes;
mod migration;
mod player_actor;
mod primitives;
mod queries;
use super::*;
use engine::{
    headless_game::{CapturedFrame, GameHost},
    save_control::{SaveEvent, SaveOutcome},
    save_format::GameSaveCodec,
};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};
fn workspace() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}
fn output() -> PathBuf {
    let p = workspace().join(format!(
        "artifacts/phase-4/persistence-demo-{}",
        AssetId::random().unwrap()
    ));
    fs::create_dir(&p).unwrap();
    p
}
fn source(out: &Path) -> AssetRoot {
    let path = out.join("source");
    fs::create_dir(&path).unwrap();
    for directory in ["models", "prefabs"] {
        fs::create_dir(path.join(directory)).unwrap();
    }
    for name in [
        "models/BoxTextured.glb",
        "models/BoxTextured.glb.meta",
        PREFAB_PATH,
        "prefabs/persistence-building.prefab.json.meta",
        "budgets.toml",
    ] {
        fs::copy(workspace().join("assets").join(name), path.join(name)).unwrap();
    }
    AssetRoot::discover(Some(&path)).unwrap()
}
fn configuration(root: &AssetRoot, out: &Path, handle: SaveHandle) -> AppConfig {
    configuration_schema(root, out, handle, false)
}
fn configuration_schema(
    root: &AssetRoot,
    out: &Path,
    handle: SaveHandle,
    current: bool,
) -> AppConfig {
    let components = registry().unwrap();
    let tree = load_prefab_blueprint(
        root,
        &ResourceReference {
            path: PREFAB_PATH.into(),
            id: Some(definition().id),
        },
        components.clone(),
    )
    .unwrap();
    let (scene, game) = Demo::create(&tree, components, handle.clone()).unwrap();
    let data = out.join("data");
    fs::create_dir_all(&data).unwrap();
    let config = AppConfig::new("Public persistence acceptance")
        .with_asset_root(root.path())
        .with_scene(scene)
        .with_identity("tests", "public-persistence")
        .unwrap()
        .with_user_data_base(&data)
        .with_save_control(handle.clone(), "0.1")
        .with_input_map(input_map().unwrap())
        .with_camera_mode(CameraMode::ThirdPerson)
        .with_development_cook_cache(None)
        .with_simulation_seed(72)
        .without_audio();
    if current {
        config
            .with_save_factory(crate::versioned::VersionedFactory(handle))
            .with_game_plugin(crate::versioned::VersionedDemo::new(game))
    } else {
        config
            .with_save_factory(Factory(handle))
            .with_game_plugin(game)
    }
}
fn press(host: &mut GameHost, keys: &[InputKey]) {
    for key in keys {
        host.key(*key, true).unwrap();
    }
    host.tick().unwrap();
    for key in keys {
        host.key(*key, false).unwrap();
    }
}
fn event(host: &mut GameHost, handle: &SaveHandle) -> SaveEvent {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        assert!(Instant::now() < deadline, "save/load timed out");
        host.poll().unwrap();
        let mut events = handle.poll().unwrap();
        if !events.is_empty() {
            assert_eq!(events.len(), 1);
            return events.remove(0);
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn frame(host: &mut GameHost, out: &Path, label: &str) -> Vec<u8> {
    let CapturedFrame {
        width,
        height,
        rgba8,
        draw_calls,
        triangles,
        ..
    } = host
        .capture_view([0., 5., 9.], [0., 1., -4.], 384, 256)
        .unwrap();
    assert!(draw_calls > 0 && triangles > 0);
    fs::write(out.join(format!("{label}.rgba")), &rgba8).unwrap();
    image::save_buffer(
        out.join(format!("{label}.png")),
        &rgba8,
        width,
        height,
        image::ColorType::Rgba8,
    )
    .unwrap();
    rgba8
}
fn run_case(out: &Path, root: &AssetRoot) {
    let handle = SaveHandle::new();
    let config = configuration(root, out, handle.clone());
    let mut host = GameHost::new(config, [-4., 1., -4.9]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    assert_eq!(host.scene().prefab_assets().count(), 2);
    assert!(
        host.capture_view([0., 1., 0.], [0., 0., 0.], 32, 32)
            .is_err()
    );
    assert!(host.capture_view([f32::NAN; 3], [0.; 3], 32, 32).is_err());
    let closed = frame(&mut host, out, "closed");
    press(&mut host, &[InputKey::E, InputKey::R]);
    let state: State =
        serde_json::from_slice(&host.snapshot().unwrap().game().unwrap().bytes).unwrap();
    assert!(state.open);
    assert_eq!(state.carried, 1);
    press(&mut host, &[InputKey::F6]);
    let saved = event(&mut host, &handle);
    assert!(
        matches!(
            saved.result,
            Ok(SaveOutcome::Saved {
                generation: 1,
                completed_tick: 2,
                ..
            })
        ),
        "{saved:?}"
    );
    let expected = host.snapshot().unwrap().encode().unwrap();
    let saved_player = host.player();
    let saved_view = host.capture(192, 128).unwrap().rgba8;
    let open = frame(&mut host, out, "saved-open");
    assert_ne!(closed, open);
    press(&mut host, &[InputKey::E, InputKey::R, InputKey::D]);
    assert_ne!(host.snapshot().unwrap().encode().unwrap(), expected);
    let working = frame(&mut host, out, "changed");
    assert_ne!(open, working);
    press(&mut host, &[InputKey::F7]);
    let loaded = event(&mut host, &handle);
    assert!(
        matches!(
            loaded.result,
            Ok(SaveOutcome::Loaded {
                generation: 1,
                completed_tick: 2,
                ..
            })
        ),
        "{loaded:?}"
    );
    assert_eq!(host.snapshot().unwrap().encode().unwrap(), expected);
    assert_eq!(host.player(), saved_player);
    assert_eq!(host.capture(192, 128).unwrap().rgba8, saved_view);
    assert_eq!(frame(&mut host, out, "loaded"), open);
    let codec =
        GameSaveCodec::new(save_format::GameIdentity::new("tests", "public-persistence").unwrap());
    let saves = out.join("data/tests/public-persistence/saves");
    for name in ["demo.save", "demo.bak1", "demo.bak2"] {
        let bytes = fs::read(saves.join(name)).unwrap();
        let (header, payload) = codec.decode(&bytes).unwrap();
        let mut payload: serde_json::Value = serde_json::from_slice(payload).unwrap();
        let raw: Vec<u8> = serde_json::from_value(payload["game"]["bytes"].clone()).unwrap();
        let mut state: State = serde_json::from_slice(&raw).unwrap();
        state.open = false;
        payload["game"]["bytes"] =
            serde_json::to_value(serde_json::to_vec(&state).unwrap()).unwrap();
        fs::write(
            saves.join(name),
            codec
                .encode(
                    header.generation,
                    &header.game_version,
                    header.unix_millis,
                    header.playtime_millis,
                    &serde_json::to_vec(&payload).unwrap(),
                )
                .unwrap(),
        )
        .unwrap();
    }
    host.key(InputKey::D, true).unwrap();
    press(&mut host, &[InputKey::F7]);
    let before = host.snapshot().unwrap().encode().unwrap();
    let failed = event(&mut host, &handle);
    assert!(failed.result.is_err());
    assert_eq!(host.snapshot().unwrap().encode().unwrap(), before);
    let after_failed = frame(&mut host, out, "rejected");
    assert_eq!(after_failed, open);
    let x = host.player().position[0];
    host.tick().unwrap();
    assert!(
        host.player().position[0] > x,
        "failed load must preserve held input"
    );
    host.key(InputKey::D, false).unwrap();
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
    assert!(handle.save("closed").is_err());
    fs::write(out.join("report.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"window_created":false,"physical_device_opened":false,
        "two_prefab_buildings":true,"door_overrides_and_inventory_restored":true,"persistent_container_links":true,"coherent_player_and_clock":true,"actual_input_save_load":true,
        "saved_and_loaded_pixels_equal":true,"bad_game_state_preserved_working_world_and_held_input":true,"managed_cpu_gpu_zero_after_shutdown":true})).unwrap()).unwrap();
}
#[test]
#[ignore = "explicit public demo real input/game/physics/worker/GPU publication; no desktop"]
fn public_game_saves_and_restores_actual_door_container_player_state_and_pixels() {
    let out = output();
    let root = source(&out);
    run_case(&out, &root);
    println!("PUBLIC_PERSISTENCE_ACCEPTANCE {}", out.display());
}
#[cfg(feature = "asset-tools")]
#[test]
#[ignore = "explicit source-free pack and public demo save/load/GPU acceptance"]
fn packaged_game_saves_and_loads_without_source_files() {
    let out = output();
    let root = source(&out);
    let pack = out.join("game.pak");
    let assets = AssetRegistry::scan(&root).unwrap();
    let mut file = fs::File::create_new(&pack).unwrap();
    asset_tools::build_pack_with_registry(
        &root,
        &assets,
        &out.join("cook"),
        &Default::default(),
        registry().unwrap(),
        &mut file,
    )
    .unwrap();
    drop(file);
    drop(root);
    let from = out.join("source");
    let to = out.join("source-offline");
    assert_eq!(from.parent(), Some(out.as_path()));
    assert_eq!(to.parent(), Some(out.as_path()));
    fs::rename(from, to).unwrap();
    let packed = AssetRoot::discover(Some(&pack)).unwrap();
    assert!(packed.is_packed());
    asset_tools::check_pack_with_registry(&packed, registry().unwrap()).unwrap();
    run_case(&out, &packed);
    println!("PUBLIC_PACKAGED_PERSISTENCE_ACCEPTANCE {}", out.display());
}
#[test]
fn windowless_startup_guards_reject_devices_recording_and_invalid_pose_before_resources() {
    assert!(GameHost::new(AppConfig::new("physical device disallowed"), [0.; 3]).is_err());
    let out = output();
    let trace = out.join("must-not-exist.jsonl");
    let report = out.join("must-not-exist.json");
    let config = AppConfig::new("recording uses its own runner")
        .without_audio()
        .with_playtest_session(engine::playtest::live::LiveSessionConfig::record(
            &trace, &report, 1,
        ));
    assert!(GameHost::new(config, [0.; 3]).is_err());
    assert!(!trace.exists() && !report.exists());

    assert!(
        GameHost::new(
            AppConfig::new("invalid pose").without_audio(),
            [f32::NAN; 3]
        )
        .is_err()
    );
}

#[test]
#[ignore = "explicit public example input recording, game observations and exact GPU replay"]
fn public_game_interaction_records_and_replays_identically() {
    use engine::playtest::{
        ReplayInput,
        headless::{self, HeadlessScript},
        live::LiveSessionConfig,
        screenshots::{ImageTolerance, ScreenshotRequest},
    };
    let out = output();
    let root = source(&out);
    let trace = out.join("interaction.jsonl");
    let mut input = InputSystem::new(input_map().unwrap()).unwrap();
    input.key(InputKey::E, true, false);
    input.key(InputKey::R, true, false);
    let first = ReplayInput::capture(&input.consume(), [0., 0.]).unwrap();
    input.key(InputKey::E, false, false);
    input.key(InputKey::R, false, false);
    let second = ReplayInput::capture(&input.consume(), [0., 0.]).unwrap();
    for replay in [false, true] {
        let label = if replay { "replay" } else { "record" };
        let shots = (1..=2)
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
        let session = if replay {
            LiveSessionConfig::replay(&trace, out.join("replay-report.json"))
        } else {
            LiveSessionConfig::record(&trace, out.join("record-report.json"), 2)
        }
        .with_screenshots(shots)
        .with_scene_assertions(vec![
            engine::playtest::scene_assertions::SceneAssertion {
                label: "stable prefab door".into(),
                tick: 0,
                check: engine::playtest::scene_assertions::SceneCheck::Entity {
                    id: PersistentId::prefab_child(PersistentId::new(2).unwrap(), "nodes/door")
                        .unwrap(),
                    exists: true,
                },
            },
            engine::playtest::scene_assertions::SceneAssertion {
                label: "crate at startup".into(),
                tick: 0,
                check: engine::playtest::scene_assertions::SceneCheck::Entity {
                    id: PersistentId::new(3).unwrap(),
                    exists: true,
                },
            },
            engine::playtest::scene_assertions::SceneAssertion {
                label: "initial supplies".into(),
                tick: 0,
                check: engine::playtest::scene_assertions::SceneCheck::Component {
                    owner: PersistentId::new(3).unwrap(),
                    type_name: Container::TYPE_NAME.into(),
                    present: true,
                    expected: serde_json::json!({"partner":"5","supplies":10}),
                },
            },
            engine::playtest::scene_assertions::SceneAssertion {
                label: "collected supplies".into(),
                tick: 1,
                check: engine::playtest::scene_assertions::SceneCheck::Component {
                    owner: PersistentId::new(3).unwrap(),
                    type_name: Container::TYPE_NAME.into(),
                    present: true,
                    expected: serde_json::json!({"partner":"5","supplies":9}),
                },
            },
            engine::playtest::scene_assertions::SceneAssertion {
                label: "persistent crate link".into(),
                tick: 2,
                check: engine::playtest::scene_assertions::SceneCheck::Reference {
                    owner: PersistentId::new(3).unwrap(),
                    type_name: Container::TYPE_NAME.into(),
                    path: "/partner".into(),
                    target: PersistentId::new(5).unwrap(),
                    resolves: true,
                },
            },
        ]);
        let config = configuration(&root, &out, SaveHandle::new()).with_playtest_session(session);
        let report = headless::run(
            config,
            HeadlessScript::new(
                [-4., 1., -4.9],
                if replay {
                    vec![]
                } else {
                    vec![first.clone(), second.clone()]
                },
            ),
        )
        .unwrap();
        assert!(report.passed, "{report:?}");
        assert_eq!(report.completed_ticks, 2);
        assert!(!report.window_created && !report.physical_device_opened);
        assert_eq!(report.screenshots.len(), 2);
        assert!(report.screenshots.iter().all(|s| s.passed));
        assert_eq!(report.scene_assertions.len(), 5);
        assert!(
            report
                .scene_assertions
                .iter()
                .all(|r| r.checked && r.passed)
        );
    }
    let bad = engine::playtest::scene_assertions::SceneAssertion {
        label: "wrong supplies".into(),
        tick: 1,
        check: engine::playtest::scene_assertions::SceneCheck::Component {
            owner: PersistentId::new(3).unwrap(),
            type_name: Container::TYPE_NAME.into(),
            present: true,
            expected: serde_json::json!({"partner":"5","supplies":8}),
        },
    };
    let session = engine::playtest::live::LiveSessionConfig::replay(
        &trace,
        out.join("assertion-failed-report.json"),
    )
    .with_scene_assertions(vec![
        bad,
        engine::playtest::scene_assertions::SceneAssertion {
            label: "unreached later check".into(),
            tick: 2,
            check: engine::playtest::scene_assertions::SceneCheck::Entity {
                id: PersistentId::new(3).unwrap(),
                exists: true,
            },
        },
    ]);
    let report = engine::playtest::headless::run(
        configuration(&root, &out, SaveHandle::new()).with_playtest_session(session),
        engine::playtest::headless::HeadlessScript::new([-4., 1., -4.9], vec![]),
    )
    .unwrap();
    assert!(!report.passed);
    assert_eq!(report.completed_ticks, 1);
    assert!(
        report
            .error
            .as_ref()
            .is_some_and(|e| e.contains("scene assertion"))
    );
    assert_eq!(report.scene_assertions.len(), 2);
    assert!(report.scene_assertions[0].checked && !report.scene_assertions[0].passed);
    assert!(!report.scene_assertions[1].checked && !report.scene_assertions[1].passed);
    println!("PUBLIC_PERSISTENCE_REPLAY_ACCEPTANCE {}", out.display());
}
