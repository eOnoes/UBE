use super::*;
use crate::{
    AppConfig,
    input::{
        self, InputBinding as B, InputContext, InputKey as K, InputMap, InputMouseButton as M,
        InputSystem,
    },
    save_fs::{NativeSaveFs, SaveFile, SaveFs},
    save_store::{AtomicStore, SlotName},
};
use std::{fs, path::PathBuf};
fn fixture() -> PathBuf {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/phase-4")
        .canonicalize()
        .unwrap();
    let path = base.join(format!(
        "settings-{}",
        engine_assets::AssetId::random().unwrap()
    ));
    fs::create_dir(&path).unwrap();
    path
}
fn map() -> InputMap {
    let mut map = InputMap::default();
    map.add_context(InputContext::new("inventory").unwrap())
        .unwrap();
    map.bind_in("inventory", "game.take", B::Key(K::E)).unwrap();
    map.bind("game.fire", B::MouseButton(M::Left)).unwrap();
    map
}
fn config(base: &std::path::Path) -> AppConfig {
    AppConfig::new("settings acceptance")
        .with_identity("tests", "preferences")
        .unwrap()
        .with_user_data_base(base)
        .with_input_map(map())
        .without_audio()
}
fn changed(config: &AppConfig) -> SettingsPreferences {
    let mut p = config.settings_preferences().unwrap();
    p.ui_scale = 1.75;
    p.window.width = 1440;
    p.window.height = 900;
    p.window.resizable = false;
    p.window.mode = engine_core::WindowMode::BorderlessFullscreen;
    p.render.present_mode = engine_core::PresentPreference::Mailbox;
    p.render.clear_color = [0.2, 0.3, 0.4, 1.];
    p.camera.vertical_fov_degrees = 73.;
    p.camera.third_person_distance = 6.;
    p.camera.third_person_target_offset = [1., 2., 3.];
    p.camera_mode = crate::CameraMode::ThirdPerson;
    p.input.pointer.sensitivity = 0.007;
    p.input.pointer.invert_y = true;
    p.input.gamepad.enabled = false;
    p.input.gamepad.dead_zone = 0.27;
    p.input.gamepad.response_exponent = 1.9;
    p.input.gamepad.look_radians_per_second = 3.2;
    p.audio = AudioVolumes {
        master: 0.9,
        music: 0.2,
        sfx: 0.7,
        ambient: 0.3,
        ui: 0.4,
        voice: 0.6,
    };
    p.input
        .bindings
        .iter_mut()
        .find(|r| r.action == input::actions::FORWARD)
        .unwrap()
        .bindings = vec![B::Key(K::ArrowUp)];
    // Explicitly unbound actions remain registered and unbound after restoration.
    p.input
        .bindings
        .iter_mut()
        .find(|r| r.action == "game.fire")
        .unwrap()
        .bindings
        .clear();
    p
}
#[test]
fn settings_native_startup_roundtrip_and_semantic_backup_apply_all_preferences() {
    let base = fixture();
    let mut first = config(&base);
    let original = first.settings_preferences().unwrap();
    assert_eq!(
        first.restore_settings_preferences().unwrap().status,
        SettingsLoadStatus::Missing
    );
    assert_eq!(
        first
            .save_settings_preferences(&original)
            .unwrap()
            .generation,
        1
    );
    let wanted = changed(&first);
    assert_eq!(
        first.save_settings_preferences(&wanted).unwrap().generation,
        2
    );
    let mut restarted = config(&base).with_persistent_settings(true);
    let report = restarted.restore_startup_settings().unwrap();
    assert_eq!(
        (report.status, report.source, report.generation),
        (
            SettingsLoadStatus::Loaded,
            Some(RecoverySource::Primary),
            Some(2)
        )
    );
    assert_eq!(restarted.settings_preferences().unwrap(), wanted);
    assert_eq!(
        restarted.audio_output_settings().policy,
        engine_audio::AudioOutputPolicy::Disabled
    );
    let mut input = InputSystem::new(restarted.take_input_map()).unwrap();
    input.key(K::W, true, false);
    assert!(!input.consume().held(input::actions::FORWARD));
    input.key(K::ArrowUp, true, false);
    assert!(input.consume().held(input::actions::FORWARD));
    input.mouse_button(M::Left, true);
    assert!(!input.consume().held("game.fire"));
    input
        .apply(input::InputCommand::push_context("inventory").unwrap())
        .unwrap();
    input.key(K::E, true, false);
    assert!(input.consume().held("game.take"));
    let path = first.user_data_paths().unwrap().settings();
    let codec = SettingsCodec::new(first.game_identity().unwrap().clone());
    let mut unsupported = wanted.clone();
    unsupported.input.bindings[0].action = "removed.action".into();
    // Structurally valid/checksummed, semantically unknown to this game's map.
    fs::write(&path, codec.encode(3, &unsupported).unwrap()).unwrap();
    let mut restarted = config(&base).with_persistent_settings(true);
    let report = restarted.restore_startup_settings().unwrap();
    assert_eq!(
        (report.source, report.generation),
        (Some(RecoverySource::Backup1), Some(1))
    );
    assert!(report.issues.iter().any(|i| i.reason.contains("not bound")));
    assert_eq!(restarted.settings_preferences().unwrap(), original);
    assert_eq!(
        fs::read(path).unwrap(),
        codec.encode(3, &unsupported).unwrap()
    );
    println!("SETTINGS_STARTUP_ACCEPTANCE {}", base.display());
}
#[test]
fn settings_corruption_recovers_and_repair_preserves_generation_and_foreign_data() {
    let base = fixture();
    let mut app = config(&base);
    let prefs = app.settings_preferences().unwrap();
    for _ in 0..3 {
        app.save_settings_preferences(&prefs).unwrap();
    }
    let path = app.user_data_paths().unwrap().settings();
    let mut damaged = fs::read(&path).unwrap();
    damaged.push(0xff);
    fs::write(&path, &damaged).unwrap();
    let report = app.restore_settings_preferences().unwrap();
    assert_eq!(
        (report.source, report.generation),
        (Some(RecoverySource::Backup1), Some(2))
    );
    assert!(!report.issues.is_empty());
    assert_eq!(app.save_settings_preferences(&prefs).unwrap().generation, 4);
    let root = app.user_data_paths().unwrap().root().to_path_buf();
    for name in ["settings.toml", "settings.bak1.toml", "settings.bak2.toml"] {
        fs::write(root.join(name), &damaged).unwrap();
    }
    let report = app.restore_settings_preferences().unwrap();
    assert_eq!(report.status, SettingsLoadStatus::Retained);
    assert_eq!(app.settings_preferences().unwrap(), prefs);
    assert_eq!(report.issues.len(), 3);
    assert_eq!(app.save_settings_preferences(&prefs).unwrap().generation, 4);
    let before = fs::read(&path).unwrap();
    fs::write(root.join("settings.bak2.toml"), b"unrelated user text").unwrap();
    let wanted = changed(&app);
    assert!(
        app.save_settings_preferences(&wanted)
            .unwrap_err()
            .contains("refusing to overwrite")
    );
    assert_eq!(app.settings_preferences().unwrap(), prefs);
    assert_eq!(fs::read(&path).unwrap(), before);
    assert_eq!(
        fs::read(root.join("settings.bak2.toml")).unwrap(),
        b"unrelated user text"
    );
    println!("SETTINGS_RECOVERY_ACCEPTANCE {}", base.display());
}
#[test]
fn settings_validation_ownership_bounds_checksum_and_lock_reject_without_mutation() {
    let base = fixture();
    let mut app = config(&base);
    let original = app.settings_preferences().unwrap();
    let codec = SettingsCodec::new(app.game_identity().unwrap().clone());
    let bytes = codec.encode(u64::MAX, &original).unwrap();
    assert_eq!(codec.decode(&bytes).unwrap().0.generation, u64::MAX);
    let text = String::from_utf8(bytes.clone()).unwrap();
    assert_eq!(
        codec
            .decode(text.replace('\n', "\r\n").as_bytes())
            .unwrap()
            .1,
        original
    );
    assert_eq!(
        codec
            .decode(format!("{text}\n# harmless comment\n").as_bytes())
            .unwrap()
            .1,
        original
    );
    let mut bad = text.replace("ui_scale = 1.0", "ui_scale = 2.0");
    assert_ne!(bad, text);
    assert!(matches!(
        codec.inspect(bad.as_bytes()),
        Err(RecordFault::Damaged { .. })
    ));
    bad = text.replace("# UBE settings 1", "# UBE settings 2");
    assert!(matches!(
        codec.inspect(bad.as_bytes()),
        Err(RecordFault::Unsupported(2))
    ));
    bad = text.replace("# studio tests", "# studio other");
    assert!(matches!(
        codec.inspect(bad.as_bytes()),
        Err(RecordFault::Foreign(_))
    ));
    let mut invalid = Vec::new();
    let mut p = original.clone();
    p.ui_scale = f32::NAN;
    invalid.push(p);
    let mut p = original.clone();
    p.camera.near_plane = p.camera.far_plane;
    invalid.push(p);
    let mut p = original.clone();
    p.window.width = 0;
    invalid.push(p);
    let mut p = original.clone();
    p.render.clear_color[0] = f64::INFINITY;
    invalid.push(p);
    let mut p = original.clone();
    p.audio.music = 1.1;
    invalid.push(p);
    let mut p = original.clone();
    p.input.pointer.sensitivity = -1.;
    invalid.push(p);
    let mut p = original.clone();
    p.input.gamepad.dead_zone = 1.;
    invalid.push(p);
    let mut p = original.clone();
    p.input.bindings.push(p.input.bindings[0].clone());
    invalid.push(p);
    let mut p = original.clone();
    p.input.bindings[0].context = "inspector".into();
    invalid.push(p);
    let mut p = original.clone();
    p.input.bindings[0].bindings = vec![B::Key(K::A); 17];
    invalid.push(p);
    for p in invalid {
        assert!(app.apply_settings_preferences(&p).is_err());
        assert!(app.save_settings_preferences(&p).is_err());
        assert!(codec.encode(1, &p).is_err());
        assert_eq!(app.settings_preferences().unwrap(), original);
    }
    assert!(
        SettingsPreferences::from_toml(&format!("{}\nunknown=1", original.to_toml().unwrap()))
            .is_err()
    );
    assert!(SettingsPreferences::from_toml(&"x".repeat(MAX_SETTINGS_BYTES + 1)).is_err());
    assert!(codec.encode(0, &original).is_err());
    app.save_settings_preferences(&original).unwrap();
    let root = app.user_data_paths().unwrap().root();
    let native = NativeSaveFs::new(root).unwrap();
    let _guard = native
        .lock(&SaveFile("settings.lock".into()), false)
        .unwrap();
    let wanted = changed(&app);
    assert!(app.save_settings_preferences(&wanted).is_err());
    assert_eq!(app.settings_preferences().unwrap(), original);
    println!("SETTINGS_GUARDS_ACCEPTANCE {}", base.display());
}
#[test]
fn settings_unframed_editor_roundtrip_covers_binding_variants_and_only_persistent_data() {
    let base = fixture();
    let app = config(&base);
    let mut preferences = changed(&app);
    let bindings = vec![
        B::Key(K::Backquote),
        B::MouseButton(M::Other(65535)),
        B::Wheel(input::WheelDirection::Left),
        B::GamepadButton(input::GamepadButton::DpadRight),
        B::GamepadAxis {
            axis: input::GamepadAxis::RightX,
            direction: input::AxisDirection::Negative,
        },
    ];
    preferences.input.bindings[0].bindings = bindings;
    let toml = preferences.to_toml().unwrap();
    assert_eq!(SettingsPreferences::from_toml(&toml).unwrap(), preferences);
    for forbidden in [
        "policy",
        "voice_limits",
        "device",
        "held",
        "just_pressed",
        "just_released",
        "stack",
        "raw",
        "blocked",
        "security",
    ] {
        assert!(!toml.contains(forbidden), "{forbidden}");
    }
    let mut source = map();
    source.bind("new.action", B::Key(K::F12)).unwrap();
    let candidate = preferences.input.prepare(&source).unwrap();
    let mut input = InputSystem::new(candidate).unwrap();
    input.key(K::F12, true, false);
    assert!(input.consume().held("new.action"));
    let plain = AppConfig::new("anonymous");
    let mut plain = plain.with_persistent_settings(true);
    assert!(plain.restore_startup_settings().is_err());
    let mut disabled = config(&base);
    assert_eq!(
        disabled.restore_startup_settings().unwrap().status,
        SettingsLoadStatus::Disabled
    );
}
#[test]
fn settings_store_enforces_lower_byte_bound_and_future_records_are_never_replaced() {
    let base = fixture();
    let app = config(&base);
    let prefs = app.settings_preferences().unwrap();
    let codec = SettingsCodec::new(app.game_identity().unwrap().clone());
    let store = AtomicStore::new(NativeSaveFs::new(&base).unwrap(), codec.clone());
    let slot = SlotName::settings_document();
    store.commit(&slot, |n| codec.encode(n, &prefs)).unwrap();
    let original = fs::read(base.join("settings.toml")).unwrap();
    assert!(
        store
            .commit(&slot, |_| Ok(vec![b'x'; MAX_SETTINGS_BYTES + 1]))
            .is_err()
    );
    assert_eq!(fs::read(base.join("settings.toml")).unwrap(), original);
    fs::write(
        base.join("settings.toml"),
        vec![b'x'; MAX_SETTINGS_BYTES + 1],
    )
    .unwrap();
    let result = store.recover(&slot).unwrap();
    assert_eq!(result.candidates[0].source, RecoverySource::Backup1);
    assert!(store.commit(&slot, |n| codec.encode(n, &prefs)).is_err());
    let future = String::from_utf8(original)
        .unwrap()
        .replace("# UBE settings 1", "# UBE settings 2");
    fs::write(base.join("settings.toml"), &future).unwrap();
    assert!(store.commit(&slot, |n| codec.encode(n, &prefs)).is_err());
    assert_eq!(
        fs::read_to_string(base.join("settings.toml")).unwrap(),
        future
    );
}
