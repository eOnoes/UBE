//! Committed asset reads and checked scene pose edits; no GPU/loader mutation escapes.
use crate::{
    PlayerSnapshot,
    asset_runtime::{ModelHandle, SceneLeases},
    input::ActionState,
};
use engine_assets::{AssetServer, AssetState, StaticModel};
use engine_core::{ModelNodeSelector, ModelPose, ModelPoseError};
use engine_scene::{Entity, Scene};
/// Read current metadata and payloads without controlling the worker or GPU commit loop.
pub struct AssetView<'a> {
    pub(crate) leases: &'a SceneLeases,
    server: ServerAccess<'a>,
}

enum ServerAccess<'a> {
    Read(&'a AssetServer),
    Gameplay(&'a mut AssetServer),
}

impl<'a> AssetView<'a> {
    pub(crate) fn read(leases: &'a SceneLeases, server: &'a AssetServer) -> Self {
        Self {
            leases,
            server: ServerAccess::Read(server),
        }
    }

    pub(crate) fn gameplay(leases: &'a SceneLeases, server: &'a mut AssetServer) -> Self {
        Self {
            leases,
            server: ServerAccess::Gameplay(server),
        }
    }

    pub(crate) fn server(&self) -> &AssetServer {
        match &self.server {
            ServerAccess::Read(server) => server,
            ServerAccess::Gameplay(server) => server,
        }
    }

    pub(crate) fn loader(&mut self) -> Result<&mut AssetServer, crate::CommandError> {
        match &mut self.server {
            ServerAccess::Gameplay(server) => Ok(server),
            ServerAccess::Read(_) => Err(crate::CommandError::Invalid(
                "this callback has read-only asset access".into(),
            )),
        }
    }

    /// A handle from a different asset server has no state in this game.
    pub fn state<T>(&self, handle: &engine_assets::Handle<T>) -> Option<AssetState> {
        self.server().state(handle)
    }

    /// Visit the current payload after the runtime has committed it.
    pub fn with_ready<T: Send + Sync + 'static, R>(
        &self,
        handle: &engine_assets::Handle<T>,
        visit: impl FnOnce(&T) -> R,
    ) -> Option<R> {
        self.server().with_ready(handle, visit)
    }
    /// Snapshot of this game's asset counts and logical CPU/GPU residency.
    /// Collect periodically for profiling. This visits entries in the asset server.
    pub fn stats(&self) -> engine_assets::AssetStats {
        self.server().stats()
    }

    /// Current scene model/material/pose readiness; audio bindings are reported separately.
    pub fn scene_ready(&self, scene: &Scene) -> Result<bool, String> {
        if let Some((_, asset, reason)) = scene.unavailable_prefabs().next() {
            return Err(format!("prefab {asset} unavailable: {reason}"));
        }
        self.leases.scene_ready(scene, self.server())
    }
    pub fn model_state(&self, entity: Entity) -> Option<AssetState> {
        self.leases.model_handle(entity)?.state(self.server())
    }
    pub fn with_model<R>(
        &self,
        entity: Entity,
        visit: impl FnOnce(&StaticModel) -> R,
    ) -> Option<R> {
        self.leases
            .model_handle(entity)?
            .with_geometry(self.server(), visit)
    }
    /// Binding state includes loader state and cached target UV validation.
    pub fn material_state(&self, entity: Entity) -> Option<AssetState> {
        self.leases.material_state(entity, self.server())
    }
    pub fn with_material<R>(
        &self,
        entity: Entity,
        visit: impl FnOnce(&engine_assets::MaterialData) -> R,
    ) -> Option<R> {
        if self.material_state(entity) != Some(AssetState::Ready) {
            return None;
        }
        self.server()
            .with_ready(self.leases.material_handle(entity)?, |asset| {
                visit(&asset.material)
            })
    }
    /// Pure compatibility check for the currently committed override and model.
    pub fn validate_material(
        &self,
        scene: &Scene,
        entity: Entity,
    ) -> Result<(), engine_scene::MaterialOverrideError> {
        if !self.leases.matches_reference(entity, scene)
            || !self.leases.material_matches_reference(entity, scene)
        {
            return Err(engine_scene::MaterialOverrideError(
                "material/model reference is not committed yet".into(),
            ));
        }
        match self.material_state(entity) {
            Some(AssetState::Ready) => Ok(()),
            Some(AssetState::Failed(error)) => {
                Err(engine_scene::MaterialOverrideError(error.to_string()))
            }
            _ => Err(engine_scene::MaterialOverrideError(
                "material binding is Pending".into(),
            )),
        }
    }
    fn check_reference(&self, scene: &Scene, entity: Entity) -> Result<(), ModelPoseError> {
        if !self.leases.matches_reference(entity, scene) {
            return Err(ModelPoseError(
                "scene model reference is not committed yet".into(),
            ));
        }
        Ok(())
    }
    pub fn try_set_model_pose(
        &self,
        scene: &mut Scene,
        entity: Entity,
        pose: ModelPose,
    ) -> Result<(), ModelPoseError> {
        if !pose.is_empty() {
            self.check_reference(scene, entity)?;
            self.with_model(entity, |m| m.graph.resolve_pose(&pose))
                .ok_or_else(|| ModelPoseError("model is not Ready".into()))?
                .map_err(|e| ModelPoseError(e.to_string()))?;
        }
        scene.try_set_model_pose(entity, pose)
    }
    pub fn try_set_node_local(
        &self,
        scene: &mut Scene,
        entity: Entity,
        node: impl Into<ModelNodeSelector>,
        local: [[f32; 4]; 4],
    ) -> Result<(), ModelPoseError> {
        let mut pose = scene
            .model_pose(entity)
            .ok_or_else(|| ModelPoseError("entity does not exist".into()))?
            .clone();
        pose.set_local(node, local)?;
        self.try_set_model_pose(scene, entity, pose)
    }
    /// Model node in scene world coordinates at the current simulation pose.
    pub fn node_world(
        &self,
        scene: &Scene,
        entity: Entity,
        node: impl Into<ModelNodeSelector>,
    ) -> Result<[[f32; 4]; 4], ModelPoseError> {
        self.check_reference(scene, entity)?;
        let selector = node.into();
        let handle = self
            .leases
            .model_handle(entity)
            .ok_or_else(|| ModelPoseError("model binding is missing".into()))?;
        let model_world = match handle {
            ModelHandle::Character(h) => self.server().with_ready(h, |model| {
                let index = model.geometry().graph.node_selected(&selector)?;
                let animator = scene.animator(entity).ok_or_else(|| {
                    engine_assets::ModelGraphError("character animator is missing".into())
                })?;
                model
                    .animator_pose(animator)?
                    .node_world(index)
                    .map(|matrix| matrix.to_cols_array_2d())
                    .ok_or_else(|| {
                        engine_assets::ModelGraphError("joint is outside the animated scene".into())
                    })
            }),
            ModelHandle::Static(h) => self.server().with_ready(h, |m| {
                let i = m.graph.node_selected(&selector)?;
                let pose = m.graph.resolve_pose(scene.model_pose(entity).unwrap())?;
                m.graph
                    .posed_node_world(&pose, i)
                    .ok_or_else(|| engine_assets::ModelGraphError("pose layout mismatch".into()))
            }),
        }
        .ok_or_else(|| ModelPoseError("model is not Ready".into()))?
        .map_err(|e| ModelPoseError(e.to_string()))?;
        let root = scene
            .world_matrix(entity)
            .ok_or_else(|| ModelPoseError("entity does not exist".into()))?;
        let world =
            glam::Mat4::from_cols_array_2d(&root) * glam::Mat4::from_cols_array_2d(&model_world);
        engine_core::AffineTransform::new(world.to_cols_array_2d()).map(|m| m.columns())
    }
    /// World transform of a prop with an authored, node-local grip or mount offset.
    pub fn attachment_world(
        &self,
        scene: &Scene,
        entity: Entity,
        node: impl Into<ModelNodeSelector>,
        offset: engine_core::AffineTransform,
    ) -> Result<[[f32; 4]; 4], ModelPoseError> {
        let joint = self.node_world(scene, entity, node)?;
        let world = glam::Mat4::from_cols_array_2d(&joint)
            * glam::Mat4::from_cols_array_2d(&offset.columns());
        engine_core::AffineTransform::new(world.to_cols_array_2d()).map(|m| m.columns())
    }
}
pub struct GameContext<'a> {
    pub(crate) player: PlayerSnapshot,
    pub(crate) simulation_tick: crate::SimulationTick,
    pub(crate) actions: &'a ActionState,
    pub(crate) assets: AssetView<'a>,
}
impl<'a> GameContext<'a> {
    pub fn simulation_tick(&self) -> crate::SimulationTick {
        self.simulation_tick
    }
    pub fn player(&self) -> PlayerSnapshot {
        self.player
    }
    pub fn actions(&self) -> &ActionState {
        self.actions
    }
    pub fn assets(&self) -> &AssetView<'a> {
        &self.assets
    }
}
