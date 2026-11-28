//! Serializable selection within a cooked model. Geometry remains asset-owned.
use crate::ModelNodeSelector;
use serde::{Deserialize, Serialize};
use std::{any::Any, sync::Arc};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CookedMeshKind {
    ConvexHull,
    TriangleMesh,
}

/// Select a primitive by ordinal within a stable source-index or named node.
/// This is not the flattened render-instance index, which changes with ordering.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeshColliderSelection {
    pub node: ModelNodeSelector,
    pub primitive: u32,
    pub kind: CookedMeshKind,
}
impl MeshColliderSelection {
    pub fn validate(&self) -> Result<(), String> {
        self.node.validate().map_err(|e| e.to_string())?;
        if self.primitive >= 1_000_000 {
            return Err("mesh collider primitive ordinal exceeds model limit".into());
        }
        Ok(())
    }
}

/// Private-engine bridge: immutable prepared geometry supplies spatial checks
/// without exposing native backend types or doing asset IO from Scene.
pub trait MeshColliderGeometry: Any + Send + Sync {
    fn as_any(&self) -> &dyn Any;
    fn kind(&self) -> CookedMeshKind;
    fn validate_world(&self, world: [[f32; 4]; 4], body: crate::BodyKind) -> Result<(), String>;
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MeshColliderReference {
    path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    id: Option<engine_core::AssetId>,
    selection: MeshColliderSelection,
    #[serde(skip)]
    resolved: Option<Arc<dyn MeshColliderGeometry>>,
}
impl std::fmt::Debug for MeshColliderReference {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MeshColliderReference")
            .field("path", &self.path)
            .field("id", &self.id)
            .field("selection", &self.selection)
            .field("resolved", &self.resolved.is_some())
            .finish()
    }
}
impl PartialEq for MeshColliderReference {
    fn eq(&self, other: &Self) -> bool {
        self.path == other.path && self.id == other.id && self.selection == other.selection
    }
}
impl Eq for MeshColliderReference {}
impl MeshColliderReference {
    pub fn new(
        path: impl Into<String>,
        selection: MeshColliderSelection,
    ) -> Result<Self, crate::SceneDataError> {
        let result = Self {
            path: path.into(),
            id: None,
            selection,
            resolved: None,
        };
        result.validate().map_err(crate::SceneDataError::Invalid)?;
        Ok(result)
    }
    pub fn with_id(mut self, id: engine_core::AssetId) -> Self {
        if self.id != Some(id) {
            self.resolved = None;
        }
        self.id = Some(id);
        self
    }
    pub fn as_str(&self) -> &str {
        &self.path
    }
    pub fn id(&self) -> Option<engine_core::AssetId> {
        self.id
    }
    pub fn selection(&self) -> &MeshColliderSelection {
        &self.selection
    }
    pub fn geometry(&self) -> Option<&Arc<dyn MeshColliderGeometry>> {
        self.resolved.as_ref()
    }
    /// Process-local cache identity. Never persist this value.
    pub fn resolved_identity(&self) -> usize {
        self.resolved
            .as_ref()
            .map_or(0, |p| Arc::as_ptr(p).cast::<()>() as usize)
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.path.len() > 4096 {
            return Err("mesh asset path exceeds4096bytes".into());
        }
        crate::ModelReference::new(self.path.clone()).map_err(|e| e.to_string())?;
        self.selection.validate()?;
        if self
            .resolved
            .as_ref()
            .is_some_and(|g| g.kind() != self.selection.kind)
        {
            return Err("prepared geometry kind does not match mesh reference".into());
        }
        Ok(())
    }
}
impl crate::Scene {
    /// Bind an absent ID from the resource registry without discarding already
    /// prepared geometry for this exact path. The resource owner supplies the ID.
    pub fn enrich_mesh_reference_id(
        &mut self,
        entity: crate::Entity,
        id: engine_core::AssetId,
    ) -> Result<(), crate::SceneMutationError> {
        if let Some(crate::ColliderShape::CookedMesh { mut source }) = self.collider_shape(entity)
            && source.id.is_none()
        {
            source.id = Some(id);
            self.try_set_collider_shape(entity, Some(crate::ColliderShape::CookedMesh { source }))?;
        }
        Ok(())
    }
    pub(crate) fn inherit_mesh_resolution(
        &self,
        entity: crate::Entity,
        shape: &mut crate::ColliderShape,
    ) {
        if let crate::ColliderShape::CookedMesh { source } = shape
            && source.resolved.is_none()
            && let Some(crate::ColliderShape::CookedMesh { source: old }) =
                self.collider_shape(entity)
            && *source == old
        {
            source.resolved = old.resolved;
        }
    }
    pub(crate) fn check_mesh_binding(&self, shape: &crate::ColliderShape) -> Result<(), String> {
        if self.mesh_bindings_required
            && let crate::ColliderShape::CookedMesh { source } = shape
            && source.geometry().is_none()
        {
            return Err("live mesh edits require prepared resource geometry".into());
        }
        Ok(())
    }
    /// Make an independent resource candidate. The caller must resolve resources
    /// and call require_resolved_mesh_colliders before publishing it as live.
    pub fn resource_candidate(&self) -> Self {
        let mut candidate = self.clone();
        candidate.mesh_bindings_required = false;
        // The candidate may resolve a new asset revision with different bounds.
        // Keep persistent intent, but never validate intermediate source edits
        // against an old revision's derived geometry. The live scene retains it.
        for entity in candidate.entities() {
            if let Some(crate::ColliderShape::CookedMesh { mut source }) =
                candidate.collider_shape(entity)
                && source.resolved.take().is_some()
            {
                candidate
                    .runtime_components
                    .insert(entity, crate::ColliderShape::CookedMesh { source })
                    .expect("engine geometry storage");
                candidate.physics_dirty.insert(entity);
            }
        }
        candidate
    }
    pub fn require_resolved_mesh_colliders(&mut self) -> Result<(), crate::SceneDataError> {
        if self.mesh_bindings_required {
            return Ok(());
        }
        for entity in self.entities() {
            if let Some(crate::ColliderShape::CookedMesh { source }) = self.collider_shape(entity) {
                let geometry = source.geometry().ok_or_else(|| {
                    crate::SceneDataError::Invalid("mesh collider resources are unresolved".into())
                })?;
                geometry
                    .validate_world(
                        self.world_matrix(entity).ok_or_else(|| {
                            crate::SceneDataError::Invalid("missing mesh transform".into())
                        })?,
                        self.rigid_body(entity)
                            .map_or(crate::BodyKind::Static, |b| b.kind),
                    )
                    .map_err(crate::SceneDataError::Invalid)?;
            }
        }
        self.mesh_bindings_required = true;
        Ok(())
    }
    pub fn try_set_resolved_mesh_collider(
        &mut self,
        entity: crate::Entity,
        mut source: MeshColliderReference,
        geometry: Arc<dyn MeshColliderGeometry>,
    ) -> Result<(), crate::SceneMutationError> {
        source.resolved = Some(geometry);
        self.try_set_collider_shape(entity, Some(crate::ColliderShape::CookedMesh { source }))
    }
    pub fn mesh_colliders_resolved(&self) -> bool {
        if self.mesh_bindings_required {
            return true;
        }
        self.entities().into_iter().all(|e| !matches!(self.collider_shape(e), Some(crate::ColliderShape::CookedMesh { source }) if source.geometry().is_none()))
    }
}
