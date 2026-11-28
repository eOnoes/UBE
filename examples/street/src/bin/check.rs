//! Unattended production GPU/save smoke; no native window or physical input.
use engine::{
    headless_game::GameHost,
    save_control::{SaveEvent, SaveHandle, SaveOutcome},
    *,
};
use engine_street::{START, State};
#[path = "check/assets.rs"]
mod asset_cases;
#[path = "check/migration.rs"]
mod migration;
#[path = "check/probe.rs"]
mod probe;
#[path = "check/targeting.rs"]
mod targeting;
use probe::{Observed, ObservedFactory, Observer};
use std::{
    error::Error,
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
type Result<T> = std::result::Result<T, Box<dyn Error>>;
fn state(host: &GameHost) -> Result<State> {
    let snapshot = host.snapshot()?;
    Ok(serde_json::from_slice(
        &snapshot.game().ok_or("street game missing")?.bytes,
    )?)
}
fn press(host: &mut GameHost, key: InputKey) -> Result<()> {
    host.key(key, true)?;
    host.tick()?;
    host.key(key, false)?;
    host.tick()?;
    Ok(())
}
fn ticks(host: &mut GameHost, n: usize) -> Result<()> {
    for _ in 0..n {
        host.tick()?;
        std::thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}
fn event(host: &mut GameHost, handle: &SaveHandle, id: u64) -> Result<SaveEvent> {
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        host.poll()?;
        for e in handle.poll()? {
            if e.request_id == id {
                return Ok(e);
            }
        }
        if Instant::now() > deadline {
            return Err("street save request timeout".into());
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn frame(host: &mut GameHost, out: &Path, name: &str) -> Result<Vec<u8>> {
    let f = host.capture(640, 360)?;
    // Shared box instances are deliberately batched; one draw can contain the
    // entire visible block. Do not confuse batching with missing geometry.
    if f.draw_calls == 0 || f.triangles < 12 {
        return Err("incomplete street graphics".into());
    }
    fs::write(
        out.join(format!("{name}-draw.json")),
        serde_json::to_vec_pretty(
            &serde_json::json!({"draw_calls":f.draw_calls,"triangles":f.triangles}),
        )?,
    )?;
    fs::write(out.join(format!("{name}.rgba")), &f.rgba8)?;
    Ok(f.rgba8)
}
fn position(host: &GameHost, target: &EntityRef) -> Result<[f32; 3]> {
    let e = target.resolved(host.scene()).ok_or("body missing")?;
    let p = host
        .scene()
        .world_matrix(e)
        .ok_or("body world pose missing")?[3];
    Ok([p[0], p[1], p[2]])
}
fn arrive(
    host: &mut GameHost,
    seen: &Observer,
    out: &Path,
    name: &str,
    goal: [f32; 3],
) -> Result<()> {
    // This includes the unoptimized asynchronous native bake. The corrected
    // short-tread kernel takes about3x the old disconnected bake in debug;
    // allow a bounded300s, retaining actual progress and failure traces.
    let deadline = Instant::now() + Duration::from_secs(300);
    let mut samples = Vec::new();
    let mut n = 0_u64;
    while Instant::now() < deadline {
        let s = state(host)?;
        let entity = s.npc.resolved(host.scene()).ok_or("NPC missing")?;
        let motor = host
            .scene()
            .actor_motor(entity)
            .ok_or("NPC motor missing")?;
        let definition = host.scene().actor(entity).ok_or("NPC definition missing")?;
        let radius = host
            .scene()
            .nav_agent(entity)
            .ok_or("NPC intent missing")?
            .arrival_radius;
        let mut feet = position(host, &s.npc)?;
        feet[1] -= definition.character.capsule_center_height(motor.stance);
        if n.is_multiple_of(30) {
            samples.push(serde_json::json!({"tick":host.completed_tick(),"feet":feet,"grounded":motor.grounded}));
        }
        let error = feet
            .into_iter()
            .zip(goal)
            .map(|(a, b)| (a - b).powi(2))
            .sum::<f32>();
        if motor.grounded
            && error <= radius * radius
            && seen.lock().unwrap().agent == Some(NavigationAgentStatus::Arrived)
        {
            fs::write(
                out.join(format!("{name}-arrival.json")),
                serde_json::to_vec_pretty(
                    &serde_json::json!({"feet":feet,"goal":goal,"radius":radius,"distance":error.sqrt(),
                    "status":"Arrived","tick":host.completed_tick()}),
                )?,
            )?;
            fs::write(
                out.join(format!("{name}-route.json")),
                serde_json::to_vec_pretty(&samples)?,
            )?;
            eprintln!("STREET NPC reached {name} at {feet:?}");
            return Ok(());
        }
        if Instant::now() > deadline {
            break;
        }
        host.tick()?;
        n += 1;
        std::thread::sleep(Duration::from_millis(5));
    }
    fs::write(
        out.join(format!("{name}-failed.snapshot.json")),
        host.snapshot()?.encode()?,
    )?;
    fs::write(
        out.join(format!("{name}-failed-observer.txt")),
        format!("{:#?}", seen.lock().unwrap()),
    )?;
    fs::write(
        out.join(format!("{name}-route.json")),
        serde_json::to_vec_pretty(&samples)?,
    )?;
    Err(format!("NPC did not reach {name}; see route and snapshot").into())
}
fn wait_seen(
    host: &mut GameHost,
    seen: &Observer,
    out: &Path,
    name: &str,
    ready: impl Fn(&probe::Seen) -> bool,
) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(300);
    while Instant::now() < deadline {
        let observed = seen.lock().unwrap().clone();
        if !observed.errors.is_empty() {
            return Err(format!("street command failures: {:?}", observed.errors).into());
        }
        if ready(&observed) {
            fs::write(
                out.join(format!("{name}-observer.txt")),
                format!("{observed:#?}"),
            )?;
            fs::write(
                out.join(format!("{name}-path.json")),
                serde_json::to_vec_pretty(&observed.path)?,
            )?;
            return Ok(());
        }
        host.tick()?;
        std::thread::sleep(Duration::from_millis(5));
    }
    fs::write(
        out.join(format!("{name}-failed.snapshot.json")),
        host.snapshot()?.encode()?,
    )?;
    fs::write(
        out.join(format!("{name}-failed-observer.txt")),
        format!("{:#?}", seen.lock().unwrap()),
    )?;
    Err(format!("street observation timed out: {name}").into())
}
fn navigation_controls(host: &mut GameHost, seen: &Observer, out: &Path) -> Result<()> {
    press(host, InputKey::N)?;
    arrive(host, seen, out, "return-left", engine_street::GOALS[2])?;
    press(host, InputKey::N)?;
    wait_seen(host, seen, out, "open-door-route", |s| {
        s.open_route_seen
            && !s.blocker_enabled
            && s.joint_active
            && s.npc_feet.is_some_and(|p| p[0] < -2.5)
            && probe::doorway_crossing(&s.path).is_some_and(|z| (-1.8..=-0.2).contains(&z))
    })?;
    let door = state(host)?.door;
    targeting::aim(host, &door)?;
    press(host, InputKey::E)?;
    wait_seen(host, seen, out, "closing-hides-old-route", |s| {
        s.blocker_enabled
            && s.profile == Some(NavigationProfileStatus::Building)
            && s.path.is_empty()
    })?;
    wait_seen(host, seen, out, "closed-door-reroute", |s| {
        s.blocker_enabled
            && s.joint_active
            && probe::doorway_crossing(&s.path).is_some_and(|z| z > 2.2)
    })?;
    arrive(host, seen, out, "rerouted-right", engine_street::GOALS[0])?;
    let closed = seen.lock().unwrap().clone();
    if !closed.closed_route_seen || closed.door_angle.abs() > 0.1 {
        return Err("closed route or actual physical hinge close was not proven".into());
    }
    // Approach from the side after the NPC settles in front of the door.
    targeting::approach_closed_door(host, seen, out)?;
    press(host, InputKey::E)?;
    if !state(host)?.door_open {
        return Err("reopen interaction did not engage the hinge motor".into());
    }
    // Clear the swing before waiting. The NPC can push an idle player back
    // into the moving leaf. Navigation must still wait for the physical hinge.
    targeting::walk(host, 0., 4.5)?;
    wait_seen(host, seen, out, "door-reopened", |s| {
        s.joint_active && !s.blocker_enabled && s.door_angle.abs() > 1.25
    })?;
    // Door physics can move the nearby NPC before follow begins. Give the
    // approach enough room to demonstrate both travel and personal space.
    let start_gap = |host: &GameHost| -> Result<f32> {
        let game = state(host)?;
        let npc = position(host, &game.npc)?;
        let player = position(host, &game.player)?;
        Ok((npc[0] - player[0]).hypot(npc[2] - player[2]))
    };
    let required_gap = engine_street::FOLLOW_DISTANCE + 0.75;
    if start_gap(host)? < required_gap {
        let npc = position(host, &state(host)?.npc)?;
        let x = if npc[0] <= 0. { 3. } else { -3. };
        targeting::walk(host, x, 4.5)?;
    }
    let gap = start_gap(host)?;
    if gap < required_gap {
        return Err(format!("could not establish follow start separation: {gap:.3} m").into());
    }
    let before = seen
        .lock()
        .unwrap()
        .npc_feet
        .ok_or("NPC observation missing")?;
    press(host, InputKey::F)?;
    let target = seen
        .lock()
        .unwrap()
        .player_feet
        .ok_or("player observation missing")?;
    arrive(host, seen, out, "follow-player", target)?;
    let after = seen
        .lock()
        .unwrap()
        .npc_feet
        .ok_or("NPC observation missing")?;
    let separation = after
        .into_iter()
        .zip(target)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f32>()
        .sqrt();
    let travel = before
        .into_iter()
        .zip(after)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f32>()
        .sqrt();
    fs::write(
        out.join("follow-movement.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "before":before,"after":after,"goal":target,"initial_horizontal_separation":gap,
            "travel":travel,"final_separation":separation,"following":state(host)?.following
        }))?,
    )?;
    if !state(host)?.following || separation < 0.59 || travel < 0.5 {
        return Err("NPC follow did not move with physical standoff".into());
    }
    press(host, InputKey::F)?;
    wait_seen(host, seen, out, "follow-stopped", |s| {
        s.agent == Some(NavigationAgentStatus::Idle)
    })?;
    let stopped = state(host)?;
    let entity = stopped.npc.resolved(host.scene()).ok_or("NPC missing")?;
    if stopped.following
        || host
            .scene()
            .nav_agent(entity)
            .ok_or("NPC intent missing")?
            .goal
            .is_some()
    {
        return Err("stopping follow did not clear the navigation goal".into());
    }
    press(host, InputKey::N)?;
    arrive(host, seen, out, "final-upstairs", engine_street::GOALS[1])?;
    targeting::walk(host, 0., -0.5)?;
    fs::write(
        out.join("navigation-controls.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
        "passed":true,"configured_arrival":true,"open_door_path":true,"closing_hides_old_path":true,
        "closed_door_reroute":true,"real_hinge_close":true,"follow_standoff":separation,
        "follow_stops_idle":true,"final_waypoint_radius":NavAgent::default().arrival_radius}))?,
    )?;
    Ok(())
}
struct Bootstrap;
impl GamePlugin for Bootstrap {
    fn fixed_update_gameplay(&mut self, _: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        Some(GameFeedback::default())
    }
}
fn run() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .with_target(false)
        .init();
    let args: Vec<String> = std::env::args().collect();
    let mode = args
        .get(1)
        .ok_or("expected create/restore, asset root, output directory")?;
    let assets = PathBuf::from(args.get(2).ok_or("asset root missing")?);
    let out = PathBuf::from(args.get(3).ok_or("output missing")?);
    fs::create_dir_all(&out)?;
    if mode == "prepare" {
        return asset_cases::prepare(&assets, &out);
    }
    if matches!(
        mode.as_str(),
        "legacy-create" | "legacy-migrate" | "migrated-restore"
    ) {
        return migration::run(
            mode,
            &assets,
            &out,
            args.get(4).is_some_and(|s| s == "following"),
        );
    }
    let geometry = if args.get(4).is_some_and(|s| s == "mesh") {
        engine_street::GeometryMode::CookedMeshes
    } else {
        engine_street::GeometryMode::Primitives
    };
    let model = args
        .get(5)
        .map(String::as_str)
        .unwrap_or(engine_street::MODEL);
    if mode == "replay" {
        return asset_cases::replay(&assets, &out, model, geometry);
    }
    let handle = SaveHandle::new();
    let seen = Observer::default();
    let asset_root = AssetRoot::discover(Some(&assets))?;
    let (scene, game) =
        engine_street::create_from_assets(&asset_root, handle.clone(), model, geometry)?;
    let mut config = engine_street::config(
        scene,
        Observed::new(game, seen.clone()),
        &assets,
        &out.join("userdata"),
        handle.clone(),
    )?
    .with_save_factory(ObservedFactory::new(handle.clone(), seen.clone()));
    if mode == "restore" {
        config = config
            .with_scene(Scene::with_component_registry(engine_street::registry()?))
            .with_game_plugin(Bootstrap);
    }
    let mut host = GameHost::new(config, START)?;
    eprintln!("STREET host created");
    host.wait_ready(Duration::from_secs(60))?;
    eprintln!("STREET assets ready");
    if mode == "interaction" {
        targeting::check(&mut host, &seen)?;
    } else if mode == "create" {
        ticks(&mut host, 20)?;
        let geometry_observation = seen.lock().unwrap().clone();
        if geometry == engine_street::GeometryMode::CookedMeshes
            && (geometry_observation.cooked_colliders != 2
                || !geometry_observation.cooked_floor_query
                || !host.scene().mesh_colliders_resolved())
        {
            return Err("cooked street requires prepared triangle floor/convex crate and actual native floor ray".into());
        }
        fs::write(
            out.join("geometry.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
            "mode":format!("{geometry:?}"),"model":model,"cooked_colliders":geometry_observation.cooked_colliders,
            "cooked_floor_query":geometry_observation.cooked_floor_query,"resolved":host.scene().mesh_colliders_resolved()}))?,
        )?;
        eprintln!("STREET first20 ticks completed");
        let overview = host.capture_view([15., 16., 20.], [-1., 1., -1.], 960, 540)?;
        fs::write(out.join("overview.rgba"), overview.rgba8)?;
        let initial = state(&host)?;
        let crate_before = position(&host, &initial.crate_body)?;
        targeting::aim(&mut host, &initial.storage)?;
        press(&mut host, InputKey::R)?;
        host.set_look(0., 0.)?;
        if state(&host)?.carried != 1 {
            return Err("nearby storage interaction failed".into());
        }
        frame(&mut host, &out, "third-before-walk")?;
        host.key(InputKey::W, true)?;
        // Reverse inside the sensor. A fixed duration can carry the player
        // through the far edge and legitimately produce a second crossing.
        for _ in 0..150 {
            host.tick()?;
            if state(&host)?.enters > 0 {
                break;
            }
        }
        host.key(InputKey::W, false)?;
        let inside = state(&host)?;
        if inside.enters != 1 || inside.exits != 0 {
            return Err("expected one trigger entry before reversing".into());
        }
        // Push into the sensor, then deliberately back out. A crate can slow a
        // forward traversal; elapsed input alone does not prove a sensor exit.
        host.key(InputKey::S, true)?;
        ticks(&mut host, 60)?;
        host.key(InputKey::S, false)?;
        ticks(&mut host, 5)?;
        let crate_after = position(&host, &initial.crate_body)?;
        let s = state(&host)?;
        fs::write(
            out.join("movement.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
            "player":host.player().position,"crate_before":crate_before,"crate_after":crate_after,
            "enters":s.enters,"exits":s.exits}))?,
        )?;
        if (crate_before[2] - crate_after[2]).abs() < 0.2 || s.enters != 1 || s.exits != 1 {
            return Err(
                "crate pushing or exactly-once trigger traversal failed (see movement.json)".into(),
            );
        }
        targeting::walk(&mut host, 4., 5.5)?;
        targeting::walk(&mut host, 0., 5.5)?;
        targeting::walk(&mut host, 0., -0.5)?;
        targeting::aim(&mut host, &initial.door)?;
        press(&mut host, InputKey::E)?;
        ticks(&mut host, 240)?;
        let s = state(&host)?;
        let door = s.door.resolved(host.scene()).ok_or("door missing")?;
        let m = host
            .scene()
            .world_matrix(door)
            .ok_or("door matrix missing")?;
        let angle = m[2][0].atan2(m[2][2]);
        let blocker = s.blocker.resolved(host.scene()).ok_or("blocker missing")?;
        fs::write(out.join("door.snapshot.json"), host.snapshot()?.encode()?)?;
        eprintln!(
            "STREET door intent={} angle={angle} joint={:?}",
            s.door_open,
            host.scene()
                .joint(s.joint.resolved(host.scene()).ok_or("hinge missing")?)
        );
        if angle.abs() < 1.25
            || host
                .scene()
                .nav_obstacle(blocker)
                .ok_or("blocker missing")?
                .enabled
        {
            return Err(format!("physical door failed to clear, angle={angle}").into());
        }
        press(&mut host, InputKey::V)?;
        press(&mut host, InputKey::V)?;
        frame(&mut host, &out, "first")?;
        press(&mut host, InputKey::V)?;
        arrive(
            &mut host,
            &seen,
            &out,
            "other-room",
            engine_street::GOALS[0],
        )?;
        press(&mut host, InputKey::N)?;
        arrive(&mut host, &seen, &out, "upstairs", engine_street::GOALS[1])?;
        navigation_controls(&mut host, &seen, &out)?;
        let id = handle.save("1")?;
        host.tick()?;
        if !matches!(
            event(&mut host, &handle, id)?.result,
            Ok(SaveOutcome::Saved { generation: 1, .. })
        ) {
            return Err("street save failed".into());
        }
        let saved = host.snapshot()?.encode()?;
        fs::write(out.join("saved.snapshot.json"), saved)?;
        frame(&mut host, &out, "saved")?;
    } else if mode == "restore" {
        let id = handle.load("1")?;
        host.tick()?;
        if !matches!(
            event(&mut host, &handle, id)?.result,
            Ok(SaveOutcome::Loaded { generation: 1, .. })
        ) {
            return Err("fresh-process street load failed".into());
        }
        let restored = host.snapshot()?.encode()?;
        fs::write(out.join("restored.snapshot.json"), &restored)?;
        if restored != fs::read(out.join("saved.snapshot.json"))? {
            return Err("fresh-process complete bytes differ".into());
        }
        if frame(&mut host, &out, "restored")? != fs::read(out.join("saved.rgba"))? {
            return Err("fresh-process restored pixels differ".into());
        }
        ticks(&mut host, 120)?;
        let door = state(&host)?.door;
        targeting::aim(&mut host, &door)?;
        press(&mut host, InputKey::E)?;
        ticks(&mut host, 240)?;
        let s = state(&host)?;
        let observed = seen.lock().unwrap().clone();
        if s.door_open
            || observed.door_angle.abs() > 0.1
            || !observed.joint_active
            || !host
                .scene()
                .nav_obstacle(s.blocker.resolved(host.scene()).ok_or("blocker")?)
                .ok_or("blocker")?
                .enabled
        {
            return Err("restored door closing did not restore logical block".into());
        }
        frame(&mut host, &out, "restored-closed")?;
    } else {
        return Err("unknown street check mode".into());
    }
    let stats = host.shutdown()?;
    if (
        stats.live,
        stats.cpu_bytes,
        stats.gpu_bytes,
        stats.outstanding_jobs,
    ) != (0, 0, 0, 0)
    {
        return Err("street asset drain leaked".into());
    }
    fs::write(
        out.join(format!("{mode}-result.json")),
        serde_json::to_vec_pretty(
            &serde_json::json!({"passed":true,"mode":mode,"asset_drain_zero":true,"native_window":false,"full_phase5_complete":false}),
        )?,
    )?;
    println!("STREET {mode} PASS");
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("STREET CHECK FAIL: {error}");
        let mut source = error.source();
        while let Some(cause) = source {
            eprintln!("caused by: {cause}");
            source = cause.source();
        }
        std::process::exit(1);
    }
}
