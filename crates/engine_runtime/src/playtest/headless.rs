//! Scripted real game/physics/assets/GPU sessions without platform or device services.
use super::*;
use crate::{
    AppConfig, RuntimeError,
    asset_runtime::RuntimeAssets,
    audio_runtime::{RuntimeAudio, RuntimeUploader},
    gameplay_step, live_runtime,
    movement_audio::FootstepCadence,
    screenshot_runtime,
    simulation::{SIMULATION_STEP, Simulation},
};
use std::{path::PathBuf, time::Instant};
mod checkpoint;
pub const HEADLESS_SCRIPT_VERSION: u32 = 1;
/// Initial capsule pose/settings and one routed input snapshot per recorded tick.
/// Replay accepts an empty input list and consumes the validated trace instead.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeadlessScript {
    pub version: u32,
    pub start: [f32; 3],
    #[serde(default)]
    pub initial_look: [f32; 2],
    #[serde(default)]
    pub seed: Option<u64>,
    #[serde(default)]
    pub camera_mode: Option<CameraMode>,
    #[serde(default)]
    pub inputs: Vec<ReplayInput>,
}
impl HeadlessScript {
    pub fn new(start: [f32; 3], inputs: Vec<ReplayInput>) -> Self {
        Self {
            version: HEADLESS_SCRIPT_VERSION,
            start,
            initial_look: [0., 0.],
            seed: None,
            camera_mode: None,
            inputs,
        }
    }
    pub fn load(path: impl AsRef<Path>) -> Result<Self, PlaytestError> {
        let script: Self = serde_json::from_slice(&read_limited(path.as_ref())?)?;
        script.validate()?;
        Ok(script)
    }
    pub fn save_new(&self, path: impl AsRef<Path>) -> Result<(), PlaytestError> {
        self.validate()?;
        write_json_new(path, self)
    }
    pub fn validate(&self) -> Result<(), PlaytestError> {
        if self.version != HEADLESS_SCRIPT_VERSION || self.inputs.len() > MAX_PLAYTEST_TICKS {
            return Err(invalid("invalid headless script version or tick count"));
        }
        if !self
            .start
            .iter()
            .all(|v| v.is_finite() && v.abs() <= engine_scene::MAX_COORDINATE)
        {
            return Err(invalid("invalid headless starting capsule centre"));
        }
        ReplayInput::capture(&ActionState::default(), self.initial_look)?;
        for input in &self.inputs {
            input.validate()?;
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug)]
/// Cooperative observed wall budget; driver calls and worker teardown cannot be preempted.
pub struct HeadlessOptions {
    pub max_wall_time: Duration,
}
impl Default for HeadlessOptions {
    fn default() -> Self {
        Self {
            max_wall_time: Duration::from_secs(300),
        }
    }
}

/// Run actual fixed gameplay and offscreen GPU capture, opening no native window or audio device.
/// Requires a configured session and explicitly disabled physical audio.
pub fn run(config: AppConfig, script: HeadlessScript) -> Result<live::LiveReport, RuntimeError> {
    run_with_options(config, script, HeadlessOptions::default())
}
/// As [`run`], with a validated 1 ms to 1 hour observed wall budget.
/// Prepared execution failures return a failed report; preparation/report I/O failures return Err.
pub fn run_with_options(
    config: AppConfig,
    script: HeadlessScript,
    options: HeadlessOptions,
) -> Result<live::LiveReport, RuntimeError> {
    execute(config, script, options, None)
}

/// Save to a new directory beside the report and reload the same completed
/// tick before consuming further input. Supply the same tick during replay.
/// The configured game must support saving and rebuilding its plugin.
pub fn run_with_checkpoint(
    config: AppConfig,
    script: HeadlessScript,
    options: HeadlessOptions,
    tick: u64,
) -> Result<live::LiveReport, RuntimeError> {
    execute(config, script, options, Some(tick))
}
fn execute(
    config: AppConfig,
    script: HeadlessScript,
    options: HeadlessOptions,
    checkpoint: Option<u64>,
) -> Result<live::LiveReport, RuntimeError> {
    let report = config.playtest_report_path().map(Path::to_path_buf);
    let result = run_validated(config, script, options, checkpoint);
    if let Err(error) = &result
        && let Some(path) = report
        && let Err(write_error) = write_failure_new(path, &invalid(format!("{error:?}")))
        && !matches!(&write_error,PlaytestError::Io(e) if e.kind()==std::io::ErrorKind::AlreadyExists)
    {
        tracing::warn!(%write_error,"headless failure report could not be created");
    }
    result
}
fn run_validated(
    mut config: AppConfig,
    script: HeadlessScript,
    options: HeadlessOptions,
    checkpoint: Option<u64>,
) -> Result<live::LiveReport, RuntimeError> {
    if config.playtest_report_path().is_none() {
        return Err(RuntimeError::playtest(invalid(
            "headless runner requires a playtest session",
        )));
    }
    if options.max_wall_time < Duration::from_millis(1)
        || options.max_wall_time > Duration::from_secs(3600)
    {
        return Err(RuntimeError::playtest(invalid(
            "headless wall budget must be1ms..1hour",
        )));
    }
    let deadline = Instant::now()
        .checked_add(options.max_wall_time)
        .ok_or_else(|| RuntimeError::playtest(invalid("invalid headless deadline")))?;
    script.validate().map_err(RuntimeError::playtest)?;
    config.validate_ui_scale()?;
    config.validate_settings()?;
    config
        .initialize_user_data()
        .map_err(RuntimeError::user_data)?;
    config.restore_startup_settings()?;
    if let Some(seed) = script.seed {
        config = config.with_simulation_seed(seed);
    }
    if let Some(mode) = script.camera_mode {
        config = config.with_camera_mode(mode);
    }
    let mut root = config
        .resolve_asset_root()
        .map_err(RuntimeError::asset_path)?;
    let checkpoint = checkpoint.map(|tick| {
        let mut path = config
            .playtest_report_path()
            .expect("validated report")
            .as_os_str()
            .to_os_string();
        path.push(".checkpoint");
        (tick, PathBuf::from(path))
    });
    let mut session = live_runtime::prepare_with_checkpoint(
        &mut config,
        &mut root,
        checkpoint.as_ref().map(|(tick, _)| *tick),
    )?
    .ok_or_else(|| {
        RuntimeError::playtest(invalid("headless runner requires a playtest session"))
    })?;
    session.headless();
    let result = run_world(config, script, &root, &mut session, deadline, checkpoint);
    session
        .finish(result.as_ref().err().map(|e| format!("{e:?}")))
        .map_err(RuntimeError::playtest)?;
    session
        .take_report()
        .ok_or_else(|| RuntimeError::playtest(invalid("headless report was not finalized")))
}

#[cfg(test)]
mod tests;
fn check_deadline(deadline: Instant) -> Result<(), RuntimeError> {
    if Instant::now() >= deadline {
        Err(RuntimeError::playtest(invalid(
            "headless wall-time budget exceeded",
        )))
    } else {
        Ok(())
    }
}
struct World {
    config: AppConfig,
    simulation: Simulation,
    physics: PhysicsWorld,
    camera: CameraController,
    input: crate::input::InputSystem,
    plugin: Option<Box<dyn crate::GamePlugin>>,
    services: crate::gameplay_context::GameplayServices,
    sounds: RuntimeAudio,
    footsteps: FootstepCadence,
    assets: RuntimeAssets,
    host: engine_render::HeadlessAssetHost,
    saves: Option<crate::save_control::SaveCoordinator>,
}
impl Drop for World {
    fn drop(&mut self) {
        self.saves.take();
        self.services.reset();
        self.sounds.clear();
        if let Err(error) = self.assets.shutdown(&mut RuntimeUploader {
            renderer: &mut self.host,
        }) {
            tracing::warn!(%error,"headless asset shutdown reported an error");
        }
        if let Err(error) = self.host.wait() {
            tracing::warn!(%error,"headless GPU cleanup reported an error");
        }
    }
}
fn run_world(
    mut config: AppConfig,
    script: HeadlessScript,
    root: &crate::AssetRoot,
    session: &mut live::Session,
    deadline: Instant,
    mut checkpoint: Option<(u64, PathBuf)>,
) -> Result<(), RuntimeError> {
    if checkpoint
        .as_ref()
        .is_some_and(|(tick, _)| *tick == 0 || *tick >= session.ticks() as u64)
    {
        return Err(RuntimeError::playtest(invalid(
            "checkpoint needs a completed tick before the final tick",
        )));
    }
    if !session.is_replay() && script.inputs.len() != session.ticks() {
        return Err(RuntimeError::playtest(invalid(
            "recording script input count must equal session ticks",
        )));
    }
    let character: engine_physics::ValidatedCharacterConfig = config
        .character()
        .try_into()
        .map_err(RuntimeError::character)?;
    let camera_settings = config
        .camera_config()
        .try_into()
        .map_err(RuntimeError::settings)?;
    let input =
        crate::input::InputSystem::new(config.take_input_map()).map_err(RuntimeError::input)?;
    let registry = crate::AssetRegistry::scan_legacy(root).map_err(RuntimeError::registry)?;
    let mut scene = live_runtime::initial_scene(&mut config, root, &registry)?;
    let mut assets =
        RuntimeAssets::new(root.clone(), registry, config.asset_server_config().clone())
            .map_err(RuntimeError::asset_server)?;
    assets
        .server
        .register_prefab_loader(config.component_registry().clone());
    assets.set_pose_limit(config.model_pose_cache_bytes());
    let sounds = RuntimeAudio::new(&config, &mut assets.server)?;
    let mut camera = CameraController::with_character(config.camera_mode(), character);
    camera.set_camera_config(camera_settings);
    camera.respawn(script.start);
    if !camera.set_playtest_look(script.initial_look[0], script.initial_look[1]) {
        return Err(RuntimeError::playtest(invalid(
            "initial headless look rejected",
        )));
    }
    let physics = PhysicsWorld::with_settings(&scene, camera.position(), character);
    scene.take_physics_changes();
    camera.apply_physics_correction(physics.position());
    let saves = crate::save_control::SaveCoordinator::from_config(&mut config, root.clone())
        .map_err(|e| RuntimeError::asset_settings(&e))?;
    if checkpoint.is_some() && saves.is_none() {
        return Err(RuntimeError::playtest(invalid(
            "checkpoint requires configured game save control",
        )));
    }
    let simulation = Simulation::from_scene(scene, config.take_scene_update());
    let plugin = config.take_game_plugin();
    check_deadline(deadline)?;
    let host = engine_render::HeadlessAssetHost::with_render_settings(
        config.frame_draw_limits(),
        config.render_settings(),
    )
    .map_err(|e| RuntimeError::playtest(invalid(e)))?;
    let mut world = World {
        config,
        simulation,
        physics,
        camera,
        input,
        plugin,
        services: Default::default(),
        sounds,
        footsteps: Default::default(),
        assets,
        host,
        saves,
    };
    let audio = None;
    while !session.done() {
        check_deadline(deadline)?;
        world
            .assets
            .live
            .sync(world.simulation.scene(), &mut world.assets.server);
        world.assets.server.commit(
            world.config.asset_commit_budget(),
            &mut RuntimeUploader {
                renderer: &mut world.host,
            },
        );
        match world.assets.poll_watched(world.simulation.scene()) {
            Some(crate::asset_runtime::WatchedOutcome::Ready(scene)) => {
                world.simulation.apply_watched_scene(scene);
                player_step::sync(
                    world.simulation.scene_mut(),
                    &mut world.physics,
                    &mut world.camera,
                );
                world.camera.reset_interpolation();
            }
            Some(crate::asset_runtime::WatchedOutcome::Rejected(error)) => {
                tracing::warn!(%error,"watched world update rejected; retaining working scene");
            }
            None => {}
        }
        world.assets.refresh_live_poses(world.simulation.scene());
        world
            .assets
            .refresh_live_materials(world.simulation.scene());
        world
            .assets
            .refresh_live_meshes(world.simulation.scene_mut());
        world.sounds.reap();
        world.sounds.update_emitters(world.simulation.scene());
        world
            .sounds
            .update_listener(&world.camera.authoritative_camera(), &audio);
        let scripted = if session.is_replay() {
            None
        } else {
            script.inputs.get(session.completed() as usize)
        };
        let outcome = gameplay_step::advance(
            &mut world.simulation,
            Some(session),
            gameplay_step::World {
                viewport_aspect: gameplay_step::configured_aspect(&world.config),
                layers: world.config.collision_layers(),
                physics: &mut world.physics,
                camera: &mut world.camera,
                input: &mut world.input,
                plugin: &mut world.plugin,
                services: &mut world.services,
                audio: &audio,
                sounds: &mut world.sounds,
                assets: &mut world.assets,
                footsteps: &mut world.footsteps,
                seed: world.config.simulation_seed(),
                scripted,
                saves: world.saves.as_mut(),
            },
            SIMULATION_STEP,
        )
        .map_err(RuntimeError::playtest)?;
        let captured = screenshot_runtime::process(
            session,
            world.simulation.scene(),
            crate::camera_mode::subject_owner(world.simulation.scene(), Some(&world.physics)),
            &mut world.assets,
            &mut screenshot_runtime::Offscreen {
                host: &mut world.host,
                clear: world.config.render_settings().clear_color,
            },
        )
        .map_err(RuntimeError::playtest)?;
        check_deadline(deadline)?;
        if checkpoint
            .as_ref()
            .is_some_and(|(tick, _)| *tick == session.completed())
        {
            let (tick, directory) = checkpoint.take().expect("scheduled checkpoint");
            session.checkpoint_restored(checkpoint::round_trip(
                &mut world, tick, directory, deadline,
            )?);
        }
        if outcome.steps == 0 && !captured {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    // A session without screenshot readback must also observe deferred GPU errors
    // before finalizing a successful report. Drop remains a cleanup fallback.
    world
        .host
        .wait()
        .map_err(|e| RuntimeError::playtest(invalid(e)))?;
    check_deadline(deadline)?;
    Ok(())
}
