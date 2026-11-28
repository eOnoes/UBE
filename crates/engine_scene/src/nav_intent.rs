//! Persisted game intent. Meshes, jobs, paths, tickets and steering stay transient.
use crate::{
    CharacterConfig, CollisionLayers, Component, Entity, LayerMask, NavSettings, Scene,
    SceneDataError, SceneMutationError,
};
use serde::{Deserialize, Serialize};
use std::any::TypeId;
pub const MAX_NAV_PROFILES: usize = 4;
pub const MAX_NAV_AGENTS: usize = 256;
/// A stable game-chosen slot, independent of entity allocation/prefab remapping.
/// Bounds are world coordinates, not relative to this component's entity.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NavWorldDefinition {
    pub profile: u8,
    pub enabled: bool,
    pub settings: NavSettings,
    pub mask: LayerMask,
    pub layers: CollisionLayers,
}
impl Default for NavWorldDefinition {
    fn default() -> Self {
        Self {
            profile: 0,
            enabled: true,
            settings: Default::default(),
            mask: LayerMask::ALL,
            layers: CollisionLayers {
                member: LayerMask::NPC,
                collides_with: LayerMask::ALL,
            },
        }
    }
}
impl Component for NavWorldDefinition {
    const TYPE_NAME: &'static str = "engine.nav_world.v1";
}
impl NavWorldDefinition {
    pub fn validate(&self) -> Result<(), String> {
        if usize::from(self.profile) >= MAX_NAV_PROFILES {
            return Err("navigation profile slot outside0..3".into());
        }
        self.settings.validate().map_err(|e| e.to_string())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NavAgent {
    pub profile: u8,
    /// World-space feet target. None is explicit idle intent.
    pub goal: Option<[f32; 3]>,
    pub speed: f32,
    pub arrival_radius: f32,
    pub separation_radius: f32,
    pub separation_strength: f32,
    pub repath_ticks: u32,
}
impl Default for NavAgent {
    fn default() -> Self {
        Self {
            profile: 0,
            goal: None,
            speed: CharacterConfig::default().walk_speed,
            arrival_radius: 0.15,
            separation_radius: 0.8,
            separation_strength: 1.,
            repath_ticks: 30,
        }
    }
}
impl Component for NavAgent {
    const TYPE_NAME: &'static str = "engine.nav_agent.v1";
}
impl NavAgent {
    pub fn validate(&self) -> Result<(), String> {
        if usize::from(self.profile) >= MAX_NAV_PROFILES
            || self.goal.is_some_and(|p| {
                p.iter()
                    .any(|v| !v.is_finite() || v.abs() > crate::MAX_COORDINATE)
            })
            || !self.speed.is_finite()
            || !(0.01..=1000.).contains(&self.speed)
            || !self.arrival_radius.is_finite()
            || !(0.01..=2.).contains(&self.arrival_radius)
            || !self.separation_radius.is_finite()
            || !(0.01..=10.).contains(&self.separation_radius)
            || !self.separation_strength.is_finite()
            || !(0.0..=10.).contains(&self.separation_strength)
            || !(1..=36000).contains(&self.repath_ticks)
        {
            return Err("navigation agent profile/goal/speed/arrival/separation/repath outside finite bounds".into());
        }
        Ok(())
    }
    /// Admission check for the initial standing provider, without guessing that a
    /// different capsule/posture/speed can follow a route baked for this profile.
    pub fn validate_actor(
        &self,
        actor: &crate::ActorDefinition,
        world: &NavWorldDefinition,
        stance: crate::PlayerStance,
    ) -> Result<(), String> {
        self.validate()?;
        actor.validate()?;
        world.validate()?;
        if !world.enabled
            || self.profile != world.profile
            || actor.character != world.settings.character
            || stance != crate::PlayerStance::Standing
            || self.speed > world.settings.character.walk_speed
        {
            return Err(
                "navigation actor does not match the standing profile/configured walk speed".into(),
            );
        }
        Ok(())
    }
}
fn invalid(reason: impl Into<String>) -> SceneMutationError {
    SceneDataError::Invalid(reason.into()).into()
}
impl Scene {
    pub fn nav_world(&self, e: Entity) -> Option<&NavWorldDefinition> {
        self.runtime_component(e)
    }
    pub fn nav_agent(&self, e: Entity) -> Option<&NavAgent> {
        self.runtime_component(e)
    }
    pub fn nav_worlds(&self) -> impl Iterator<Item = (Entity, &NavWorldDefinition)> {
        self.runtime_components
            .store::<NavWorldDefinition>()
            .into_iter()
            .flat_map(|s| {
                s.entities
                    .iter()
                    .filter_map(move |&e| s.get(e).map(|v| (e, v)))
            })
    }
    pub fn nav_agents(&self) -> impl Iterator<Item = (Entity, &NavAgent)> {
        self.runtime_components
            .store::<NavAgent>()
            .into_iter()
            .flat_map(|s| {
                s.entities
                    .iter()
                    .filter_map(move |&e| s.get(e).map(|v| (e, v)))
            })
    }
    pub(crate) fn preflight_nav_world(
        &self,
        entity: Entity,
        value: &NavWorldDefinition,
    ) -> Result<(), String> {
        value.validate()?;
        if self.nav_world(entity).is_none() && self.nav_worlds().count() >= MAX_NAV_PROFILES {
            return Err("navigation profile count limit".into());
        }
        if self
            .nav_worlds()
            .any(|(e, v)| e != entity && v.profile == value.profile)
        {
            return Err("navigation profile slot already owned".into());
        }
        Ok(())
    }
    pub(crate) fn validate_navigation_intent(&self) -> Result<(), String> {
        if self.nav_agents().count() > MAX_NAV_AGENTS {
            return Err("navigation agent count limit".into());
        }
        for (e, v) in self.nav_worlds() {
            self.preflight_nav_world(e, v)?;
        }
        Ok(())
    }
    pub fn try_set_nav_world(
        &mut self,
        e: Entity,
        value: Option<NavWorldDefinition>,
    ) -> Result<(), SceneMutationError> {
        if !self.contains(e) {
            return Err(SceneMutationError::MissingEntity);
        }
        if let Some(v) = &value {
            self.preflight_nav_world(e, v).map_err(invalid)?;
        }
        match value {
            Some(v) => {
                self.runtime_components
                    .insert(e, v)
                    .map_err(|e| invalid(e.to_string()))?;
            }
            None => {
                self.runtime_components
                    .remove_type(TypeId::of::<NavWorldDefinition>(), e);
            }
        }
        Ok(())
    }
    /// Intent may outlive an absent/suspended actor/profile. Runtime must report
    /// that status and withhold steering; persistence never invents a replacement.
    pub fn try_set_nav_agent(
        &mut self,
        e: Entity,
        value: Option<NavAgent>,
    ) -> Result<(), SceneMutationError> {
        if !self.contains(e) {
            return Err(SceneMutationError::MissingEntity);
        }
        if let Some(v) = &value {
            v.validate().map_err(invalid)?;
            if self.nav_agent(e).is_none() && self.nav_agents().count() >= MAX_NAV_AGENTS {
                return Err(invalid("navigation agent count limit"));
            }
        }
        match value {
            Some(v) => {
                self.runtime_components
                    .insert(e, v)
                    .map_err(|e| invalid(e.to_string()))?;
            }
            None => {
                self.runtime_components
                    .remove_type(TypeId::of::<NavAgent>(), e);
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests;
