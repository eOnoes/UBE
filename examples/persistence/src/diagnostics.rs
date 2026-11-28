//! Opt-in, game-window acceptance telemetry. It never changes gameplay/input.
use engine::{ActionState, PlayerSnapshot, input::actions};
use serde_json::json;
use std::{
    fmt::Debug,
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};

fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("UBE_PERSISTENCE_TEST_TRACE").is_some())
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| u64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}
pub(super) fn frame(tick: u64, player: PlayerSnapshot, input: &ActionState) {
    if !enabled() {
        return;
    }
    let movement = [
        input.value(actions::FORWARD),
        input.value(actions::BACKWARD),
        input.value(actions::LEFT),
        input.value(actions::RIGHT),
    ];
    let save = input.just_pressed(crate::SAVE);
    let load = input.just_pressed(crate::LOAD);
    if !tick.is_multiple_of(6) && !save && !load && movement.iter().all(|v| v.abs() <= 0.0001) {
        return;
    }
    eprintln!(
        "PERSISTENCE_INPUT {}",
        json!({
            "kind":"frame","unix_millis":now(),"tick":tick,"position":player.position,
            "yaw":player.yaw,"pitch":player.pitch,"stance":format!("{:?}",player.stance),
            "camera":format!("{:?}",player.camera_mode),"movement_forward_back_left_right":movement,
            "sprint":input.value(actions::SPRINT),"save_pressed":save,"load_pressed":load
        })
    );
}
pub(super) fn request(tick: u64, action: &str, result: &impl Debug) {
    if enabled() {
        eprintln!(
            "PERSISTENCE_INPUT {}",
            json!({"kind":"request","unix_millis":now(),
            "tick":tick,"action":action,"result":format!("{result:?}")})
        );
    }
}
pub(super) fn event(tick: u64, event: &impl Debug) {
    if enabled() {
        eprintln!(
            "PERSISTENCE_INPUT {}",
            json!({"kind":"event","unix_millis":now(),
            "tick":tick,"event":format!("{event:?}")})
        );
    }
}
