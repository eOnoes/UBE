use super::*;
use crate::input::{
    InputBinding, InputCommand, InputContext, InputKey, InputMap, InputSystem, actions, contexts,
};
struct Fixture(std::path::PathBuf);
impl Fixture {
    fn new() -> Self {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../artifacts")
            .canonicalize()
            .unwrap();
        let path = root.join(format!(
            "playtest-test-{}",
            engine_core::AssetId::random().unwrap()
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../artifacts")
            .canonicalize()
            .unwrap();
        let p = self.0.canonicalize().unwrap();
        assert_eq!(p.parent(), Some(root.as_path()));
        assert!(
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("playtest-test-")
        );
        std::fs::remove_dir_all(p).unwrap();
    }
}
fn scenario() -> PlaytestScenario {
    let mut scene = Scene::new();
    let floor = scene.spawn(engine_scene::Transform::default().with_translation([0., -0.1, 0.]));
    scene.set_collider(
        floor,
        Some(engine_scene::BoxCollider::new([20., 0.1, 20.]).unwrap()),
    );
    let mut input = InputSystem::new(InputMap::default()).unwrap();
    let mut inputs = Vec::new();
    for tick in 1..=180 {
        if tick == 30 {
            input.key(InputKey::W, true, false);
        }
        if tick == 120 {
            input.key(InputKey::W, false, false);
        }
        inputs.push(ReplayInput::capture(&input.consume(), [0., 0.]).unwrap());
    }
    PlaytestScenario {
        version: 1,
        seed: 42,
        scene: scene.to_document().unwrap(),
        start: [0., 0.91, 3.],
        character: Default::default(),
        camera: Default::default(),
        camera_mode: CameraMode::FirstPerson,
        inputs,
        assertions: vec![
            PlaytestAssertion::Position {
                tick: 180,
                // From z = 3, walk forward for 90 ticks at 60 Hz.
                target: [0., 0.9, 3. - CharacterConfig::default().walk_speed * 1.5],
                radius: 0.05,
            },
            PlaytestAssertion::Grounded {
                tick: 180,
                expected: true,
            },
        ],
    }
}
#[test]
fn real_movement_records_replays_and_failing_assertions_stay_machine_readable() {
    let f = Fixture::new();
    let spec = scenario();
    let path = f.0.join("trace.jsonl");
    let record = record_playtest(&spec, &path).unwrap();
    assert!(record.passed, "{:?}", record);
    let replay = replay_playtest(&spec, &path).unwrap();
    assert!(replay.passed);
    assert_eq!(record.final_player, replay.final_player);
    assert_eq!(record.trace_sha256, replay.trace_sha256);
    assert_eq!(record.trace_sha256, digest(&std::fs::read(&path).unwrap()));
    assert_eq!(replay.completed_ticks, 180);
    assert!(!replay.window_created && !replay.physical_device_opened);
    assert!(record_playtest(&spec, &path).is_err());
    let mut wrong = spec.clone();
    wrong.assertions.push(PlaytestAssertion::Position {
        tick: 100,
        target: [10., 10., 10.],
        radius: 0.,
    });
    let report = record_playtest(&wrong, f.0.join("failed.jsonl")).unwrap();
    assert!(!report.passed);
    assert!(report.assertions.iter().any(|a| !a.passed));
    write_json_new(f.0.join("report.json"), &report).unwrap();
    assert!(write_json_new(f.0.join("report.json"), &report).is_err());
}
#[test]
fn actual_context_analog_and_fast_tap_edges_roundtrip_without_rebinding_loss() {
    let mut map = InputMap::default();
    map.add_context(InputContext::new("menu").unwrap()).unwrap();
    map.bind_in("menu", "confirm", InputBinding::Key(InputKey::Enter))
        .unwrap();
    let mut input = InputSystem::new(map).unwrap();
    input.gamepad_axis(1, crate::input::GamepadAxis::LeftY, -0.6);
    let analog = input.consume();
    let value = analog.value(actions::FORWARD);
    assert!(value > 0. && value < 1.);
    let replay = RecordedActions::capture(&analog)
        .unwrap()
        .restore()
        .unwrap();
    assert_eq!(value.to_bits(), replay.value(actions::FORWARD).to_bits());
    input.gamepad_axis(1, crate::input::GamepadAxis::LeftY, 0.);
    input.consume();
    input.key(InputKey::Space, true, false);
    input.key(InputKey::Space, false, false);
    let state = input.consume();
    let captured = RecordedActions::capture(&state).unwrap();
    let bytes = serde_json::to_vec(&captured).unwrap();
    let decoded: RecordedActions = serde_json::from_slice(&bytes).unwrap();
    let restored = decoded.restore().unwrap();
    assert!(
        restored
            .in_context(contexts::GAMEPLAY)
            .just_pressed(actions::JUMP)
    );
    assert!(
        restored
            .in_context(contexts::GAMEPLAY)
            .just_released(actions::JUMP)
    );
    assert!(!restored.in_context(contexts::GAMEPLAY).held(actions::JUMP));
    input
        .apply(InputCommand::push_context("menu").unwrap())
        .unwrap();
    input.key(InputKey::Enter, true, false);
    let state = input.consume();
    let restored = RecordedActions::capture(&state).unwrap().restore().unwrap();
    assert!(restored.in_context("menu").just_pressed("confirm"));
    assert_eq!(restored.get("confirm").value, 1.);
    let mut json = serde_json::to_value(RecordedActions::capture(&state).unwrap()).unwrap();
    let contexts = json["contexts"].as_array_mut().unwrap();
    contexts.push(contexts[0].clone());
    let bad: RecordedActions = serde_json::from_value(json).unwrap();
    assert!(bad.restore().is_err());
}
#[test]
fn strict_versions_names_look_settings_ticks_and_unsupported_assets_reject() {
    let mut spec = scenario();
    spec.version = 999;
    assert!(spec.validate().is_err());
    spec.version = 1;
    spec.inputs[0].look = [f32::NAN, 0.];
    assert!(spec.validate().is_err());
    spec.inputs[0].look = [0., 0.];
    spec.character.walk_speed = -1.;
    assert!(spec.validate().is_err());
    spec.character = Default::default();
    spec.assertions.push(PlaytestAssertion::Grounded {
        tick: 0,
        expected: true,
    });
    assert!(spec.validate().is_err());
    spec.assertions.pop();
    spec.scene.entities[0].model = Some("models/unknown.glb".into());
    assert!(spec.validate().is_err());
    let json = serde_json::json!({"order":["gameplay","gameplay"],"contexts":[]});
    let actions: RecordedActions = serde_json::from_value(json).unwrap();
    assert!(actions.restore().is_err());
    let json = serde_json::json!({"order":[],"contexts":[{"name":"bad\nname","actions":[]}]});
    let actions: RecordedActions = serde_json::from_value(json).unwrap();
    assert!(actions.restore().is_err());
}
#[test]
fn truncated_corrupt_noncontiguous_wrong_identity_and_footer_records_reject() {
    let f = Fixture::new();
    let spec = scenario();
    let path = f.0.join("good.jsonl");
    record_playtest(&spec, &path).unwrap();
    let good = std::fs::read(&path).unwrap();
    let text = String::from_utf8(good.clone()).unwrap();
    let lines: Vec<_> = text.lines().collect();
    let mut cases = vec![
        good[..good.len() - 1].to_vec(),
        (lines[..lines.len() - 1].join("\n") + "\n").into_bytes(),
        [good.clone(), b"{}\n".to_vec()].concat(),
    ];
    for (line, key, value) in [
        (0, "build", serde_json::json!("different")),
        (0, "version", serde_json::json!(999)),
        (1, "tick", serde_json::json!(5)),
        (lines.len() - 1, "sha256", serde_json::json!("wrong")),
    ] {
        let mut altered: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
        let mut record: serde_json::Value = serde_json::from_str(&altered[line]).unwrap();
        record["data"][key] = value;
        altered[line] = serde_json::to_string(&record).unwrap();
        cases.push((altered.join("\n") + "\n").into_bytes());
    }
    for (i, bytes) in cases.iter().enumerate() {
        let p = f.0.join(format!("bad{i}.jsonl"));
        std::fs::write(&p, bytes).unwrap();
        assert!(replay_playtest(&spec, p).is_err(), "case{i}");
    }
    let mut different = spec.clone();
    different.seed += 1;
    assert!(replay_playtest(&different, &path).is_err());
}

#[test]
fn file_line_limits_and_validly_checksummed_player_divergence_are_observed() {
    let f = Fixture::new();
    let spec = scenario();
    let file = f.0.join("too-large.jsonl");
    let sparse = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&file)
        .unwrap();
    sparse.set_len(MAX_PLAYTEST_BYTES as u64 + 1).unwrap();
    drop(sparse);
    assert!(replay_playtest(&spec, &file).is_err());
    let path = f.0.join("good.jsonl");
    record_playtest(&spec, &path).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let mut lines: Vec<_> = text.lines().map(str::to_string).collect();
    let mut frame: serde_json::Value = serde_json::from_str(&lines[1]).unwrap();
    frame["data"]["player"]["position"][0] = serde_json::json!(10.);
    lines[1] = serde_json::to_string(&frame).unwrap();
    let count = lines.len();
    let payload = lines[..count - 1].join("\n") + "\n";
    let mut end: serde_json::Value = serde_json::from_str(&lines[count - 1]).unwrap();
    end["data"]["sha256"] = serde_json::json!(digest(payload.as_bytes()));
    lines[count - 1] = serde_json::to_string(&end).unwrap();
    let path = f.0.join("divergent.jsonl");
    std::fs::write(&path, lines.join("\n") + "\n").unwrap();
    let replay = replay_playtest(&spec, path).unwrap();
    assert!(!replay.passed);
    assert_eq!(replay.first_divergence.unwrap().tick, 1);
    assert!(
        replay
            .assertions
            .iter()
            .all(|a| !a.passed && a.detail.contains("not executed"))
    );
    let mut long = lines[0].clone();
    long.push('\n');
    long.push_str(&" ".repeat(256 * 1024 + 1));
    long.push('\n');
    let path = f.0.join("long-line.jsonl");
    std::fs::write(&path, long).unwrap();
    assert!(replay_playtest(&spec, path).is_err());
}
