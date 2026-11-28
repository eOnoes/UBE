//! Shared fixed player path used by the native runtime and CPU playtest driver.
use crate::{camera_controller::CameraController, input::ActionState};
use engine_physics::{CharacterMovement, PhysicsWorld};
use engine_scene::Scene;
use std::time::Duration;
pub(crate) fn sync(scene: &mut Scene, physics: &mut PhysicsWorld, camera: &mut CameraController) {
    scene.update_world_transforms();
    let changes = scene.take_physics_changes();
    let report = physics.sync(scene, changes);
    if physics.player_actor().is_some() {
        camera.synchronize_actor(physics);
    } else if report.depenetrated {
        camera.apply_physics_correction(physics.position());
    }
}
pub(crate) fn prepare_actor(
    scene: &mut Scene,
    camera: &mut CameraController,
    physics: &mut PhysicsWorld,
    actions: &ActionState,
    step: Duration,
) -> Result<Option<[f32; 3]>, engine_physics::ActorError> {
    if physics.player_actor().is_none() {
        return Ok(None);
    }
    let previous = camera.position();
    camera.prepare_actor_step(scene, physics, actions, step)?;
    Ok(Some(previous))
}
pub(crate) fn finish_actor(
    camera: &mut CameraController,
    physics: &PhysicsWorld,
    previous: [f32; 3],
) -> (CharacterMovement, bool) {
    let movement = camera.finish_actor_step(physics);
    let moved = (movement.position[0] - previous[0]).powi(2)
        + (movement.position[2] - previous[2]).powi(2)
        > 0.00000001;
    (movement, moved)
}
pub(crate) fn update(
    camera: &mut CameraController,
    physics: &mut PhysicsWorld,
    actions: &ActionState,
    step: Duration,
) -> (CharacterMovement, bool) {
    camera.apply_actions(actions);
    let previous = camera.position();
    let movement = camera.update(step, physics);
    let delta = [
        movement.position[0] - previous[0],
        movement.position[2] - previous[2],
    ];
    let moved = delta.iter().map(|v| v * v).sum::<f32>() > 0.00000001;
    (movement, moved)
}

/// Apply scene collision changes and validated respawn before another fixed tick.
pub(crate) fn finish(
    scene: &mut Scene,
    physics: &mut PhysicsWorld,
    camera: &mut CameraController,
    respawn: Option<[f32; 3]>,
) -> Result<(), [f32; 3]> {
    sync(scene, physics, camera);
    if let Some(position) = respawn {
        if !position
            .iter()
            .all(|v| v.is_finite() && v.abs() <= engine_scene::MAX_COORDINATE)
        {
            return Err(position);
        }
        let accepted = if physics.player_actor().is_some() {
            physics
                .respawn_player_actor(scene, position)
                .map_err(|_| position)?
        } else {
            physics.respawn(position)
        };
        if accepted {
            camera.respawn(physics.position());
        } else {
            return Err(position);
        }
    }
    Ok(())
}
