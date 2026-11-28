use super::*;
use serde::{de, ser};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fmt, num::NonZeroU64, str::FromStr};
#[cfg(test)]
mod tests;

/// Ordinary allocation uses the low63 bits; prefab-derived IDs use the high bit.
pub const MAX_ORDINARY_ID: u64 = (1u64 << 63) - 1;
const ORDINARY_END: u64 = 1u64 << 63;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct PersistentId(NonZeroU64);
impl PersistentId {
    pub fn new(value: u64) -> Result<Self, IdentityError> {
        NonZeroU64::new(value).map(Self).ok_or(IdentityError::Zero)
    }
    pub const fn get(self) -> u64 {
        self.0.get()
    }
    pub const fn is_prefab(self) -> bool {
        self.get() & ORDINARY_END != 0
    }
    /// Stable explicit node keys, not friendly names or vector positions.
    pub fn prefab_child(instance: Self, stable_path: &str) -> Result<Self, IdentityError> {
        if stable_path.is_empty()
            || stable_path.len() > 1024
            || stable_path.split('/').any(|segment| {
                segment.is_empty()
                    || segment.len() > 128
                    || segment == "."
                    || segment == ".."
                    || !segment
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
            })
        {
            return Err(IdentityError::InvalidPrefabPath);
        }
        let mut hash = Sha256::new();
        hash.update(b"UBE/prefab-child/v1\0");
        hash.update(instance.get().to_le_bytes());
        hash.update((stable_path.len() as u64).to_le_bytes());
        hash.update(stable_path.as_bytes());
        let digest = hash.finalize();
        let mut bytes = [0; 8];
        bytes.copy_from_slice(&digest[..8]);
        Self::new(u64::from_le_bytes(bytes) | ORDINARY_END)
    }
}
impl fmt::Display for PersistentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
impl FromStr for PersistentId {
    type Err = IdentityError;
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::new(parse_decimal(value)?)
    }
}
impl Serialize for PersistentId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}
impl<'de> Deserialize<'de> for PersistentId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Self::new(read_decimal(d)?).map_err(de::Error::custom)
    }
}

#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum IdentityError {
    #[error("persistent ID must be nonzero")]
    Zero,
    #[error("persistent IDs and counters require canonical decimal strings")]
    InvalidEncoding,
    #[error("ordinary persistent ID counter must be in1..=9223372036854775808")]
    InvalidCounter,
    #[error("ordinary persistent ID space is exhausted")]
    Exhausted,
    #[error("persistent ID {0} is already present")]
    Collision(PersistentId),
    #[error("persistent identity metadata requires scene format version5")]
    RequiresVersionFive,
    #[error("persistent identity metadata must include the counter and every entity ID")]
    IncompleteDocument,
    #[error("persistent ID counter {next} does not exceed live ordinary ID {highest}")]
    CounterBehind { next: u64, highest: PersistentId },
    #[error("persistent entity index is inconsistent")]
    InvalidIndex,
    #[error("runtime entity slot space is exhausted")]
    RuntimeExhausted,
    #[error("persistent target {0} is missing")]
    MissingTarget(PersistentId),
    #[error("prefab stable paths require bounded ASCII key segments without traversal")]
    InvalidPrefabPath,
}

fn parse_decimal(value: &str) -> Result<u64, IdentityError> {
    if value.is_empty()
        || value.len() > 20
        || value.starts_with('0')
        || !value.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(IdentityError::InvalidEncoding);
    }
    value.parse().map_err(|_| IdentityError::InvalidEncoding)
}
fn read_decimal<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    struct Decimal;
    impl de::Visitor<'_> for Decimal {
        type Value = u64;
        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("a canonical nonzero decimal string")
        }
        fn visit_str<E: de::Error>(self, value: &str) -> Result<u64, E> {
            parse_decimal(value).map_err(E::custom)
        }
    }
    d.deserialize_str(Decimal)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneIdentity {
    #[serde(with = "counter_wire")]
    pub next_ordinary: u64,
}
impl SceneIdentity {
    pub fn new(next_ordinary: u64) -> Result<Self, IdentityError> {
        if !(1..=ORDINARY_END).contains(&next_ordinary) {
            return Err(IdentityError::InvalidCounter);
        }
        Ok(Self { next_ordinary })
    }
}
mod counter_wire {
    use super::*;
    pub fn serialize<S: serde::Serializer>(value: &u64, s: S) -> Result<S::Ok, S::Error> {
        SceneIdentity::new(*value).map_err(ser::Error::custom)?;
        s.collect_str(value)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
        SceneIdentity::new(read_decimal(d)?)
            .map(|v| v.next_ordinary)
            .map_err(de::Error::custom)
    }
}

/// Equality and wire data contain persistent intent only. The optional cache is
/// always checked against both generation and persistent identity in this scene.
#[derive(Clone, Debug)]
pub struct EntityRef {
    target: PersistentId,
    cached: Option<Entity>,
}
impl EntityRef {
    pub fn new(target: PersistentId) -> Self {
        Self {
            target,
            cached: None,
        }
    }
    pub fn id(&self) -> PersistentId {
        self.target
    }
    pub fn resolved(&self, scene: &Scene) -> Option<Entity> {
        self.cached
            .filter(|entity| scene.persistent_id(*entity) == Some(self.target))
            .or_else(|| scene.find_persistent(self.target))
    }
    pub fn resolve(&mut self, scene: &Scene) -> Option<Entity> {
        self.cached = self.resolved(scene);
        self.cached
    }
    /// Explicit bounded diagnostic; ordinary missing lookups do not flood logs.
    pub fn resolve_checked(&mut self, scene: &Scene) -> Result<Entity, IdentityError> {
        self.resolve(scene)
            .ok_or(IdentityError::MissingTarget(self.target))
    }
}
impl PartialEq for EntityRef {
    fn eq(&self, other: &Self) -> bool {
        self.target == other.target
    }
}
impl Eq for EntityRef {}
impl Serialize for EntityRef {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.target.serialize(s)
    }
}
impl<'de> Deserialize<'de> for EntityRef {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        PersistentId::deserialize(d).map(Self::new)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct IdentityStore {
    pub(crate) next_ordinary: u64,
    pub(crate) live: HashMap<PersistentId, Entity>,
}
impl Default for IdentityStore {
    fn default() -> Self {
        Self {
            next_ordinary: 1,
            live: HashMap::new(),
        }
    }
}
impl IdentityStore {
    pub(crate) fn next(&self) -> Result<PersistentId, IdentityError> {
        SceneIdentity::new(self.next_ordinary)?;
        if self.next_ordinary == ORDINARY_END {
            return Err(IdentityError::Exhausted);
        }
        let id = PersistentId::new(self.next_ordinary)?;
        if self.live.contains_key(&id) {
            return Err(IdentityError::Collision(id));
        }
        Ok(id)
    }
}
fn check_counter(next: u64, highest: u64) -> Result<(), IdentityError> {
    SceneIdentity::new(next)?;
    if highest >= next {
        return Err(IdentityError::CounterBehind {
            next,
            highest: PersistentId::new(highest)?,
        });
    }
    Ok(())
}

#[derive(Debug)]
pub(crate) struct PreparedIdentity {
    /// Persistent IDs in source row order, including deterministic IDs for legacy rows.
    pub(crate) ids: Vec<PersistentId>,
    pub(crate) next_ordinary: u64,
}
pub(crate) fn prepare_document(
    document: &SceneDocument,
) -> Result<PreparedIdentity, SceneDataError> {
    let mut locals = HashSet::with_capacity(document.entities.len());
    for entity in &document.entities {
        if !locals.insert(entity.id) {
            return Err(SceneDataError::Invalid(format!(
                "duplicate entity id {}",
                entity.id
            )));
        }
    }
    drop(locals);
    let explicit = document.identity.is_some();
    let any = document.entities.iter().any(|e| e.persistent_id.is_some());
    if document.version < 5 && (explicit || any) {
        return Err(IdentityError::RequiresVersionFive.into());
    }
    if (!explicit && any)
        || (explicit && document.entities.iter().any(|e| e.persistent_id.is_none()))
    {
        return Err(IdentityError::IncompleteDocument.into());
    }
    let mut ids = Vec::with_capacity(document.entities.len());
    let mut seen = HashSet::with_capacity(document.entities.len());
    let mut highest = 0;
    for entity in &document.entities {
        let id = if explicit {
            entity
                .persistent_id
                .ok_or(IdentityError::IncompleteDocument)?
        } else {
            PersistentId::new(u64::from(entity.id) + 1)?
        };
        if !seen.insert(id) {
            return Err(IdentityError::Collision(id).into());
        }
        if !id.is_prefab() {
            highest = highest.max(id.get());
        }
        ids.push(id);
    }
    let next_ordinary = document
        .identity
        .map_or(highest + 1, |state| state.next_ordinary);
    check_counter(next_ordinary, highest)?;
    Ok(PreparedIdentity { ids, next_ordinary })
}
impl Scene {
    pub fn persistent_id(&self, entity: Entity) -> Option<PersistentId> {
        self.node(entity).map(|n| n.persistent_id)
    }
    pub fn find_persistent(&self, id: PersistentId) -> Option<Entity> {
        self.identities
            .live
            .get(&id)
            .copied()
            .filter(|e| self.persistent_id(*e) == Some(id))
    }
    pub fn entity_ref(&self, entity: Entity) -> Option<EntityRef> {
        self.persistent_id(entity).map(|target| EntityRef {
            target,
            cached: Some(entity),
        })
    }
    pub fn identity_state(&self) -> SceneIdentity {
        SceneIdentity {
            next_ordinary: self.identities.next_ordinary,
        }
    }
    pub fn next_persistent_id(&self) -> Option<PersistentId> {
        self.identities.next().ok()
    }
    pub(crate) fn validate_identity(&self) -> Result<SceneIdentity, IdentityError> {
        let mut count = 0;
        let mut highest = 0;
        for (index, slot) in self.slots.iter().enumerate() {
            if let Some(node) = &slot.node {
                let entity = Entity {
                    index: index as u32,
                    generation: slot.generation,
                };
                if self.identities.live.get(&node.persistent_id) != Some(&entity) {
                    return Err(IdentityError::InvalidIndex);
                }
                if !node.persistent_id.is_prefab() {
                    highest = highest.max(node.persistent_id.get());
                }
                count += 1;
            }
        }
        if count != self.identities.live.len() {
            return Err(IdentityError::InvalidIndex);
        }
        check_counter(self.identities.next_ordinary, highest)?;
        Ok(self.identity_state())
    }
}
