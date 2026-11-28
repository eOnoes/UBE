use super::*;
use std::fs;
#[test]
fn collision_layer_config_is_bounded_and_changes_replay_identity() {
    let plain = crate::AppConfig::new("layers");
    let named = crate::AppConfig::new("layers")
        .with_collision_layer(15, "loot")
        .unwrap();
    assert_eq!(
        named.collision_layers().layer("LOOT"),
        Some(engine_scene::LayerMask::game(15).unwrap())
    );
    assert_ne!(
        Identity::new(&plain, "assets").unwrap().settings,
        Identity::new(&named, "assets").unwrap().settings
    );
    assert!(
        crate::AppConfig::new("layers")
            .with_collision_layer(16, "extra")
            .is_err()
    );
    assert!(
        crate::AppConfig::new("layers")
            .with_collision_layer(0, "Player")
            .is_err()
    );
}
struct Fixture {
    base: PathBuf,
    path: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../artifacts")
            .canonicalize()
            .unwrap();
        let path = base.join(format!(
            "live-session-test-{}",
            engine_assets::AssetId::random().unwrap()
        ));
        fs::create_dir(&path).unwrap();
        Self { base, path }
    }
    fn record(&self, n: usize) -> LiveSessionConfig {
        LiveSessionConfig::record(
            self.path.join("trace.jsonl"),
            self.path.join("record.json"),
            n,
        )
    }
    fn replay(&self, name: &str) -> LiveSessionConfig {
        LiveSessionConfig::replay(self.path.join("trace.jsonl"), self.path.join(name))
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let path = self.path.canonicalize().unwrap();
        assert_eq!(path.parent(), Some(self.base.as_path()));
        assert!(
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("live-session-test-")
        );
        fs::remove_dir_all(path).unwrap();
    }
}
fn identity() -> Identity {
    Identity {
        checkpoint_tick: None,
        build: "a".repeat(64),
        assets: "b".repeat(64),
        settings: "c".repeat(64),
        seed: 42,
    }
}
#[test]
fn configured_resource_wait_is_bounded_resets_on_readiness_and_never_consumes_ticks() {
    let f = Fixture::new();
    let mut session = Session::prepare(
        f.record(1).with_resource_timeout(Duration::from_secs(120)),
        identity(),
    )
    .unwrap();
    session.waiting = Some(Instant::now() - Duration::from_secs(31));
    assert!(!session.resources(false).unwrap());
    assert_eq!(session.completed, 0);
    assert!(!session.started);
    assert!(session.resources(true).unwrap());
    assert!(session.waiting.is_none());
    assert!(!session.resources(false).unwrap());
    session.waiting = Some(Instant::now() - Duration::from_secs(121));
    assert!(
        session
            .resources(false)
            .unwrap_err()
            .to_string()
            .contains("120000milliseconds")
    );
    assert_eq!(session.completed, 0);
}
#[test]
fn invalid_resource_wait_is_rejected_before_creating_a_report_or_trace() {
    let f = Fixture::new();
    for timeout in [Duration::ZERO, Duration::from_secs(3601)] {
        assert!(Session::prepare(f.record(1).with_resource_timeout(timeout), identity()).is_err());
        assert!(!f.path.join("record.json").exists());
        assert!(!f.path.join("trace.jsonl").exists());
    }
}
fn observation(tick: u64) -> Observation {
    Observation {
        player: RecordedPlayer {
            position: [tick as f32, 1., 0.],
            yaw: 0.,
            pitch: 0.,
            camera_mode: CameraMode::ThirdPerson,
            stance: PlayerStance::Standing,
            sprint_energy: 100.,
            sprinting: false,
            grounded: true,
        },
        scene_sha256: digest(&tick.to_le_bytes()),
        game_state: Some(format!("game-v1:{tick}")),
    }
}
fn input() -> (ReplayInput, f32) {
    (
        ReplayInput::capture(&ActionState::default(), [0., 0.]).unwrap(),
        1.0,
    )
}
#[test]
fn no_error_logs_keeps_completed_failing_tick_and_preserves_trace_diagnostics() {
    use tracing_subscriber::prelude::*;
    let f = Fixture::new();
    let capture = crate::playtest::logs::LogCapture::new();
    let subscriber = tracing_subscriber::registry().with(capture.layer());
    tracing::subscriber::with_default(subscriber, || {
        let mut session =
            Session::prepare(f.record(3).with_log_assertions(capture), identity()).unwrap();
        session.start(observation(0)).unwrap();
        assert!(session.observe(1, input(), observation(1)).unwrap());
        tracing::error!(target: "game", "error during the second tick");
        assert!(!session.observe(2, input(), observation(2)).unwrap());
        assert_eq!(session.completed, 2);
        assert!(session.done());
        assert!(!session.finish(None).unwrap());
        assert!(!session.finish(None).unwrap());
    });
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(f.path.join("record.json")).unwrap()).unwrap();
    assert_eq!(report["completed_ticks"], 2);
    assert_eq!(report["log_assertion"]["error_events"], 1);
    assert_eq!(report["first_divergence"], serde_json::Value::Null);
    assert!(report["error"].as_str().unwrap().contains("no-error-log"));
    assert!(codec::load(&f.path.join("trace.jsonl"), &identity()).is_err());
}
#[test]
fn final_tick_error_and_clean_early_close_cannot_pass() {
    use tracing_subscriber::prelude::*;
    for late_error in [true, false] {
        let f = Fixture::new();
        let capture = crate::playtest::logs::LogCapture::new();
        let subscriber = tracing_subscriber::registry().with(capture.layer());
        tracing::subscriber::with_default(subscriber, || {
            let mut session =
                Session::prepare(f.record(1).with_log_assertions(capture), identity()).unwrap();
            session.start(observation(0)).unwrap();
            if late_error {
                session.observe(1, input(), observation(1)).unwrap();
                tracing::error!("after the final tick but before finalization");
            }
            assert!(!session.finish(None).unwrap());
        });
        let report: serde_json::Value =
            serde_json::from_slice(&fs::read(f.path.join("record.json")).unwrap()).unwrap();
        assert_eq!(report["log_assertion"]["passed"], !late_error);
        assert!(report["error"].as_str().unwrap().contains(if late_error {
            "no-error-log"
        } else {
            "before all ticks"
        }));
    }
}
#[test]
fn log_layer_preparation_failure_preserves_existing_outputs() {
    let f = Fixture::new();
    assert!(
        Session::prepare(
            f.record(1)
                .with_log_assertions(crate::playtest::logs::LogCapture::new()),
            identity()
        )
        .is_err()
    );
    assert!(!f.path.join("trace.jsonl").exists());
    let before = fs::read(f.path.join("record.json")).unwrap();
    assert!(Session::prepare(f.record(1), identity()).is_err());
    assert_eq!(fs::read(f.path.join("record.json")).unwrap(), before);
}
fn record(f: &Fixture, count: usize) {
    let mut session = Session::prepare(f.record(count), identity()).unwrap();
    session.start(observation(0)).unwrap();
    for tick in 1..=count as u64 {
        let aspect = if tick == 1 { 4.0 / 3.0 } else { 32.0 / 9.0 };
        let routed = session
            .input(tick, ActionState::default, [0., 0.], aspect)
            .unwrap();
        session.observe(tick, routed, observation(tick)).unwrap();
    }
    assert!(session.finish(None).unwrap());
}
#[test]
fn complete_trace_replays_physical_input_is_ignored_and_full_file_digest_matches() {
    let f = Fixture::new();
    record(&f, 3);
    let mut replay = Session::prepare(f.replay("replay.json"), identity()).unwrap();
    assert!(!replay.resources(false).unwrap());
    assert_eq!(replay.completed, 0);
    assert!(replay.resources(true).unwrap());
    replay.start(observation(0)).unwrap();
    for tick in 1..=3 {
        let routed = replay
            .input(
                tick,
                || panic!("physical replay input must not be consumed"),
                [f32::NAN; 2],
                f32::NAN,
            )
            .unwrap();
        assert_eq!(routed.0.look, [0., 0.]);
        assert_eq!(routed.1, if tick == 1 { 4.0 / 3.0 } else { 32.0 / 9.0 });
        assert_eq!(
            replay.observe(tick, routed, observation(tick)).unwrap(),
            tick != 3
        );
    }
    assert!(replay.finish(None).unwrap());
    assert!(replay.finish(Some("ignored second finish".into())).unwrap());
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(f.path.join("replay.json")).unwrap()).unwrap();
    assert_eq!(
        report["trace_sha256"],
        digest(&fs::read(f.path.join("trace.jsonl")).unwrap())
    );
}
#[test]
fn divergence_reports_first_exact_game_player_and_scene_observation() {
    let f = Fixture::new();
    record(&f, 3);
    let mut replay = Session::prepare(f.replay("diverged.json"), identity()).unwrap();
    replay.start(observation(0)).unwrap();
    replay.observe(1, input(), observation(1)).unwrap();
    let mut bad = observation(2);
    bad.game_state = Some("changed inventory".into());
    assert!(replay.observe(2, input(), bad).is_err());
    assert!(replay.done());
    assert!(!replay.finish(None).unwrap());
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(f.path.join("diverged.json")).unwrap()).unwrap();
    assert_eq!(report["completed_ticks"], 2);
    assert_eq!(report["first_divergence"]["tick"], 2);
    assert_eq!(
        report["first_divergence"]["actual_game_state"],
        "changed inventory"
    );
    assert_eq!(
        report["first_divergence"]["expected_game_state"],
        "game-v1:2"
    );
}
#[test]
fn old_live_frames_use_square_aim_and_invalid_viewports_are_rejected() {
    let f = Fixture::new();
    record(&f, 1);
    let trace = fs::read_to_string(f.path.join("trace.jsonl")).unwrap();
    let mut lines = trace.lines();
    let header = lines.next().unwrap();
    let mut frame: serde_json::Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    let mut footer: serde_json::Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    for (name, aspect) in [
        ("legacy", None),
        ("zero", Some(0.0)),
        ("negative", Some(-1.0)),
    ] {
        let data = frame["data"].as_object_mut().unwrap();
        if let Some(aspect) = aspect {
            data.insert("viewport_aspect".into(), aspect.into());
        } else {
            data.remove("viewport_aspect").unwrap();
        }
        let body = format!("{header}\n{frame}\n");
        footer["data"]["sha256"] = digest(body.as_bytes()).into();
        let path = f.path.join(format!("{name}.jsonl"));
        fs::write(&path, format!("{body}{footer}\n")).unwrap();
        let result = codec::load(&path, &identity());
        if aspect.is_none() {
            assert_eq!(result.unwrap().frames[0].viewport_aspect, 1.0);
        } else {
            assert!(
                result
                    .err()
                    .unwrap()
                    .to_string()
                    .contains("viewport aspect")
            );
        }
    }
}

#[test]
fn identity_initial_state_corruption_and_output_protection_reject_without_truncation() {
    let f = Fixture::new();
    record(&f, 3);
    let original = fs::read(f.path.join("trace.jsonl")).unwrap();
    assert!(Session::prepare(f.record(3), identity()).is_err());
    for (index, mut id) in [identity(), identity(), identity(), identity()]
        .into_iter()
        .enumerate()
    {
        match index {
            0 => id.build = "d".repeat(64),
            1 => id.assets = "d".repeat(64),
            2 => id.settings = "d".repeat(64),
            _ => id.seed += 1,
        }
        assert!(Session::prepare(f.replay(&format!("wrong{index}.json")), id).is_err());
    }
    let mut initial = Session::prepare(f.replay("initial.json"), identity()).unwrap();
    assert!(initial.start(observation(99)).is_err());
    assert!(!initial.finish(None).unwrap());
    drop(initial);
    assert_eq!(fs::read(f.path.join("trace.jsonl")).unwrap(), original);
    let mut truncated = original.clone();
    truncated.pop();
    fs::write(f.path.join("bad.jsonl"), truncated).unwrap();
    assert!(codec::load(&f.path.join("bad.jsonl"), &identity()).is_err());
    let mut changed: Vec<serde_json::Value> = original
        .split_inclusive(|b| *b == b'\n')
        .map(|s| serde_json::from_slice(s).unwrap())
        .collect();
    changed[1]["data"]["tick"] = 2.into();
    let bytes: Vec<_> = changed
        .iter()
        .flat_map(|v| {
            let mut line = serde_json::to_vec(v).unwrap();
            line.push(b'\n');
            line
        })
        .collect();
    fs::write(f.path.join("bad.jsonl"), bytes).unwrap();
    assert!(codec::load(&f.path.join("bad.jsonl"), &identity()).is_err());
    let mut extra = original.clone();
    extra.extend_from_slice(b"{}\n");
    fs::write(f.path.join("bad.jsonl"), extra).unwrap();
    assert!(codec::load(&f.path.join("bad.jsonl"), &identity()).is_err());
}
#[test]
fn incomplete_session_budget_limits_and_readiness_timeout_are_explicit_failures() {
    let f = Fixture::new();
    assert!(Session::prepare(f.record(0), identity()).is_err());
    assert!(Session::prepare(f.record(MAX_PLAYTEST_TICKS + 1), identity()).is_err());
    {
        let mut s = Session::prepare(f.record(3), identity()).unwrap();
        s.start(observation(0)).unwrap();
        s.observe(1, input(), observation(1)).unwrap();
        s.waiting = Some(Instant::now() - Duration::from_secs(31));
        assert!(s.resources(false).is_err());
    }
    assert!(codec::load(&f.path.join("trace.jsonl"), &identity()).is_err());
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(f.path.join("record.json")).unwrap()).unwrap();
    assert_eq!(report["passed"], false);
    let mut bad = observation(0);
    bad.game_state = Some("x".repeat(MAX_GAME_STATE + 1));
    assert!(bad.validate().is_err());
    let file = File::create(f.path.join("large.jsonl")).unwrap();
    file.set_len(MAX_PLAYTEST_BYTES as u64 + 1).unwrap();
    drop(file);
    assert!(codec::load(&f.path.join("large.jsonl"), &identity()).is_err());
}

#[test]
fn codec_rejects_versions_invalid_state_unknown_fields_and_digest_damage() {
    let f = Fixture::new();
    record(&f, 3);
    let original = fs::read(f.path.join("trace.jsonl")).unwrap();
    let records: Vec<serde_json::Value> = original
        .split_inclusive(|b| *b == b'\n')
        .map(|b| serde_json::from_slice(b).unwrap())
        .collect();
    for change in 0..10 {
        let mut lines = records.clone();
        match change {
            0 => lines[0]["data"]["version"] = 99.into(),
            1 => lines[0]["data"]["sample_version"] = 99.into(),
            2 => lines[0]["data"]["ticks"] = (MAX_PLAYTEST_TICKS + 1).into(),
            3 => lines[0]["data"]["unexpected"] = true.into(),
            4 => lines[1]["data"]["input"]["look"] = serde_json::json!([1000001, 0]),
            5 => lines[1]["data"]["after"]["player"]["sprint_energy"] = (-1).into(),
            6 => lines[1]["data"]["after"]["game_state"] = "x".repeat(MAX_GAME_STATE + 1).into(),
            7 => lines[1]["data"]["after"]["scene_sha256"] = "invalid".into(),
            8 => lines.last_mut().unwrap()["data"]["sha256"] = "d".repeat(64).into(),
            _ => lines.last_mut().unwrap()["data"]["ticks"] = 2.into(),
        }
        let bytes: Vec<_> = lines
            .iter()
            .flat_map(|v| {
                let mut b = serde_json::to_vec(v).unwrap();
                b.push(b'\n');
                b
            })
            .collect();
        fs::write(f.path.join("bad.jsonl"), bytes).unwrap();
        assert!(
            codec::load(&f.path.join("bad.jsonl"), &identity()).is_err(),
            "case{change}"
        );
    }
    fs::write(
        f.path.join("bad.jsonl"),
        [vec![b' '; 256 * 1024], original].concat(),
    )
    .unwrap();
    assert!(codec::load(&f.path.join("bad.jsonl"), &identity()).is_err());
}

#[test]
fn game_observation_requires_opt_in_and_binds_transform_and_generational_state() {
    struct Missing;
    impl crate::GamePlugin for Missing {}
    struct TooLarge;
    impl crate::GamePlugin for TooLarge {
        fn playtest_state(&self) -> Option<String> {
            Some("x".repeat(MAX_GAME_STATE + 1))
        }
    }
    let mut scene = Scene::new();
    let e = scene.spawn(crate::Transform::default());
    let p = crate::PlayerSnapshot {
        position: [0., 1., 0.],
        yaw: 0.,
        pitch: 0.,
        camera_mode: CameraMode::ThirdPerson,
        stance: PlayerStance::Standing,
        sprint_energy: 100.,
        sprinting: false,
        grounded: true,
    };
    assert!(Observation::capture(&scene, p, Some(&Missing)).is_err());
    assert!(Observation::capture(&scene, p, Some(&TooLarge)).is_err());
    let first = Observation::capture(&scene, p, None).unwrap();
    scene
        .try_set_local_transform(
            e,
            crate::Transform::default().with_translation([1., 0., 0.]),
        )
        .unwrap();
    assert_ne!(
        first.scene_sha256,
        Observation::capture(&scene, p, None).unwrap().scene_sha256
    );
    let before = Observation::capture(&scene, p, None).unwrap();
    let document = scene.to_document().unwrap();
    scene.despawn(e);
    let replacement = scene.spawn(crate::Transform::default().with_translation([1., 0., 0.]));
    assert_eq!(replacement.index(), e.index());
    assert_ne!(replacement.generation(), e.generation());
    let replacement_document = scene.to_document().unwrap();
    assert_ne!(
        replacement_document.entities[0].persistent_id,
        document.entities[0].persistent_id
    );
    assert_ne!(replacement_document.identity, document.identity);
    let mut same_data = replacement_document.clone();
    same_data.identity = document.identity;
    same_data.entities[0].persistent_id = document.entities[0].persistent_id;
    assert_eq!(same_data, document);
    assert_ne!(
        before.scene_sha256,
        Observation::capture(&scene, p, None).unwrap().scene_sha256
    );
    let restored = Scene::from_document(&replacement_document).unwrap();
    assert_eq!(restored.to_document().unwrap(), replacement_document);
    assert_ne!(
        restored.entities()[0].generation(),
        replacement.generation()
    );
    assert_ne!(
        Observation::capture(&scene, p, None).unwrap().scene_sha256,
        Observation::capture(&restored, p, None)
            .unwrap()
            .scene_sha256
    );
}

#[test]
fn screenshot_barrier_holds_final_tick_and_report_failure_is_not_retried() {
    let f = Fixture::new();
    let request =
        crate::playtest::screenshots::ScreenshotRequest::new(1, f.path.join("one.png"), 2, 1);
    let mut session =
        Session::prepare(f.record(1).with_screenshots(vec![request]), identity()).unwrap();
    session.start(observation(0)).unwrap();
    assert!(!session.observe(1, input(), observation(1)).unwrap());
    assert!(session.capture_pending());
    assert!(!session.done());
    session.freeze_capture_camera(engine_render::Camera::default());
    session
        .accept_capture(engine_render::CapturedFrame {
            sun_shadow: Default::default(),
            flashlight_shadow: Default::default(),
            width: 2,
            height: 1,
            rgba8: vec![0; 8],
            srgb: true,
            draw_calls: 0,
            triangles: 0,
        })
        .unwrap();
    assert!(session.done());
    // A read-only descriptor deterministically fails report writes without disk manipulation.
    session.report = File::open(f.path.join("record.json")).unwrap();
    assert!(session.finish(None).is_err());
    assert!(!session.finish(None).unwrap());
    drop(session);
    assert!(fs::read(f.path.join("record.json")).unwrap().is_empty());
}
