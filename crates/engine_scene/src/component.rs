//! Generation-checked typed storage with registered persistence and explicitly
//! runtime-only insertion; save-game transactions build on the scene schema.
#[cfg(test)]
mod tests;
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use crate::{Entity, Scene};

/// Game-owned typed data. Names must remain stable across application versions.
/// This trait alone does not opt a value into save files.
///
/// Mutable query references cannot escape their callback:
/// ```compile_fail
/// use engine_scene::{Component, Scene};
/// #[derive(Clone)] struct Velocity(f32);
/// impl Component for Velocity { const TYPE_NAME: &'static str = "velocity"; }
/// fn retain_reference(scene: &mut Scene) {
///     let mut escaped = None;
///     scene.runtime_for_each_mut::<Velocity>(|_, value| escaped = Some(value));
/// }
/// ```
pub trait Component: Clone + Send + Sync + 'static {
    const TYPE_NAME: &'static str;
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ComponentError {
    #[error("component entity does not exist")]
    MissingEntity,
    #[error("component type name must contain 1..=128 non-whitespace, non-control bytes")]
    InvalidTypeName,
    #[error("component type name is already owned by another Rust type: {0}")]
    DuplicateTypeName(&'static str),
    #[error("mutable component query repeats a type")]
    RepeatedMutableType,
    #[error("engine-owned component must be changed through its validated Scene setter: {0}")]
    EngineOwned(&'static str),
    #[error("component persistence policy conflicts with existing data: {0}")]
    PolicyConflict(&'static str),
    #[error("component type is already registered: {0}")]
    AlreadyRegistered(&'static str),
    #[error("unknown component type: {0}")]
    UnknownType(String),
    #[error("runtime-only component cannot appear in a persistent snapshot: {0}")]
    RuntimeOnlyType(String),
    #[error("duplicate component record: {0}")]
    DuplicateRecord(String),
    #[error("invalid component inspection descriptor: {0}")]
    InvalidDescriptor(String),
    #[error("component {type_name} failed {stage}: {reason}")]
    InvalidValue {
        type_name: &'static str,
        stage: &'static str,
        reason: String,
    },
    #[error("component snapshot limit exceeded: {0}")]
    Limit(&'static str),
}

pub(crate) fn validate_type_name(name: &str) -> Result<(), ComponentError> {
    if name.is_empty()
        || name.len() > 128
        || name.chars().any(|c| c.is_whitespace() || c.is_control())
    {
        return Err(ComponentError::InvalidTypeName);
    }
    Ok(())
}

#[derive(Clone)]
pub(crate) struct SparseSet<T> {
    pub(crate) entities: Vec<Entity>,
    values: Vec<T>,
    sparse: Vec<Option<usize>>,
    binding_revision: Option<Arc<()>>,
}

impl<T: 'static> Default for SparseSet<T> {
    fn default() -> Self {
        Self {
            entities: Vec::new(),
            values: Vec::new(),
            sparse: Vec::new(),
            binding_revision: [
                TypeId::of::<crate::ModelReference>(),
                TypeId::of::<crate::MaterialReference>(),
                TypeId::of::<crate::ColliderShape>(),
                TypeId::of::<crate::animator::Animator>(),
            ]
            .contains(&TypeId::of::<T>())
            .then(Arc::default),
        }
    }
}

impl<T: 'static> SparseSet<T> {
    fn position(&self, entity: Entity) -> Option<usize> {
        let position = *self.sparse.get(entity.index as usize)?.as_ref()?;
        (self.entities.get(position) == Some(&entity)).then_some(position)
    }
    pub(crate) fn get(&self, entity: Entity) -> Option<&T> {
        self.position(entity).map(|index| &self.values[index])
    }
    pub(crate) fn get_mut(&mut self, entity: Entity) -> Option<&mut T> {
        let index = self.position(entity)?;
        self.binding_changed(false);
        Some(&mut self.values[index])
    }
    // An unobserved revision can retain its identity. A clone or a runtime
    // observer holding the old token must be able to distinguish the new data.
    fn binding_changed(&mut self, membership: bool) {
        if (membership || TypeId::of::<T>() != TypeId::of::<crate::animator::Animator>())
            && let Some(revision) = &mut self.binding_revision
            && Arc::strong_count(revision) > 1
        {
            *revision = Arc::default();
        }
    }
    fn insert(&mut self, entity: Entity, value: T) -> Option<T> {
        if let Some(index) = self.position(entity) {
            self.binding_changed(false);
            return Some(std::mem::replace(&mut self.values[index], value));
        }
        self.binding_changed(true);
        let index = entity.index as usize;
        if index >= self.sparse.len() {
            self.sparse.resize(index + 1, None);
        }
        assert!(
            self.sparse[index].is_none(),
            "remove old generation before inserting a reused slot"
        );
        self.sparse[index] = Some(self.values.len());
        self.entities.push(entity);
        self.values.push(value);
        None
    }
    fn remove(&mut self, entity: Entity) -> Option<T> {
        let index = self.position(entity)?;
        self.binding_changed(true);
        self.sparse[entity.index as usize] = None;
        self.entities.swap_remove(index);
        let value = self.values.swap_remove(index);
        if let Some(moved) = self.entities.get(index) {
            self.sparse[moved.index as usize] = Some(index);
        }
        Some(value)
    }
}

pub(crate) type RestoreComponent =
    Box<dyn Fn(&mut Scene, Entity) -> Result<(), ComponentError> + Send + Sync>;
pub(crate) trait ErasedStore: Send + Sync {
    fn capture_runtime(&self, entity: Entity) -> Option<RestoreComponent>;
    fn entities(&self) -> &[Entity];
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn clone_box(&self) -> Box<dyn ErasedStore>;
    fn remove_entity(&mut self, entity: Entity) -> bool;
}
impl<T: Component> ErasedStore for SparseSet<T> {
    fn capture_runtime(&self, entity: Entity) -> Option<RestoreComponent> {
        let value = self.get(entity)?.clone();
        Some(Box::new(move |scene, target| {
            scene
                .insert_runtime_component(target, value.clone())
                .map(|_| ())
        }))
    }
    fn entities(&self) -> &[Entity] {
        &self.entities
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn clone_box(&self) -> Box<dyn ErasedStore> {
        Box::new(self.clone())
    }
    fn remove_entity(&mut self, entity: Entity) -> bool {
        self.remove(entity).is_some()
    }
}

#[derive(Default)]
pub(crate) struct ComponentStores {
    pub(crate) registry: Arc<crate::ComponentRegistry>,
    pub(crate) stores: Vec<Box<dyn ErasedStore>>,
    types: HashMap<TypeId, usize>,
    names: HashMap<&'static str, TypeId>,
}
impl Clone for ComponentStores {
    fn clone(&self) -> Self {
        Self {
            registry: self.registry.clone(),
            stores: self.stores.iter().map(|store| store.clone_box()).collect(),
            types: self.types.clone(),
            names: self.names.clone(),
        }
    }
}
impl fmt::Debug for ComponentStores {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut names: Vec<_> = self.names.keys().copied().collect();
        names.sort_unstable();
        formatter
            .debug_struct("ComponentStores")
            .field("types", &names)
            .finish()
    }
}
impl ComponentStores {
    pub(crate) fn capture_runtime_rows(
        &self,
        scene: &Scene,
        branch: &[Entity],
    ) -> Vec<(crate::PersistentId, RestoreComponent)> {
        let mut result = Vec::new();
        for (&id, &index) in &self.types {
            if self.registry.protected_by_id(id)
                || self.registry.policy_by_id(id) == Some(crate::ComponentPolicy::Persistent)
            {
                continue;
            }
            let store = &self.stores[index];
            for &e in branch {
                if let Some(row) = store.capture_runtime(e) {
                    result.push((scene.persistent_id(e).expect("live prefab member"), row));
                }
            }
        }
        result
    }
    pub(crate) fn index<T: Component>(&self) -> Option<usize> {
        self.types.get(&TypeId::of::<T>()).copied()
    }
    pub(crate) fn store<T: Component>(&self) -> Option<&SparseSet<T>> {
        self.stores.get(self.index::<T>()?)?.as_any().downcast_ref()
    }
    fn store_mut<T: Component>(&mut self) -> Option<&mut SparseSet<T>> {
        let index = self.index::<T>()?;
        self.stores[index].as_any_mut().downcast_mut()
    }
    pub(crate) fn insert<T: Component>(
        &mut self,
        entity: Entity,
        value: T,
    ) -> Result<Option<T>, ComponentError> {
        let id = TypeId::of::<T>();
        let index = match self.index::<T>() {
            Some(index) => index,
            None => {
                // Binding a new registry also validates every established type.
                validate_type_name(T::TYPE_NAME)?;
                if self.registry.descriptor(T::TYPE_NAME).is_some()
                    && !self.registry.matches_type(T::TYPE_NAME, id)
                {
                    return Err(ComponentError::DuplicateTypeName(T::TYPE_NAME));
                }
                self.check_type(T::TYPE_NAME, id)?;
                let index = self.stores.len();
                self.stores.push(Box::<SparseSet<T>>::default());
                self.types.insert(id, index);
                self.names.insert(T::TYPE_NAME, id);
                index
            }
        };
        Ok(self.stores[index]
            .as_any_mut()
            .downcast_mut::<SparseSet<T>>()
            .expect("type map owns its matching storage")
            .insert(entity, value))
    }
    pub(crate) fn remove_entity(&mut self, entity: Entity) -> usize {
        let mut probed = 0;
        for store in &mut self.stores {
            store.remove_entity(entity);
            probed += 1;
        }
        probed
    }
    pub(crate) fn check_type(&self, name: &'static str, id: TypeId) -> Result<(), ComponentError> {
        if self.names.get(name).is_some_and(|old| *old != id) {
            return Err(ComponentError::DuplicateTypeName(name));
        }
        Ok(())
    }
    pub(crate) fn erased(&self, id: TypeId) -> Option<&dyn ErasedStore> {
        Some(self.stores[*self.types.get(&id)?].as_ref())
    }
    pub(crate) fn remove_type(&mut self, id: TypeId, entity: Entity) -> bool {
        self.types
            .get(&id)
            .copied()
            .is_some_and(|index| self.stores[index].remove_entity(entity))
    }
}

/// Identity of the model, material and mesh binding requests in a scene.
/// Animator membership selects a model loader. Advancing an animation has no
/// effect on that selection. Branches share an identity until their first edit.
#[derive(Clone, Debug)]
pub struct AssetBindingRevision([Option<Arc<()>>; 4]);
impl PartialEq for AssetBindingRevision {
    fn eq(&self, other: &Self) -> bool {
        self.0.iter().zip(&other.0).all(|(a, b)| match (a, b) {
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        })
    }
}
impl Eq for AssetBindingRevision {}

impl Scene {
    pub fn asset_binding_revision(&self) -> AssetBindingRevision {
        let stores = &self.runtime_components;
        AssetBindingRevision([
            stores
                .store::<crate::ModelReference>()
                .and_then(|v| v.binding_revision.clone()),
            stores
                .store::<crate::MaterialReference>()
                .and_then(|v| v.binding_revision.clone()),
            stores
                .store::<crate::ColliderShape>()
                .and_then(|v| v.binding_revision.clone()),
            stores
                .store::<crate::animator::Animator>()
                .and_then(|v| v.binding_revision.clone()),
        ])
    }
    /// Bind a typed store for a read-only pass. Each lookup still checks the generation.
    pub fn component_lookup<'scene, T: Component>(
        &'scene self,
    ) -> impl Fn(Entity) -> Option<&'scene T> {
        let store = self.runtime_components.store::<T>();
        move |entity| store.and_then(|store| store.get(entity))
    }
    /// Only entities with this component, in the same slot order as `entities()`.
    /// Resource loaders use that order for deterministic admission and diagnostics.
    pub fn components_in_slot_order<T: Component>(&self) -> Vec<(Entity, &T)> {
        let Some(store) = self.runtime_components.store::<T>() else {
            return Vec::new();
        };
        // Dense scenes already have a slot-ordered index. Sparse components
        // keep the cheaper dense-member sort when the scene has many holes.
        if store.sparse.len() <= store.entities.len().saturating_mul(2) {
            let mut items = Vec::with_capacity(store.entities.len());
            items.extend(
                store
                    .sparse
                    .iter()
                    .flatten()
                    .map(|&i| (store.entities[i], &store.values[i])),
            );
            return items;
        }
        let mut items: Vec<_> = store.entities.iter().copied().zip(&store.values).collect();
        items.sort_unstable_by_key(|(entity, _)| entity.index());
        items
    }

    /// Dense component membership. Order can change when an entity is removed.
    pub fn model_pose_entities(&self) -> &[Entity] {
        self.runtime_components
            .store::<Arc<engine_core::ModelPose>>()
            .map_or(&[], |s| &s.entities)
    }
    pub fn material_entities(&self) -> &[Entity] {
        self.runtime_components
            .store::<crate::MaterialReference>()
            .map_or(&[], |s| &s.entities)
    }
    pub fn with_component_registry(registry: Arc<crate::ComponentRegistry>) -> Self {
        let mut scene = Self::new();
        scene.runtime_components.registry = registry;
        scene
    }
    pub fn component_registry(&self) -> &Arc<crate::ComponentRegistry> {
        &self.runtime_components.registry
    }
    /// Changes schemas only after all existing data passes policy/type/validation
    /// checks. Explicit runtime-only values cannot silently become persistent.
    pub fn bind_component_registry(
        &mut self,
        registry: Arc<crate::ComponentRegistry>,
    ) -> Result<(), ComponentError> {
        for (&name, &id) in &self.runtime_components.names {
            self.runtime_components.check_type(name, id)?;
            if let Some(descriptor) = registry.descriptor(name) {
                if !registry.matches_type(name, id) {
                    return Err(ComponentError::DuplicateTypeName(name));
                }
                let old = self
                    .component_registry()
                    .policy_by_id(id)
                    .unwrap_or(crate::ComponentPolicy::RuntimeOnly);
                if old != descriptor.policy
                    && self
                        .runtime_components
                        .erased(id)
                        .is_some_and(|store| !store.entities().is_empty())
                {
                    return Err(ComponentError::PolicyConflict(name));
                }
            } else if self.component_registry().policy_by_id(id)
                == Some(crate::ComponentPolicy::Persistent)
                && self
                    .runtime_components
                    .erased(id)
                    .is_some_and(|store| !store.entities().is_empty())
            {
                return Err(ComponentError::UnknownType(name.into()));
            }
        }
        registry.validate_stores(self)?;
        self.runtime_components.registry = registry;
        Ok(())
    }
    pub fn insert_component<T: Component>(
        &mut self,
        entity: Entity,
        value: T,
    ) -> Result<Option<T>, ComponentError> {
        if !self.contains(entity) {
            return Err(ComponentError::MissingEntity);
        }
        self.ensure_component_writable::<T>()?;
        self.component_registry().validate_component(&value)?;
        self.runtime_components.insert(entity, value)
    }
    pub fn component<T: Component>(&self, entity: Entity) -> Option<&T> {
        self.runtime_component(entity)
    }
    pub fn component_mut<T: Component>(&mut self, entity: Entity) -> Option<&mut T> {
        self.runtime_component_mut(entity)
    }
    pub fn remove_component<T: Component>(&mut self, entity: Entity) -> Option<T> {
        self.remove_runtime_component(entity)
    }
    pub fn has_component<T: Component>(&self, entity: Entity) -> bool {
        self.component::<T>(entity).is_some()
    }
    /// Attaches explicitly runtime-only data. Scene saves deliberately omit it.
    /// Engine model/collider/material APIs retain their own semantics; attaching
    /// custom data here does not change rendering or physics automatically.
    pub fn insert_runtime_component<T: Component>(
        &mut self,
        entity: Entity,
        value: T,
    ) -> Result<Option<T>, ComponentError> {
        if !self.contains(entity) {
            return Err(ComponentError::MissingEntity);
        }
        self.ensure_component_writable::<T>()?;
        if self.component_registry().policy_by_id(TypeId::of::<T>())
            == Some(crate::ComponentPolicy::Persistent)
        {
            return Err(ComponentError::PolicyConflict(T::TYPE_NAME));
        }
        self.runtime_components.insert(entity, value)
    }
    pub fn runtime_component<T: Component>(&self, entity: Entity) -> Option<&T> {
        if !self.contains(entity) {
            return None;
        }
        self.runtime_components.store::<T>()?.get(entity)
    }
    pub fn runtime_component_mut<T: Component>(&mut self, entity: Entity) -> Option<&mut T> {
        self.ensure_component_writable::<T>().ok()?;
        if !self.contains(entity) {
            return None;
        }
        self.runtime_components.store_mut::<T>()?.get_mut(entity)
    }
    pub fn remove_runtime_component<T: Component>(&mut self, entity: Entity) -> Option<T> {
        self.ensure_component_writable::<T>().ok()?;
        if !self.contains(entity) {
            return None;
        }
        self.runtime_components.store_mut::<T>()?.remove(entity)
    }
    pub fn has_runtime_component<T: Component>(&self, entity: Entity) -> bool {
        self.runtime_component::<T>(entity).is_some()
    }
    pub(crate) fn ensure_component_writable<T: Component>(&self) -> Result<(), ComponentError> {
        if self.component_registry().protected_by_id(TypeId::of::<T>()) {
            return Err(ComponentError::EngineOwned(T::TYPE_NAME));
        }
        Ok(())
    }
}
