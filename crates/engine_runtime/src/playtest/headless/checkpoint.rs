use super::{World, check_deadline};
use crate::{
    RuntimeError,
    audio_runtime::RuntimeUploader,
    movement_audio::FootstepCadence,
    playtest::invalid,
    save_control::{ActiveSession, CaptureBoundary, SaveOutcome},
    save_runtime::SaveSnapshot,
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

pub(super) fn round_trip(
    world: &mut World,
    tick: u64,
    directory: PathBuf,
    deadline: Instant,
) -> Result<crate::playtest::live::CheckpointResult, RuntimeError> {
    let fail = |reason: String| {
        RuntimeError::playtest(invalid(format!("checkpoint at tick {tick}: {reason}")))
    };
    let (mut saves, handle) = world
        .saves
        .as_ref()
        .ok_or_else(|| fail("save control unavailable".into()))?
        .checkpoint_store(directory)
        .map_err(fail)?;
    let snapshot = |world: &World| -> Result<Vec<u8>, RuntimeError> {
        let state = world
            .camera
            .session_state(
                &world.physics,
                world.config.simulation_seed(),
                world.simulation.completed_tick(),
            )
            .map_err(|e| fail(e.to_string()))?;
        SaveSnapshot::capture(world.simulation.scene(), state, world.plugin.as_deref())
            .and_then(|snapshot| snapshot.encode())
            .map_err(|e| fail(e.to_string()))
    };
    let original = snapshot(world)?;
    for load in [false, true] {
        let request = if load {
            handle.load("checkpoint")
        } else {
            handle.save("checkpoint")
        }
        .map_err(fail)?;
        saves.boundary(CaptureBoundary {
            scene: world.simulation.scene(),
            camera: &world.camera,
            physics: &world.physics,
            plugin: world.plugin.as_deref(),
            seed: world.config.simulation_seed(),
            tick,
            playtest: false,
            reload_pending: false,
        });
        loop {
            check_deadline(deadline)?;
            world.assets.server.commit(
                world.config.asset_commit_budget(),
                &mut RuntimeUploader {
                    renderer: &mut world.host,
                },
            );
            if let Some(publication) = saves.poll(&mut world.assets) {
                let state = publication
                    .prepared
                    .session()
                    .map_err(|e| fail(e.to_string()))?;
                let mut seed = world.config.simulation_seed();
                if saves.publish(
                    publication,
                    &mut world.assets,
                    ActiveSession {
                        simulation: &mut world.simulation,
                        physics: &mut world.physics,
                        camera: &mut world.camera,
                        plugin: &mut world.plugin,
                        seed: &mut seed,
                    },
                ) {
                    world.services.reset();
                    world.config.adopt_saved_session(&state);
                    world.input.reset_for_session();
                    world.camera.set_pointer(world.input.pointer_settings());
                    world.sounds.cancel_session_voices();
                    world.footsteps = FootstepCadence::default();
                }
            }
            if let Some(event) = handle.poll().map_err(fail)?.into_iter().next() {
                let ok = match event.result.map_err(fail)? {
                    SaveOutcome::Saved {
                        generation: 1,
                        completed_tick,
                        warnings,
                    } => !load && completed_tick == tick && warnings.is_empty(),
                    SaveOutcome::Loaded {
                        generation: 1,
                        completed_tick,
                        issues,
                        ..
                    } => load && completed_tick == tick && issues.is_empty(),
                    _ => false,
                };
                if event.request_id != request || !ok {
                    return Err(fail(
                        "unexpected slot generation, tick or recovery result".into(),
                    ));
                }
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    if original != snapshot(world)? {
        return Err(fail(
            "restored persistent session differs from saved session".into(),
        ));
    }
    Ok(crate::playtest::live::CheckpointResult {
        completed_tick: tick,
        generation: 1,
        snapshot_sha256: crate::playtest::digest(&original),
    })
}
