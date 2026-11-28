//! Persistent motor state; broad-phase handles and controller scratch are rebuilt.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharacterState {
    pub position: [f32; 3],
    pub stance: PlayerStance,
    pub vertical_velocity: f32,
    pub grounded: bool,
}
#[derive(Debug, Clone, Copy, Eq, PartialEq, thiserror::Error)]
pub enum CharacterStateError {
    #[error("invalid saved character configuration: {0}")]
    Configuration(#[from] CharacterConfigError),
    #[error("saved character position or vertical velocity is invalid")]
    Invalid,
    #[error("saved character intersects candidate geometry")]
    Occupied,
    #[error("candidate scene contains an unrepresentable collider")]
    Collider,
}
impl CharacterState {
    pub fn validate(self, config: CharacterConfig) -> Result<(), CharacterStateError> {
        config.validate()?;
        if self
            .position
            .iter()
            .any(|v| !v.is_finite() || v.abs() > MAX_COORDINATE)
            || !self.vertical_velocity.is_finite()
            || self.vertical_velocity < -config.max_fall_speed
            || self.vertical_velocity > config.jump_speed
            || (self.grounded && self.vertical_velocity != 0.0)
        {
            return Err(CharacterStateError::Invalid);
        }
        Ok(())
    }
}
impl PhysicsWorld {
    pub fn character_config(&self) -> CharacterConfig {
        self.config
    }
    pub fn character_state(&self) -> CharacterState {
        CharacterState {
            position: self.position(),
            stance: self.stance,
            vertical_velocity: self.vertical_velocity,
            grounded: self.grounded,
        }
    }
    /// Builds a private candidate, never editing an active world. Occupied saves
    /// reject rather than silently moving the saved player to a different place.
    pub fn from_character_state(
        scene: &Scene,
        state: CharacterState,
        config: CharacterConfig,
    ) -> Result<Self, CharacterStateError> {
        state.validate(config)?;
        let mut candidate = Self::build(scene, state.position, state.stance, config.try_into()?);
        if !candidate.invalid_colliders.is_empty() {
            return Err(CharacterStateError::Collider);
        }
        if candidate.position() != state.position
            || !candidate.penetrations(candidate.position).is_empty()
        {
            return Err(CharacterStateError::Occupied);
        }
        candidate.vertical_velocity = state.vertical_velocity;
        candidate.grounded = state.grounded;
        Ok(candidate)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_motor_continues_the_same_jump_and_stance_without_handle_serialization() {
        let scene = Scene::new();
        for stance in [
            PlayerStance::Standing,
            PlayerStance::Crouching,
            PlayerStance::Prone,
        ] {
            let mut a = PhysicsWorld::from_scene(&scene, [1., 4., 2.]);
            assert!(a.set_stance(stance));
            if stance == PlayerStance::Standing {
                a.grounded = true;
                assert!(a.jump(CharacterConfig::default().jump_speed));
            }
            a.move_character([1., 0., 0.], Duration::from_nanos(16_666_667));
            let state = a.character_state();
            let mut b =
                PhysicsWorld::from_character_state(&scene, state, CharacterConfig::default())
                    .unwrap();
            assert_eq!(a.character_state(), state);
            for _ in 0..30 {
                assert_eq!(
                    a.move_character([1., 0., 0.], Duration::from_nanos(16_666_667)),
                    b.move_character([1., 0., 0.], Duration::from_nanos(16_666_667))
                );
                assert_eq!(a.character_state(), b.character_state());
            }
        }
    }
    #[test]
    fn motor_validation_rejects_invalid_state_and_occupied_candidate_without_editing_scene() {
        let mut scene = Scene::new();
        let wall = scene.spawn(engine_scene::Transform::default());
        scene.set_collider(wall, Some(BoxCollider::new([2.; 3]).unwrap()));
        let before = scene.to_document().unwrap();
        let state = CharacterState {
            position: [0.; 3],
            stance: PlayerStance::Prone,
            vertical_velocity: 0.,
            grounded: true,
        };
        assert!(matches!(
            PhysicsWorld::from_character_state(&scene, state, CharacterConfig::default()),
            Err(CharacterStateError::Occupied)
        ));
        for bad in [
            CharacterState {
                position: [f32::NAN, 0., 0.],
                ..state
            },
            CharacterState {
                vertical_velocity: f32::INFINITY,
                ..state
            },
            CharacterState {
                vertical_velocity: 1.,
                ..state
            },
            CharacterState {
                vertical_velocity: -41.,
                grounded: false,
                ..state
            },
        ] {
            assert!(matches!(
                bad.validate(CharacterConfig::default()),
                Err(CharacterStateError::Invalid)
            ));
        }
        assert_eq!(scene.to_document().unwrap(), before);
    }
}
