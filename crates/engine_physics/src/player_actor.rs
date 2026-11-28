//! Authoritative native player binding. Runtime input/save integration is separate.
use super::*;
use engine_scene::EntityRef;

impl PhysicsWorld {
    /// Stage a selected actor before occupancy validation. The saved compatibility
    /// motor must exactly agree with the scene actor; its own capsule is excluded,
    /// while every other blocking collider remains part of the candidate check.
    /// No active world or scene is mutated.
    pub fn from_player_actor_state(
        scene: &Scene,
        target: EntityRef,
        state: CharacterState,
        config: CharacterConfig,
    ) -> Result<Self, CharacterStateError> {
        state.validate(config)?;
        let mut candidate = Self::build(
            &Scene::new(),
            state.position,
            state.stance,
            config.try_into()?,
        );
        candidate.replace_collision_player(scene, Some(target.clone()));
        if !candidate.invalid_colliders.is_empty() {
            return Err(CharacterStateError::Collider);
        }
        let (actual_config, actual_state) = candidate
            .player_actor_state(scene, &target)
            .map_err(|_| CharacterStateError::Invalid)?;
        if actual_config != config || actual_state != state {
            return Err(CharacterStateError::Invalid);
        }
        if !candidate.penetrations(candidate.position).is_empty() {
            return Err(CharacterStateError::Occupied);
        }
        Ok(candidate)
    }
    /// Select an already synchronized active actor. The legacy character becomes
    /// a read-only mirror; use actor drives/body commands to move the actor.
    /// Invalid selection preserves the prior binding and character state.
    pub fn select_player_actor(
        &mut self,
        scene: &Scene,
        target: Option<EntityRef>,
    ) -> Result<(), ActorError> {
        let state = target
            .as_ref()
            .map(|target| self.player_actor_state(scene, target))
            .transpose()?;
        self.player_actor = target;
        if let Some((config, motor)) = state {
            self.mirror_actor(config, motor);
        } else {
            self.overlap_warned = false;
            self.resolve_overlap();
        }
        Ok(())
    }
    /// Stable intent stays visible when suspended or missing; it never falls back
    /// to a reused entity slot. An explicit deselection returns to legacy mode.
    pub fn player_actor(&self) -> Option<&EntityRef> {
        self.player_actor.as_ref()
    }
    /// Apply the P2 bounded overlap correction before player input without
    /// resetting posture, grounded state or the current jump/fall velocity.
    pub fn correct_player_actor_overlap(&mut self, scene: &mut Scene) -> Result<bool, ActorError> {
        let target = self.player_actor.clone().ok_or(ActorError::Inactive)?;
        let (config, old) = self.player_actor_state(scene, &target)?;
        self.mirror_actor(config, old);
        let corrected = self.resolve_character_overlap();
        let position = self.position.to_array();
        self.mirror_actor(config, old);
        if corrected {
            let e = target.resolved(scene).ok_or(ActorError::Missing)?;
            let motion = scene.body_motion(e).unwrap_or_default();
            self.publish_player_motor(
                scene,
                &target,
                position,
                engine_scene::ActorMotorState {
                    stance: old.stance,
                    vertical_velocity: old.vertical_velocity,
                    grounded: old.grounded,
                },
                motion,
            )?;
        }
        Ok(corrected)
    }
    /// Resolve player posture before deriving stance-dependent input speed.
    /// Called after game commands, before the shared solver step.
    pub fn set_player_actor_stance(
        &mut self,
        scene: &mut Scene,
        stance: PlayerStance,
    ) -> Result<bool, ActorError> {
        let target = self.player_actor.clone().ok_or(ActorError::Inactive)?;
        let (config, old) = self.player_actor_state(scene, &target)?;
        if old.stance == stance {
            return Ok(true);
        }
        let e = target.resolved(scene).ok_or(ActorError::Missing)?;
        let center = Vector::from(old.position)
            + Vector::Y * (stance.center_height(config) - old.stance.center_height(config));
        let shape = stance.capsule(config);
        let body = self.dynamics.entries[&e].handle;
        let query = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            self.actor_filter(scene, e, body),
        );
        if query
            .intersect_shape(Pose::from_translation(center + Vector::Y * 0.02), &shape)
            .next()
            .is_some()
        {
            return Ok(false);
        }
        self.publish_player_motor(
            scene,
            &target,
            center.to_array(),
            engine_scene::ActorMotorState {
                stance,
                vertical_velocity: old.vertical_velocity.min(0.),
                grounded: old.grounded,
            },
            scene.body_motion(e).unwrap_or_default(),
        )?;
        Ok(true)
    }
    /// Checked respawn uses the existing bounded overlap correction and publishes
    /// standing capsule, cleared motion and pose together. Failure leaves intent.
    pub fn respawn_player_actor(
        &mut self,
        scene: &mut Scene,
        position: [f32; 3],
    ) -> Result<bool, ActorError> {
        if position
            .iter()
            .any(|v| !v.is_finite() || v.abs() > MAX_COORDINATE)
        {
            return Err(ActorError::Invalid(
                "respawn position outside finite scene bounds".into(),
            ));
        }
        let target = self.player_actor.clone().ok_or(ActorError::Inactive)?;
        let (config, old) = self.player_actor_state(scene, &target)?;
        let warned = self.overlap_warned;
        self.position = Vector::from(position);
        self.character_shape = PlayerStance::Standing.capsule(config);
        self.resolve_character_overlap();
        let corrected = self.position;
        let clear = self.penetrations(corrected).is_empty();
        self.mirror_actor(config, old);
        self.overlap_warned = warned;
        if !clear {
            return Ok(false);
        }
        self.publish_player_motor(
            scene,
            &target,
            corrected.to_array(),
            engine_scene::ActorMotorState::default(),
            engine_scene::BodyMotion::default(),
        )?;
        Ok(true)
    }
    fn publish_player_motor(
        &mut self,
        scene: &mut Scene,
        target: &EntityRef,
        position: [f32; 3],
        state: engine_scene::ActorMotorState,
        motion: engine_scene::BodyMotion,
    ) -> Result<(), ActorError> {
        let entity = target.resolved(scene).ok_or(ActorError::Missing)?;
        let mut world = scene.world_matrix(entity).ok_or(ActorError::Missing)?;
        world[3][..3].copy_from_slice(&position);
        scene
            .try_publish_body_actor_frames(
                &[engine_scene::BodyFrame {
                    entity,
                    world,
                    motion,
                }],
                &[engine_scene::ActorMotorFrame { entity, state }],
            )
            .map_err(|e| ActorError::Invalid(e.to_string()))?;
        let changes = scene.take_physics_changes();
        self.sync(scene, changes);
        self.refresh_player_actor(scene)
    }
    pub(super) fn player_actor_state(
        &self,
        scene: &Scene,
        target: &EntityRef,
    ) -> Result<(CharacterConfig, CharacterState), ActorError> {
        let e = target.resolved(scene).ok_or(ActorError::Missing)?;
        let definition = scene.actor(e).ok_or(ActorError::Inactive)?;
        let state = scene.actor_motor(e).ok_or(ActorError::Inactive)?;
        definition
            .validate_target(scene, e, state)
            .map_err(ActorError::Invalid)?;
        if self.actor_status(scene, target) != Some(ActorStatus::Active) {
            return Err(ActorError::Inactive);
        }
        let world = scene.world_matrix(e).ok_or(ActorError::Missing)?;
        let motor = CharacterState {
            position: [world[3][0], world[3][1], world[3][2]],
            stance: state.stance,
            vertical_velocity: state.vertical_velocity,
            grounded: state.grounded,
        };
        motor
            .validate(definition.character)
            .map_err(|e| ActorError::Invalid(e.to_string()))?;
        Ok((definition.character, motor))
    }
    fn mirror_actor(&mut self, config: CharacterConfig, state: CharacterState) {
        self.config = config;
        self.controller = actors::controller(config);
        self.character_shape = state.stance.capsule(config);
        self.position = Vector::from(state.position);
        self.stance = state.stance;
        self.vertical_velocity = state.vertical_velocity;
        self.grounded = state.grounded;
        self.overlap_warned = false;
    }
    pub(super) fn refresh_player_actor(&mut self, scene: &Scene) -> Result<(), ActorError> {
        if let Some(target) = self.player_actor.as_ref() {
            let (config, state) = self.player_actor_state(scene, target)?;
            self.mirror_actor(config, state);
        }
        Ok(())
    }
}
