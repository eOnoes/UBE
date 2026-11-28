use super::*;
use std::{fs, path::PathBuf};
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
            "headless-test-{}",
            engine_assets::AssetId::random().unwrap()
        ));
        fs::create_dir(&path).unwrap();
        Self { base, path }
    }
    fn config(&self, name: &str) -> AppConfig {
        AppConfig::new("headless guard")
            .without_audio()
            .with_asset_root(&self.path)
            .with_playtest_session(live::LiveSessionConfig::record(
                self.path.join(format!("{name}.jsonl")),
                self.path.join(format!("{name}.json")),
                2,
            ))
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
                .starts_with("headless-test-")
        );
        fs::remove_dir_all(path).unwrap();
    }
}
fn script() -> HeadlessScript {
    HeadlessScript::new(
        [0., 1., 0.],
        vec![ReplayInput::capture(&ActionState::default(), [0., 0.]).unwrap()],
    )
}
#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn manual_exposure_reaches_game_capture_record_and_replay() {
    let f = Fixture::new();
    let assets = f.path.join("assets");
    fs::create_dir(&assets).unwrap();
    let config = || {
        AppConfig::new("Exposure check")
            .with_asset_root(&assets)
            .without_audio()
            .with_scene(engine_scene::Scene::new())
            .with_render_settings(engine_core::RenderSettings {
                clear_color: [0.18, 1., 0., 0.25],
                exposure_ev: -2.,
                ..Default::default()
            })
    };
    let mut host = crate::headless_game::GameHost::new(config(), [0., 1., 0.]).unwrap();
    let game_frame = host.capture(41, 29).unwrap();
    host.shutdown().unwrap();
    let expected = [54u8, 165, 0, 64];
    assert!(game_frame.rgba8.as_chunks::<4>().0.iter().all(|p| {
        p.iter()
            .zip(expected)
            .all(|(actual, reference)| actual.abs_diff(reference) <= 1)
    }));
    let trace = f.path.join("exposure.jsonl");
    for replay in [false, true] {
        let label = if replay { "replay" } else { "record" };
        let report = f.path.join(format!("{label}.json"));
        let png = f.path.join(format!("{label}.png"));
        let shot = screenshots::ScreenshotRequest::new(1, &png, 41, 29);
        let mut input = script();
        let (session, shot) = if replay {
            input.inputs.clear();
            (
                live::LiveSessionConfig::replay(&trace, report),
                shot.compare_to(f.path.join("record.png"), Default::default()),
            )
        } else {
            (live::LiveSessionConfig::record(&trace, report, 1), shot)
        };
        let report = run(
            config().with_playtest_session(session.with_screenshots(vec![shot])),
            input,
        )
        .unwrap();
        assert!(report.passed && report.screenshots[0].passed, "{report:?}");
        assert_eq!(
            image::open(&png).unwrap().to_rgba8().as_raw(),
            &game_frame.rgba8
        );
    }
}
#[test]
fn script_roundtrip_rejects_schema_pose_look_and_overwrites() {
    let f = Fixture::new();
    let path = f.path.join("script.json");
    script().save_new(&path).unwrap();
    let loaded = HeadlessScript::load(&path).unwrap();
    assert_eq!(loaded.inputs.len(), 1);
    assert!(loaded.save_new(&path).is_err());
    let mut bad = script();
    bad.version = 99;
    assert!(bad.validate().is_err());
    bad.version = 1;
    bad.start[0] = f32::NAN;
    assert!(bad.validate().is_err());
    bad.start = [0.; 3];
    bad.initial_look[1] = 2.;
    assert!(bad.validate().is_err());
    fs::write(&path, br#"{"version":1,"start":[0,1,0],"unexpected":true}"#).unwrap();
    assert!(HeadlessScript::load(&path).is_err());
}
#[test]
fn pre_gpu_failures_write_protected_json_without_window_or_device() {
    let f = Fixture::new();
    let mut bad = script();
    bad.version = 99;
    assert!(run(f.config("invalid"), bad).is_err());
    let report: serde_json::Value =
        serde_json::from_slice(&fs::read(f.path.join("invalid.json")).unwrap()).unwrap();
    assert_eq!(report["passed"], false);
    assert_eq!(report["window_created"], false);
    assert!(!f.path.join("invalid.jsonl").exists());
    let before = fs::read(f.path.join("invalid.json")).unwrap();
    assert!(
        run_with_options(
            f.config("invalid"),
            script(),
            HeadlessOptions {
                max_wall_time: Duration::ZERO
            }
        )
        .is_err()
    );
    assert_eq!(fs::read(f.path.join("invalid.json")).unwrap(), before);
    let config = AppConfig::new("no physical output")
        .with_asset_root(&f.path)
        .with_playtest_session(live::LiveSessionConfig::record(
            f.path.join("audio.jsonl"),
            f.path.join("audio.json"),
            1,
        ));
    assert!(run(config, script()).is_err());
    assert!(!f.path.join("audio.jsonl").exists());
}
#[test]
fn prepared_count_failure_returns_report_and_releases_private_capture_before_gpu() {
    let f = Fixture::new();
    fs::write(f.path.join("sentinel"), b"original").unwrap();
    let root = crate::AssetRoot::discover(Some(&f.path)).unwrap();
    let pin = root.pin_for_replay(Default::default()).unwrap();
    let private = pin.root().path().to_path_buf();
    let report = run(f.config("count").with_captured_assets(pin), script()).unwrap();
    assert!(!report.passed);
    assert_eq!(report.execution, "headless");
    assert!(!report.window_created);
    assert!(!report.physical_device_opened);
    assert_eq!(report.completed_ticks, 0);
    assert!(report.error.unwrap().contains("input count"));
    assert!(!private.exists());
    assert_eq!(fs::read(f.path.join("sentinel")).unwrap(), b"original");
}
