//! The shipped command UI, observed through real public game callbacks/services.
use super::*;
use std::sync::{Arc, Mutex};
type Observed = Arc<Mutex<(serde_json::Value, HudModel)>>;
struct Observe {
    game: crate::mesh_commands::MeshCommandExample,
    observed: Observed,
}
impl Observe {
    fn publish(&self) {
        *self.observed.lock().unwrap() = (
            serde_json::from_str(&self.game.playtest_state().unwrap()).unwrap(),
            self.game.hud(),
        );
    }
}
impl GamePlugin for Observe {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        let result = self.game.fixed_update_gameplay(ctx);
        self.publish();
        result
    }
    fn on_game_event(&mut self, ctx: &mut GameplayContext<'_>, event: &GameEvent) {
        self.game.on_game_event(ctx, event);
        self.publish();
    }
    fn playtest_state(&self) -> Option<String> {
        self.game.playtest_state()
    }
    fn hud(&self) -> HudModel {
        self.game.hud()
    }
}
fn observation(observed: &Observed) -> (serde_json::Value, HudModel) {
    observed.lock().unwrap().clone()
}
fn settle(host: &mut GameHost, observed: &Observed) {
    let end = Instant::now() + Duration::from_secs(60);
    while observation(observed).0["pending"] == true {
        host.tick().unwrap();
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(1));
    }
    host.tick().unwrap();
}
#[test]
#[ignore = "explicit public collision-command pending/error/recovery UI and real GPU/query acceptance"]
fn mesh_command_example_preserves_pending_content_and_recovers_after_rejection() {
    let out = output();
    let root = packed_fixture(&out);
    let (scene, game) = crate::mesh_commands::MeshCommandExample::create(COLLISION, 1).unwrap();
    fs::create_dir(out.join("userdata")).unwrap();
    let observed = Arc::new(Mutex::new((serde_json::Value::Null, HudModel::default())));
    let config = AppConfig::new("Mesh command presentation acceptance")
        .with_identity("UBEAcceptance", "MeshCommandPresentation")
        .unwrap()
        .with_user_data_base(out.join("userdata"))
        .with_asset_root(root.path())
        .with_scene(scene)
        .with_input_map(crate::mesh_commands::input_map().unwrap())
        .with_asset_commit_budget(engine::CommitBudget {
            bytes: 1024,
            time: Duration::from_millis(3),
        })
        .with_game_plugin(Observe {
            game,
            observed: observed.clone(),
        })
        .without_audio();
    let mut host = GameHost::new(config, [0., 1., 5.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    host.tick().unwrap();
    let baseline = host.scene().to_document().unwrap();
    let pixels = host
        .capture_view([3., 3., 2.], [0., 1., -4.], 320, 240)
        .unwrap()
        .rgba8;
    let old = observation(&observed).0["query_distance"].as_f64().unwrap();
    assert!((old - 8.75).abs() < 0.001);
    let mut evidence = vec![];
    // The real example owns all UI text, requests and event handling.
    host.key(InputKey::T, true).unwrap();
    host.tick().unwrap();
    let (pending, hud) = observation(&observed);
    assert_eq!(pending["pending"], true);
    assert_eq!(pending["requests"], 1);
    assert!(
        hud.panels[0]
            .lines
            .iter()
            .any(|s| s == "Preparing update...")
    );
    assert_eq!(host.scene().to_document().unwrap(), baseline);
    assert_eq!(
        host.capture_view([3., 3., 2.], [0., 1., -4.], 320, 240)
            .unwrap()
            .rgba8,
        pixels
    );
    evidence.push(
        serde_json::json!({"stage":"pending","state":pending,"hud_lines":hud.panels[0].lines}),
    );
    settle(&mut host, &observed);
    let installed = host.scene().to_document().unwrap();
    assert_ne!(installed, baseline);
    let (state, hud) = observation(&observed);
    assert_eq!(state["receipts"], 1);
    assert_eq!(state["active"], "Cooked mesh");
    assert!((state["query_distance"].as_f64().unwrap() - 8.5).abs() < 0.001);
    evidence.push(
        serde_json::json!({"stage":"installed","state":state,"hud_lines":hud.panels[0].lines}),
    );
    // Held apply input stays held through completion and must not queue again.
    for _ in 0..8 {
        host.tick().unwrap();
    }
    assert_eq!(observation(&observed).0["requests"], 1);
    host.key(InputKey::T, false).unwrap();
    host.key(InputKey::B, true).unwrap();
    host.tick().unwrap();
    assert_eq!(observation(&observed).0["pending"], true);
    settle(&mut host, &observed);
    let (rejected, hud) = observation(&observed);
    assert_eq!(rejected["status"], "Update rejected");
    assert_eq!(rejected["active"], "Cooked mesh");
    assert!(rejected["error"].as_str().is_some_and(|s| !s.is_empty()));
    assert_eq!(rejected["receipts"], 2);
    assert_eq!(host.scene().to_document().unwrap(), installed);
    assert!((rejected["query_distance"].as_f64().unwrap() - 8.5).abs() < 0.001);
    assert!(
        hud.panels[0]
            .lines
            .iter()
            .any(|s| s == "Rejected; old collider kept.")
    );
    evidence.push(
        serde_json::json!({"stage":"rejected","state":rejected,"hud_lines":hud.panels[0].lines}),
    );
    host.key(InputKey::B, false).unwrap();
    host.key(InputKey::R, true).unwrap();
    host.tick().unwrap();
    settle(&mut host, &observed);
    assert_eq!(host.scene().to_document().unwrap(), baseline);
    let (state, hud) = observation(&observed);
    assert_eq!(state["active"], "Original collider");
    assert!(state["error"].is_null());
    assert_eq!(state["receipts"], 3);
    evidence
        .push(serde_json::json!({"stage":"reset","state":state,"hud_lines":hud.panels[0].lines}));
    host.key(InputKey::R, false).unwrap();
    host.key(InputKey::T, true).unwrap();
    host.tick().unwrap();
    settle(&mut host, &observed);
    let (state, hud) = observation(&observed);
    assert_eq!(state["active"], "Cooked mesh");
    assert!(state["error"].is_null());
    assert_eq!(state["requests"], 4);
    assert_eq!(state["receipts"], 4);
    assert!((state["query_distance"].as_f64().unwrap() - 8.5).abs() < 0.001);
    evidence.push(
        serde_json::json!({"stage":"recovered","state":state,"hud_lines":hud.panels[0].lines}),
    );
    assert_eq!(
        host.capture_view([3., 3., 2.], [0., 1., -4.], 320, 240)
            .unwrap()
            .rgba8,
        pixels
    );
    zero(host.shutdown().unwrap());
    fs::write(out.join("mesh-presentation.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"stages":evidence,"original_distance":old,"held_input_no_duplicate":true,"scene_pixels_preserved":true,"shutdown_zero":true,"window_created":false,"native_hud_pixels_verified":false})).unwrap()).unwrap();
    println!("MESH_PRESENTATION_ACCEPTANCE {}", out.display());
}
