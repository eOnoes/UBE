//! Persistent capsule-controller intent. Native motor ownership lives in physics.
use crate::{
    BodyKind, CharacterConfig, ColliderShape, Component, Entity, PlayerStance, Scene,
    SceneDataError, SceneMutationError, Transform,
};
use serde::{Deserialize, Serialize};
use std::any::TypeId;

pub const MAX_ACTORS: usize = 256;
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActorDefinition {
    pub character: CharacterConfig,
    /// Mass supplied to prop-pushing calculations, in kilograms.
    pub mass: f32,
    /// Zero disables prop pushing. World impulse magnitude per fixed step.
    pub push_impulse_limit: f32,
}
impl Default for ActorDefinition {
    fn default() -> Self {
        Self {
            character: Default::default(),
            mass: 80.,
            push_impulse_limit: 0.,
        }
    }
}
impl Component for ActorDefinition {
    const TYPE_NAME: &'static str = "engine.actor.v1";
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActorMotorState {
    pub stance: PlayerStance,
    pub vertical_velocity: f32,
    pub grounded: bool,
}
impl Component for ActorMotorState {
    const TYPE_NAME: &'static str = "engine.actor_motor.v1";
}
impl ActorMotorState {
    pub fn validate(&self) -> Result<(), String> {
        if !self.vertical_velocity.is_finite()
            || self.vertical_velocity.abs() > 1000.
            || (self.grounded && self.vertical_velocity != 0.)
        {
            return Err(
                "actor vertical velocity must be finite/bounded and zero while grounded".into(),
            );
        }
        Ok(())
    }
    pub fn validate_for(&self, definition: &ActorDefinition) -> Result<(), String> {
        definition.validate()?;
        self.validate()?;
        if self.vertical_velocity < -definition.character.max_fall_speed
            || self.vertical_velocity > definition.character.jump_speed
        {
            return Err("actor vertical velocity exceeds configured fall/jump bounds".into());
        }
        Ok(())
    }
}
impl ActorDefinition {
    pub fn validate(&self) -> Result<(), String> {
        self.character.validate().map_err(|e| e.to_string())?;
        if !self.mass.is_finite()
            || !(0.0001..=1_000_000.).contains(&self.mass)
            || !self.push_impulse_limit.is_finite()
            || !(0.0..=1_000_000.).contains(&self.push_impulse_limit)
        {
            return Err(
                "actor mass and prop-pushing impulse limit are outside finite bounds".into(),
            );
        }
        Ok(())
    }
    pub fn collider(&self, stance: PlayerStance) -> ColliderShape {
        let half_height = match stance {
            PlayerStance::Standing => self.character.standing_half_height,
            PlayerStance::Crouching => self.character.crouching_half_height,
            PlayerStance::Prone => self.character.prone_half_height,
        };
        ColliderShape::Capsule {
            radius: self.character.capsule_radius,
            half_height,
        }
    }
    /// Live attachment needs an explicit upright unit-scale kinematic capsule.
    /// A later incompatible body edit can retain intent for native suspension.
    pub fn validate_target(
        &self,
        scene: &Scene,
        entity: Entity,
        state: ActorMotorState,
    ) -> Result<(), String> {
        state.validate_for(self)?;
        if !scene
            .rigid_body(entity)
            .is_some_and(|b| b.kind == BodyKind::KinematicPosition)
        {
            return Err("actor requires a position-kinematic rigid body".into());
        }
        if scene.collider_shape(entity) != Some(self.collider(state.stance))
            || scene.collision_profile(entity).unwrap_or_default().sensor
        {
            return Err("actor requires a solid capsule matching its configured posture".into());
        }
        self.validate_world(glam::Mat4::from_cols_array_2d(
            &scene
                .world_matrix(entity)
                .ok_or("actor world transform missing")?,
        ))
    }
    pub(crate) fn validate_world(&self, matrix: glam::Mat4) -> Result<(), String> {
        let world = Transform::from_trs_matrix(matrix).map_err(|e| e.to_string())?;
        let q = glam::Quat::from_xyzw(
            world.rotation[0],
            world.rotation[1],
            world.rotation[2],
            world.rotation[3],
        );
        if world.scale.iter().any(|s| (*s - 1.).abs() > 0.0001)
            || (q * glam::Vec3::Y - glam::Vec3::Y).length() > 0.0001
        {
            return Err("actor world pose must have unit scale and remain upright".into());
        }
        Ok(())
    }
}
fn invalid(reason: impl Into<String>) -> SceneMutationError {
    SceneDataError::Invalid(reason.into()).into()
}
impl Scene {
    pub fn actor(&self, entity: Entity) -> Option<&ActorDefinition> {
        self.runtime_component(entity)
    }
    pub fn actor_motor(&self, entity: Entity) -> Option<ActorMotorState> {
        self.actor(entity).map(|_| {
            self.runtime_component::<ActorMotorState>(entity)
                .copied()
                .unwrap_or_default()
        })
    }
    pub fn actor_definitions(&self) -> impl Iterator<Item = (Entity, &ActorDefinition)> {
        self.runtime_components
            .store::<ActorDefinition>()
            .into_iter()
            .flat_map(|store| {
                store
                    .entities
                    .iter()
                    .filter_map(move |&e| store.get(e).map(|a| (e, a)))
            })
    }
    pub(crate) fn actor_stamp(
        &self,
        entity: Entity,
    ) -> (Option<ActorDefinition>, Option<ActorMotorState>) {
        (self.actor(entity).copied(), self.actor_motor(entity))
    }
    /// Attach controller intent to an authored kinematic capsule. Removing intent
    /// releases control and saved motor state, retaining the explicit body/shape.
    pub fn try_set_actor(
        &mut self,
        entity: Entity,
        definition: Option<ActorDefinition>,
    ) -> Result<(), SceneMutationError> {
        if !self.contains(entity) {
            return Err(SceneMutationError::MissingEntity);
        }
        if let Some(value) = definition {
            value
                .validate_target(self, entity, self.actor_motor(entity).unwrap_or_default())
                .map_err(invalid)?;
            if self.actor(entity).is_none() && self.actor_definitions().count() >= MAX_ACTORS {
                return Err(invalid("actor definition limit reached"));
            }
        }
        if self.actor(entity) != definition.as_ref() {
            match definition {
                Some(value) => {
                    self.runtime_components
                        .insert(entity, value)
                        .map_err(|e| invalid(e.to_string()))?;
                }
                None => {
                    self.runtime_components
                        .remove_type(TypeId::of::<ActorDefinition>(), entity);
                    self.runtime_components
                        .remove_type(TypeId::of::<ActorMotorState>(), entity);
                }
            }
            self.physics_dirty.insert(entity);
        }
        Ok(())
    }
    /// Publish checked motor state after preparing its matching capsule/pose.
    /// Native stance requests must additionally check occupied space in physics.
    pub fn try_set_actor_motor(
        &mut self,
        entity: Entity,
        state: ActorMotorState,
    ) -> Result<(), SceneMutationError> {
        if !self.contains(entity) {
            return Err(SceneMutationError::MissingEntity);
        }
        let definition = self
            .actor(entity)
            .ok_or_else(|| invalid("motor state requires actor intent"))?;
        definition
            .validate_target(self, entity, state)
            .map_err(invalid)?;
        if self.actor_motor(entity) != Some(state) {
            self.runtime_components
                .insert(entity, state)
                .map_err(|e| invalid(e.to_string()))?;
            self.physics_dirty.insert(entity);
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests;
