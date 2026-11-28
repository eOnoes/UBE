//! Shared component codecs used by scene v5 and future prefab/save documents.
//! Record replacement and rejection keep ownership and persistence policy explicit.
mod fields;
pub use fields::InspectedField;
#[cfg(test)]
mod tests;
use crate::component::{ErasedStore, SparseSet, validate_type_name};
use crate::{Component, ComponentError, Entity, Scene};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::any::{Any, TypeId};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::io::{self, Write};
use std::sync::Arc;

pub use serde_json::Value as ComponentValue;
const MAX_TYPES: usize = 1024;
const MAX_VALUE_BYTES: usize = 1024 * 1024;
const MAX_SNAPSHOT_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ComponentPolicy {
    /// Stored in typed sets; Scene's validated setters and builtin file fields own writes.
    EngineOwned,
    RuntimeOnly,
    Persistent,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ComponentFieldKind {
    Boolean,
    Integer,
    Number,
    Text,
    Vector3,
    AssetReference,
    EntityReference,
    ReadOnly,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComponentField {
    pub name: String,
    pub label: String,
    pub kind: ComponentFieldKind,
}
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ComponentInspection {
    pub label: String,
    pub fields: Vec<ComponentField>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ComponentDescriptor {
    pub type_name: &'static str,
    pub policy: ComponentPolicy,
    pub inspection: ComponentInspection,
}

/// Codecs return a value or contextual failure, before any target is changed.
pub struct ComponentCodec<T> {
    pub encode: fn(&T) -> Result<ComponentValue, String>,
    pub decode: fn(ComponentValue) -> Result<T, String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentRecord {
    pub type_name: String,
    pub value: ComponentValue,
}

type Validator = dyn Fn(&dyn ErasedStore, Entity) -> Result<(), ComponentError> + Send + Sync;
type ValueValidator = dyn Fn(&dyn Any) -> Result<(), ComponentError> + Send + Sync;
type Encoder = dyn Fn(&dyn ErasedStore, Entity) -> Result<Option<ComponentValue>, ComponentError>
    + Send
    + Sync;
type Decoder =
    dyn Fn(ComponentValue) -> Result<Box<dyn PreparedValue>, ComponentError> + Send + Sync;
struct Registration {
    id: TypeId,
    protected: bool,
    descriptor: ComponentDescriptor,
    validate: Arc<Validator>,
    validate_value: Arc<ValueValidator>,
    encode: Option<Arc<Encoder>>,
    decode: Option<Arc<Decoder>>,
}

type BoundEncoder<'a> = (&'static str, &'a Encoder, &'a dyn ErasedStore);

pub(crate) struct DocumentCapture<'a> {
    stores: Vec<BoundEncoder<'a>>,
}
impl DocumentCapture<'_> {
    pub(crate) fn capture(
        &self,
        live_entity: Entity,
    ) -> Result<Vec<ComponentRecord>, ComponentError> {
        capture_from_stores(self.stores.iter().copied(), live_entity)
    }
}
fn capture_from_stores<'a>(
    stores: impl Iterator<Item = BoundEncoder<'a>>,
    entity: Entity,
) -> Result<Vec<ComponentRecord>, ComponentError> {
    let mut result = Vec::new();
    let mut budget = 0;
    for (name, encode, store) in stores {
        let Some(value) = encode(store, entity)? else {
            continue;
        };
        let value = OwnedJson(Some(value));
        charge(value.get(), name, &mut budget)?;
        result.push(ComponentRecord {
            type_name: name.into(),
            value: value.into_inner(),
        });
    }
    Ok(result)
}

#[derive(Clone)]
pub struct ComponentRegistry {
    registrations: BTreeMap<&'static str, Arc<Registration>>,
    types: HashMap<TypeId, &'static str>,
}
impl Default for ComponentRegistry {
    fn default() -> Self {
        let mut registry = Self {
            registrations: BTreeMap::new(),
            types: HashMap::new(),
        };
        crate::builtin::register(&mut registry);
        registry
    }
}
impl fmt::Debug for ComponentRegistry {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_list().entries(self.descriptors()).finish()
    }
}

fn invalid<T: Component>(stage: &'static str, mut reason: String) -> ComponentError {
    if reason.len() > 2048 {
        let mut end = 2045;
        while !reason.is_char_boundary(end) {
            end -= 1;
        }
        reason.truncate(end);
        reason.push('…');
    }
    ComponentError::InvalidValue {
        type_name: T::TYPE_NAME,
        stage,
        reason,
    }
}
fn inspect(
    mut inspection: ComponentInspection,
    name: &'static str,
) -> Result<ComponentInspection, ComponentError> {
    if inspection.label.is_empty() {
        inspection.label = name.to_owned();
    }
    if inspection.label.len() > 256
        || inspection.label.chars().any(char::is_control)
        || inspection.fields.len() > 256
    {
        return Err(ComponentError::InvalidDescriptor(name.into()));
    }
    let mut names = HashSet::new();
    for field in &inspection.fields {
        if field.name.is_empty()
            || field.name.len() > 128
            || !field
                .name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'.')
            || field.label.len() > 256
            || field.label.chars().any(char::is_control)
            || !names.insert(&field.name)
        {
            return Err(ComponentError::InvalidDescriptor(name.into()));
        }
    }
    Ok(inspection)
}

impl ComponentRegistry {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn descriptors(&self) -> impl ExactSizeIterator<Item = &ComponentDescriptor> {
        self.registrations
            .values()
            .map(|registration| &registration.descriptor)
    }
    pub fn descriptor(&self, name: &str) -> Option<&ComponentDescriptor> {
        self.registrations
            .get(name)
            .map(|registration| &registration.descriptor)
    }
    fn admit<T: Component>(
        &self,
        inspection: ComponentInspection,
    ) -> Result<ComponentInspection, ComponentError> {
        validate_type_name(T::TYPE_NAME)?;
        if self.protected_by_id(TypeId::of::<T>()) {
            return Err(ComponentError::EngineOwned(T::TYPE_NAME));
        }
        if self.types.contains_key(&TypeId::of::<T>()) {
            return Err(ComponentError::AlreadyRegistered(T::TYPE_NAME));
        }
        if self.registrations.contains_key(T::TYPE_NAME) {
            return Err(ComponentError::DuplicateTypeName(T::TYPE_NAME));
        }
        if self.registrations.len() >= MAX_TYPES {
            return Err(ComponentError::Limit("registered types"));
        }
        inspect(inspection, T::TYPE_NAME)
    }
    fn insert<T: Component>(&mut self, registration: Registration) {
        self.types.insert(TypeId::of::<T>(), T::TYPE_NAME);
        self.registrations
            .insert(T::TYPE_NAME, Arc::new(registration));
    }
    pub(crate) fn engine_owned<T: Component>(
        &mut self,
        inspection: ComponentInspection,
        validate: fn(&T) -> Result<(), String>,
    ) {
        self.insert::<T>(Registration {
            id: TypeId::of::<T>(),
            protected: true,
            descriptor: ComponentDescriptor {
                type_name: T::TYPE_NAME,
                policy: ComponentPolicy::EngineOwned,
                inspection,
            },
            validate: validator::<T>(validate),
            validate_value: value_validator::<T>(validate),
            encode: None,
            decode: None,
        });
    }
    pub fn register_runtime<T: Component>(
        &mut self,
        inspection: ComponentInspection,
        validate: fn(&T) -> Result<(), String>,
    ) -> Result<(), ComponentError> {
        let inspection = self.admit::<T>(inspection)?;
        self.insert::<T>(Registration {
            id: TypeId::of::<T>(),
            protected: false,
            descriptor: ComponentDescriptor {
                type_name: T::TYPE_NAME,
                policy: ComponentPolicy::RuntimeOnly,
                inspection,
            },
            validate: validator::<T>(validate),
            validate_value: value_validator::<T>(validate),
            encode: None,
            decode: None,
        });
        Ok(())
    }
    pub fn register_persistent<T: Component>(
        &mut self,
        inspection: ComponentInspection,
        codec: ComponentCodec<T>,
        validate: fn(&T) -> Result<(), String>,
    ) -> Result<(), ComponentError> {
        self.persistent(inspection, codec, validate, false)
    }
    pub(crate) fn engine_persistent<T: Component + Serialize + DeserializeOwned>(
        &mut self,
        inspection: ComponentInspection,
        validate: fn(&T) -> Result<(), String>,
    ) {
        self.persistent::<T>(
            inspection,
            ComponentCodec {
                encode: |value| serde_json::to_value(value).map_err(|error| error.to_string()),
                decode: |value| serde_json::from_value(value).map_err(|error| error.to_string()),
            },
            validate,
            true,
        )
        .expect("unique builtin component registration");
    }
    fn persistent<T: Component>(
        &mut self,
        inspection: ComponentInspection,
        codec: ComponentCodec<T>,
        validate: fn(&T) -> Result<(), String>,
        protected: bool,
    ) -> Result<(), ComponentError> {
        let inspection = self.admit::<T>(inspection)?;
        let encode = codec.encode;
        let decode = codec.decode;
        self.insert::<T>(Registration {
            id: TypeId::of::<T>(),
            protected,
            descriptor: ComponentDescriptor {
                type_name: T::TYPE_NAME,
                policy: ComponentPolicy::Persistent,
                inspection,
            },
            validate: validator::<T>(validate),
            validate_value: value_validator::<T>(validate),
            encode: Some(Arc::new(move |store, entity| {
                let Some(value) = store
                    .as_any()
                    .downcast_ref::<SparseSet<T>>()
                    .expect("registered typed store")
                    .get(entity)
                else {
                    return Ok(None);
                };
                validate(value).map_err(|reason| invalid::<T>("validation", reason))?;
                encode(value)
                    .map(Some)
                    .map_err(|reason| invalid::<T>("encoding", reason))
            })),
            decode: Some(Arc::new(move |value| {
                let value = decode(value).map_err(|reason| invalid::<T>("decoding", reason))?;
                validate(&value).map_err(|reason| invalid::<T>("validation", reason))?;
                Ok(Box::new(TypedValue(value, encode)))
            })),
        });
        Ok(())
    }
    pub fn register_serde<T: Component + Serialize + DeserializeOwned>(
        &mut self,
        inspection: ComponentInspection,
        validate: fn(&T) -> Result<(), String>,
    ) -> Result<(), ComponentError> {
        self.register_persistent::<T>(
            inspection,
            ComponentCodec {
                encode: |value| serde_json::to_value(value).map_err(|error| error.to_string()),
                decode: |value| serde_json::from_value(value).map_err(|error| error.to_string()),
            },
            validate,
        )
    }
    fn check_target(&self, scene: &Scene, entity: Entity) -> Result<(), ComponentError> {
        if !scene.contains(entity) {
            return Err(ComponentError::MissingEntity);
        }
        self.check_scene_schema(scene)
    }
    fn check_scene_schema(&self, scene: &Scene) -> Result<(), ComponentError> {
        for (&name, registration) in &self.registrations {
            scene.runtime_components.check_type(name, registration.id)?;
            if scene
                .component_registry()
                .policy_by_id(registration.id)
                .is_some_and(|policy| policy != registration.descriptor.policy)
            {
                return Err(ComponentError::PolicyConflict(name));
            }
        }
        Ok(())
    }
    pub(crate) fn matches_type(&self, name: &str, id: TypeId) -> bool {
        self.registrations
            .get(name)
            .is_some_and(|registration| registration.id == id)
    }
    pub(crate) fn policy_by_id(&self, id: TypeId) -> Option<ComponentPolicy> {
        Some(
            self.registrations
                .get(self.types.get(&id)?)?
                .descriptor
                .policy,
        )
    }
    pub(crate) fn protected_by_id(&self, id: TypeId) -> bool {
        self.types
            .get(&id)
            .and_then(|name| self.registrations.get(name))
            .is_some_and(|registration| registration.protected)
    }
    pub(crate) fn validate_component<T: Component>(&self, value: &T) -> Result<(), ComponentError> {
        let name = self
            .types
            .get(&TypeId::of::<T>())
            .ok_or_else(|| ComponentError::UnknownType(T::TYPE_NAME.into()))?;
        (self.registrations[name].validate_value)(value)
    }
    pub(crate) fn validate_stores(&self, scene: &Scene) -> Result<(), ComponentError> {
        for registration in self.registrations.values() {
            if let Some(store) = scene.runtime_components.erased(registration.id) {
                for &entity in store.entities() {
                    (registration.validate)(store, entity)?;
                }
            }
        }
        self.validate_bodies(scene)
    }
    pub(crate) fn validate_bodies(&self, scene: &Scene) -> Result<(), ComponentError> {
        self.validate_body_stores(scene, true)
    }
    pub(crate) fn validate_prefab_bodies(&self, scene: &Scene) -> Result<(), ComponentError> {
        self.validate_body_stores(scene, false)
    }
    fn validate_body_stores(&self, scene: &Scene, world: bool) -> Result<(), ComponentError> {
        scene.validate_navigation_intent().map_err(|reason| {
            invalid::<crate::NavWorldDefinition>("navigation configuration", reason)
        })?;
        if scene.nav_obstacles().count() > crate::MAX_NAV_OBSTACLES {
            return Err(ComponentError::Limit("navigation obstacles"));
        }
        if world {
            for (entity, value) in scene.nav_obstacles() {
                value
                    .world_bounds(
                        scene
                            .world_matrix(entity)
                            .ok_or(ComponentError::MissingEntity)?,
                    )
                    .map_err(|reason| invalid::<crate::NavObstacle>("world bounds", reason))?;
            }
        }
        if scene.actor_definitions().count() > crate::MAX_ACTORS {
            return Err(ComponentError::Limit("actor definitions"));
        }
        if let Some(store) = scene.runtime_components.store::<crate::ActorMotorState>() {
            for &entity in &store.entities {
                let definition = scene.actor(entity).ok_or_else(|| {
                    invalid::<crate::ActorMotorState>(
                        "actor configuration",
                        "orphan motor state".into(),
                    )
                })?;
                store
                    .get(entity)
                    .expect("stored motor")
                    .validate_for(definition)
                    .map_err(|reason| {
                        invalid::<crate::ActorMotorState>("actor configuration", reason)
                    })?;
            }
        }
        if scene.joint_definitions().count() > crate::MAX_PHYSICS_JOINTS {
            return Err(ComponentError::Limit("physics joint definitions"));
        }
        for kind in [
            TypeId::of::<crate::RigidBody>(),
            TypeId::of::<crate::BodyMotion>(),
            TypeId::of::<crate::ColliderShape>(),
        ] {
            if let Some(store) = scene.runtime_components.erased(kind) {
                for &entity in store.entities() {
                    let body = scene.rigid_body(entity);
                    let motion = scene
                        .runtime_component::<crate::BodyMotion>(entity)
                        .copied();
                    if scene.has_runtime_component::<crate::ColliderShape>(entity)
                        && scene.collider(entity).is_some()
                    {
                        return Err(invalid::<crate::ColliderShape>(
                            "geometry configuration",
                            "legacy and registered collider geometry cannot coexist".into(),
                        ));
                    }
                    let collider = scene.collider_shape(entity);
                    if let Some(shape) = &collider {
                        if world {
                            scene.check_mesh_binding(shape).map_err(|reason| {
                                invalid::<crate::ColliderShape>("geometry configuration", reason)
                            })?;
                        }
                        shape.validate().map_err(|reason| {
                            invalid::<crate::ColliderShape>("geometry configuration", reason)
                        })?;
                        if world {
                            shape
                                .validate_world(glam::Mat4::from_cols_array_2d(
                                    &scene
                                        .world_matrix(entity)
                                        .ok_or(ComponentError::MissingEntity)?,
                                ))
                                .map_err(|reason| {
                                    invalid::<crate::ColliderShape>(
                                        "geometry configuration",
                                        reason,
                                    )
                                })?;
                        }
                    }
                    let result = if world {
                        scene.validate_body_fields(entity, body, motion, collider.as_ref())
                    } else {
                        crate::rigid_body::validate_body_intrinsic(body, motion, collider.as_ref())
                    };
                    result.map_err(|reason| {
                        invalid::<crate::RigidBody>("body configuration", reason)
                    })?;
                }
            }
        }
        Ok(())
    }
    /// Validates limits before cloning borrowed JSON; a too-deep document must
    /// fail without recursively cloning its invalid component values.
    pub(crate) fn prepare_record_refs(
        &self,
        records: &[ComponentRecord],
    ) -> Result<PreparedComponents, ComponentError> {
        if records.len() > MAX_TYPES {
            return Err(ComponentError::Limit("records"));
        }
        let mut budget = 0;
        for record in records {
            validate_type_name(&record.type_name)?;
            charge(&record.value, &record.type_name, &mut budget)?;
        }
        self.prepare_records(records.to_vec())
    }
    pub fn validate_entity(&self, scene: &Scene, entity: Entity) -> Result<(), ComponentError> {
        self.check_target(scene, entity)?;
        for registration in self.registrations.values() {
            if let Some(store) = scene.runtime_components.erased(registration.id) {
                (registration.validate)(store, entity)?;
            }
        }
        Ok(())
    }
    /// Captures registered persistent types in stable name order. Explicit
    /// runtime-only/unregistered runtime data is excluded. No scene IO occurs.
    pub fn capture_entity(
        &self,
        scene: &Scene,
        entity: Entity,
    ) -> Result<Vec<ComponentRecord>, ComponentError> {
        self.check_target(scene, entity)?;
        capture_from_stores(self.bound_encoders(scene), entity)
    }

    /// The scene is immutably borrowed throughout the export, so registration
    /// compatibility and store bindings can be checked once for all live rows.
    pub(crate) fn begin_document_capture<'a>(
        &'a self,
        scene: &'a Scene,
    ) -> Result<DocumentCapture<'a>, ComponentError> {
        self.check_scene_schema(scene)?;
        Ok(DocumentCapture {
            stores: self.bound_encoders(scene).collect(),
        })
    }

    fn bound_encoders<'a>(&'a self, scene: &'a Scene) -> impl Iterator<Item = BoundEncoder<'a>> {
        self.registrations.iter().filter_map(|(&name, reg)| {
            Some((
                name,
                reg.encode.as_deref()?,
                scene.runtime_components.erased(reg.id)?,
            ))
        })
    }
    /// Fully decodes/validates a replacement before acquiring a target. Unknown,
    /// duplicate or runtime-only records fail, rather than dropping their data.
    pub fn prepare_records(
        &self,
        records: Vec<ComponentRecord>,
    ) -> Result<PreparedComponents, ComponentError> {
        let count = records.len();
        let mut records = PendingRecords(records.into_iter());
        if count > MAX_TYPES {
            return Err(ComponentError::Limit("records"));
        }
        let mut names = HashSet::new();
        let mut entries = Vec::new();
        let mut budget = 0;
        for ComponentRecord { type_name, value } in records.0.by_ref() {
            let value = OwnedJson(Some(value));
            validate_type_name(&type_name)?;
            if !names.insert(type_name.clone()) {
                return Err(ComponentError::DuplicateRecord(type_name));
            }
            let registration = self
                .registrations
                .get(type_name.as_str())
                .ok_or_else(|| ComponentError::UnknownType(type_name.clone()))?;
            if registration.descriptor.policy == ComponentPolicy::EngineOwned {
                return Err(ComponentError::EngineOwned(
                    registration.descriptor.type_name,
                ));
            }
            let decode = registration
                .decode
                .as_ref()
                .ok_or_else(|| ComponentError::RuntimeOnlyType(type_name.clone()))?;
            charge(value.get(), &type_name, &mut budget)?;
            entries.push(decode(value.into_inner())?);
        }
        Ok(PreparedComponents {
            registry: self.clone(),
            entries,
        })
    }
}

fn validator<T: Component>(validate: fn(&T) -> Result<(), String>) -> Arc<Validator> {
    Arc::new(move |store, entity| {
        if let Some(value) = store
            .as_any()
            .downcast_ref::<SparseSet<T>>()
            .expect("registered typed store")
            .get(entity)
        {
            validate(value).map_err(|reason| invalid::<T>("validation", reason))?;
        }
        Ok(())
    })
}
fn value_validator<T: Component>(validate: fn(&T) -> Result<(), String>) -> Arc<ValueValidator> {
    Arc::new(move |value| {
        validate(value.downcast_ref::<T>().expect("registered value type"))
            .map_err(|reason| invalid::<T>("validation", reason))
    })
}
trait PreparedValue: Send + Sync {
    fn as_any(&self) -> &dyn Any;
    fn encoded(&self) -> Result<ComponentValue, ComponentError>;
    fn install(self: Box<Self>, scene: &mut Scene, entity: Entity);
}
struct TypedValue<T>(T, fn(&T) -> Result<ComponentValue, String>);
impl<T: Component> PreparedValue for TypedValue<T> {
    fn as_any(&self) -> &dyn Any {
        &self.0
    }
    fn encoded(&self) -> Result<ComponentValue, ComponentError> {
        (self.1)(&self.0).map_err(|reason| invalid::<T>("encoding", reason))
    }
    fn install(self: Box<Self>, scene: &mut Scene, entity: Entity) {
        scene
            .runtime_components
            .insert(entity, self.0)
            .expect("prepared registry types and target were preflighted");
    }
}
pub struct PreparedComponents {
    registry: ComponentRegistry,
    entries: Vec<Box<dyn PreparedValue>>,
}
impl fmt::Debug for PreparedComponents {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PreparedComponents")
            .field("entries", &self.entries.len())
            .finish_non_exhaustive()
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ComponentApplyReport {
    pub inserted: usize,
    pub removed: usize,
}
impl PreparedComponents {
    /// Replaces only this registry's persistent types; preserves runtime-only
    /// data. Returned errors occur before mutation. Arbitrary game Clone/Drop/
    /// codec/validator side effects or panics are outside that guarantee.
    pub fn apply(
        self,
        scene: &mut Scene,
        entity: Entity,
    ) -> Result<ComponentApplyReport, ComponentError> {
        self.apply_inner(scene, entity, true)
    }
    pub(crate) fn apply_for_prefab_validation(
        self,
        scene: &mut Scene,
        entity: Entity,
    ) -> Result<ComponentApplyReport, ComponentError> {
        self.apply_inner(scene, entity, false)
    }
    fn apply_inner(
        self,
        scene: &mut Scene,
        entity: Entity,
        world: bool,
    ) -> Result<ComponentApplyReport, ComponentError> {
        self.registry.check_target(scene, entity)?;
        if let Some(value) = self
            .entries
            .iter()
            .find_map(|entry| entry.as_any().downcast_ref::<crate::NavWorldDefinition>())
        {
            scene.preflight_nav_world(entity, value).map_err(|reason| {
                invalid::<crate::NavWorldDefinition>("navigation configuration", reason)
            })?;
        }
        if self
            .entries
            .iter()
            .any(|entry| entry.as_any().is::<crate::NavAgent>())
            && scene.nav_agent(entity).is_none()
            && scene.nav_agents().count() >= crate::MAX_NAV_AGENTS
        {
            return Err(ComponentError::Limit("navigation agents"));
        }
        if let Some(value) = self
            .entries
            .iter()
            .find_map(|entry| entry.as_any().downcast_ref::<crate::NavObstacle>())
        {
            if scene.nav_obstacle(entity).is_none()
                && scene.nav_obstacles().count() >= crate::MAX_NAV_OBSTACLES
            {
                return Err(ComponentError::Limit("navigation obstacles"));
            }
            if world {
                value
                    .world_bounds(
                        scene
                            .world_matrix(entity)
                            .ok_or(ComponentError::MissingEntity)?,
                    )
                    .map_err(|reason| invalid::<crate::NavObstacle>("world bounds", reason))?;
            }
        }
        let actor = self
            .entries
            .iter()
            .find_map(|entry| entry.as_any().downcast_ref::<crate::ActorDefinition>());
        let motor = self
            .entries
            .iter()
            .find_map(|entry| entry.as_any().downcast_ref::<crate::ActorMotorState>());
        if actor.is_some()
            && scene.actor(entity).is_none()
            && scene.actor_definitions().count() >= crate::MAX_ACTORS
        {
            return Err(ComponentError::Limit("actor definitions"));
        }
        if let Some(motor) = motor {
            let actor = actor.ok_or_else(|| {
                invalid::<crate::ActorMotorState>(
                    "actor configuration",
                    "orphan motor state".into(),
                )
            })?;
            motor.validate_for(actor).map_err(|reason| {
                invalid::<crate::ActorMotorState>("actor configuration", reason)
            })?;
        }
        let joint = self
            .entries
            .iter()
            .find_map(|entry| entry.as_any().downcast_ref::<crate::JointDefinition>());
        if joint.is_some()
            && scene.joint(entity).is_none()
            && scene.joint_definitions().count() >= crate::MAX_PHYSICS_JOINTS
        {
            return Err(ComponentError::Limit("physics joint definitions"));
        }
        for (&name, registration) in &self.registry.registrations {
            if registration.descriptor.policy == ComponentPolicy::Persistent
                && scene.component_registry().policy_by_id(registration.id)
                    != Some(ComponentPolicy::Persistent)
            {
                return Err(ComponentError::UnknownType(name.into()));
            }
        }
        let body = self
            .entries
            .iter()
            .find_map(|entry| entry.as_any().downcast_ref::<crate::RigidBody>().copied());
        let motion = self
            .entries
            .iter()
            .find_map(|entry| entry.as_any().downcast_ref::<crate::BodyMotion>().copied());
        let stored_shape = self.entries.iter().find_map(|entry| {
            entry
                .as_any()
                .downcast_ref::<crate::ColliderShape>()
                .cloned()
        });
        if stored_shape.is_some() && scene.collider(entity).is_some() {
            return Err(invalid::<crate::ColliderShape>(
                "geometry configuration",
                "legacy and registered collider geometry cannot coexist".into(),
            ));
        }
        let mut shape = stored_shape.or_else(|| scene.collider(entity).map(Into::into));
        if let Some(shape) = &mut shape {
            scene.inherit_mesh_resolution(entity, shape);
            if world {
                scene.check_mesh_binding(shape).map_err(|reason| {
                    invalid::<crate::ColliderShape>("geometry configuration", reason)
                })?;
            }
        }
        if let Some(shape) = &shape {
            shape.validate().map_err(|reason| {
                invalid::<crate::ColliderShape>("geometry configuration", reason)
            })?;
            if world {
                shape
                    .validate_world(glam::Mat4::from_cols_array_2d(
                        &scene
                            .world_matrix(entity)
                            .ok_or(ComponentError::MissingEntity)?,
                    ))
                    .map_err(|reason| {
                        invalid::<crate::ColliderShape>("geometry configuration", reason)
                    })?;
            }
        }
        let result = if world {
            scene.validate_body_fields(entity, body, motion, shape.as_ref())
        } else {
            crate::rigid_body::validate_body_intrinsic(body, motion, shape.as_ref())
        };
        result.map_err(|reason| invalid::<crate::RigidBody>("body configuration", reason))?;
        let previous_profile = scene.body_stamp(entity);
        let previous_joint = scene.joint(entity).cloned();
        let previous_actor = scene.actor_stamp(entity);
        let mut removed = 0;
        for registration in self.registry.registrations.values() {
            if registration.descriptor.policy == ComponentPolicy::Persistent {
                removed += usize::from(
                    scene
                        .runtime_components
                        .remove_type(registration.id, entity),
                );
            }
        }
        let inserted = self.entries.len();
        for entry in self.entries {
            entry.install(scene, entity);
        }
        // Decoding intentionally excludes runtime resource ownership. Reattach
        // only an identical reference's already-validated binding on live apply.
        if let Some(shape @ crate::ColliderShape::CookedMesh { .. }) = shape {
            scene
                .runtime_components
                .insert(entity, shape)
                .expect("preflighted geometry storage");
        }
        if previous_profile != scene.body_stamp(entity)
            || previous_joint.as_ref() != scene.joint(entity)
            || previous_actor != scene.actor_stamp(entity)
        {
            scene.physics_dirty.insert(entity);
        }
        Ok(ComponentApplyReport { inserted, removed })
    }
}

// Value's normal Drop recurses. Rejected values can be deeper than our accepted
// limit, including records not yet inspected when an earlier record fails.
struct OwnedJson(Option<ComponentValue>);
impl OwnedJson {
    fn get(&self) -> &ComponentValue {
        self.0.as_ref().expect("owned JSON")
    }
    fn into_inner(mut self) -> ComponentValue {
        self.0.take().expect("owned JSON")
    }
}
impl Drop for OwnedJson {
    fn drop(&mut self) {
        if let Some(value) = self.0.take() {
            drop_json_iterative(value);
        }
    }
}
struct PendingRecords(std::vec::IntoIter<ComponentRecord>);
impl Drop for PendingRecords {
    fn drop(&mut self) {
        for record in self.0.by_ref() {
            drop_json_iterative(record.value);
        }
    }
}
enum JsonChildren {
    Array(std::vec::IntoIter<ComponentValue>),
    Object(serde_json::map::IntoIter),
}
impl JsonChildren {
    fn next_value(&mut self) -> Option<ComponentValue> {
        match self {
            Self::Array(values) => values.next(),
            Self::Object(values) => values.next().map(|(_, value)| value),
        }
    }
}
fn drop_json_iterative(value: ComponentValue) {
    let mut parents = Vec::new();
    let mut next = Some(value);
    loop {
        if let Some(value) = next.take() {
            match value {
                ComponentValue::Array(values) => {
                    parents.push(JsonChildren::Array(values.into_iter()))
                }
                ComponentValue::Object(values) => {
                    parents.push(JsonChildren::Object(values.into_iter()))
                }
                _ => {}
            }
        }
        loop {
            let Some(parent) = parents.last_mut() else {
                return;
            };
            next = parent.next_value();
            if next.is_some() {
                break;
            }
            parents.pop(); // Only empty child iterators are dropped here.
        }
    }
}
struct Counter(usize);
impl Write for Counter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_add(bytes.len())
            .filter(|size| *size <= MAX_VALUE_BYTES)
            .ok_or_else(|| io::Error::other("component JSON byte limit"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
pub(crate) fn charge(
    value: &ComponentValue,
    name: &str,
    budget: &mut usize,
) -> Result<(), ComponentError> {
    let mut stack = vec![(value, 0)];
    let mut visited = 0;
    while let Some((value, depth)) = stack.pop() {
        visited += 1;
        if depth > 64 {
            return Err(ComponentError::Limit("JSON depth"));
        }
        let children = match value {
            ComponentValue::Array(values) => values.len(),
            ComponentValue::Object(values) => values.len(),
            _ => 0,
        };
        if visited + stack.len() + children > 65_536 {
            return Err(ComponentError::Limit("JSON nodes"));
        }
        match value {
            ComponentValue::Array(values) => {
                stack.extend(values.iter().map(|value| (value, depth + 1)))
            }
            ComponentValue::Object(values) => {
                stack.extend(values.values().map(|value| (value, depth + 1)))
            }
            _ => {}
        }
    }
    let mut counter = Counter(0);
    serde_json::to_writer(&mut counter, value)
        .map_err(|_| ComponentError::Limit("component JSON bytes"))?;
    *budget = budget
        .checked_add(counter.0 + name.len() * 6 + 32)
        .filter(|size| *size <= MAX_SNAPSHOT_BYTES)
        .ok_or(ComponentError::Limit("snapshot JSON bytes"))?;
    Ok(())
}
