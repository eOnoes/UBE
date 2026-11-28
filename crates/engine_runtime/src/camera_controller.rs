use engine_core::ValidatedCameraConfig;
use std::time::Duration;

use crate::input::{ActionState, PointerSettings, actions, contexts};
#[cfg(test)]
use crate::input::{InputMap, InputSystem};
use engine_physics::{
    CharacterConfig, CharacterMovement, PhysicsWorld, PlayerStance, ValidatedCharacterConfig,
};
#[cfg(test)]
use engine_platform::{Key, KeyInput};
use engine_render::Camera;
use tracing::debug;

use crate::CameraMode;

const PITCH_LIMIT_RADIANS: f32 = 1.54;

pub(crate) fn valid_look(yaw: f32, pitch: f32) -> bool {
    yaw.is_finite()
        && yaw.abs() <= 1_000_000.
        && pitch.is_finite()
        && pitch.abs() <= PITCH_LIMIT_RADIANS
}
#[cfg(test)]
const THIRD_PERSON_DISTANCE: f32 = 4.5;
#[cfg(test)]
const THIRD_PERSON_TARGET_HEIGHT: f32 = 1.25;
const EYE_HEIGHT_TIME_CONSTANT: f32 = 0.15;
#[cfg(test)]
const TOP_DOWN_HEIGHT: f32 = 14.0;

/// Runtime-owned gameplay camera state and held-input tracking.
pub struct CameraController {
    camera: Camera,
    boom: crate::camera_obstruction::CameraBoom,
    presentation_boom: crate::camera_obstruction::CameraBoom,
    presentation_obstruction: Option<crate::camera_obstruction::CameraObstruction>,
    obstruction: Option<crate::camera_obstruction::CameraObstruction>,
    character: CharacterConfig,
    camera_settings: ValidatedCameraConfig,
    position: [f32; 3],
    previous_position: [f32; 3],
    previous_stance: PlayerStance,
    eye_height: f32,
    yaw: f32,
    pitch: f32,
    mode: CameraMode,
    stance: PlayerStance,
    requested_stance: Option<PlayerStance>,
    jump_requested: bool,
    sprint_energy: f32,
    sprinting: bool,
    grounded: bool,
    move_input: [f32; 2],
    sprint_held: bool,
    pointer: PointerSettings,
    #[cfg(test)]
    test_input: Option<InputSystem>,
    mouse_look_active: bool,
}

#[cfg(test)]
mod authoritative_capture_tests {
    use super::*;
    #[test]
    fn authoritative_first_person_camera_uses_current_stance_without_frame_smoothing() {
        let mut c = CameraController::with_character(
            CameraMode::FirstPerson,
            engine_physics::CharacterConfig::default()
                .try_into()
                .unwrap(),
        );
        c.mode = CameraMode::FirstPerson;
        c.stance = PlayerStance::Crouching;
        c.position = [1., 2., 3.];
        c.previous_position = [10., 20., 30.];
        c.eye_height = 100.;
        let camera = c.authoritative_camera();
        let expected =
            2. - c.character.capsule_center_height(c.stance) + c.character.eye_height(c.stance);
        assert_eq!(camera.position(), [1., expected, 3.]);
        c.eye_height = -50.;
        c.previous_position = [-10.; 3];
        assert_eq!(camera.position(), c.authoritative_camera().position());
    }
}

impl Default for CameraController {
    fn default() -> Self {
        Self::new(CameraMode::default())
    }
}

impl CameraController {
    pub(crate) fn session_state(
        &self,
        physics: &PhysicsWorld,
        seed: u64,
        completed_tick: u64,
    ) -> Result<crate::save_runtime::SessionState, crate::save_runtime::SessionError> {
        use crate::save_runtime::{SessionError, SessionState, ViewState};
        if physics.character_config() != self.character
            || physics.position() != self.position
            || physics.stance() != self.stance
            || physics.grounded() != self.grounded
        {
            return Err(SessionError::Invalid(
                "camera and motor are not at a coherent boundary".into(),
            ));
        }
        let state = SessionState {
            seed,
            completed_tick,
            rng_version: crate::SimulationTick::ALGORITHM_VERSION,
            fixed_step_nanos: crate::simulation::SIMULATION_STEP.as_nanos() as u64,
            character: self.character,
            motor: physics.character_state(),
            physics_events: physics.event_state(),
            player_actor: physics.player_actor().cloned(),
            camera: self.camera_settings.config(),
            view: ViewState {
                yaw: self.yaw,
                pitch: self.pitch,
                mode: self.mode,
                sprint_energy: self.sprint_energy,
                sprinting: self.sprinting,
            },
        };
        state.validate()?;
        Ok(state)
    }
    pub(crate) fn from_session_state(
        state: &crate::save_runtime::SessionState,
    ) -> Result<Self, crate::save_runtime::SessionError> {
        state.validate()?;
        let mut camera = Self::with_character(
            state.view.mode,
            state
                .character
                .try_into()
                .map_err(|e: engine_physics::CharacterConfigError| {
                    crate::save_runtime::SessionError::Invalid(e.to_string())
                })?,
        );
        camera.set_camera_config(state.camera.try_into().map_err(
            |e: engine_core::SettingsError| {
                crate::save_runtime::SessionError::Invalid(e.to_string())
            },
        )?);
        camera.position = state.motor.position;
        camera.stance = state.motor.stance;
        camera.eye_height = state.character.eye_height(camera.stance);
        camera.yaw = state.view.yaw;
        camera.pitch = state.view.pitch;
        camera.sprint_energy = state.view.sprint_energy;
        camera.sprinting = state.view.sprinting;
        camera.grounded = state.motor.grounded;
        camera.reset_interpolation();
        camera.rebuild_camera();
        Ok(camera)
    }
    pub fn new(mode: CameraMode) -> Self {
        Self::with_character(mode, ValidatedCharacterConfig::default())
    }

    pub fn with_character(mode: CameraMode, settings: ValidatedCharacterConfig) -> Self {
        let character = settings.config();
        let camera = Camera::default();
        let position = camera.position();
        let direction = normalize(subtract(camera.target(), position));
        let mut position = position;
        let defaults = CharacterConfig::default();
        // Preserve the initial feet location when changing capsule dimensions.
        position[1] += character.standing_half_height + character.capsule_radius
            - defaults.standing_half_height
            - defaults.capsule_radius;
        let mut controller = Self {
            camera,
            boom: Default::default(),
            presentation_boom: Default::default(),
            presentation_obstruction: None,
            obstruction: None,
            character,
            camera_settings: ValidatedCameraConfig::default(),
            position,
            previous_position: position,
            previous_stance: PlayerStance::Standing,
            eye_height: character.standing_eye_height,
            yaw: direction[0].atan2(-direction[2]),
            pitch: direction[1].asin(),
            mode,
            stance: PlayerStance::Standing,
            requested_stance: None,
            jump_requested: false,
            sprint_energy: character.sprint_energy_capacity,
            sprinting: false,
            grounded: false,
            move_input: [0.0; 2],
            sprint_held: false,
            pointer: PointerSettings::default(),
            #[cfg(test)]
            test_input: None,
            mouse_look_active: false,
        };
        controller.rebuild_camera();
        controller
    }

    #[cfg(test)]
    pub fn camera(&self) -> &Camera {
        &self.camera
    }

    pub fn set_camera_config(&mut self, settings: ValidatedCameraConfig) {
        self.camera_settings = settings;
        self.reset_obstruction();
        self.rebuild_camera();
    }

    pub fn cycle_camera_mode(&mut self) -> CameraMode {
        self.mode = self.mode.next();
        self.reset_obstruction();
        self.rebuild_camera();
        self.mode
    }

    pub fn apply_actions(&mut self, actions: &ActionState) {
        let action = actions.in_context(contexts::GAMEPLAY);
        self.move_input = [
            action.value(actions::FORWARD) - action.value(actions::BACKWARD),
            action.value(actions::RIGHT) - action.value(actions::LEFT),
        ];
        self.sprint_held = action.held(actions::SPRINT);
        if action.just_pressed(actions::JUMP) {
            self.jump_requested = true;
        }
        if action.just_pressed(actions::CROUCH) {
            self.requested_stance = Some(if self.stance == PlayerStance::Crouching {
                PlayerStance::Standing
            } else {
                PlayerStance::Crouching
            });
        }
        if action.just_pressed(actions::PRONE) {
            self.requested_stance = Some(if self.stance == PlayerStance::Prone {
                PlayerStance::Standing
            } else {
                PlayerStance::Prone
            });
        }
        if action.just_pressed(actions::CYCLE_CAMERA) {
            let mode = self.cycle_camera_mode();
            debug!(?mode,position=?self.camera.position(),target=?self.camera.target(),"camera mode changed");
        }
    }
    pub(crate) fn set_playtest_look(&mut self, yaw: f32, pitch: f32) -> bool {
        if !valid_look(yaw, pitch) {
            return false;
        }
        self.yaw = yaw;
        self.pitch = pitch;
        self.rebuild_camera();
        true
    }
    pub fn set_pointer(&mut self, settings: PointerSettings) {
        self.pointer = settings;
    }
    #[cfg(test)]
    pub fn handle_key(&mut self, input: KeyInput) {
        let system = self
            .test_input
            .get_or_insert_with(|| InputSystem::new(InputMap::default()).unwrap());
        system.key(input.key, input.pressed, input.repeat);
        let actions = system.consume();
        self.apply_actions(&actions);
    }

    pub fn set_mouse_look(&mut self, active: bool) {
        self.mouse_look_active = active;
    }

    pub fn handle_mouse_motion(&mut self, delta_x: f32, delta_y: f32) {
        if !self.mouse_look_active || !delta_x.is_finite() || !delta_y.is_finite() {
            return;
        }
        self.yaw += delta_x * self.pointer.sensitivity;
        self.pitch = (self.pitch
            + delta_y * self.pointer.sensitivity * if self.pointer.invert_y { 1.0 } else { -1.0 })
        .clamp(-PITCH_LIMIT_RADIANS, PITCH_LIMIT_RADIANS);
        self.rebuild_camera();
    }

    pub fn handle_gamepad_look(&mut self, x: f32, y: f32, seconds: f32, speed: f32) {
        if ![x, y, seconds, speed].iter().all(|v| v.is_finite()) || seconds < 0.0 {
            return;
        }
        self.yaw += x * speed * seconds;
        self.pitch = (self.pitch
            + y * speed * seconds * if self.pointer.invert_y { 1.0 } else { -1.0 })
        .clamp(-PITCH_LIMIT_RADIANS, PITCH_LIMIT_RADIANS);
        self.rebuild_camera();
    }

    pub fn clear_input(&mut self) {
        self.move_input = [0.0; 2];
        self.sprint_held = false;
        #[cfg(test)]
        if let Some(input) = &mut self.test_input {
            input.clear();
        }
        self.mouse_look_active = false;
        self.jump_requested = false;
        self.requested_stance = None;
        self.sprinting = false;
    }

    pub fn update(&mut self, elapsed: Duration, physics: &mut PhysicsWorld) -> CharacterMovement {
        self.previous_stance = self.stance;
        if physics.stance() != self.stance && !physics.set_stance(self.stance) {
            self.stance = physics.stance();
        }
        if let Some(requested) = self.requested_stance.take()
            && physics.set_stance(requested)
        {
            self.stance = requested;
            debug!(stance = ?requested, "character stance changed");
        }
        if std::mem::take(&mut self.jump_requested) && physics.jump(self.character.jump_speed) {
            debug!("character jumped");
        }

        let velocity = self.movement_velocity(elapsed);
        let movement = physics.move_character(velocity, elapsed);
        self.previous_position = self.position;
        self.position = movement.position;
        self.grounded = movement.grounded;
        self.rebuild_camera();
        movement
    }

    fn movement_velocity(&mut self, elapsed: Duration) -> [f32; 3] {
        let movement_yaw = match self.mode {
            CameraMode::TopDown => 0.0,
            CameraMode::FirstPerson | CameraMode::ThirdPerson => self.yaw,
        };
        let forward = [movement_yaw.sin(), 0.0, -movement_yaw.cos()];
        let right = [movement_yaw.cos(), 0.0, movement_yaw.sin()];
        let movement: [f32; 3] = std::array::from_fn(|axis| {
            forward[axis] * self.move_input[0] + right[axis] * self.move_input[1]
        });

        let dt = elapsed.as_secs_f32();
        let length_squared = dot(movement, movement);
        let was_sprinting = self.sprinting;
        self.sprinting = length_squared > 0.0
            && self.sprint_held
            && self.stance == PlayerStance::Standing
            && self.sprint_energy > 0.0;
        if self.sprinting {
            self.sprint_energy =
                (self.sprint_energy - self.character.sprint_energy_drain * dt).max(0.0);
            if self.sprint_energy == 0.0 {
                self.sprinting = false;
            }
        } else {
            self.sprint_energy = (self.sprint_energy + self.character.sprint_energy_recovery * dt)
                .min(self.character.sprint_energy_capacity);
        }
        if was_sprinting != self.sprinting {
            debug!(
                sprinting = self.sprinting,
                energy = self.sprint_energy,
                "character sprint state changed"
            );
        }

        let stance_multiplier = match self.stance {
            PlayerStance::Standing => 1.0,
            PlayerStance::Crouching => self.character.crouch_multiplier,
            PlayerStance::Prone => self.character.prone_multiplier,
        };
        let sprint_multiplier = if self.sprinting {
            self.character.sprint_multiplier
        } else {
            1.0
        };
        if length_squared > 0.0 {
            let scale = self.character.walk_speed * stance_multiplier * sprint_multiplier
                / length_squared.sqrt().max(1.0);
            movement.map(|component| component * scale)
        } else {
            [0.0; 3]
        }
    }

    pub(crate) fn synchronize_actor(&mut self, physics: &PhysicsWorld) {
        let changed = self.position != physics.position()
            || self.stance != physics.stance()
            || self.character != physics.character_config();
        self.character = physics.character_config();
        self.sprint_energy = self
            .sprint_energy
            .min(self.character.sprint_energy_capacity);
        self.position = physics.position();
        self.stance = physics.stance();
        self.grounded = physics.grounded();
        if changed {
            self.reset_interpolation();
        }
        self.rebuild_camera();
    }
    pub(crate) fn prepare_actor_step(
        &mut self,
        scene: &mut engine_scene::Scene,
        physics: &mut PhysicsWorld,
        actions: &ActionState,
        step: Duration,
    ) -> Result<(), engine_physics::ActorError> {
        physics.correct_player_actor_overlap(scene)?;
        self.synchronize_actor(physics);
        self.apply_actions(actions);
        self.previous_position = self.position;
        self.previous_stance = self.stance;
        if let Some(stance) = self.requested_stance.take() {
            physics.set_player_actor_stance(scene, stance)?;
        }
        self.stance = physics.stance();
        let velocity = self.movement_velocity(step);
        let target = physics
            .player_actor()
            .cloned()
            .ok_or(engine_physics::ActorError::Inactive)?;
        physics.drive_actor(
            scene,
            &target,
            engine_physics::ActorDrive {
                horizontal_velocity: velocity,
                jump: std::mem::take(&mut self.jump_requested),
                stance: None,
            },
        )
    }
    pub(crate) fn finish_actor_step(&mut self, physics: &PhysicsWorld) -> CharacterMovement {
        self.position = physics.position();
        self.stance = physics.stance();
        self.grounded = physics.grounded();
        self.rebuild_camera();
        CharacterMovement {
            position: self.position,
            grounded: self.grounded,
        }
    }

    fn reset_obstruction(&mut self) {
        self.boom.reset();
        self.presentation_boom.reset();
        self.presentation_obstruction = None;
        self.obstruction = None;
    }
    pub(crate) fn obstruction(&self) -> Option<&crate::camera_obstruction::CameraObstruction> {
        self.obstruction.as_ref()
    }
    fn solve_obstruction(
        &self,
        physics: &PhysicsWorld,
        camera: Camera,
        head: [f32; 3],
        aspect: f32,
    ) -> Result<crate::camera_obstruction::CameraObstruction, engine_physics::PhysicsQueryError>
    {
        let config = self.camera_settings.config();
        crate::camera_obstruction::resolve(
            &physics.queries(),
            crate::camera_obstruction::CameraProbe {
                head,
                desired: camera.position(),
                near_plane: config.near_plane,
                vertical_fov_degrees: config.vertical_fov_degrees,
                aspect_ratio: aspect,
            },
            config.collision,
            physics
                .player_actor()
                .map(std::slice::from_ref)
                .unwrap_or(&[]),
        )
    }
    pub(crate) fn presentation_obstruction(
        &self,
    ) -> Option<&crate::camera_obstruction::CameraObstruction> {
        self.presentation_obstruction.as_ref()
    }
    fn safe_solution(
        &self,
        physics: &PhysicsWorld,
        camera: Camera,
        head: [f32; 3],
        aspect: f32,
    ) -> Result<
        (Camera, crate::camera_obstruction::CameraObstruction),
        engine_physics::PhysicsQueryError,
    > {
        let original = self.solve_obstruction(physics, camera, head, aspect)?;
        if original.resolved {
            return Ok((camera, original));
        }
        let mut config = self.camera_settings.config();
        let direction = normalize(subtract(camera.target(), camera.position()));
        // Reducing the near plane cannot help when the configured minimum radius
        // already overlaps. Keep the error explicit; the game can still move/switch.
        if original.probe_radius <= config.collision.radius {
            return Err(engine_physics::PhysicsQueryError::Invalid(
                "camera head has no safe minimum-radius view",
            ));
        }
        for _ in 0..32 {
            config.near_plane = (config.near_plane * 0.5).max(0.001);
            let settings = ValidatedCameraConfig::try_from(config).map_err(|_| {
                engine_physics::PhysicsQueryError::Invalid("invalid fallback projection")
            })?;
            let mut state = crate::camera_obstruction::resolve(
                &physics.queries(),
                crate::camera_obstruction::CameraProbe {
                    head,
                    desired: head,
                    near_plane: config.near_plane,
                    vertical_fov_degrees: config.vertical_fov_degrees,
                    aspect_ratio: aspect,
                },
                config.collision,
                physics
                    .player_actor()
                    .map(std::slice::from_ref)
                    .unwrap_or(&[]),
            )?;
            if state.resolved {
                state.projection_fallback = true;
                state.obstructed = true;
                state.hit = original.hit;
                return Ok((
                    Camera::new(head, add(head, direction)).with_settings(settings),
                    state,
                ));
            }
            if config.near_plane == 0.001 || state.probe_radius <= config.collision.radius {
                break;
            }
        }
        Err(engine_physics::PhysicsQueryError::Invalid(
            "camera head has no safe near-plane fallback",
        ))
    }
    pub(crate) fn refresh_obstruction(
        &mut self,
        physics: &PhysicsWorld,
        elapsed: Duration,
        aspect: f32,
    ) -> Result<(), engine_physics::PhysicsQueryError> {
        self.obstruction = None;
        if self.mode != CameraMode::ThirdPerson {
            self.reset_obstruction();
            return Ok(());
        }
        let head = add(
            self.feet(self.position, self.stance),
            [0., self.character.eye_height(self.stance), 0.],
        );
        let (_, safe) = self.safe_solution(physics, self.authoritative_camera(), head, aspect)?;
        self.obstruction = Some(self.boom.update(
            safe,
            elapsed,
            self.camera_settings.config().collision,
        )?);
        Ok(())
    }
    fn obstructed_view(
        &self,
        physics: &PhysicsWorld,
        camera: Camera,
        head: [f32; 3],
        aspect: f32,
    ) -> Result<Camera, engine_physics::PhysicsQueryError> {
        if self.mode != CameraMode::ThirdPerson {
            return Ok(camera.with_subject_fade(f32::from(self.mode == CameraMode::FirstPerson)));
        }
        let (camera, safe) = self.safe_solution(physics, camera, head, aspect)?;
        Ok(self
            .camera_from_position(camera, safe.position)?
            .with_subject_fade(safe.player_fade))
    }
    fn camera_from_position(
        &self,
        camera: Camera,
        position: [f32; 3],
    ) -> Result<Camera, engine_physics::PhysicsQueryError> {
        if position == camera.position() {
            return Ok(camera);
        }
        let mut target = camera.target();
        if subtract(target, position)
            .iter()
            .map(|v| v * v)
            .sum::<f32>()
            < 1e-8
        {
            target = add(
                position,
                normalize(subtract(camera.target(), camera.position())),
            );
        }
        Ok(Camera::new(position, target).with_settings(self.camera_settings))
    }
    pub(crate) fn render_camera_obstructed(
        &mut self,
        physics: &PhysicsWorld,
        alpha: f32,
        aspect: f32,
        elapsed: Duration,
    ) -> Result<Camera, engine_physics::PhysicsQueryError> {
        let alpha = if alpha.is_finite() {
            alpha.clamp(0., 1.)
        } else {
            1.
        };
        self.presentation_obstruction = None;
        let camera = self.render_camera(alpha);
        if self.mode != CameraMode::ThirdPerson {
            self.presentation_boom.reset();
            return Ok(camera.with_subject_fade(f32::from(self.mode == CameraMode::FirstPerson)));
        }
        let previous = self.feet(self.previous_position, self.previous_stance);
        let current = self.feet(self.position, self.stance);
        let feet = std::array::from_fn(|i| previous[i] + (current[i] - previous[i]) * alpha);
        let head = add(feet, [0., self.character.eye_height(self.stance), 0.]);
        let (camera, safe) = self.safe_solution(physics, camera, head, aspect)?;
        let safe = self.presentation_boom.update(
            safe,
            elapsed,
            self.camera_settings.config().collision,
        )?;
        let view = self
            .camera_from_position(camera, safe.position)?
            .with_subject_fade(safe.player_fade);
        self.presentation_obstruction = Some(safe);
        Ok(view)
    }
    pub(crate) fn authoritative_camera_obstructed(
        &self,
        physics: &PhysicsWorld,
        aspect: f32,
    ) -> Result<Camera, engine_physics::PhysicsQueryError> {
        let feet = self.feet(self.position, self.stance);
        self.obstructed_view(
            physics,
            self.authoritative_camera(),
            add(feet, [0., self.character.eye_height(self.stance), 0.]),
            aspect,
        )
    }
    fn rebuild_camera(&mut self) {
        self.camera = self.camera_at(self.feet(self.position, self.stance));
    }

    pub fn render_camera(&self, alpha: f32) -> Camera {
        let alpha = if alpha.is_finite() {
            alpha.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let previous = self.feet(self.previous_position, self.previous_stance);
        let current = self.feet(self.position, self.stance);
        let feet =
            std::array::from_fn(|axis| previous[axis] + (current[axis] - previous[axis]) * alpha);
        self.camera_at(feet)
    }

    pub fn reset_interpolation(&mut self) {
        self.reset_obstruction();
        self.previous_position = self.position;
        self.previous_stance = self.stance;
    }

    fn feet(&self, mut position: [f32; 3], stance: PlayerStance) -> [f32; 3] {
        position[1] -= self.character.capsule_center_height(stance);
        position
    }

    /// Presentation-time smoothing, independent of fixed-step/render frequency.
    pub fn update_presentation(&mut self, elapsed: Duration) {
        let target = self.character.eye_height(self.stance);
        let blend = 1.0 - (-elapsed.as_secs_f32() / EYE_HEIGHT_TIME_CONSTANT).exp();
        self.eye_height += (target - self.eye_height) * blend;
        self.rebuild_camera();
    }

    fn camera_at(&self, position: [f32; 3]) -> Camera {
        self.camera_at_with_eye(position, self.eye_height)
    }
    pub(crate) fn authoritative_camera(&self) -> Camera {
        self.camera_at_with_eye(
            self.feet(self.position, self.stance),
            self.character.eye_height(self.stance),
        )
    }
    fn camera_at_with_eye(&self, position: [f32; 3], eye_height: f32) -> Camera {
        let settings = self.camera_settings.config();
        match self.mode {
            CameraMode::FirstPerson => {
                let eye = add(position, [0.0, eye_height, 0.0]);
                Camera::new(eye, add(eye, self.direction()))
            }
            CameraMode::ThirdPerson => {
                let [x, y, z] = settings.third_person_target_offset;
                let target = add(
                    position,
                    [
                        x * self.yaw.cos() + z * self.yaw.sin(),
                        y,
                        x * self.yaw.sin() - z * self.yaw.cos(),
                    ],
                );
                let offset = self
                    .direction()
                    .map(|component| component * settings.third_person_distance);
                Camera::new(subtract(target, offset), target)
            }
            CameraMode::TopDown => Camera::new(
                add(position, [0.0, settings.top_down_height, 0.01]),
                position,
            ),
        }
        .with_settings(self.camera_settings)
    }

    fn direction(&self) -> [f32; 3] {
        [
            self.yaw.sin() * self.pitch.cos(),
            self.pitch.sin(),
            -self.yaw.cos() * self.pitch.cos(),
        ]
    }

    pub(crate) fn position(&self) -> [f32; 3] {
        self.position
    }

    pub(crate) fn player_snapshot(&self) -> crate::PlayerSnapshot {
        crate::PlayerSnapshot {
            position: self.position,
            yaw: self.yaw,
            pitch: self.pitch,
            camera_mode: self.mode,
            stance: self.stance,
            sprint_energy: self.sprint_energy,
            sprinting: self.sprinting,
            grounded: self.grounded,
        }
    }

    pub(crate) fn apply_physics_correction(&mut self, position: [f32; 3]) {
        self.position = position;
        self.reset_interpolation();
        self.rebuild_camera();
    }

    pub(crate) fn respawn(&mut self, position: [f32; 3]) {
        self.position = position;
        self.stance = PlayerStance::Standing;
        self.eye_height = self.character.standing_eye_height;
        self.reset_interpolation();
        self.sprint_energy = self.character.sprint_energy_capacity;
        self.grounded = false;
        self.clear_input();
        self.rebuild_camera();
    }

    #[cfg(test)]
    fn pitch(&self) -> f32 {
        self.pitch
    }
}

fn add(left: [f32; 3], right: [f32; 3]) -> [f32; 3] {
    [left[0] + right[0], left[1] + right[1], left[2] + right[2]]
}

fn subtract(left: [f32; 3], right: [f32; 3]) -> [f32; 3] {
    [left[0] - right[0], left[1] - right[1], left[2] - right[2]]
}

fn dot(left: [f32; 3], right: [f32; 3]) -> f32 {
    left[0] * right[0] + left[1] * right[1] + left[2] * right[2]
}

fn normalize(value: [f32; 3]) -> [f32; 3] {
    let inverse_length = dot(value, value).sqrt().recip();
    value.map(|component| component * inverse_length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn render_camera_interpolates_position_without_changing_gameplay() {
        let mut controller = CameraController::default();
        let mut physics = grounded_physics();
        controller.handle_key(key(Key::D, true));
        let old = controller.position();
        controller.update(Duration::from_nanos(16_666_667), &mut physics);
        let current = controller.position();
        assert!(current[0] > old[0]);
        for mode in [
            CameraMode::FirstPerson,
            CameraMode::ThirdPerson,
            CameraMode::TopDown,
        ] {
            controller.mode = mode;
            let a = controller.render_camera(0.0);
            let b = controller.render_camera(1.0);
            let half = controller.render_camera(0.5);
            for axis in 0..3 {
                assert!(
                    (half.position()[axis] - (a.position()[axis] + b.position()[axis]) * 0.5).abs()
                        < 0.00001
                );
            }
        }
        assert_eq!(controller.player_snapshot().position, current);
        controller.respawn([7.0, 8.0, 9.0]);
        assert_eq!(
            controller.render_camera(0.0).position(),
            controller.render_camera(1.0).position()
        );
    }

    #[test]
    fn mouse_look_changes_presentation_immediately_between_steps() {
        let mut controller = CameraController::default();
        let old = controller.render_camera(0.5);
        controller.set_mouse_look(true);
        controller.handle_mouse_motion(20.0, 0.0);
        let changed = controller.render_camera(0.5);
        assert_eq!(old.position(), changed.position());
        assert_ne!(old.target(), changed.target());
    }

    #[test]
    fn custom_speed_jump_and_energy_reach_the_motor() {
        let config = CharacterConfig {
            walk_speed: 6.0,
            sprint_multiplier: 2.0,
            jump_speed: 3.0,
            sprint_energy_capacity: 50.0,
            sprint_energy_drain: 10.0,
            sprint_energy_recovery: 5.0,
            ..CharacterConfig::default()
        };
        let mut controller =
            CameraController::with_character(CameraMode::FirstPerson, config.try_into().unwrap());
        let mut physics = PhysicsWorld::try_with_character(
            &engine_scene::Scene::new(),
            controller.position(),
            config,
        )
        .unwrap();
        controller.handle_key(key(Key::W, true));
        controller.handle_key(key(Key::ShiftLeft, true));
        let initial = controller.position();
        for _ in 0..30 {
            controller.update(Duration::from_nanos(16_666_667), &mut physics);
        }
        assert!((initial[2] - controller.position()[2] - 6.0).abs() < 0.001);
        assert!((controller.sprint_energy - 45.0).abs() < 0.001);
        controller.handle_key(key(Key::ShiftLeft, false));
        for _ in 0..30 {
            controller.update(Duration::from_nanos(16_666_667), &mut physics);
        }
        assert!((controller.sprint_energy - 47.5).abs() < 0.001);
        controller.respawn([0.0, 0.91, 0.0]);
        assert_eq!(controller.sprint_energy, 50.0);
        let mut floor = engine_scene::Scene::new();
        let entity =
            floor.spawn(engine_scene::Transform::default().with_translation([0.0, -0.1, 0.0]));
        floor.set_collider(
            entity,
            Some(engine_scene::BoxCollider::new([10.0, 0.1, 10.0]).unwrap()),
        );
        let mut physics =
            PhysicsWorld::try_with_character(&floor, controller.position(), config).unwrap();
        for _ in 0..30 {
            controller.update(Duration::from_nanos(16_666_667), &mut physics);
        }
        let before = controller.position()[1];
        controller.handle_key(key(Key::Space, true));
        let mut apex = before;
        for _ in 0..60 {
            apex = apex.max(
                controller
                    .update(Duration::from_nanos(16_666_667), &mut physics)
                    .position[1],
            );
        }
        assert!(
            apex > before + 0.18 && apex < before + 0.3,
            "custom jump rise {}",
            apex - before
        );
    }

    #[test]
    fn custom_capsule_spawn_preserves_initial_feet_location() {
        let config = CharacterConfig {
            capsule_radius: 0.4,
            ..CharacterConfig::default()
        };
        let controller =
            CameraController::with_character(CameraMode::FirstPerson, config.try_into().unwrap());
        assert!(
            (controller.position()[1] - config.standing_half_height - config.capsule_radius - 0.01)
                .abs()
                < 0.00001
        );
    }

    #[test]
    fn stance_eye_heights_converge_above_fixed_feet_at_any_render_rate() {
        for (stance, expected) in [
            (PlayerStance::Standing, 1.62),
            (PlayerStance::Crouching, 1.10),
            (PlayerStance::Prone, 0.45),
        ] {
            let mut a = CameraController::default();
            a.stance = stance;
            a.position = [0.0, a.character.capsule_center_height(stance), 0.0];
            a.reset_interpolation();
            let mut b = CameraController {
                stance,
                position: a.position,
                ..CameraController::default()
            };
            b.reset_interpolation();
            for _ in 0..60 {
                a.update_presentation(Duration::from_secs_f64(1.0 / 60.0));
            }
            for _ in 0..144 {
                b.update_presentation(Duration::from_secs_f64(1.0 / 144.0));
            }
            assert!((a.render_camera(0.5).position()[1] - expected).abs() < 0.002);
            assert!(
                (a.render_camera(0.5).position()[1] - b.render_camera(0.5).position()[1]).abs()
                    < 0.00001
            );
        }
    }

    #[test]
    fn stance_change_interpolates_feet_without_a_capsule_height_bump() {
        let mut c = CameraController::with_character(
            CameraMode::FirstPerson,
            engine_physics::CharacterConfig::default()
                .try_into()
                .unwrap(),
        );
        c.previous_position = [
            0.0,
            c.character.capsule_center_height(PlayerStance::Standing),
            0.0,
        ];
        c.previous_stance = PlayerStance::Standing;
        c.stance = PlayerStance::Prone;
        c.position = [
            0.0,
            c.character.capsule_center_height(PlayerStance::Prone),
            0.0,
        ];
        c.update_presentation(Duration::from_millis(75));
        let y = c.render_camera(0.0).position()[1];
        assert!(y > 0.45 && y < 1.62);
        for alpha in [0.25, 0.5, 0.75, 1.0] {
            assert!((c.render_camera(alpha).position()[1] - y).abs() < 0.00001);
        }
    }

    #[test]
    fn analog_action_value_preserves_partial_movement_speed() {
        use crate::input::{AxisDirection, GamepadAxis, InputBinding};
        let mut map = InputMap::default();
        map.bind(
            actions::FORWARD,
            InputBinding::GamepadAxis {
                axis: GamepadAxis::LeftY,
                direction: AxisDirection::Negative,
            },
        )
        .unwrap();
        let mut input = InputSystem::new(map).unwrap();
        input.gamepad_axis(7, GamepadAxis::LeftY, -0.4);
        let mut c = CameraController::with_character(
            CameraMode::FirstPerson,
            engine_physics::CharacterConfig::default()
                .try_into()
                .unwrap(),
        );
        let start = c.position();
        let mut physics = unobstructed_physics();
        for _ in 0..30 {
            c.apply_actions(&input.consume());
            c.update(Duration::from_nanos(16_666_667), &mut physics);
        }
        assert!((start[2] - c.position()[2] - 0.6).abs() < 0.0001);
    }
    #[test]
    fn gamepad_look_is_time_based_context_routed_and_does_not_consume_jump() {
        use crate::input::{GamepadAxis, GamepadButton, InputCommand};
        fn turn(hz: u32) -> CameraController {
            let mut input = InputSystem::new(InputMap::default()).unwrap();
            input.gamepad_axis(0, GamepadAxis::RightX, 0.5);
            input.gamepad_axis(0, GamepadAxis::RightY, -0.2);
            input.gamepad_button(0, GamepadButton::South, true);
            let mut c = CameraController::with_character(
                CameraMode::FirstPerson,
                engine_physics::CharacterConfig::default()
                    .try_into()
                    .unwrap(),
            );
            for _ in 0..hz {
                c.handle_gamepad_look(
                    input.value_in(contexts::GAMEPLAY, actions::LOOK_X),
                    input.value_in(contexts::GAMEPLAY, actions::LOOK_Y),
                    1.0 / hz as f32,
                    2.0,
                );
            }
            assert!(input.consume().just_pressed(actions::JUMP));
            let before = c.yaw;
            input
                .apply(InputCommand::push_context(contexts::UI).unwrap())
                .unwrap();
            c.handle_gamepad_look(
                input.value_in(contexts::GAMEPLAY, actions::LOOK_X),
                input.value_in(contexts::GAMEPLAY, actions::LOOK_Y),
                0.1,
                2.0,
            );
            assert_eq!(c.yaw, before);
            c
        }
        let a = turn(60);
        let b = turn(144);
        assert!((a.yaw - b.yaw).abs() < 0.00001);
        assert!((a.pitch - b.pitch).abs() < 0.00001);
        assert!(a.pitch > 0.0);
        let mut c = CameraController::with_character(
            CameraMode::FirstPerson,
            engine_physics::CharacterConfig::default()
                .try_into()
                .unwrap(),
        );
        c.set_pointer(PointerSettings {
            invert_y: true,
            ..Default::default()
        });
        let before = c.pitch;
        c.handle_gamepad_look(0.0, -1.0, 0.1, 2.0);
        assert!(c.pitch < before);
        c.handle_gamepad_look(0.0, 1.0, 100.0, 2.0);
        assert_eq!(c.pitch, PITCH_LIMIT_RADIANS);
    }
    #[test]
    fn custom_camera_framing_survives_modes_interpolation_and_respawn() {
        let mut c = CameraController::with_character(
            CameraMode::FirstPerson,
            engine_physics::CharacterConfig::default()
                .try_into()
                .unwrap(),
        );
        c.set_camera_config(
            ValidatedCameraConfig::try_from(engine_core::CameraConfig {
                vertical_fov_degrees: 70.0,
                near_plane: 0.25,
                far_plane: 800.0,
                third_person_distance: 8.0,
                third_person_target_offset: [1.0, 2.0, 0.5],
                top_down_height: 20.0,
                collision: Default::default(),
            })
            .unwrap(),
        );
        c.mode = CameraMode::ThirdPerson;
        c.rebuild_camera();
        let feet = c.feet(c.position, c.stance);
        let camera = c.render_camera(0.5);
        assert!((camera.target()[0] - feet[0] - 1.0).abs() < 0.00001);
        assert!((camera.target()[1] - feet[1] - 2.0).abs() < 0.00001);
        assert!((camera.target()[2] - feet[2] + 0.5).abs() < 0.00001);
        assert!((camera.position()[2] - camera.target()[2] - 8.0).abs() < 0.00001);
        c.yaw = std::f32::consts::FRAC_PI_2;
        c.rebuild_camera();
        assert!((c.camera.target()[0] - feet[0] - 0.5).abs() < 0.00001);
        assert!((c.camera.target()[2] - feet[2] - 1.0).abs() < 0.00001);
        c.mode = CameraMode::TopDown;
        c.respawn([0.0, 1.0, 3.0]);
        let feet = c.feet(c.position, c.stance);
        let camera = c.render_camera(0.0);
        assert!((camera.position()[1] - feet[1] - 20.0).abs() < 0.00001);
        assert_eq!(c.camera_settings.config().far_plane, 800.0);
        c.apply_physics_correction([1.0, 1.0, 3.0]);
        c.update_presentation(Duration::from_millis(16));
        assert_eq!(c.camera_settings.config().vertical_fov_degrees, 70.0);
    }
    fn key(key: Key, pressed: bool) -> KeyInput {
        KeyInput {
            key,
            pressed,
            repeat: false,
        }
    }

    fn grounded_physics() -> PhysicsWorld {
        let mut scene = engine_scene::Scene::new();
        let floor =
            scene.spawn(engine_scene::Transform::default().with_translation([0.0, -0.1, 0.0]));
        scene.set_collider(
            floor,
            Some(engine_scene::BoxCollider::new([20.0, 0.1, 20.0]).unwrap()),
        );
        let mut physics = PhysicsWorld::from_scene(&scene, CameraController::default().position());
        for _ in 0..10 {
            physics.move_character([0.0; 3], Duration::from_nanos(16_666_667));
        }
        physics
    }

    fn unobstructed_physics() -> PhysicsWorld {
        PhysicsWorld::from_scene(
            &engine_scene::Scene::new(),
            CameraController::default().position(),
        )
    }

    #[test]
    fn released_mouse_look_ignores_motion_until_reacquired() {
        let mut c = CameraController::with_character(
            CameraMode::FirstPerson,
            engine_physics::CharacterConfig::default()
                .try_into()
                .unwrap(),
        );
        c.set_mouse_look(true);
        c.handle_mouse_motion(10.0, 2.0);
        let target = c.camera().target();
        c.set_mouse_look(false);
        c.handle_mouse_motion(100.0, 100.0);
        assert_eq!(c.camera().target(), target);
        c.set_mouse_look(true);
        c.handle_mouse_motion(5.0, 0.0);
        assert_ne!(c.camera().target(), target);
    }

    #[test]
    fn diagonal_movement_is_normalized() {
        let mut forward = CameraController::default();
        let mut diagonal = CameraController::default();
        let start = forward.position();
        forward.handle_key(key(Key::W, true));
        diagonal.handle_key(key(Key::W, true));
        diagonal.handle_key(key(Key::D, true));

        let mut forward_physics = unobstructed_physics();
        let mut diagonal_physics = unobstructed_physics();
        for _ in 0..60 {
            forward.update(Duration::from_nanos(16_666_667), &mut forward_physics);
            diagonal.update(Duration::from_nanos(16_666_667), &mut diagonal_physics);
        }

        let forward_displacement = subtract(forward.position(), start);
        let forward_distance =
            (forward_displacement[0].powi(2) + forward_displacement[2].powi(2)).sqrt();
        let diagonal_displacement = subtract(diagonal.position(), start);
        let diagonal_distance =
            (diagonal_displacement[0].powi(2) + diagonal_displacement[2].powi(2)).sqrt();
        assert!((forward_distance - CharacterConfig::default().walk_speed).abs() < 0.0001);
        assert!((diagonal_distance - CharacterConfig::default().walk_speed).abs() < 0.0001);
    }

    #[test]
    fn mouse_look_requires_button_and_clamps_pitch() {
        let mut controller = CameraController::default();
        let initial_pitch = controller.pitch();
        controller.handle_mouse_motion(0.0, 100.0);
        assert_eq!(controller.pitch(), initial_pitch);

        controller.set_mouse_look(true);
        controller.handle_mouse_motion(0.0, -100_000.0);
        assert_eq!(controller.pitch(), PITCH_LIMIT_RADIANS);
    }

    #[test]
    fn gameplay_cameras_have_distinct_positions_and_targets() {
        let first = CameraController::new(CameraMode::FirstPerson);
        assert!(
            (first.camera().position()[1]
                - first.feet(first.position(), first.stance)[1]
                - first.character.standing_eye_height)
                .abs()
                < 0.00001
        );

        let third = CameraController::new(CameraMode::ThirdPerson);
        assert!(
            (third.camera().position()[2] - (third.position()[2] + THIRD_PERSON_DISTANCE)).abs()
                < 0.0001
        );
        assert!(
            (third.camera().target()[1]
                - (third.feet(third.position(), third.stance)[1] + THIRD_PERSON_TARGET_HEIGHT))
                .abs()
                < 0.0001
        );

        let top_down = CameraController::new(CameraMode::TopDown);
        assert_eq!(
            top_down.camera().target(),
            top_down.feet(top_down.position(), top_down.stance)
        );
        assert!(
            (top_down.camera().position()[1]
                - (top_down.feet(top_down.position(), top_down.stance)[1] + TOP_DOWN_HEIGHT))
                .abs()
                < 0.0001
        );
    }

    #[test]
    fn top_down_movement_uses_world_axes_and_camera_follows() {
        let mut controller = CameraController::new(CameraMode::TopDown);
        let initial_position = controller.position();
        controller.handle_mouse_motion(0.0, 0.0);
        controller.handle_key(key(Key::W, true));
        let mut physics = grounded_physics();
        for _ in 0..60 {
            controller.update(Duration::from_nanos(16_666_667), &mut physics);
        }

        assert!(controller.position()[2] < initial_position[2] - 2.9);
        assert!(
            (controller.camera().position()[1]
                - (controller.feet(controller.position(), controller.stance)[1] + TOP_DOWN_HEIGHT))
                .abs()
                < 0.0001
        );
        assert_eq!(
            controller.camera().target(),
            controller.feet(controller.position(), controller.stance)
        );
    }

    #[test]
    fn focus_loss_clears_held_movement() {
        let mut controller = CameraController::default();
        controller.handle_key(key(Key::W, true));
        controller.set_mouse_look(true);
        controller.clear_input();
        let position = controller.position();

        let mut physics = grounded_physics();
        for _ in 0..60 {
            controller.update(Duration::from_nanos(16_666_667), &mut physics);
        }
        controller.handle_mouse_motion(100.0, 100.0);

        let settled = controller.position();
        assert!((settled[0] - position[0]).abs() < 0.0001);
        assert!((settled[2] - position[2]).abs() < 0.0001);
    }

    #[test]
    fn sprint_drains_energy_and_recovers_when_released() {
        let mut controller = CameraController::default();
        let mut physics = unobstructed_physics();
        let start = controller.position();
        controller.handle_key(key(Key::W, true));
        controller.handle_key(key(Key::ShiftLeft, true));
        for _ in 0..60 {
            controller.update(Duration::from_nanos(16_666_667), &mut physics);
        }

        let displacement = subtract(controller.position(), start);
        let sprint_distance = (displacement[0].powi(2) + displacement[2].powi(2)).sqrt();
        assert!(
            (sprint_distance
                - CharacterConfig::default().walk_speed
                    * CharacterConfig::default().sprint_multiplier)
                .abs()
                < 0.001
        );
        assert!((controller.player_snapshot().sprint_energy - 78.0).abs() < 0.001);
        assert!(controller.player_snapshot().sprinting);

        controller.handle_key(key(Key::ShiftLeft, false));
        for _ in 0..60 {
            controller.update(Duration::from_nanos(16_666_667), &mut physics);
        }
        assert!((controller.player_snapshot().sprint_energy - 94.0).abs() < 0.001);
        controller.handle_key(key(Key::W, false));
        for _ in 0..60 {
            controller.update(Duration::from_nanos(16_666_667), &mut physics);
        }
        assert_eq!(
            controller.player_snapshot().sprint_energy,
            CharacterConfig::default().sprint_energy_capacity
        );
    }

    #[test]
    fn stance_toggles_change_capsule_and_camera_height() {
        let mut controller = CameraController::default();
        let mut physics = grounded_physics();
        for _ in 0..10 {
            controller.update(Duration::from_nanos(16_666_667), &mut physics);
        }
        controller.handle_key(key(Key::ControlLeft, true));
        controller.update(Duration::from_nanos(16_666_667), &mut physics);
        assert_eq!(controller.player_snapshot().stance, PlayerStance::Crouching);
        assert!(controller.position()[1] < 0.7);

        controller.handle_key(key(Key::ControlLeft, false));
        controller.handle_key(key(Key::Z, true));
        controller.update(Duration::from_nanos(16_666_667), &mut physics);
        assert_eq!(controller.player_snapshot().stance, PlayerStance::Prone);
        assert!(controller.position()[1] < 0.4);

        controller.handle_key(key(Key::Z, false));
        controller.handle_key(key(Key::Z, true));
        controller.update(Duration::from_nanos(16_666_667), &mut physics);
        assert_eq!(controller.player_snapshot().stance, PlayerStance::Standing);
        assert!(controller.position()[1] > 0.85);
    }

    #[test]
    fn space_produces_a_real_jump() {
        let mut controller = CameraController::default();
        let mut physics = grounded_physics();
        for _ in 0..10 {
            controller.update(Duration::from_nanos(16_666_667), &mut physics);
        }
        let start_height = controller.position()[1];
        controller.handle_key(key(Key::Space, true));
        controller.update(Duration::from_millis(100), &mut physics);
        assert!(controller.position()[1] > start_height + 0.4);
        assert!(!controller.player_snapshot().grounded);
    }
}

#[cfg(test)]
mod obstruction_tests {
    use super::*;
    use engine_scene::{ActorDefinition, BodyKind, BoxCollider, RigidBody, Scene, Transform};
    fn setup() -> (Scene, PhysicsWorld, CameraController, engine_scene::Entity) {
        let mut c = CameraController::new(CameraMode::ThirdPerson);
        c.respawn([
            0.,
            c.character.capsule_center_height(PlayerStance::Standing),
            0.,
        ]);
        c.yaw = 0.;
        c.pitch = 0.;
        c.rebuild_camera();
        let mut scene = Scene::new();
        let wall = scene.spawn(Transform::default().with_translation([0., 1.5, 2.]));
        scene
            .try_set_collider(wall, Some(BoxCollider::new([3., 1.5, 0.1]).unwrap()))
            .unwrap();
        let physics = PhysicsWorld::from_scene(&scene, c.position);
        scene.take_physics_changes();
        (scene, physics, c, wall)
    }
    #[test]
    fn final_camera_recasts_current_geometry_and_resets_after_modes_teleport_and_load() {
        let (mut scene, mut world, mut c, wall) = setup();
        let mut config = c.camera_settings.config();
        config.collision.fade_start = 3.2;
        config.collision.fade_end = 0.4;
        c.set_camera_config(config.try_into().unwrap());
        c.refresh_obstruction(&world, Duration::ZERO, 1.).unwrap();
        let blocked = c.obstruction().unwrap().distance;
        let view = c
            .render_camera_obstructed(&world, 1., 3., Duration::ZERO)
            .unwrap();
        assert!((0.1..0.9).contains(&view.subject_fade()));
        assert_eq!(
            view.subject_fade(),
            c.presentation_obstruction().unwrap().player_fade
        );
        assert!(blocked < 2.);
        let saved = c.session_state(&world, 7, 12).unwrap();
        let saved_camera = c.authoritative_camera_obstructed(&world, 3.).unwrap();
        let loaded = CameraController::from_session_state(&saved).unwrap();
        assert!(loaded.obstruction().is_none());
        let restored = loaded.authoritative_camera_obstructed(&world, 3.).unwrap();
        assert_eq!(saved_camera.position(), restored.position());
        assert_eq!(saved_camera.subject_fade(), restored.subject_fade());
        scene.despawn(wall);
        scene.update_world_transforms();
        let changes = scene.take_physics_changes();
        world.sync(&scene, changes);
        c.refresh_obstruction(&world, Duration::from_millis(16), 1.)
            .unwrap();
        assert!(c.obstruction().unwrap().recovering);
        let recovering = c
            .render_camera_obstructed(&world, 1., 3., Duration::from_millis(16))
            .unwrap();
        let raw = c.render_camera(1.);
        assert!(recovering.position()[2] < raw.position()[2]);
        assert!(recovering.subject_fade() < view.subject_fade());
        let wall = scene.spawn(Transform::default().with_translation([0., 1.5, 0.8]));
        scene
            .try_set_collider(wall, Some(BoxCollider::new([3., 1.5, 0.1]).unwrap()))
            .unwrap();
        scene.update_world_transforms();
        let changes = scene.take_physics_changes();
        world.sync(&scene, changes);
        let clipped = c
            .render_camera_obstructed(&world, 1., 3., Duration::from_millis(16))
            .unwrap();
        assert!(clipped.position()[2] < 0.7);
        assert!(clipped.position()[2] < recovering.position()[2]);
        assert!(clipped.subject_fade() > recovering.subject_fade());
        assert_eq!(c.cycle_camera_mode(), CameraMode::TopDown);
        assert!(c.obstruction().is_none());
        let top = c
            .render_camera_obstructed(&world, 1., 3., Duration::from_millis(16))
            .unwrap();
        assert_eq!(top.position(), c.render_camera(1.).position());
        assert_eq!(top.subject_fade(), 0.);
        assert_eq!(c.cycle_camera_mode(), CameraMode::FirstPerson);
        let first = c
            .render_camera_obstructed(&world, 1., 3., Duration::from_millis(16))
            .unwrap();
        assert_eq!(first.position(), c.render_camera(1.).position());
        assert_eq!(first.subject_fade(), 1.);
        c.cycle_camera_mode();
        c.refresh_obstruction(&world, Duration::ZERO, 1.).unwrap();
        assert!(c.obstruction().is_some());
        c.respawn([20., c.position[1], 0.]);
        assert!(c.obstruction().is_none());
        c.refresh_obstruction(&world, Duration::ZERO, 1.).unwrap();
        assert!(!c.obstruction().unwrap().recovering);
    }
    #[test]
    fn wide_view_in_a_room_that_fits_the_player_does_not_abort_the_camera() {
        let (mut scene, mut world, mut c, _) = setup();
        let ceiling = scene.spawn(Transform::default().with_translation([0., 2., 0.]));
        scene
            .try_set_collider(ceiling, Some(BoxCollider::new([3., 0.1, 3.]).unwrap()))
            .unwrap();
        scene.update_world_transforms();
        let changes = scene.take_physics_changes();
        world.sync(&scene, changes);
        let mut config = c.camera_settings.config();
        config.vertical_fov_degrees = 90.;
        c.set_camera_config(config.try_into().unwrap());
        assert!(c.character.capsule_center_height(PlayerStance::Standing) * 2. < 1.9);
        let view = c.render_camera_obstructed(&world, 1., 3., Duration::ZERO);
        assert!(
            view.is_ok(),
            "a valid wide view in an actor-accessible room must not exit the runtime: {view:?}"
        );
        let view = view.unwrap();
        let state = c.presentation_obstruction().unwrap();
        assert!(state.resolved && state.projection_fallback && state.player_fade == 1.);
        assert!(view.config().near_plane < config.near_plane);
        assert_eq!(c.camera_settings.config(), config);
        assert_eq!(view.position(), state.head);
        assert!(
            world
                .queries()
                .overlap(
                    engine_physics::QueryShape::Sphere {
                        radius: state.probe_radius
                    },
                    engine_physics::QueryPose::at(view.position()),
                    Default::default()
                )
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn actual_wide_view_recovery_is_frame_rate_independent_and_clamps_new_walls_immediately() {
        fn run(hz: u32) -> [f32; 3] {
            let (mut scene, mut world, mut c, wall) = setup();
            let mut config = c.camera_settings.config();
            config.vertical_fov_degrees = 90.;
            c.set_camera_config(config.try_into().unwrap());
            let blocked = c
                .render_camera_obstructed(&world, 1., 3., Duration::ZERO)
                .unwrap();
            scene.despawn(wall);
            scene.update_world_transforms();
            let changes = scene.take_physics_changes();
            world.sync(&scene, changes);
            let mut recovered = blocked;
            for n in 0..hz {
                recovered = c
                    .render_camera_obstructed(
                        &world,
                        1.,
                        3.,
                        Duration::from_secs_f64(1. / f64::from(hz)),
                    )
                    .unwrap();
                if n == 0 {
                    assert!(recovered.position()[2] > blocked.position()[2]);
                    assert!(recovered.position()[2] - blocked.position()[2] < 0.35);
                }
            }
            let result = recovered.position();
            assert!(result[2] < 4.5);
            let wall = scene.spawn(Transform::default().with_translation([0., 1.5, 0.8]));
            scene
                .try_set_collider(wall, Some(BoxCollider::new([3., 1.5, 0.1]).unwrap()))
                .unwrap();
            scene.update_world_transforms();
            let changes = scene.take_physics_changes();
            world.sync(&scene, changes);
            assert!(
                c.render_camera_obstructed(&world, 1., 3., Duration::ZERO)
                    .unwrap()
                    .position()[2]
                    < 0.7
            );
            result
        }
        let a = run(30);
        let b = run(120);
        for axis in 0..3 {
            assert!((a[axis] - b[axis]).abs() < 0.0001);
        }
    }
    #[test]
    fn selected_native_actor_is_excluded_even_when_authored_on_world_layers() {
        let mut c = CameraController::new(CameraMode::ThirdPerson);
        let def = ActorDefinition::default();
        let mut scene = Scene::new();
        let e = scene.spawn(Transform::default().with_translation([
            0.,
            def.character.capsule_center_height(PlayerStance::Standing),
            0.,
        ]));
        scene
            .try_set_collider_shape(e, Some(def.collider(PlayerStance::Standing)))
            .unwrap();
        scene
            .try_set_rigid_body(
                e,
                Some(RigidBody {
                    kind: BodyKind::KinematicPosition,
                    gravity_scale: 0.,
                    ..Default::default()
                }),
            )
            .unwrap();
        scene.try_set_actor(e, Some(def)).unwrap();
        let target = scene.entity_ref(e).unwrap();
        let mut world = PhysicsWorld::from_scene(&scene, [20.; 3]);
        world.select_player_actor(&scene, Some(target)).unwrap();
        c.synchronize_actor(&world);
        c.refresh_obstruction(&world, Duration::ZERO, 1.).unwrap();
        assert!(!c.obstruction().unwrap().initial_overlap);
        assert!(c.authoritative_camera_obstructed(&world, 3.).is_ok());
    }
}
