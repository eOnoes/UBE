use engine::{
    AppConfig,
    playtest::{MAX_PLAYTEST_TICKS, live::LiveSessionConfig},
};
use std::{error::Error, ffi::OsString};
pub fn configuration(
    config: AppConfig,
    mut args: Vec<OsString>,
    capture: Option<engine::playtest::logs::LogCapture>,
) -> Result<AppConfig, Box<dyn Error>> {
    let assert_logs = if let Some(index) = args.iter().position(|a| a == "--assert-no-errors") {
        args.remove(index);
        if args.iter().any(|a| a == "--assert-no-errors") {
            return Err("duplicate --assert-no-errors".into());
        }
        true
    } else {
        false
    };
    let screenshots = if let Some(index) = args.iter().position(|a| a == "--screenshots") {
        if index + 2 != args.len() {
            return Err("--screenshots requires one final PLAN_JSON path".into());
        }
        let path = args[index + 1].clone();
        args.truncate(index);
        Some(engine::playtest::screenshots::load_screenshot_plan(path)?)
    } else {
        None
    };
    let record = args.first().is_some_and(|a| a == "--record");
    let expected = if record { 4 } else { 3 };
    if args.len() < expected || args.len() > expected + 1 {
        return Err("usage: --record NEW_TRACE NEW_REPORT TICKS [SCENE] | --replay TRACE NEW_REPORT [SCENE]".into());
    }
    let session = if record {
        let ticks: usize = args[3].to_str().ok_or("tick count must be UTF8")?.parse()?;
        if !(1..=MAX_PLAYTEST_TICKS).contains(&ticks) {
            return Err("tick count must be1..108000".into());
        }
        LiveSessionConfig::record(&args[1], &args[2], ticks)
    } else {
        LiveSessionConfig::replay(&args[1], &args[2])
    };
    let session = if let Some(requests) = screenshots {
        session.with_screenshots(requests)
    } else {
        session
    };
    let session = if assert_logs {
        session.with_log_assertions(capture.ok_or("--assert-no-errors requires log capture")?)
    } else {
        session
    };
    let mut config = config.without_audio().with_playtest_session(session);
    if let Some(scene) = args.get(expected) {
        config = config.with_scene_path(scene);
    }
    Ok(config)
}
