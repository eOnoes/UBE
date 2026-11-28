//! One fixed gameplay path for ordinary applications and controlled replay sessions.
use crate::{
    playtest::{
        PlaytestError,
        live::{Observation, Session},
    },
    simulation::{Simulation, StepBoundary},
    *,
};
use std::time::Duration;
pub(crate) struct World<'a> {
    pub physics: &'a mut engine_physics::PhysicsWorld,
    pub layers: &'a engine_scene::CollisionLayerCatalog,
    pub camera: &'a mut camera_controller::CameraController,
    pub input: &'a mut input::InputSystem,
    pub plugin: &'a mut Option<Box<dyn GamePlugin>>,
    pub services: &'a mut gameplay_context::GameplayServices,
    pub audio: &'a Option<engine_audio::AudioOutput>,
    pub sounds: &'a mut audio_runtime::RuntimeAudio,
    pub assets: &'a mut asset_runtime::RuntimeAssets,
    pub footsteps: &'a mut movement_audio::FootstepCadence,
    pub seed: u64,
    pub viewport_aspect: f32,
    pub scripted: Option<&'a crate::playtest::ReplayInput>,
    pub saves: Option<&'a mut crate::save_control::SaveCoordinator>,
}
/// Projection for a windowless game with no native surface.
pub(crate) fn configured_aspect(config: &AppConfig) -> f32 {
    let size = config.window_settings();
    size.width as f32 / size.height.max(1) as f32
}
pub(crate) fn advance(
    simulation: &mut Simulation,
    mut session: Option<&mut Session>,
    mut world: World<'_>,
    elapsed: Duration,
) -> Result<engine_core::StepOutcome, PlaytestError> {
    let mut captured = None;
    let mut viewport_aspect = world.viewport_aspect;
    let mut respawn = None;
    simulation.advance_controlled(elapsed, |boundary, step, scene, tick| match boundary {
        StepBoundary::Before => {
            if !world
                .assets
                .stream_cells(scene, world.camera.position(), true, session.is_some())
                .map_err(playtest::invalid)?
            {
                return Ok(false);
            }
            if !scene.mesh_colliders_resolved() {
                world.services.navigation.unavailable();
                return Ok(false);
            }
            // Record/replay waits for private command IO before consuming input
            // or advancing logical time. Ordinary games keep ticking meanwhile.
            if session.is_some() && !world.services.resources_loaded(world.assets) {
                return Ok(false);
            }
            player_step::sync(scene, world.physics, world.camera);
            let navigation_ready = match world.services.navigation.refresh(scene, world.physics) {
                Ok(ready) => ready,
                Err(error) if session.is_some() => return Err(playtest::invalid(error)),
                Err(_) => false,
            };
            if let Some(session) = session.as_deref_mut() {
                if session.done() || session.capture_pending() {
                    return Ok(false);
                }
                let ready = AssetView::read(&world.assets.live, &world.assets.server)
                    .scene_ready(scene)
                    .map_err(playtest::invalid)?;
                let audio_stats = world.sounds.stats(&world.assets.server, world.audio);
                if audio_stats.failed_bindings != 0 {
                    return Err(playtest::invalid("live playtest audio binding failed"));
                }
                if !session
                    .resources(ready && audio_stats.pending_bindings == 0 && navigation_ready)?
                {
                    return Ok(false);
                }
                if session.needs_initial() {
                    if let Some(look) = session.initial_look()
                        && !world.camera.set_playtest_look(look[0], look[1])
                    {
                        return Err(playtest::invalid("live initial look rejected"));
                    }
                    session.check_scene(0, scene)?;
                    session.start(Observation::capture(
                        scene,
                        world.camera.player_snapshot(),
                        world.plugin.as_deref(),
                    )?)?;
                }
            }
            let actions = if let Some(session) = session.as_deref_mut() {
                let player = world.camera.player_snapshot();
                let scripted = world.scripted.filter(|_| !session.is_replay());
                let mut scripted_actions = scripted.map(|s| s.actions.restore()).transpose()?;
                let look = scripted.map_or([player.yaw, player.pitch], |s| s.look);
                let (input, aspect) = session.input(
                    tick,
                    || {
                        scripted_actions
                            .take()
                            .unwrap_or_else(|| world.input.consume())
                    },
                    look,
                    world.viewport_aspect,
                )?;
                if !world.camera.set_playtest_look(input.look[0], input.look[1]) {
                    return Err(playtest::invalid("live look rejected"));
                }
                let actions = input.actions.restore()?;
                captured = Some((input, aspect));
                viewport_aspect = aspect;
                actions
            } else {
                world.input.consume()
            };
            let mut modern_feedback = None;
            let mut audio_requests = Vec::new();
            let animation_events = world
                .assets
                .step_characters(scene, step, tick, session.is_some())
                .map_err(playtest::invalid)?;
            let physics_events = world.physics.take_events();
            if let Some(plugin) = world.plugin.as_mut() {
                let mut events = world.services.take_events();
                events.extend(animation_events);
                events.extend(
                    world
                        .services
                        .navigation
                        .take_events()
                        .into_iter()
                        .map(|event| GameEvent::Navigation {
                            completed_tick: tick.saturating_sub(1),
                            event,
                        }),
                );
                events.extend(physics_events.into_iter().map(|event| GameEvent::Physics {
                    completed_tick: tick.saturating_sub(1),
                    event,
                }));
                let read = GameContext {
                    player: world.camera.player_snapshot(),
                    simulation_tick: SimulationTick::new(world.seed, tick),
                    actions: &actions,
                    assets: AssetView::gameplay(&world.assets.live, &mut world.assets.server),
                };
                let mut context = GameplayContext {
                    audio_requests: &mut audio_requests,
                    camera: world.camera,
                    viewport_aspect,
                    scene,
                    read,
                    step,
                    services: world.services,
                    physics: world.physics,
                    layers: world.layers,
                };
                for event in &events {
                    plugin.on_game_event(&mut context, event);
                }
                modern_feedback = plugin.fixed_update_gameplay(&mut context);
            }
            if modern_feedback.is_some() {
                if world
                    .services
                    .commit_with_world(scene, tick, world.assets, world.physics)
                {
                    world
                        .camera
                        .apply_physics_correction(world.physics.position());
                }
                player_step::sync(scene, world.physics, world.camera);
            }
            // Re-evaluate authored goals/obstacles after modern callbacks, before
            // any actor moves. New background output is adopted only by refresh.
            if let Err(error) = world.services.navigation.refresh(scene, world.physics)
                && session.is_some()
            {
                return Err(playtest::invalid(error));
            }
            world
                .services
                .navigation
                .step(scene, world.physics, tick, step);
            let actor_previous =
                player_step::prepare_actor(scene, world.camera, world.physics, &actions, step)
                    .map_err(|e| playtest::invalid(e.to_string()))?;
            world
                .assets
                .drive_animation_roots(scene, world.physics, step, session.is_some())
                .map_err(playtest::invalid)?;
            let dynamics = world
                .physics
                .step_dynamics(scene, step)
                .map_err(|e| playtest::invalid(e.to_string()))?;
            if dynamics.depenetrated {
                world
                    .camera
                    .apply_physics_correction(world.physics.position());
            }
            let (movement, moved) = if let Some(previous) = actor_previous {
                player_step::finish_actor(world.camera, world.physics, previous)
            } else {
                player_step::update(world.camera, world.physics, &actions, step)
            };
            if world.footsteps.update(movement.grounded && moved, step)
                && world
                    .sounds
                    .footstep(movement.position, &world.assets.server, world.audio)
            {
                tracing::debug!(position=?movement.position,"footstep playback requested");
            }
            if let Some(plugin) = world.plugin.as_mut() {
                let context = GameContext {
                    player: world.camera.player_snapshot(),
                    simulation_tick: SimulationTick::new(world.seed, tick),
                    actions: &actions,
                    assets: AssetView::read(&world.assets.live, &world.assets.server),
                };
                let mut feedback = match modern_feedback {
                    Some(feedback) => feedback,
                    None => {
                        let feedback = plugin.fixed_update_with_context(scene, step, &context);
                        if world.services.commit_with_world(
                            scene,
                            tick,
                            world.assets,
                            world.physics,
                        ) {
                            world
                                .camera
                                .apply_physics_correction(world.physics.position());
                        }
                        feedback
                    }
                };
                let feedback_emitters = std::mem::take(&mut feedback.emitter_requests)
                    .into_iter()
                    .map(gameplay_context::GameplayAudioRequest::Emitter);
                world.sounds.apply_gameplay_audio(
                    audio_requests.into_iter().chain(feedback_emitters),
                    scene,
                    &world.assets.server,
                    world.audio,
                    plugin.as_mut(),
                );
                apply_feedback(
                    world.audio,
                    world.sounds,
                    &world.assets.server,
                    feedback,
                    world.input,
                    &mut respawn,
                    plugin.as_mut(),
                );
            }
            Ok(true)
        }
        StepBoundary::After => {
            if let Err(position) =
                player_step::finish(scene, world.physics, world.camera, respawn.take())
            {
                if session.is_some() {
                    return Err(playtest::invalid("live game requested invalid respawn"));
                }
                tracing::warn!(?position, "invalid character respawn rejected");
            }
            // A view failure must not stop gameplay; controls can leave the bad
            // volume or change camera mode. Exact screenshot barriers still reject.
            world.services.camera_obstruction_error = world
                .camera
                .refresh_obstruction(world.physics, step, viewport_aspect)
                .err();
            world.services.camera_obstruction = world.camera.obstruction().cloned();
            if let Some(saves) = world.saves.as_deref_mut() {
                saves.boundary(crate::save_control::CaptureBoundary {
                    scene,
                    camera: world.camera,
                    physics: world.physics,
                    plugin: world.plugin.as_deref(),
                    seed: world.seed,
                    tick,
                    playtest: session.is_some(),
                    reload_pending: world.assets.reload_pending(),
                });
            }
            if let Some(session) = session.as_deref_mut() {
                let after = Observation::capture(
                    scene,
                    world.camera.player_snapshot(),
                    world.plugin.as_deref(),
                )?;
                let running = session.observe(
                    tick,
                    captured
                        .take()
                        .ok_or_else(|| playtest::invalid("live input missing at observation"))?,
                    after,
                )?;
                session.check_scene(tick, scene)?;
                if session.capture_pending() {
                    let aspect = session
                        .capture_aspect()
                        .ok_or_else(|| playtest::invalid("pending screenshot dimensions absent"))?;
                    let camera = world
                        .camera
                        .authoritative_camera_obstructed(world.physics, aspect)
                        .map_err(|e| playtest::invalid(e.to_string()))?;
                    session.freeze_capture_camera(camera);
                }
                Ok(running)
            } else {
                Ok(true)
            }
        }
    })
}

fn apply_feedback(
    audio: &Option<AudioOutput>,
    sounds: &mut audio_runtime::RuntimeAudio,
    server: &AssetServer,
    feedback: GameFeedback,
    input: &mut input::InputSystem,
    respawn: &mut Option<[f32; 3]>,
    plugin: &mut dyn GamePlugin,
) {
    for command in feedback.input_commands {
        if let Err(error) = input.apply(command) {
            warn!(%error,"input command rejected");
        }
    }
    for name in feedback.sound_effects {
        if sounds.effect(&name, server, audio) {
            tracing::debug!(effect=%name,"game sound playback requested");
        } else {
            tracing::debug!(effect=%name,"game sound playback skipped");
        }
    }
    sounds.apply_requests(feedback.sound_requests, server, audio, plugin);
    if let Some(settings) = feedback.audio_mix {
        audio_runtime::RuntimeAudio::apply_mix(settings, audio, plugin);
    }
    if feedback.respawn.is_some() {
        *respawn = feedback.respawn;
    }
}
