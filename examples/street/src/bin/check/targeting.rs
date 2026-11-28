use super::*;

pub(super) fn camera(host: &mut GameHost, mode: CameraMode) -> Result<()> {
    for _ in 0..3 {
        if host.player().camera_mode == mode {
            return Ok(());
        }
        press(host, InputKey::V)?;
    }
    Err("camera mode did not cycle".into())
}

pub(super) fn aim(host: &mut GameHost, entity: &EntityRef) -> Result<()> {
    let session = host.session()?;
    let mut origin = host.player().position;
    let height = session
        .character
        .capsule_center_height(session.motor.stance);
    origin[1] -= height;
    origin[1] += match host.player().camera_mode {
        CameraMode::FirstPerson => session.character.eye_height(session.motor.stance),
        CameraMode::ThirdPerson => session.camera.third_person_target_offset[1],
        _ => return Err("aim requires first or third person".into()),
    };
    let target = position(host, entity)?;
    let dx = target[0] - origin[0];
    let dz = target[2] - origin[2];
    host.set_look(dx.atan2(-dz), (target[1] - origin[1]).atan2(dx.hypot(dz)))?;
    host.tick()?;
    Ok(())
}

/// Use ordinary player movement so every turn, collision and door approach
/// exercises the same input and motor as a player at the keyboard.
pub(super) fn walk(host: &mut GameHost, x: f32, z: f32) -> Result<()> {
    if walk_within(host, x, z)? {
        return Ok(());
    }
    Err(format!(
        "player did not reach ({x},{z}) from {:?}",
        host.player().position
    )
    .into())
}

fn walk_within(host: &mut GameHost, x: f32, z: f32) -> Result<bool> {
    host.key(InputKey::W, true)?;
    for _ in 0..300 {
        let p = host.player().position;
        let (dx, dz) = (x - p[0], z - p[2]);
        if dx.hypot(dz) < 0.12 {
            host.key(InputKey::W, false)?;
            host.tick()?;
            return Ok(true);
        }
        host.set_look(dx.atan2(-dz), 0.)?;
        host.tick()?;
    }
    host.key(InputKey::W, false)?;
    host.tick()?;
    Ok(false)
}

/// The follower can stand between the player and the closed door. Find a
/// visible approach with normal movement and record what the player saw.
pub(super) fn approach_closed_door(host: &mut GameHost, seen: &Observer, out: &Path) -> Result<()> {
    let door = state(host)?.door;
    let mut attempts = Vec::new();
    for (x, z) in [(-0.8, 0.35), (-1.3, 0.65), (-1.4, -0.52), (-0.7, -1.35)] {
        let reached = walk_within(host, x, z)?;
        aim(host, &door)?;
        let witness = seen.lock().unwrap().clone();
        let visible = witness.prompt == "E: Open door";
        attempts.push(serde_json::json!({"waypoint":[x,z], "reached":reached, "feet":witness.player_feet, "npc":witness.npc_feet, "prompt":witness.prompt}));
        fs::write(
            out.join("reopen-approaches.json"),
            serde_json::to_vec_pretty(&attempts)?,
        )?;
        if visible {
            return Ok(());
        }
    }
    Err("no visible approach to the closed door; see reopen-approaches.json".into())
}

pub(super) fn check(host: &mut GameHost, seen: &Observer) -> Result<()> {
    ticks(host, 12)?;
    let s = state(host)?;
    let prompt = || seen.lock().unwrap().prompt.clone();
    press(host, InputKey::E)?;
    press(host, InputKey::R)?;
    if state(host)?.door_open || state(host)?.carried != 0 || !prompt().is_empty() {
        return Err("looking away still allowed interaction".into());
    }
    for (mode, count) in [(CameraMode::FirstPerson, 1), (CameraMode::ThirdPerson, 2)] {
        camera(host, mode)?;
        aim(host, &s.storage)?;
        if prompt() != "E: Collect supply" {
            return Err(format!("missing storage prompt in {mode:?}: {}", prompt()).into());
        }
        press(host, InputKey::E)?;
        if state(host)?.carried != count {
            return Err("targeted storage use failed".into());
        }
    }
    for _ in 2..20 {
        press(host, InputKey::R)?;
    }
    press(host, InputKey::E)?;
    if state(host)?.carried != 20 || prompt() != "Storage empty" {
        return Err("empty storage still offered a supply".into());
    }
    camera(host, CameraMode::FirstPerson)?;
    walk(host, 4., 5.5)?;
    walk(host, 0., 5.5)?;
    aim(host, &s.door)?;
    press(host, InputKey::E)?;
    if state(host)?.door_open || !prompt().is_empty() {
        return Err("a distant door offered interaction".into());
    }
    walk(host, 0., -0.5)?;
    aim(host, &s.door)?;
    if prompt() != "E: Open door" {
        return Err(format!("missing open prompt: {}", prompt()).into());
    }
    press(host, InputKey::E)?;
    ticks(host, 240)?;
    aim(host, &s.door)?;
    if !state(host)?.door_open || prompt() != "E: Close door" {
        return Err("missing close interaction".into());
    }
    press(host, InputKey::E)?;
    ticks(host, 240)?;
    if state(host)?.door_open || seen.lock().unwrap().door_angle.abs() > 0.1 {
        return Err("aimed close failed".into());
    }
    Ok(())
}
