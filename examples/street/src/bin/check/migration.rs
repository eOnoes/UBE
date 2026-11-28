//! Actual old-writer -> new coordinator -> cold current-reader acceptance.
use super::{Bootstrap, GameHost, Result, event, frame, fs, state};
use engine::{
    save_control::{SaveHandle, SaveOutcome},
    save_runtime::GameSaveState,
    *,
};
use engine_street::{FOLLOW_DISTANCE, START, State};
use std::{path::Path, time::Duration};

// Reproduce the committed v1 producer's save layout and both legacy navigation
// states. It intentionally keeps the default radius and does not normalize old
// stopped-follow goals. It is a separate producer, never the current Street.
struct LegacyWriter {
    state: State,
    selected: bool,
    error: Option<String>,
}
impl GamePlugin for LegacyWriter {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        self.state.ticks = ctx.clock().tick().number();
        if !self.selected {
            match ctx.request_player_actor(Some(self.state.player.clone())) {
                Ok(_) => self.selected = true,
                Err(error) => self.error = Some(error.to_string()),
            }
        }
        Some(GameFeedback::default())
    }
    fn save_state(&self) -> std::result::Result<GameSaveState, String> {
        if let Some(error) = &self.error {
            return Err(error.clone());
        }
        Ok(GameSaveState {
            version: 1,
            bytes: serde_json::to_vec(&self.state).map_err(|e| e.to_string())?,
        })
    }
}
fn snapshot(host: &GameHost, version: u32) -> Result<Vec<u8>> {
    let value = host.snapshot()?;
    if value.game().ok_or("missing migrated game")?.version != version {
        return Err("unexpected street payload version".into());
    }
    Ok(value.encode()?)
}
pub fn run(mode: &str, assets: &Path, out: &Path, following: bool) -> Result<()> {
    let handle = SaveHandle::new();
    let config = if mode == "legacy-create" {
        let (mut scene, mut game) = engine_street::create(handle.clone())?;
        game.state.following = following;
        let npc = game
            .state
            .npc
            .resolved(&scene)
            .ok_or("legacy NPC missing")?;
        let mut intent = *scene.nav_agent(npc).ok_or("legacy navigation missing")?;
        intent.goal = Some([4., 0., 4.]);
        intent.arrival_radius = NavAgent::default().arrival_radius;
        scene.try_set_nav_agent(npc, Some(intent))?;
        engine_street::config(
            scene,
            LegacyWriter {
                state: game.state,
                selected: false,
                error: None,
            },
            assets,
            &out.join("userdata"),
            handle.clone(),
        )?
    } else {
        engine_street::config(
            Scene::with_component_registry(engine_street::registry()?),
            Bootstrap,
            assets,
            &out.join("userdata"),
            handle.clone(),
        )?
    };
    let mut host = GameHost::new(config, START)?;
    host.wait_ready(Duration::from_secs(60))?;
    if mode == "legacy-create" {
        host.tick()?;
        host.tick()?;
        let id = handle.save("1")?;
        host.tick()?;
        if !matches!(
            event(&mut host, &handle, id)?.result,
            Ok(SaveOutcome::Saved { generation: 1, .. })
        ) {
            return Err("legacy writer save failed".into());
        }
        fs::write(out.join("legacy.snapshot.json"), snapshot(&host, 1)?)?;
        frame(&mut host, out, "legacy")?;
    } else {
        let generation = if mode == "legacy-migrate" { 1 } else { 2 };
        let id = handle.load("1")?;
        host.tick()?;
        match event(&mut host, &handle, id)?.result {
            Ok(SaveOutcome::Loaded {
                generation: actual, ..
            }) if actual == generation => {}
            value => return Err(format!("legacy/current load failed: {value:?}").into()),
        }
        let old = mode == "legacy-migrate";
        let name = if old { "legacy" } else { "migrated" };
        let bytes = snapshot(&host, if old { 1 } else { 2 })?;
        if bytes != fs::read(out.join(format!("{name}.snapshot.json")))? {
            return Err("cold legacy/current complete bytes differ before gameplay".into());
        }
        fs::write(out.join(format!("{mode}-loaded.snapshot.json")), &bytes)?;
        if frame(&mut host, out, &format!("{mode}-loaded"))?
            != fs::read(out.join(format!("{name}.rgba")))?
        {
            return Err("cold legacy/current pixels differ before gameplay".into());
        }
        let before = state(&host)?;
        let before_goal = host
            .scene()
            .nav_agent(
                before
                    .npc
                    .resolved(host.scene())
                    .ok_or("NPC before migration missing")?,
            )
            .ok_or("navigation before migration missing")?
            .goal;
        if before.following != following {
            return Err("legacy follow intent lost".into());
        }
        let player = before
            .player
            .resolved(host.scene())
            .ok_or("legacy player missing")?;
        let pose = host
            .scene()
            .world_matrix(player)
            .ok_or("player pose missing")?[3];
        let character = host
            .scene()
            .actor(player)
            .ok_or("player character missing")?
            .character;
        let motor = host
            .scene()
            .actor_motor(player)
            .ok_or("player motor missing")?;
        let feet = [
            pose[0],
            pose[1] - character.capsule_center_height(motor.stance),
            pose[2],
        ];
        host.tick()?;
        let after = state(&host)?;
        after.validate(host.scene())?;
        snapshot(&host, 2)?;
        let npc = after
            .npc
            .resolved(host.scene())
            .ok_or("migrated NPC missing")?;
        let intent = host
            .scene()
            .nav_agent(npc)
            .ok_or("migrated navigation missing")?;
        if after.carried != before.carried
            || after.door_open != before.door_open
            || after.following != before.following
            || after.ticks != before.ticks + 1
        {
            return Err("migration changed unrelated game state or clock".into());
        }
        if following {
            let goal = intent.goal.ok_or("migrated follower has no goal")?;
            if intent.arrival_radius != FOLLOW_DISTANCE
                || (old && goal != feet)
                || (!old && Some(goal) != before_goal)
            {
                return Err(
                    "legacy follower did not acquire actual player feet/personal space".into(),
                );
            }
        } else if intent.goal.is_some()
            || intent.arrival_radius != NavAgent::default().arrival_radius
        {
            return Err("stopped legacy follower retained old chase intent".into());
        }
        if old {
            let id = handle.save("1")?;
            host.tick()?;
            if !matches!(
                event(&mut host, &handle, id)?.result,
                Ok(SaveOutcome::Saved { generation: 2, .. })
            ) {
                return Err("migrated current-version save failed".into());
            }
            fs::write(out.join("migrated.snapshot.json"), snapshot(&host, 2)?)?;
            frame(&mut host, out, "migrated")?;
        }
    }
    let stats = host.shutdown()?;
    if (
        stats.live,
        stats.cpu_bytes,
        stats.gpu_bytes,
        stats.outstanding_jobs,
    ) != (0, 0, 0, 0)
    {
        return Err("street migration asset drain leaked".into());
    }
    fs::write(
        out.join(format!("{mode}-result.json")),
        serde_json::to_vec_pretty(&serde_json::json!({
            "passed":true,"mode":mode,"following":following,"asset_drain_zero":true,"native_window":false,
            "legacy_payload_version":1,"current_payload_version":2,"full_phase5_complete":false
        }))?,
    )?;
    println!("STREET {mode} PASS");
    Ok(())
}
