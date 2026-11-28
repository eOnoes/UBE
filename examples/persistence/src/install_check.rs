//! Unattended installed-game check. Each invocation owns a disposable roaming profile.
use engine::{
    AppConfig, AssetRoot, CameraMode, InputKey,
    headless_game::GameHost,
    save_control::{SaveHandle, SaveOutcome},
};
use std::{
    error::Error,
    fs,
    io::Write,
    path::Path,
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub(super) fn prepare_profile(phase: &str, dir: &Path) -> Result<()> {
    let base = std::env::var_os("APPDATA").ok_or("missing test profile")?;
    // The launcher explicitly redirects APPDATA inside this test directory.
    // Refuse to exercise a player's real settings or save slots.
    let profile = dir.canonicalize()?.join("profile");
    if Path::new(&base).canonicalize()? != profile {
        return Err("check requires APPDATA redirected to the test directory's profile".into());
    }
    if phase == "save" && fs::read_dir(&profile)?.next().is_some() {
        return Err("first launch requires an empty test profile".into());
    }
    Ok(())
}

pub(super) fn run(
    mut config: AppConfig,
    handle: &SaveHandle,
    root: &AssetRoot,
    phase: &str,
    dir: &Path,
) -> Result<()> {
    let expected = std::env::current_exe()?
        .parent()
        .ok_or("missing executable directory")?
        .join("assets.pak")
        .canonicalize()?;
    if !root.is_packed() || root.path() != expected {
        return Err("game did not discover its executable-relative asset pack".into());
    }
    let save = phase == "save";
    if save {
        let mut prefs = config.settings_preferences()?;
        prefs.camera_mode = CameraMode::FirstPerson;
        config.save_settings_preferences(&prefs)?;
    }
    let mut host = GameHost::new(config, [-4., 1., -4.9])?;
    host.wait_ready(Duration::from_secs(45))?;
    if host.player().camera_mode != CameraMode::FirstPerson {
        return Err("first-person preference was not restored at startup".into());
    }
    let neutral = host.capture_view([0., 5., 9.], [0., 1., -4.], 384, 256)?;
    let ticket = if save {
        for key in [InputKey::E, InputKey::R] {
            host.key(key, true)?;
        }
        host.tick()?;
        for key in [InputKey::E, InputKey::R] {
            host.key(key, false)?;
        }
        handle.save("package-check")?
    } else {
        handle.load("package-check")?
    };
    host.tick()?;
    let deadline = Instant::now() + Duration::from_secs(45);
    let tick = loop {
        host.poll()?;
        if let Some(event) = handle.poll()?.into_iter().next() {
            if event.request_id != ticket {
                return Err("unexpected save event".into());
            }
            match event.result? {
                SaveOutcome::Saved {
                    generation: 1,
                    completed_tick,
                    ..
                } if save => break completed_tick,
                SaveOutcome::Loaded {
                    generation: 1,
                    completed_tick,
                    ..
                } if !save => break completed_tick,
                other => return Err(format!("unexpected save result {other:?}").into()),
            }
        }
        if Instant::now() > deadline {
            return Err("package save/load timed out".into());
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    host.wait_ready(Duration::from_secs(45))?;
    let snapshot = host.snapshot()?;
    let game: serde_json::Value =
        serde_json::from_slice(&snapshot.game().ok_or("missing game")?.bytes)?;
    if game["open"] != true || game["carried"] != 1 {
        return Err("expected open doors and one carried supply".into());
    }
    let frame = host.capture_view([0., 5., 9.], [0., 1., -4.], 384, 256)?;
    if frame.draw_calls == 0 || frame.triangles == 0 || neutral.rgba8 == frame.rgba8 {
        return Err("door interaction did not change the rendered scene".into());
    }
    let bytes = snapshot.encode()?;
    for (name, data) in [
        ("expected.snapshot", bytes.as_slice()),
        ("expected.rgba", frame.rgba8.as_slice()),
    ] {
        let path = dir.join(name);
        if save {
            fs::File::create_new(path)?.write_all(data)?;
        } else if fs::read(path)? != data {
            return Err(format!("restored {name} differs from first launch").into());
        }
    }
    let receipt = serde_json::json!({"phase":phase,"passed":true,"generation":1,"tick":tick,"game":game,
        "camera":"first_person","adapter":host.adapter_name(),"draw_calls":frame.draw_calls,"triangles":frame.triangles,"pack":expected});
    host.shutdown()?;
    fs::File::create_new(dir.join(format!("{phase}.json")))?
        .write_all(&serde_json::to_vec_pretty(&receipt)?)?;
    Ok(())
}
