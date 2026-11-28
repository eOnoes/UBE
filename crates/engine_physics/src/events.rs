//! Bounded, backend-independent contact history and next-boundary notifications.
use super::*;
use engine_scene::{EntityRef, PersistentId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MAX_PHYSICS_EVENT_PAIRS: usize = 4096;
pub const MAX_PHYSICS_EVENTS: usize = MAX_PHYSICS_EVENT_PAIRS * 4;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhysicsEventConfig {
    /// Emit per-step summed normal impulse / dt when strictly above this force
    /// in newtons. None disables force reports; transitions remain enabled.
    pub contact_force_threshold: Option<f32>,
}
impl PhysicsEventConfig {
    pub fn validate(self) -> Result<(), PhysicsEventError> {
        if self
            .contact_force_threshold
            .is_some_and(|v| !v.is_finite() || !(0.0..=1.0e12).contains(&v))
        {
            return Err(PhysicsEventError::Invalid("force threshold"));
        }
        Ok(())
    }
}
/// Endpoints are ordered by persistent ID, independently of native handle order.
/// Either reference may no longer resolve when an ended/exited event is delivered.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhysicsPair {
    pub a: EntityRef,
    pub b: EntityRef,
    pub sensor_a: bool,
    pub sensor_b: bool,
}
impl PhysicsPair {
    fn key(&self) -> (PersistentId, PersistentId, bool, bool) {
        (self.a.id(), self.b.id(), self.sensor_a, self.sensor_b)
    }
    fn sensor(&self) -> bool {
        self.sensor_a || self.sensor_b
    }
    fn validate(&self) -> Result<(), PhysicsEventError> {
        if self.a.id() >= self.b.id() {
            return Err(PhysicsEventError::Invalid("canonical distinct pair"));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum PhysicsEventKind {
    CollisionStarted,
    CollisionEnded,
    TriggerEntered,
    TriggerExited,
    /// Vector is the solver's summed normal impulse oriented from canonical a
    /// toward b, divided by dt. Magnitude sums contact impulse lengths / dt;
    /// opposing normals may therefore cancel in the vector but not magnitude.
    ContactForce {
        vector: [f32; 3],
        magnitude: f32,
    },
}
impl PhysicsEventKind {
    fn rank(&self) -> u8 {
        match self {
            Self::CollisionEnded => 0,
            Self::TriggerExited => 1,
            Self::CollisionStarted => 2,
            Self::TriggerEntered => 3,
            Self::ContactForce { .. } => 4,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhysicsEvent {
    pub pair: PhysicsPair,
    pub kind: PhysicsEventKind,
}
impl PhysicsEvent {
    fn validate(&self) -> Result<(), PhysicsEventError> {
        self.pair.validate()?;
        let sensor_kind = matches!(
            self.kind,
            PhysicsEventKind::TriggerEntered | PhysicsEventKind::TriggerExited
        );
        if sensor_kind != self.pair.sensor() {
            return Err(PhysicsEventError::Invalid("event/sensor kind"));
        }
        if let PhysicsEventKind::ContactForce { vector, magnitude } = self.kind
            && (!magnitude.is_finite() || magnitude < 0.0 || vector.iter().any(|v| !v.is_finite()))
        {
            return Err(PhysicsEventError::Invalid("contact force"));
        }
        Ok(())
    }
}
/// Serializable engine intent/history only; no native handles or solver caches.
/// Restore this together with the corresponding Scene at one owner boundary.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PhysicsEventState {
    config: PhysicsEventConfig,
    pairs: Vec<PhysicsPair>,
    pending: Vec<PhysicsEvent>,
}
impl PhysicsEventState {
    pub fn config(&self) -> PhysicsEventConfig {
        self.config
    }
    pub fn tracked_pairs(&self) -> &[PhysicsPair] {
        &self.pairs
    }
    pub fn pending(&self) -> &[PhysicsEvent] {
        &self.pending
    }
    pub fn validate(&self) -> Result<(), PhysicsEventError> {
        self.config.validate()?;
        if self.pairs.len() > MAX_PHYSICS_EVENT_PAIRS || self.pending.len() > MAX_PHYSICS_EVENTS {
            return Err(PhysicsEventError::Capacity);
        }
        for pair in &self.pairs {
            pair.validate()?;
        }
        if self
            .pairs
            .windows(2)
            .any(|p| p[0].key() >= p[1].key() || (p[0].a == p[1].a && p[0].b == p[1].b))
        {
            return Err(PhysicsEventError::Invalid("ordered unique pairs"));
        }
        for event in &self.pending {
            event.validate()?;
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum PhysicsEventError {
    #[error("invalid physics event state: {0}")]
    Invalid(&'static str),
    #[error("physics event pair/output capacity exceeded; history was not published")]
    Capacity,
    #[error("physics collider has an invalid persistent identity")]
    Identity,
}

fn pair(
    colliders: &ColliderSet,
    a: ColliderHandle,
    b: ColliderHandle,
) -> Result<(PhysicsPair, bool), PhysicsEventError> {
    let a = colliders.get(a).ok_or(PhysicsEventError::Identity)?;
    let b = colliders.get(b).ok_or(PhysicsEventError::Identity)?;
    let id = |c: &Collider| {
        PersistentId::new(u64::try_from(c.user_data).map_err(|_| PhysicsEventError::Identity)?)
            .map_err(|_| PhysicsEventError::Identity)
    };
    let (ia, ib) = (id(a)?, id(b)?);
    let flipped = ia > ib;
    let p = if flipped {
        PhysicsPair {
            a: EntityRef::new(ib),
            b: EntityRef::new(ia),
            sensor_a: b.is_sensor(),
            sensor_b: a.is_sensor(),
        }
    } else {
        PhysicsPair {
            a: EntityRef::new(ia),
            b: EntityRef::new(ib),
            sensor_a: a.is_sensor(),
            sensor_b: b.is_sensor(),
        }
    };
    p.validate()?;
    Ok((p, flipped))
}
impl PhysicsWorld {
    pub fn event_config(&self) -> PhysicsEventConfig {
        self.events.config
    }
    pub fn event_state(&self) -> PhysicsEventState {
        self.events.clone()
    }
    /// Rejected configuration or history leaves all prior notification state intact.
    pub fn restore_event_state(
        &mut self,
        state: PhysicsEventState,
    ) -> Result<(), PhysicsEventError> {
        state.validate()?;
        self.events = state;
        Ok(())
    }
    pub fn set_event_config(
        &mut self,
        config: PhysicsEventConfig,
    ) -> Result<(), PhysicsEventError> {
        config.validate()?;
        self.events.config = config;
        Ok(())
    }
    /// Drain at the beginning of the next fixed game callback. Output accumulates
    /// until drained; callers must consume it before the bounded queue fills.
    pub fn take_events(&mut self) -> Vec<PhysicsEvent> {
        std::mem::take(&mut self.events.pending)
    }

    pub(super) fn collect_events(&mut self, elapsed: Duration) -> Result<(), PhysicsEventError> {
        let mut current = BTreeMap::new();
        let mut forces = Vec::new();
        for contact in self
            .narrow_phase
            .contact_pairs()
            .filter(|p| p.has_any_active_contact())
        {
            let (pair, flipped) = pair(&self.colliders, contact.collider1, contact.collider2)?;
            if let Some(threshold) = self.events.config.contact_force_threshold {
                // Sleeping cached manifolds retain their old impulses, which are
                // not new forces. At least one dynamic endpoint must be awake.
                let awake = [contact.collider1, contact.collider2].into_iter().any(|h| {
                    self.colliders[h]
                        .parent()
                        .and_then(|b| self.bodies.get(b))
                        .is_some_and(|b| b.is_dynamic() && !b.is_sleeping())
                });
                let magnitude = contact.total_impulse_magnitude() / elapsed.as_secs_f32();
                if awake && magnitude > threshold {
                    let vector = contact.total_impulse()
                        * (if flipped { -1.0 } else { 1.0 } / elapsed.as_secs_f32());
                    forces.push(PhysicsEvent {
                        pair: pair.clone(),
                        kind: PhysicsEventKind::ContactForce {
                            vector: vector.to_array(),
                            magnitude,
                        },
                    });
                    if forces.len() > MAX_PHYSICS_EVENT_PAIRS {
                        return Err(PhysicsEventError::Capacity);
                    }
                }
            }
            current.insert(pair.key(), pair);
            if current.len() > MAX_PHYSICS_EVENT_PAIRS {
                return Err(PhysicsEventError::Capacity);
            }
        }
        for (a, b, intersecting) in self.narrow_phase.intersection_pairs() {
            if !intersecting {
                continue;
            }
            let (pair, _) = pair(&self.colliders, a, b)?;
            current.insert(pair.key(), pair);
            if current.len() > MAX_PHYSICS_EVENT_PAIRS {
                return Err(PhysicsEventError::Capacity);
            }
        }
        let mut next = Vec::new();
        for old in &self.events.pairs {
            if !current.contains_key(&old.key()) {
                next.push(PhysicsEvent {
                    pair: old.clone(),
                    kind: if old.sensor() {
                        PhysicsEventKind::TriggerExited
                    } else {
                        PhysicsEventKind::CollisionEnded
                    },
                });
            }
        }
        for pair in current.values() {
            if self
                .events
                .pairs
                .binary_search_by_key(&pair.key(), PhysicsPair::key)
                .is_err()
            {
                next.push(PhysicsEvent {
                    pair: pair.clone(),
                    kind: if pair.sensor() {
                        PhysicsEventKind::TriggerEntered
                    } else {
                        PhysicsEventKind::CollisionStarted
                    },
                });
            }
        }
        next.extend(forces);
        for event in &next {
            event.validate()?;
        }
        if self.events.pending.len().saturating_add(next.len()) > MAX_PHYSICS_EVENTS {
            return Err(PhysicsEventError::Capacity);
        }
        next.sort_by_key(|e| {
            (
                e.pair.a.id(),
                e.pair.b.id(),
                e.kind.rank(),
                e.pair.sensor_a,
                e.pair.sensor_b,
            )
        });
        self.events.pairs = current.into_values().collect();
        self.events.pending.extend(next);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
