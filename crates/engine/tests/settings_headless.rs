#![cfg(feature = "playtest-headless")]
use engine::playtest::{
    ReplayInput,
    headless::{self, HeadlessScript},
    live::LiveSessionConfig,
    screenshots::ScreenshotRequest,
};
use engine::{AppConfig, AssetId, CameraMode, Scene};
use std::{fs, path::PathBuf};
#[test]
#[ignore = "explicit public settings startup and actual offscreen framebuffer acceptance; no window"]
fn persisted_settings_change_the_running_frame_and_corrupt_primary_recovers_before_startup() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let out = workspace.join(format!(
        "artifacts/phase-4/settings-public-{}",
        AssetId::random().unwrap()
    ));
    fs::create_dir(&out).unwrap();
    let data = out.join("data");
    fs::create_dir(&data).unwrap();
    let base = || {
        AppConfig::new("Public settings startup")
            .with_asset_root(workspace.join("assets"))
            .with_identity("tests", "settings-frame")
            .unwrap()
            .with_user_data_base(&data)
            .with_scene(Scene::new())
            .without_audio()
    };
    let mut writer = base();
    let mut prefs = writer.settings_preferences().unwrap();
    prefs.render.clear_color = [0.7, 0.02, 0.01, 1.];
    prefs.camera.vertical_fov_degrees = 65.;
    prefs.camera_mode = CameraMode::ThirdPerson;
    prefs.ui_scale = 1.5;
    prefs.audio.music = 0.25;
    writer.save_settings_preferences(&prefs).unwrap();
    writer.save_settings_preferences(&prefs).unwrap();
    let path = writer.user_data_paths().unwrap().settings();
    let healthy = fs::read(&path).unwrap();
    let mut hashes = Vec::new();
    let mut settings = Vec::new();
    for label in ["baseline", "explicit", "loaded", "fallback"] {
        let mut config = base();
        if label == "explicit" {
            config.apply_settings_preferences(&prefs).unwrap();
        }
        if label == "loaded" || label == "fallback" {
            config = config.with_persistent_settings(true);
        }
        if label == "fallback" {
            let mut bytes = healthy.clone();
            bytes.push(0xff);
            fs::write(&path, bytes).unwrap();
        }
        let session = LiveSessionConfig::record(
            out.join(format!("{label}.jsonl")),
            out.join(format!("{label}-report.json")),
            1,
        )
        .with_screenshots(vec![ScreenshotRequest::new(
            1,
            out.join(format!("{label}.png")),
            160,
            120,
        )]);
        let report = headless::run(
            config.with_playtest_session(session),
            HeadlessScript::new(
                [0., 1., 4.],
                vec![
                    ReplayInput::capture(&engine::input::ActionState::default(), [0., 0.]).unwrap(),
                ],
            ),
        )
        .unwrap();
        assert!(report.passed, "{report:?}");
        assert!(!report.window_created && !report.physical_device_opened);
        assert_eq!(report.completed_ticks, 1);
        assert_eq!(report.screenshots.len(), 1);
        assert!(report.screenshots[0].passed);
        hashes.push(report.screenshots[0].rgba_sha256.clone());
        settings.push(report.settings_sha256.clone());
    }
    assert_ne!(hashes[0], hashes[1]);
    assert_eq!(hashes[1], hashes[2]);
    assert_eq!(hashes[1], hashes[3]);
    assert_ne!(settings[0], settings[1]);
    assert_eq!(settings[1], settings[2]);
    assert_eq!(settings[1], settings[3]);
    assert_eq!(fs::read(&path).unwrap().last(), Some(&0xff));
    println!("PUBLIC_SETTINGS_ACCEPTANCE {}", out.display());
}
