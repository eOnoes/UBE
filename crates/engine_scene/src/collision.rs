//! Stable collision memberships and persisted, guarded collider properties.
use crate::{Component, ComponentError, Entity, Scene};
use serde::{Deserialize, Serialize};
use std::{
    fmt,
    ops::{BitAnd, BitOr, Not},
};

pub const MAX_GAME_COLLISION_LAYERS: u8 = 16;
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CollisionLayerError(pub &'static str);
impl fmt::Display for CollisionLayerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for CollisionLayerError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct LayerMask(u32);
impl LayerMask {
    pub const NONE: Self = Self(0);
    pub const WORLD: Self = Self(1);
    pub const PLAYER: Self = Self(1 << 1);
    pub const NPC: Self = Self(1 << 2);
    pub const PROP: Self = Self(1 << 3);
    pub const TRIGGER: Self = Self(1 << 4);
    pub const PROJECTILE: Self = Self(1 << 5);
    pub const DEBRIS: Self = Self(1 << 6);
    pub const ALL: Self = Self((1 << 23) - 1);
    pub const fn bits(self) -> u32 {
        self.0
    }
    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
    pub fn game(slot: u8) -> Result<Self, CollisionLayerError> {
        if slot >= MAX_GAME_COLLISION_LAYERS {
            Err(CollisionLayerError(
                "game collision layer slot must be 0 through 15",
            ))
        } else {
            Ok(Self(1 << (7 + slot)))
        }
    }
}
impl TryFrom<u32> for LayerMask {
    type Error = CollisionLayerError;
    fn try_from(bits: u32) -> Result<Self, Self::Error> {
        if bits & !Self::ALL.0 != 0 {
            Err(CollisionLayerError(
                "collision mask contains unsupported layer bits",
            ))
        } else {
            Ok(Self(bits))
        }
    }
}
impl From<LayerMask> for u32 {
    fn from(value: LayerMask) -> Self {
        value.0
    }
}
impl BitOr for LayerMask {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}
impl BitAnd for LayerMask {
    type Output = Self;
    fn bitand(self, rhs: Self) -> Self {
        Self(self.0 & rhs.0)
    }
}
impl Not for LayerMask {
    type Output = Self;
    fn not(self) -> Self {
        Self(!self.0 & Self::ALL.0)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CollisionLayers {
    pub member: LayerMask,
    pub collides_with: LayerMask,
}
impl Default for CollisionLayers {
    fn default() -> Self {
        Self {
            member: LayerMask::WORLD,
            collides_with: LayerMask::ALL,
        }
    }
}
impl CollisionLayers {
    pub const fn interacts(self, other: Self) -> bool {
        self.member.intersects(other.collides_with) && other.member.intersects(self.collides_with)
    }
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CollisionProfile {
    pub layers: CollisionLayers,
    pub sensor: bool,
}
impl Component for CollisionProfile {
    const TYPE_NAME: &'static str = "engine.collision_profile.v1";
}

/// Friendly aliases use explicit stable slots; adding a name never renumbers saved masks.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize)]
pub struct CollisionLayerCatalog {
    slots: [Option<String>; 16],
}
const ENGINE_LAYERS: [(&str, LayerMask); 7] = [
    ("world", LayerMask::WORLD),
    ("player", LayerMask::PLAYER),
    ("npc", LayerMask::NPC),
    ("prop", LayerMask::PROP),
    ("trigger", LayerMask::TRIGGER),
    ("projectile", LayerMask::PROJECTILE),
    ("debris", LayerMask::DEBRIS),
];
impl CollisionLayerCatalog {
    pub fn register(
        &mut self,
        slot: u8,
        name: impl Into<String>,
    ) -> Result<LayerMask, CollisionLayerError> {
        let mask = LayerMask::game(slot)?;
        let name = name.into();
        if name.is_empty()
            || name.len() > 48
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
        {
            return Err(CollisionLayerError(
                "collision layer name must be 1 through 48 ASCII letters/digits/_.-",
            ));
        }
        if ENGINE_LAYERS
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case(&name))
        {
            return Err(CollisionLayerError(
                "collision layer name is reserved by the engine",
            ));
        }
        if self.slots[slot as usize].is_some() {
            return Err(CollisionLayerError("collision layer slot is already named"));
        }
        if self
            .slots
            .iter()
            .flatten()
            .any(|n| n.eq_ignore_ascii_case(&name))
        {
            return Err(CollisionLayerError(
                "collision layer name is already registered",
            ));
        }
        self.slots[slot as usize] = Some(name);
        Ok(mask)
    }
    pub fn layer(&self, name: &str) -> Option<LayerMask> {
        ENGINE_LAYERS
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, m)| *m)
            .or_else(|| {
                self.slots
                    .iter()
                    .position(|n| n.as_ref().is_some_and(|n| n.eq_ignore_ascii_case(name)))
                    .and_then(|slot| LayerMask::game(slot as u8).ok())
            })
    }
}
impl Scene {
    pub fn collision_profile(&self, entity: Entity) -> Option<CollisionProfile> {
        self.contains(entity).then(|| {
            self.runtime_component::<CollisionProfile>(entity)
                .copied()
                .unwrap_or_default()
        })
    }
    pub fn set_collision_profile(
        &mut self,
        entity: Entity,
        value: CollisionProfile,
    ) -> Result<(), ComponentError> {
        if !self.contains(entity) {
            return Err(ComponentError::MissingEntity);
        }
        if self.runtime_component::<CollisionProfile>(entity) != Some(&value) {
            self.runtime_components.insert(entity, value)?;
            self.physics_dirty.insert(entity);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
