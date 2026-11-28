mod actor;
mod lighting;
pub use lighting::SceneLight;
mod audio_emitter;
pub use audio_emitter::AudioEmitter;
pub mod animator;
mod nav_intent;
mod nav_obstacle;
mod nav_settings;
pub use nav_intent::{MAX_NAV_AGENTS, MAX_NAV_PROFILES, NavAgent, NavWorldDefinition};
pub use nav_obstacle::{MAX_NAV_OBSTACLES, NavObstacle};
pub use nav_settings::{NavSettings, NavSettingsError};
mod character;
pub use actor::{ActorDefinition, ActorMotorState, MAX_ACTORS};
pub use character::{
    CharacterConfig, CharacterConfigError, PlayerStance, ValidatedCharacterConfig,
};
mod builtin;
#[cfg(test)]
mod builtin_tests;
mod collider_shape;
mod mesh_collider;
pub use mesh_collider::{
    CookedMeshKind, MeshColliderGeometry, MeshColliderReference, MeshColliderSelection,
};
mod collision;
pub use collider_shape::ColliderShape;
mod component;
pub use collision::{
    CollisionLayerCatalog, CollisionLayerError, CollisionLayers, CollisionProfile, LayerMask,
    MAX_GAME_COLLISION_LAYERS,
};
mod body_publication;
mod hierarchy;
mod identity;
mod joint;
mod prefab;
mod rigid_body;
pub use body_publication::{ActorMotorFrame, BodyFrame};
pub use joint::{HingeMotor, JointDefinition, JointFrame, JointKind, MAX_PHYSICS_JOINTS};
mod world_edit;
pub use identity::{EntityRef, IdentityError, MAX_ORDINARY_ID, PersistentId, SceneIdentity};
pub use prefab::{
    MAX_PREFAB_BYTES, MAX_PREFAB_NESTING, MAX_PREFAB_NODES, PREFAB_FORMAT_VERSION, PrefabAddedNode,
    PrefabBlueprint, PrefabBlueprintNode, PrefabComponentEdit, PrefabComponentPatch,
    PrefabDocument, PrefabEditSnapshot, PrefabError, PrefabInstanceRecord, PrefabLibrary,
    PrefabMount, PrefabNode, PrefabNodeData, PrefabUpdateReport,
};
pub use rigid_body::{BodyKind, BodyMass, BodyMotion, RigidBody};
#[cfg(test)]
mod scale_tests;
pub use hierarchy::{KeepTransform, MAX_HIERARCHY_DEPTH, RemovalStats, WorldTransformStats};
mod material;
mod query;
mod registry;
pub use component::{AssetBindingRevision, Component, ComponentError};
pub use engine_core::{
    AffineTransform, ModelNodeSelector, ModelNodeTransform, ModelPose, ModelPoseError,
};
pub use material::{MaterialOverrideError, MaterialReference};
pub use query::QueryStats;
pub use registry::{
    ComponentApplyReport, ComponentCodec, ComponentDescriptor, ComponentField, ComponentFieldKind,
    ComponentInspection, ComponentPolicy, ComponentRecord, ComponentRegistry, ComponentValue,
    InspectedField, PreparedComponents,
};
pub mod migration;
mod persistence;
mod world_cell;
pub use world_cell::{
    CellTransition, DecodedCellFile, SavedWorldCells, WorldCell, WorldCellFile, WorldStreamer,
};

pub use persistence::{
    MAX_SCENE_BYTES, ModelReference, SCENE_FORMAT_VERSION, SceneDataError, SceneDocument,
    SceneEntity, SceneFileError, load_scene, load_scene_bytes, load_scene_bytes_with_registry,
    load_scene_with_prefabs, load_scene_with_registry, publish_workspace_file, save_scene,
    save_scene_atomic,
};

use std::collections::HashSet;

use glam::{Mat4, Quat, Vec3};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A generational handle to an entity stored in a scene.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Entity {
    index: u32,
    generation: u32,
}

impl Entity {
    /// Compatibility-spawn failure sentinel; never allocated or serialized.
    pub const INVALID: Self = Self {
        index: u32::MAX,
        generation: u32::MAX,
    };
    pub fn index(self) -> u32 {
        self.index
    }

    pub fn generation(self) -> u32 {
        self.generation
    }
}

/// Local translation, quaternion rotation (`x, y, z, w`), and positive XYZ scale.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transform {
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    #[serde(deserialize_with = "deserialize_scale")]
    pub scale: [f32; 3],
}

fn deserialize_scale<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<[f32; 3], D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Scale {
        Uniform(f32),
        Axes([f32; 3]),
    }
    Ok(match Scale::deserialize(deserializer)? {
        Scale::Uniform(value) => [value; 3],
        Scale::Axes(value) => value,
    })
}

/// Per-axis input-sanity bound; this is not a precision guarantee at that distance.
pub const MAX_COORDINATE: f32 = 1.0e6;
/// Maximum accepted local scale on each axis.
pub const MAX_SCALE: f32 = 1.0e4;

impl Transform {
    /// Validates the same local-transform invariants used by scene persistence.
    pub fn validate(&self) -> Result<(), SceneDataError> {
        if !self
            .translation
            .iter()
            .chain(self.rotation.iter())
            .all(|v| v.is_finite())
        {
            return Err(SceneDataError::Invalid(
                "transform contains a non-finite value".into(),
            ));
        }
        if self.translation.iter().any(|v| v.abs() > MAX_COORDINATE) {
            return Err(SceneDataError::Invalid(format!(
                "transform coordinate exceeds {MAX_COORDINATE}"
            )));
        }
        if self
            .scale
            .iter()
            .any(|value| !value.is_finite() || *value <= 0.0 || *value > MAX_SCALE)
        {
            return Err(SceneDataError::Invalid(format!(
                "transform scale must be finite and positive on each axis, with each value at most {MAX_SCALE}"
            )));
        }
        let length: f32 = self.rotation.iter().map(|v| v * v).sum();
        if !length.is_finite() || length <= f32::EPSILON {
            return Err(SceneDataError::Invalid(
                "transform rotation must have finite, non-zero quaternion length".into(),
            ));
        }
        Ok(())
    }

    pub fn with_translation(mut self, translation: [f32; 3]) -> Self {
        self.translation = translation;
        self
    }

    pub fn with_rotation_y(mut self, radians: f32) -> Self {
        self.rotation = Quat::from_rotation_y(radians).to_array();
        self
    }

    pub fn rotated_y(mut self, radians: f32) -> Self {
        self.rotation = (Quat::from_array(self.rotation) * Quat::from_rotation_y(radians))
            .normalize()
            .to_array();
        self
    }

    /// Composes a local X-axis rotation for recoil, swinging, and similar motion.
    pub fn rotated_x(mut self, radians: f32) -> Self {
        self.rotation = (Quat::from_array(self.rotation) * Quat::from_rotation_x(radians))
            .normalize()
            .to_array();
        self
    }

    pub fn with_scale(mut self, scale: f32) -> Self {
        self.scale = [scale; 3];
        self
    }

    pub fn with_scale_xyz(mut self, scale: [f32; 3]) -> Self {
        self.scale = scale;
        self
    }

    pub fn try_with_scale_xyz(self, scale: [f32; 3]) -> Result<Self, SceneDataError> {
        let transform = self.with_scale_xyz(scale);
        transform.validate()?;
        Ok(transform)
    }

    /// Builds a scaled transform and reports invalid values before scene mutation.
    pub fn try_with_scale(self, scale: f32) -> Result<Self, SceneDataError> {
        let transform = self.with_scale(scale);
        transform.validate()?;
        Ok(transform)
    }

    /// Column-major affine matrix used to compose this local pose in the scene hierarchy.
    pub fn to_matrix(self) -> [[f32; 4]; 4] {
        self.matrix().to_cols_array_2d()
    }

    fn matrix(self) -> Mat4 {
        Mat4::from_scale_rotation_translation(
            Vec3::from(self.scale),
            Quat::from_array(self.rotation).normalize(),
            Vec3::from(self.translation),
        )
    }
}

impl Default for Transform {
    fn default() -> Self {
        Self {
            translation: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
        }
    }
}

/// A validated static box collider attached to a scene entity.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "BoxColliderData")]
pub struct BoxCollider {
    half_extents: [f32; 3],
}

#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
#[error("collider half-extents must be finite and positive")]
pub struct ColliderError;

#[derive(Deserialize)]
struct BoxColliderData {
    half_extents: [f32; 3],
}
impl TryFrom<BoxColliderData> for BoxCollider {
    type Error = ColliderError;
    fn try_from(data: BoxColliderData) -> Result<Self, Self::Error> {
        Self::new(data.half_extents)
    }
}

impl BoxCollider {
    pub fn new(half_extents: [f32; 3]) -> Result<Self, ColliderError> {
        if !half_extents
            .iter()
            .all(|value| value.is_finite() && *value > 0.0)
        {
            return Err(ColliderError);
        }
        Ok(Self { half_extents })
    }

    pub fn half_extents(self) -> [f32; 3] {
        self.half_extents
    }
}

#[derive(Clone, Debug)]
struct Node {
    persistent_id: PersistentId,
    parent: Option<Entity>,
    parent_index: usize,
    children: Vec<Entity>,
    local: Transform,
    depth: u8,
}

#[derive(Clone, Debug)]
struct Slot {
    generation: u32,
    node: Option<Node>,
}

/// Runtime-owned dirty collider batch. Entity generations also identify removals.
#[derive(Clone, Debug, Default)]
pub struct PhysicsChanges {
    entities: Vec<Entity>,
}
impl PhysicsChanges {
    pub fn entities(&self) -> impl ExactSizeIterator<Item = Entity> + '_ {
        self.entities.iter().copied()
    }
    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }
    pub fn len(&self) -> usize {
        self.entities.len()
    }
}

/// Owns entity identity, local transforms, and acyclic parent/child relationships.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    world_cells: Option<std::sync::Arc<WorldStreamer>>,
    mesh_bindings_required: bool,
    prefab_instances: Box<prefab::InstanceStore>,
    identities: Box<identity::IdentityStore>,
    world_cache: Box<hierarchy::WorldCache>,
    runtime_components: Box<component::ComponentStores>,
    slots: Vec<Slot>,
    vacant: Vec<u32>,
    teleported: HashSet<Entity>,
    physics_dirty: HashSet<Entity>,
}

#[derive(Clone, Copy, Debug, Error, Eq, PartialEq)]
pub enum SceneError {
    #[error("child entity does not exist")]
    MissingChild,
    #[error("parent entity does not exist")]
    MissingParent,
    #[error("parent assignment would create a cycle")]
    Cycle,
    #[error("parent assignment exceeds the maximum hierarchy depth of {MAX_HIERARCHY_DEPTH}")]
    DepthLimit,
    #[error("keep-world local transform cannot be represented within validated transform bounds")]
    UnrepresentableTransform,
}

/// A rejected edit leaves the previous scene state unchanged.
#[derive(Debug, Error, Eq, PartialEq)]
pub enum SceneMutationError {
    #[error("entity does not exist")]
    MissingEntity,
    #[error("invalid local transform: {0}")]
    Invalid(#[from] SceneDataError),
}

impl Scene {
    pub fn new() -> Self {
        Self::default()
    }

    /// Compatibility constructor: invalid local transforms are replaced by identity
    /// with a warning. Prefer try_spawn when rejection must be handled explicitly.
    /// Allocation failure logs an error and returns Entity::INVALID without edits.
    pub fn spawn(&mut self, local: Transform) -> Entity {
        let local = match local.validate() {
            Ok(()) => local,
            Err(error) => {
                tracing::warn!(?local, %error, "invalid spawn transform replaced with identity");
                Transform::default()
            }
        };
        match self.try_spawn(local) {
            Ok(entity) => entity,
            Err(error) => {
                tracing::error!(%error,"scene allocation failed; use try_spawn to handle this error");
                Entity::INVALID
            }
        }
    }

    /// Checks transform/identity/slot allocation before publishing an entity.
    pub fn try_spawn(&mut self, local: Transform) -> Result<Entity, SceneDataError> {
        local.validate()?;
        let id = self.identities.next()?;
        let next = id.get().checked_add(1).ok_or(IdentityError::Exhausted)?;
        let entity = self.spawn_with_identity(local, id)?;
        self.identities.next_ordinary = next;
        Ok(entity)
    }

    fn spawn_with_identity(
        &mut self,
        local: Transform,
        persistent_id: PersistentId,
    ) -> Result<Entity, SceneDataError> {
        local.validate()?;
        if self.identities.live.contains_key(&persistent_id) {
            return Err(IdentityError::Collision(persistent_id).into());
        }
        if self.vacant.is_empty() && self.slots.len() >= u32::MAX as usize {
            return Err(IdentityError::RuntimeExhausted.into());
        }
        let entity = if let Some(index) = self.vacant.pop() {
            let slot = &mut self.slots[index as usize];
            slot.node = Some(Node {
                persistent_id,
                parent: None,
                parent_index: 0,
                children: Vec::new(),
                local,
                depth: 0,
            });
            Entity {
                index,
                generation: slot.generation,
            }
        } else {
            let index = self.slots.len() as u32;
            self.slots.push(Slot {
                generation: 0,
                node: Some(Node {
                    persistent_id,
                    parent: None,
                    parent_index: 0,
                    children: Vec::new(),
                    local,
                    depth: 0,
                }),
            });
            Entity {
                index,
                generation: 0,
            }
        };
        self.world_cache.spawn(entity);
        self.identities.live.insert(persistent_id, entity);
        Ok(entity)
    }

    /// Marks a discontinuous move of this entity and its current descendants.
    /// Call after changing the transform; presentation snaps instead of blending.
    /// Returns false for a stale or missing entity. This flag is not serialized.
    pub fn mark_teleported(&mut self, entity: Entity) -> bool {
        if !self.contains(entity) {
            return false;
        }
        let affected = self.subtree(entity);
        self.teleported.extend(affected);
        true
    }

    /// Drains discontinuities for the runtime presentation layer.
    #[doc(hidden)]
    pub fn take_teleported_entities(&mut self) -> Vec<Entity> {
        self.teleported.drain().collect()
    }

    pub fn contains(&self, entity: Entity) -> bool {
        self.node(entity).is_some()
    }

    /// Returns false for missing entities or invalid input, retaining the prior transform.
    pub fn set_local_transform(&mut self, entity: Entity, local: Transform) -> bool {
        self.try_set_local_transform(entity, local).is_ok()
    }

    /// Applies a validated local edit without partial mutation on failure.
    pub fn try_set_local_transform(
        &mut self,
        entity: Entity,
        local: Transform,
    ) -> Result<(), SceneMutationError> {
        self.validate_local_edit(entity, local)?;
        self.publish_local_edit(entity, local);
        Ok(())
    }

    fn validate_local_edit(
        &self,
        entity: Entity,
        local: Transform,
    ) -> Result<(), SceneMutationError> {
        if !self.contains(entity) {
            return Err(SceneMutationError::MissingEntity);
        }
        local.validate()?;
        self.validate_body_subtree(entity, self.parent(entity), local)?;
        Ok(())
    }
    fn publish_local_edit(&mut self, entity: Entity, local: Transform) {
        let node = self.node_mut(entity).expect("validated live transform");
        if node.local != local {
            node.local = local;
            self.mark_transform_subtree(entity);
        }
    }

    /// Atomically edit distinct hierarchy roots. Subtree physics checks are independent
    /// because no edited root may be an ancestor of another.
    pub fn try_set_disjoint_local_transforms(
        &mut self,
        edits: &[(Entity, Transform)],
    ) -> Result<(), SceneMutationError> {
        if let [(entity, local)] = edits {
            return self.try_set_local_transform(*entity, *local);
        }
        let roots: std::collections::HashSet<_> = edits.iter().map(|(e, _)| *e).collect();
        if roots.len() != edits.len() {
            return Err(SceneDataError::Invalid("duplicate transform root".into()).into());
        }
        for &(entity, local) in edits {
            let mut parent = self.parent(entity);
            while let Some(p) = parent {
                if roots.contains(&p) {
                    return Err(
                        SceneDataError::Invalid("overlapping transform roots".into()).into(),
                    );
                }
                parent = self.parent(p);
            }
            self.validate_local_edit(entity, local)?;
        }
        for &(entity, local) in edits {
            self.publish_local_edit(entity, local);
        }
        Ok(())
    }

    pub fn local_transform(&self, entity: Entity) -> Option<Transform> {
        self.node(entity).map(|node| node.local)
    }

    pub fn entities(&self) -> Vec<Entity> {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| {
                slot.node.as_ref().map(|_| Entity {
                    index: index as u32,
                    generation: slot.generation,
                })
            })
            .collect()
    }

    pub fn parent(&self, entity: Entity) -> Option<Entity> {
        self.node(entity).and_then(|node| node.parent)
    }

    pub fn set_model(&mut self, entity: Entity, model: Option<ModelReference>) -> bool {
        if !self.contains(entity) {
            return false;
        }
        let previous = self.model(entity);
        let same = previous == model.as_ref()
            || match (previous, &model) {
                (Some(a), Some(b)) => a.id().is_some() && a.id() == b.id(),
                _ => false,
            };
        if !same {
            self.runtime_components
                .remove_type(std::any::TypeId::of::<std::sync::Arc<ModelPose>>(), entity);
        }
        if model.is_none() {
            self.runtime_components
                .remove_type(std::any::TypeId::of::<MaterialReference>(), entity);
        }
        match model {
            Some(model) => {
                self.runtime_components
                    .insert(entity, model)
                    .expect("engine model storage");
            }
            None => {
                self.runtime_components
                    .remove_type(std::any::TypeId::of::<ModelReference>(), entity);
            }
        }
        true
    }
    /// Resource intent only; loading/UV compatibility is resolved asynchronously.
    pub fn try_set_material(
        &mut self,
        entity: Entity,
        material: Option<MaterialReference>,
    ) -> Result<(), MaterialOverrideError> {
        if !self.contains(entity) {
            return Err(MaterialOverrideError("entity does not exist".into()));
        }
        if material.is_some() && self.model(entity).is_none() {
            return Err(MaterialOverrideError(
                "material override requires a model reference".into(),
            ));
        }
        match material {
            Some(material) => {
                self.runtime_components
                    .insert(entity, material)
                    .expect("engine material storage");
            }
            None => {
                self.runtime_components
                    .remove_type(std::any::TypeId::of::<MaterialReference>(), entity);
            }
        }
        Ok(())
    }
    pub fn material(&self, entity: Entity) -> Option<&MaterialReference> {
        self.runtime_component(entity)
    }
    pub fn model_pose(&self, entity: Entity) -> Option<&ModelPose> {
        static EMPTY: ModelPose = ModelPose::new();
        self.node(entity).map(|_| {
            self.model_pose_handle(entity)
                .map_or(&EMPTY, |pose| pose.as_ref())
        })
    }
    /// Immutable component token; None means bind pose or stale entity.
    pub fn model_pose_handle(&self, entity: Entity) -> Option<&std::sync::Arc<ModelPose>> {
        self.runtime_component(entity)
    }
    /// Validates component shape; ready graph compatibility is checked by GameContext assets.
    pub fn try_set_model_pose(
        &mut self,
        entity: Entity,
        pose: ModelPose,
    ) -> Result<(), ModelPoseError> {
        if !self.contains(entity) {
            return Err(ModelPoseError("entity does not exist".into()));
        }
        if !pose.is_empty() && self.model(entity).is_none() {
            return Err(ModelPoseError(
                "node pose requires a model reference".into(),
            ));
        }
        if pose.is_empty() {
            self.runtime_components
                .remove_type(std::any::TypeId::of::<std::sync::Arc<ModelPose>>(), entity);
        } else if self.model_pose_handle(entity).map(|value| value.as_ref()) != Some(&pose) {
            self.runtime_components
                .insert(entity, pose.shared())
                .expect("engine pose storage");
        }
        Ok(())
    }
    /// Bind the model store once for a read-only presentation pass. Slot reuse
    /// still checks the entity generation for every lookup.
    pub fn model_lookup<'scene>(&'scene self) -> impl Fn(Entity) -> Option<&'scene ModelReference> {
        self.component_lookup::<ModelReference>()
    }
    /// Attach a registry ID to an existing path hint. Poses and material overrides
    /// still refer to the same model, and the binding revision observes the ID change.
    pub fn enrich_model_reference_id(&mut self, entity: Entity, id: engine_core::AssetId) {
        if let Some(model) = self.model(entity)
            && model.id().is_none()
        {
            let model = model.clone().with_id(id);
            self.runtime_components
                .insert(entity, model)
                .expect("engine model storage");
        }
    }
    pub fn model(&self, entity: Entity) -> Option<&ModelReference> {
        self.runtime_component(entity)
    }
    pub fn set_collider(&mut self, entity: Entity, collider: Option<BoxCollider>) -> bool {
        self.try_set_collider(entity, collider).is_ok()
    }
    pub fn try_set_collider(
        &mut self,
        entity: Entity,
        collider: Option<BoxCollider>,
    ) -> Result<(), SceneMutationError> {
        self.try_set_collider_shape(entity, collider.map(Into::into))
    }
    pub fn collider(&self, entity: Entity) -> Option<BoxCollider> {
        self.runtime_component::<BoxCollider>(entity).copied()
    }

    /// Drains coalesced collider changes for the runtime. Includes removed handles.
    /// Games should leave consumption to the runtime when using engine::run.
    pub fn take_physics_changes(&mut self) -> PhysicsChanges {
        let mut entities = self.physics_dirty.drain().collect::<Vec<_>>();
        entities.sort_by_key(|entity| (entity.index, entity.generation));
        PhysicsChanges { entities }
    }
    /// Read-only visibility for diagnostics; consumption remains runtime-owned.
    pub fn physics_changes_pending(&self) -> bool {
        !self.physics_dirty.is_empty()
    }

    fn subtree(&self, root: Entity) -> Vec<Entity> {
        let mut pending = vec![root];
        let mut result = Vec::new();
        while let Some(entity) = pending.pop() {
            if let Some(node) = self.node(entity) {
                result.push(entity);
                pending.extend(node.children.iter().copied());
            }
        }
        result
    }

    fn is_ancestor(&self, possible_ancestor: Entity, mut descendant: Entity) -> bool {
        while let Some(parent) = self.node(descendant).and_then(|node| node.parent) {
            if parent == possible_ancestor {
                return true;
            }
            descendant = parent;
        }
        false
    }

    fn node(&self, entity: Entity) -> Option<&Node> {
        let slot = self.slots.get(entity.index as usize)?;
        if slot.generation != entity.generation {
            return None;
        }
        slot.node.as_ref()
    }

    fn node_mut(&mut self, entity: Entity) -> Option<&mut Node> {
        let slot = self.slots.get_mut(entity.index as usize)?;
        if slot.generation != entity.generation {
            return None;
        }
        slot.node.as_mut()
    }
}

#[cfg(test)]
mod hierarchy_safety_tests {
    use super::*;
    #[test]
    fn cached_world_matrices_preserve_root_first_arithmetic() {
        for count in [1, 16, 17, MAX_HIERARCHY_DEPTH + 1] {
            let mut scene = Scene::new();
            let mut parent = None;
            let mut expected = None;
            for index in 0..count {
                let local = Transform::default()
                    .with_translation([0.013 * index as f32, 0.002, -0.017])
                    .with_rotation_y(index as f32 * 0.003)
                    .with_scale(1.001);
                let entity = scene.try_spawn(local).unwrap();
                scene.set_parent(entity, parent).unwrap();
                expected = Some(expected.map_or(local.matrix(), |m: Mat4| m * local.matrix()));
                parent = Some(entity);
            }
            assert_eq!(
                scene.world_matrix(parent.unwrap()).unwrap(),
                expected.unwrap().to_cols_array_2d()
            );
        }
    }
    #[test]
    fn bounded_hierarchy_and_deep_document_rejection_use_a_small_stack() {
        std::thread::Builder::new()
            .stack_size(128 * 1024)
            .spawn(|| {
                let mut scene = Scene::new();
                let mut parent = None;
                for _ in 0..=MAX_HIERARCHY_DEPTH {
                    let entity = scene.try_spawn(Transform::default()).unwrap();
                    scene.set_parent(entity, parent).unwrap();
                    parent = Some(entity);
                }
                assert_eq!(
                    scene.world_matrix(parent.unwrap()).unwrap(),
                    Mat4::IDENTITY.to_cols_array_2d()
                );
                let mut document = scene.to_document().unwrap();
                let template = document.entities[0].clone();
                document.entities = (0..12000u32)
                    .map(|id| {
                        let mut entity = template.clone();
                        entity.id = id;
                        entity.persistent_id = Some(PersistentId::new(u64::from(id) + 1).unwrap());
                        entity.parent = id.checked_sub(1);
                        entity
                    })
                    .collect();
                document.identity = Some(SceneIdentity::new(12001).unwrap());
                for _ in 0..2 {
                    assert!(matches!(
                        Scene::from_document(&document),
                        Err(SceneDataError::Hierarchy(SceneError::DepthLimit))
                    ));
                    document.entities.reverse();
                }
            })
            .unwrap()
            .join()
            .unwrap();
    }
    #[test]
    fn missing_stale_and_broken_internal_links_do_not_panic_or_loop() {
        let mut scene = Scene::new();
        let old = scene.spawn(Transform::default());
        scene.despawn(old);
        assert!(scene.world_matrix(old).is_none());
        let live = scene.spawn(Transform::default());
        scene.node_mut(live).unwrap().parent = Some(old);
        assert!(scene.world_matrix(live).is_none());
        scene.node_mut(live).unwrap().parent = Some(live);
        scene.mark_transform_subtree(live);
        assert!(scene.world_matrix(live).is_none());
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn pose_components_are_independent_and_model_replacement_clears_them() {
        let mut scene = Scene::new();
        let a = scene.spawn(Transform::default());
        let b = scene.spawn(Transform::default());
        let reference = ModelReference::new("a.glb").unwrap();
        scene.set_model(a, Some(reference.clone()));
        scene.set_model(b, Some(reference.clone()));
        scene.take_physics_changes();
        let mut pose = ModelPose::new();
        pose.set_local("Door", Mat4::IDENTITY.to_cols_array_2d())
            .unwrap();
        scene.try_set_model_pose(a, pose.clone()).unwrap();
        assert_eq!(scene.model_pose(a), Some(&pose));
        assert!(scene.model_pose(b).unwrap().is_empty());
        assert!(scene.take_physics_changes().is_empty());
        let token = scene.model_pose_handle(a).unwrap().clone();
        scene.try_set_model_pose(a, pose).unwrap();
        assert!(std::sync::Arc::ptr_eq(
            &token,
            scene.model_pose_handle(a).unwrap()
        ));
        scene.set_model(a, Some(reference));
        assert!(scene.model_pose_handle(a).is_some());
        scene.set_model(a, Some(ModelReference::new("b.glb").unwrap()));
        assert!(scene.model_pose(a).unwrap().is_empty());
        scene.despawn(a);
        assert!(scene.model_pose(a).is_none());
    }
    #[test]
    fn collider_dirty_batches_track_ancestors_reparent_and_detach() {
        let mut scene = Scene::new();
        let a = scene.spawn(Transform::default());
        let b = scene.spawn(Transform::default());
        let child = scene.spawn(Transform::default());
        scene.set_collider(child, Some(BoxCollider::new([0.5; 3]).unwrap()));
        scene.set_parent(child, Some(a)).unwrap();
        scene.take_physics_changes();
        scene.set_local_transform(a, Transform::default().with_translation([2.0, 0.0, 0.0]));
        scene.set_local_transform(a, Transform::default().with_translation([3.0, 0.0, 0.0]));
        assert_eq!(
            scene.take_physics_changes().entities().collect::<Vec<_>>(),
            vec![child]
        );
        scene.set_parent(child, Some(b)).unwrap();
        assert_eq!(
            scene.take_physics_changes().entities().collect::<Vec<_>>(),
            vec![child]
        );
        assert!(scene.despawn(a));
        assert!(scene.take_physics_changes().is_empty());
        assert!(scene.despawn(b));
        assert_eq!(scene.parent(child), None);
        assert_eq!(
            scene.take_physics_changes().entities().collect::<Vec<_>>(),
            vec![child]
        );
    }

    #[test]
    fn dirty_batches_keep_old_and_reused_generations_and_ignore_noops() {
        let mut scene = Scene::new();
        let old = scene.spawn(Transform::default());
        let collider = BoxCollider::new([0.5; 3]).unwrap();
        scene.set_collider(old, Some(collider));
        scene.take_physics_changes();
        scene.set_local_transform(old, Transform::default());
        scene.set_collider(old, Some(collider));
        assert!(scene.take_physics_changes().is_empty());
        scene.despawn(old);
        let new = scene.spawn(Transform::default());
        scene.set_collider(new, Some(collider));
        assert_eq!(old.index(), new.index());
        assert_eq!(
            scene.take_physics_changes().entities().collect::<Vec<_>>(),
            vec![old, new]
        );
    }

    use super::*;

    #[test]
    fn parent_transform_propagates_to_child() {
        let mut scene = Scene::new();
        let root = scene.spawn(Transform::default().with_translation([1.0, 2.0, 3.0]));
        let child = scene.spawn(Transform::default().with_translation([4.0, 0.0, 0.0]));
        scene.set_parent(child, Some(root)).unwrap();

        let world = Mat4::from_cols_array_2d(&scene.world_matrix(child).unwrap());
        let position = world.transform_point3(Vec3::ZERO);

        assert!((position - Vec3::new(5.0, 2.0, 3.0)).length() < 0.0001);
    }

    #[test]
    fn parent_rotation_affects_child_offset() {
        let mut scene = Scene::new();
        let root = scene.spawn(Transform::default().with_rotation_y(90.0_f32.to_radians()));
        let child = scene.spawn(Transform::default().with_translation([1.0, 0.0, 0.0]));
        scene.set_parent(child, Some(root)).unwrap();

        let world = Mat4::from_cols_array_2d(&scene.world_matrix(child).unwrap());
        let position = world.transform_point3(Vec3::ZERO);

        assert!(position.x.abs() < 0.0001);
        assert!((position.z + 1.0).abs() < 0.0001);
    }

    #[test]
    fn cyclic_parenting_is_rejected() {
        let mut scene = Scene::new();
        let root = scene.spawn(Transform::default());
        let child = scene.spawn(Transform::default());
        scene.set_parent(child, Some(root)).unwrap();

        assert_eq!(scene.set_parent(root, Some(child)), Err(SceneError::Cycle));
        assert_eq!(scene.set_parent(root, Some(root)), Err(SceneError::Cycle));
    }

    #[test]
    fn stale_handle_cannot_access_reused_slot() {
        let mut scene = Scene::new();
        let stale = scene.spawn(Transform::default());
        assert!(scene.despawn(stale));
        let replacement = scene.spawn(Transform::default());

        assert_eq!(stale.index(), replacement.index());
        assert_ne!(stale.generation(), replacement.generation());
        assert!(!scene.contains(stale));
        assert!(scene.world_matrix(stale).is_none());
    }

    #[test]
    fn despawning_parent_detaches_children() {
        let mut scene = Scene::new();
        let parent = scene.spawn(Transform::default().with_translation([10.0, 0.0, 0.0]));
        let child = scene.spawn(Transform::default().with_translation([1.0, 0.0, 0.0]));
        scene.set_parent(child, Some(parent)).unwrap();

        assert!(scene.despawn(parent));
        let world = Mat4::from_cols_array_2d(&scene.world_matrix(child).unwrap());
        let position = world.transform_point3(Vec3::ZERO);

        assert!((position - Vec3::X).length() < 0.0001);
    }
}

#[cfg(test)]
mod mutation_validation_tests {
    use super::*;
    fn invalid() -> Vec<Transform> {
        let mut values = vec![
            Transform {
                rotation: [0.0; 4],
                ..Default::default()
            },
            Transform {
                rotation: [1.0e30; 4],
                ..Default::default()
            },
        ];
        for x in [f32::NAN, f32::INFINITY, 2.0e6] {
            values.push(Transform {
                translation: [x, 0.0, 0.0],
                ..Default::default()
            });
        }
        for x in [0.0, -1.0, f32::NAN, 1.0e5] {
            values.push(Transform {
                scale: [1., x, 1.],
                ..Default::default()
            });
        }
        values
    }
    #[test]
    fn invalid_edits_are_atomic_and_legacy_spawn_is_safe() {
        let mut scene = Scene::new();
        let good = scene
            .try_spawn(Transform::default().with_translation([1.0, 2.0, 3.0]))
            .unwrap();
        let before = scene.local_transform(good);
        for t in invalid() {
            let count = scene.entities().len();
            assert!(scene.try_spawn(t).is_err());
            assert_eq!(scene.entities().len(), count);
            assert!(scene.try_set_local_transform(good, t).is_err());
            assert!(!scene.set_local_transform(good, t));
            assert_eq!(scene.local_transform(good), before);
            let fallback = scene.spawn(t);
            assert_eq!(scene.local_transform(fallback), Some(Transform::default()));
        }
        let gone = scene.spawn(Transform::default());
        scene.despawn(gone);
        assert_eq!(
            scene.try_set_local_transform(gone, Transform::default()),
            Err(SceneMutationError::MissingEntity)
        );
    }
    #[test]
    fn invalid_collider_json_is_rejected_without_changing_wire_format() {
        let error =
            serde_json::from_str::<BoxCollider>(r#"{"half_extents":[-1.0,1.0,1.0]}"#).unwrap_err();
        assert!(error.to_string().contains("finite and positive"));
        let c = BoxCollider::new([1.0, 2.0, 3.0]).unwrap();
        assert_eq!(
            serde_json::to_value(c).unwrap(),
            serde_json::json!({"half_extents":[1.0,2.0,3.0]})
        );
    }
    #[test]
    fn accepted_public_mutations_round_trip_through_a_file() {
        let mut scene = Scene::new();
        for t in invalid() {
            scene.spawn(t);
        }
        let entity = scene.try_spawn(Transform::default()).unwrap();
        scene
            .try_set_local_transform(entity, Transform::default().try_with_scale(2.0).unwrap())
            .unwrap();
        assert!(Transform::default().try_with_scale(-1.0).is_err());
        let path =
            std::env::temp_dir().join(format!("ube-validated-scene-{}.json", std::process::id()));
        save_scene(&path, &scene).unwrap();
        let loaded = load_scene(&path).unwrap();
        assert_eq!(scene.to_document().unwrap(), loaded.to_document().unwrap());
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod material_component_tests {
    use super::*;
    #[test]
    fn material_intent_is_independent_preserves_physics_and_clears_on_model_removal() {
        let mut scene = Scene::new();
        let a = scene.spawn(Transform::default());
        let b = scene.spawn(Transform::default());
        let material = MaterialReference::new("materials/wall.material.json").unwrap();
        assert!(scene.try_set_material(a, Some(material.clone())).is_err());
        assert!(scene.material(a).is_none());
        for e in [a, b] {
            scene.set_model(e, Some(ModelReference::new("a.glb").unwrap()));
        }
        scene.take_physics_changes();
        scene.try_set_material(a, Some(material.clone())).unwrap();
        assert_eq!(scene.material(a), Some(&material));
        assert!(scene.material(b).is_none());
        scene.set_model(a, Some(ModelReference::new("b.glb").unwrap()));
        assert_eq!(scene.material(a), Some(&material));
        assert!(scene.take_physics_changes().is_empty());
        scene.set_model(a, None);
        assert!(scene.material(a).is_none());
        assert!(scene.take_physics_changes().is_empty());
        scene.despawn(a);
        assert!(scene.try_set_material(a, None).is_err());
        let replacement = scene.spawn(Transform::default());
        assert!(scene.material(replacement).is_none());
    }
}
