/// Load a scene from either loose or verified packed root bytes, preserving validation.
pub fn load_scene_from_asset_root(
    root: &engine_assets::AssetRoot,
    path: impl AsRef<std::path::Path>,
) -> Result<engine_scene::Scene, crate::RuntimeError> {
    load_scene_from_asset_root_with_registry(root, path, Default::default())
}
pub fn load_scene_from_asset_root_with_registry(
    root: &engine_assets::AssetRoot,
    path: impl AsRef<std::path::Path>,
    registry: std::sync::Arc<engine_scene::ComponentRegistry>,
) -> Result<engine_scene::Scene, crate::RuntimeError> {
    load_scene_from_root_view(root, None, path.as_ref(), registry, false)
}
pub(crate) fn load_scene_from_root_view(
    root: &engine_assets::AssetRoot,
    assets: Option<&engine_assets::AssetRegistry>,
    path: &std::path::Path,
    components: std::sync::Arc<engine_scene::ComponentRegistry>,
    recovering: bool,
) -> Result<engine_scene::Scene, crate::RuntimeError> {
    if root.is_packed()
        && root
            .resource_kind(path)
            .map_err(crate::RuntimeError::asset_path)?
            .is_some_and(|k| k != engine_assets::pack::PackKind::Scene)
    {
        return Err(crate::RuntimeError::asset_path(
            engine_assets::AssetPathError::Invalid {
                path: path.display().to_string(),
                reason: "packed resource is not a scene",
            },
        ));
    }
    let bytes = root
        .read_view(path, 16 * 1024 * 1024)
        .map_err(crate::RuntimeError::asset_path)?;
    if recovering {
        return engine_assets::prefab::load_scene_bytes_from_root_recovering(
            root, assets, &bytes, path, components,
        )
        .map_err(crate::RuntimeError::scene);
    }
    match assets {
        Some(assets) => engine_assets::prefab::load_scene_bytes_from_root_with_registry(
            root, assets, &bytes, path, components,
        ),
        None => engine_assets::prefab::load_scene_bytes_from_root(root, &bytes, path, components),
    }
    .map_err(crate::RuntimeError::scene)
}

/// Developer scene paths are explicit files; only their asset references use
/// the selected root. Reuse the same metadata view as the staging worker.
pub(crate) fn load_scene_file_from_asset_root(
    root: &engine_assets::AssetRoot,
    assets: &engine_assets::AssetRegistry,
    path: &std::path::Path,
    components: std::sync::Arc<engine_scene::ComponentRegistry>,
) -> Result<engine_scene::Scene, engine_scene::SceneFileError> {
    load_scene_file_with_policy(root, assets, path, components, false)
}
pub(crate) fn load_initial_scene_file_from_asset_root(
    root: &engine_assets::AssetRoot,
    assets: &engine_assets::AssetRegistry,
    path: &std::path::Path,
    components: std::sync::Arc<engine_scene::ComponentRegistry>,
) -> Result<engine_scene::Scene, engine_scene::SceneFileError> {
    load_scene_file_with_policy(root, assets, path, components, true)
}
fn load_scene_file_with_policy(
    root: &engine_assets::AssetRoot,
    assets: &engine_assets::AssetRegistry,
    path: &std::path::Path,
    components: std::sync::Arc<engine_scene::ComponentRegistry>,
    recovering: bool,
) -> Result<engine_scene::Scene, engine_scene::SceneFileError> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| {
            file.take(engine_scene::MAX_SCENE_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|source| engine_scene::SceneFileError::Read {
            path: path.to_owned(),
            source,
        })?;
    if recovering {
        return engine_assets::prefab::load_scene_bytes_from_root_recovering(
            root,
            Some(assets),
            &bytes,
            path,
            components,
        );
    }
    engine_assets::prefab::load_scene_bytes_from_root_with_registry(
        root, assets, &bytes, path, components,
    )
}
use engine_assets::{
    AssetRegistry, AssetRequest, AssetRoot, AssetScope, AssetScopeMonitor, AssetServer,
    AssetServerConfig, AssetState, Handle, ServerError, StaticModel,
};
mod characters;
mod commands;
mod model_handle;
pub(crate) use model_handle::ModelHandle;
mod cells;
mod saved;
mod watched;
pub(crate) use commands::ResourceAttempt;
use engine_scene::{Entity, ModelReference, Scene};
pub(crate) use saved::SavedAssets;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc,
    thread::{self, JoinHandle},
};
pub(crate) use watched::WatchedOutcome;

pub(crate) struct SceneLeases {
    entries: HashMap<Entity, ModelLease>,
    bound_revision: Option<engine_scene::AssetBindingRevision>,
    model_representatives: Vec<Entity>,
    // Dense slots keep repeated prop bindings off the frame's per-entity hash path.
    // Higher sparse indices retain the ordinary lease lookup.
    static_model_groups: Vec<(Entity, usize)>,
    cached_pose_entities: Vec<Entity>,
    pose_limit: usize,
    materials: crate::material_runtime::MaterialLeases,
    meshes: crate::mesh_runtime::MeshLeases,
    scoped_live: bool,
}
impl Default for SceneLeases {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
            bound_revision: None,
            model_representatives: Vec::new(),
            static_model_groups: Vec::new(),
            cached_pose_entities: Vec::new(),
            pose_limit: 64 * 1024 * 1024,
            materials: Default::default(),
            meshes: Default::default(),
            scoped_live: false,
        }
    }
}
#[derive(Clone, Default)]
struct PoseCache {
    token: Option<std::sync::Arc<engine_core::ModelPose>>,
    layout: u64,
    resolved: Option<engine_assets::ResolvedModelPose>,
    error: Option<String>,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct ModelPoseStats {
    pub requested: usize,
    pub resolved: usize,
    pub failed: usize,
    pub retained_bytes: usize,
    pub limit_bytes: usize,
    pub diagnostic_bytes: usize,
}

#[derive(Clone)]
struct ModelLease {
    reference: ModelReference,
    handle: ModelHandle,
    pose: PoseCache,
    monitor: Option<AssetScopeMonitor>,
}
impl SceneLeases {
    #[cfg(all(
        test,
        feature = "asset-tools",
        feature = "resource-churn",
        feature = "playtest-headless"
    ))]
    pub(crate) fn mesh_budget_for_test(&self) -> engine_physics::MeshPreparationBudget {
        self.meshes.preparation_budget_for_test()
    }
    fn rebase(&self, live: &Self) -> Result<Self, String> {
        let mut entries = self.entries.clone();
        entries.extend(live.entries.clone());
        let cached_pose_entities = entries
            .iter()
            .filter_map(|(&entity, lease)| lease.pose.token.is_some().then_some(entity))
            .collect();
        Ok(Self {
            entries,
            bound_revision: None,
            model_representatives: Vec::new(),
            static_model_groups: Vec::new(),
            cached_pose_entities,
            pose_limit: live.pose_limit,
            scoped_live: live.scoped_live,
            materials: self.materials.rebase(&live.materials),
            meshes: self.meshes.rebase(&live.meshes)?,
        })
    }
    pub(crate) fn prepared_mesh(
        &self,
        source: &engine_scene::MeshColliderReference,
        server: &AssetServer,
    ) -> Result<crate::mesh_runtime::MeshBinding, String> {
        if let Some(data) = self.meshes.prepared(source, server) {
            return Ok(data);
        }
        let lease = self
            .entries
            .values()
            .find(|l| match source.id() {
                Some(id) => l.reference.id() == Some(id),
                None => l.reference.as_str() == source.as_str(),
            })
            .ok_or("mesh asset is not prepared; preload it or stage a scene resource load")?;
        let normalized = lease
            .reference
            .id()
            .map_or_else(|| source.clone(), |id| source.clone().with_id(id));
        self.meshes
            .prepare_ready(
                lease
                    .handle
                    .as_static()
                    .ok_or("preload a dedicated collision mesh for a rigged model")?,
                source.selection(),
                server,
            )
            .map(|data| (normalized, data))
    }
    pub(crate) fn model_handle(&self, entity: Entity) -> Option<&ModelHandle> {
        self.entries.get(&entity).map(|lease| &lease.handle)
    }
    #[cfg(any(test, feature = "resource-churn"))]
    pub(crate) fn entry_handle(&self, entity: Entity) -> Option<Handle<StaticModel>> {
        self.model_handle(entity)?.as_static().cloned()
    }
    pub(crate) fn matches_reference(&self, entity: Entity, scene: &Scene) -> bool {
        self.entries.get(&entity).is_some_and(|l| {
            Some(&l.reference) == scene.model(entity)
                && l.handle.is_character() == scene.animator(entity).is_some()
        })
    }
    pub(crate) fn scene_ready(&self, scene: &Scene, server: &AssetServer) -> Result<bool, String> {
        self.validate_animators(scene, server)?;
        let bound = self.bound_revision.as_ref() == Some(&scene.asset_binding_revision());
        let mut ready = if bound && self.meshes.is_empty() {
            true
        } else {
            self.meshes.ready(scene, server)?
        };
        // A failed or pending model takes the ordinary slot-ordered path so
        // existing error messages and readiness semantics remain identical.
        let entities = if bound
            && self.model_representatives.iter().all(|entity| {
                self.entries.get(entity).is_some_and(|lease| {
                    matches!(lease.handle.state(server), Some(AssetState::Ready))
                })
            }) {
            let mut special = self.cached_pose_entities.clone();
            special.extend_from_slice(scene.model_pose_entities());
            special.extend_from_slice(scene.material_entities());
            special.sort_unstable_by_key(|e| (e.index(), e.generation()));
            special.dedup();
            special
        } else {
            scene.entities()
        };
        for entity in entities {
            if scene.model(entity).is_none() {
                continue;
            }
            let Some(lease) = self.entries.get(&entity) else {
                ready = false;
                continue;
            };
            if !self.matches_reference(entity, scene) {
                ready = false;
                continue;
            }
            match lease.handle.state(server) {
                Some(AssetState::Ready) => {}
                Some(AssetState::Failed(e)) => {
                    return Err(format!("model {}: {e}", lease.reference.as_str()));
                }
                _ => {
                    ready = false;
                    continue;
                }
            }
            if let Some(requested) = scene.model_pose_handle(entity) {
                if !lease
                    .pose
                    .token
                    .as_ref()
                    .is_some_and(|p| std::sync::Arc::ptr_eq(p, requested))
                {
                    ready = false;
                    continue;
                }
                if let Some(error) = &lease.pose.error {
                    return Err(format!("model pose: {error}"));
                }
                let layout = lease.handle.with_geometry(server, |m| m.graph.layout_id());
                if layout != Some(lease.pose.layout) || lease.pose.resolved.is_none() {
                    ready = false;
                }
            } else if lease.pose.token.is_some() {
                ready = false;
            }
            if scene.material(entity).is_some() {
                if !self.materials.matches_reference(entity, scene) {
                    ready = false;
                    continue;
                }
                match self.materials.state(entity, server) {
                    Some(AssetState::Ready) => {}
                    Some(AssetState::Failed(e)) => return Err(format!("material: {e}")),
                    _ => ready = false,
                }
            } else if self.materials.handle(entity).is_some() {
                ready = false;
            }
        }
        Ok(ready)
    }
    pub fn sync(&mut self, scene: &Scene, server: &mut AssetServer) {
        if self.bound_revision.as_ref() == Some(&scene.asset_binding_revision()) {
            return;
        }
        if self.scoped_live {
            let changes = scene
                .entities()
                .into_iter()
                .any(|e| scene.model(e).is_some() && !self.matches_reference(e, scene))
                || self.materials.needs_sync(scene)
                || self.meshes.needs_sync(scene);
            if changes {
                let result = server
                    .create_scope()
                    .and_then(|scope| self.sync_selected(scene, server, false, Some(&scope), true));
                if let Err(error) = result {
                    tracing::warn!(%error,"watched scene binding rejected");
                }
            } else {
                self.entries.retain(|e, _| scene.model(*e).is_some());
                self.bound_revision = None;
                match self
                    .materials
                    .sync(scene, server, false)
                    .and_then(|()| self.meshes.sync(scene, server, false, None, false))
                {
                    Ok(()) => self.remember_bindings(scene),
                    Err(error) => tracing::warn!(%error,"watched scene binding rejected"),
                }
            }
        } else {
            self.sync_policy(scene, server, false);
        }
    }
    fn remember_bindings(&mut self, scene: &Scene) {
        let mut groups = HashMap::new();
        self.model_representatives.clear();
        self.static_model_groups.clear();
        let max_slots = self.entries.len().saturating_mul(2);
        for (&entity, lease) in &self.entries {
            let group = *groups.entry(lease.handle.key()).or_insert_with(|| {
                let group = self.model_representatives.len();
                self.model_representatives.push(entity);
                group
            });
            let slot = entity.index() as usize;
            if !lease.handle.is_character() && slot < max_slots {
                if slot >= self.static_model_groups.len() {
                    self.static_model_groups
                        .resize(slot + 1, (Entity::INVALID, 0));
                }
                self.static_model_groups[slot] = (entity, group);
            }
        }
        self.bound_revision = Some(scene.asset_binding_revision());
    }
    fn sync_policy(&mut self, scene: &Scene, server: &mut AssetServer, retry: bool) {
        if let Err(error) = self.sync_selected(scene, server, retry, None, false) {
            tracing::warn!(%error,"scene binding rejected");
        }
    }
    fn sync_scoped(
        &mut self,
        scene: &Scene,
        server: &mut AssetServer,
        scope: &AssetScope,
    ) -> Result<(), String> {
        self.sync_selected(scene, server, false, Some(scope), false)
    }
    fn sync_selected(
        &mut self,
        scene: &Scene,
        server: &mut AssetServer,
        retry: bool,
        scope: Option<&AssetScope>,
        live: bool,
    ) -> Result<(), String> {
        self.bound_revision = None;
        let model = scene.model_lookup();
        self.entries.retain(|e, _| model(*e).is_some());
        let monitor = scope.map(AssetScope::monitor);
        let mut reusable = if live {
            self.entries
                .values()
                .filter(|l| l.monitor.as_ref().is_none_or(|m| !m.is_invalidated()))
                .map(|l| {
                    (
                        (l.reference.clone(), l.handle.is_character()),
                        (l.handle.clone(), l.monitor.clone()),
                    )
                })
                .collect::<HashMap<_, _>>()
        } else {
            HashMap::new()
        };
        let animator = scene.component_lookup::<engine_scene::animator::Animator>();
        for (entity, reference) in scene.components_in_slot_order::<ModelReference>() {
            let animated = animator(entity).is_some();
            if self.entries.get(&entity).is_some_and(|l| {
                l.reference == *reference
                    && l.handle.is_character() == animated
                    && (scope.is_none() || live || l.monitor == monitor)
            }) {
                continue;
            }
            let key = (reference.clone(), animated);
            let (handle, selected_monitor) = if let Some(existing) = reusable.get(&key) {
                existing.clone()
            } else {
                let request = match reference.id() {
                    Some(id) => AssetRequest::Id {
                        id,
                        path_hint: reference.as_str().into(),
                    },
                    None => reference.as_str().into(),
                };
                let result = (
                    ModelHandle::load(server, request, scope, retry, animated)?,
                    monitor.clone(),
                );
                // Ordinary duplicate requests share one server entry. Scoped loads
                // must still observe invalidation, and explicit retries may replace failures.
                if scope.is_none() && !retry {
                    reusable.insert(key, result.clone());
                }
                result
            };
            self.entries.insert(
                entity,
                ModelLease {
                    reference: reference.clone(),
                    pose: Default::default(),
                    handle,
                    monitor: selected_monitor,
                },
            );
        }
        if let Some(scope) = scope {
            if live {
                self.materials.sync_watched(scene, server, scope)?;
            } else {
                self.materials.sync_scoped(scene, server, scope)?;
            }
        } else {
            self.materials.sync(scene, server, retry)?;
        }
        self.meshes.sync(scene, server, retry, scope, live)?;
        self.remember_bindings(scene);
        Ok(())
    }
    fn invalidation_tokens(&self) -> Vec<(engine_assets::AssetKey, u64)> {
        let mut tokens = self
            .entries
            .values()
            .filter_map(|l| {
                l.monitor
                    .as_ref()
                    .map(|m| (l.handle.key(), m.invalidation_generation()))
            })
            .collect::<Vec<_>>();
        tokens.extend(self.materials.invalidation_tokens());
        tokens.extend(self.meshes.invalidation_tokens());
        tokens.sort_unstable();
        tokens.dedup();
        tokens
    }
    pub fn index(&self, entity: Entity, server: &AssetServer, placeholder: usize) -> usize {
        self.entries
            .get(&entity)
            .and_then(|lease| lease.handle.resident(server))
            .map_or(placeholder, |r| r.token as usize)
    }
    fn all_ready(&self, server: &AssetServer) -> Result<bool, String> {
        let mut ready = true;
        for lease in self.entries.values() {
            match lease.handle.state(server) {
                Some(AssetState::Ready) => {}
                Some(AssetState::Failed(error)) => {
                    return Err(format!("{}: {error}", lease.reference.as_str()));
                }
                _ => ready = false,
            }
        }
        let materials_ready = self.materials.all_loaded(server)?;
        Ok(ready && materials_ready && self.meshes.all_loaded(server)?)
    }
    pub(crate) fn material_state(
        &self,
        entity: Entity,
        server: &AssetServer,
    ) -> Option<AssetState> {
        self.materials.state(entity, server)
    }
    pub(crate) fn material_handle(
        &self,
        entity: Entity,
    ) -> Option<&Handle<engine_assets::MaterialAsset>> {
        self.materials.handle(entity)
    }
    pub(crate) fn material_matches_reference(&self, entity: Entity, scene: &Scene) -> bool {
        self.materials.matches_reference(entity, scene)
    }
    pub fn material_stats(&self, server: &AssetServer) -> crate::MaterialBindingStats {
        self.materials.stats(server)
    }
    fn refresh_materials(
        &mut self,
        scene: &Scene,
        server: &AssetServer,
        strict: bool,
    ) -> Result<(), String> {
        let entries = &self.entries;
        self.materials.refresh(
            scene,
            server,
            |e| entries.get(&e).map(|l| &l.handle),
            strict,
        )
    }
    pub fn material_binding(
        &self,
        entity: Entity,
        server: &AssetServer,
        renderer: &engine_render::Renderer,
    ) -> Option<engine_render::MaterialToken> {
        self.materials.binding(
            entity,
            server,
            || {
                self.entries
                    .get(&entity)
                    .is_some_and(|m| m.handle.state(server) == Some(AssetState::Ready))
            },
            renderer,
        )
    }
    pub fn pose(
        &self,
        entity: Entity,
        server: &AssetServer,
    ) -> Option<&engine_assets::ResolvedModelPose> {
        if self.cached_pose_entities.is_empty() {
            return None;
        }
        let lease = self.entries.get(&entity)?;
        let pose = lease.pose.resolved.as_ref()?;
        (pose.layout_id() == lease.pose.layout
            && lease.handle.state(server) == Some(AssetState::Ready))
        .then_some(pose)
    }
    pub fn pose_stats(&self) -> ModelPoseStats {
        let mut stats = ModelPoseStats {
            limit_bytes: self.pose_limit,
            ..Default::default()
        };
        for lease in self
            .cached_pose_entities
            .iter()
            .filter_map(|e| self.entries.get(e))
        {
            stats.requested += usize::from(lease.pose.token.is_some());
            stats.failed += usize::from(lease.pose.error.is_some());
            stats.diagnostic_bytes += lease.pose.error.as_ref().map_or(0, String::capacity);
            if let Some(pose) = &lease.pose.resolved {
                stats.retained_bytes += pose.retained_bytes();
                stats.resolved += usize::from(pose.layout_id() == lease.pose.layout);
            }
        }
        stats
    }
    fn validate_animators(&self, scene: &Scene, server: &AssetServer) -> Result<(), String> {
        for (entity, state) in scene.animators() {
            let reference = scene.model(entity).ok_or("animated entity has no model")?;
            if let Some(ModelHandle::Character(h)) = self.model_handle(entity)
                && let Some(result) = server.with_ready(h, |asset| asset.validate_animator(state))
            {
                result.map_err(|e| format!("animation {}: {e}", reference.as_str()))?;
            }
        }
        Ok(())
    }
    fn refresh_poses(
        &mut self,
        scene: &Scene,
        server: &AssetServer,
        strict: bool,
    ) -> Result<(), String> {
        if strict {
            self.validate_animators(scene, server)?;
        }
        if self.cached_pose_entities.is_empty() && scene.model_pose_entities().is_empty() {
            return Ok(());
        }
        let mut total = self.pose_stats().retained_bytes;
        let mut entities = std::mem::take(&mut self.cached_pose_entities);
        entities.extend_from_slice(scene.model_pose_entities());
        entities.sort_unstable_by_key(|e| (e.index(), e.generation()));
        entities.dedup();
        for &entity in &entities {
            let Some(lease) = self.entries.get_mut(&entity) else {
                continue;
            };
            let requested = scene.model_pose_handle(entity);
            if requested.is_none() {
                total -= lease
                    .pose
                    .resolved
                    .as_ref()
                    .map_or(0, |p| p.retained_bytes());
                lease.pose = PoseCache::default();
                continue;
            }
            let Some(layout) = lease
                .handle
                .with_geometry(server, |model| model.graph.layout_id())
            else {
                continue;
            };
            let same = lease.pose.layout == layout
                && lease
                    .pose
                    .token
                    .as_ref()
                    .zip(requested)
                    .is_some_and(|(a, b)| std::sync::Arc::ptr_eq(a, b));
            if same {
                continue;
            }
            let token = requested.unwrap().clone();
            let previous = lease
                .pose
                .resolved
                .as_ref()
                .map_or(0, |p| p.retained_bytes());
            let result = lease
                .handle
                .with_geometry(server, |model| model.graph.resolve_pose(&token))
                .unwrap()
                .map_err(|e| e.to_string())
                .and_then(|pose| {
                    if total
                        .saturating_sub(previous)
                        .saturating_add(pose.retained_bytes())
                        <= self.pose_limit
                    {
                        Ok(pose)
                    } else {
                        Err("model pose cache byte limit exceeded".into())
                    }
                });
            lease.pose.token = Some(token);
            lease.pose.layout = layout;
            match result {
                Ok(pose) => {
                    total = total - previous + pose.retained_bytes();
                    lease.pose.resolved = Some(pose);
                    lease.pose.error = None;
                }
                Err(error) => {
                    tracing::warn!(?entity,path=lease.reference.as_str(),%error,"model pose rejected; retaining compatible last pose");
                    lease.pose.error = Some(error);
                    if lease
                        .pose
                        .resolved
                        .as_ref()
                        .is_some_and(|p| p.layout_id() != layout)
                    {
                        lease.pose.resolved = None;
                        total -= previous;
                    }
                }
            }
        }
        entities.retain(|e| {
            self.entries
                .get(e)
                .is_some_and(|lease| lease.pose.token.is_some())
        });
        self.cached_pose_entities = entities;
        if strict && let Some(error) = self.entries.values().find_map(|l| l.pose.error.as_ref()) {
            Err(error.clone())
        } else {
            Ok(())
        }
    }
    pub fn clear(&mut self) {
        self.bound_revision = None;
        self.model_representatives.clear();
        self.static_model_groups.clear();
        self.cached_pose_entities.clear();
        self.meshes.clear();
        self.materials.clear();
        self.entries.clear();
    }
}
struct ReloadSource {
    scene: Scene,
    registry: std::sync::Arc<AssetRegistry>,
    path: PathBuf,
}
struct ReadJob {
    thread: JoinHandle<()>,
    receiver: mpsc::Receiver<Result<ReloadSource, String>>,
}
struct Candidate {
    source: ReloadSource,
    leases: SceneLeases,
    scope: AssetScope,
}
pub(crate) enum ReloadOutcome {
    Ready { scene: Scene, path: PathBuf },
    Rejected(String),
}
pub(crate) struct RuntimeAssets {
    cell: Option<cells::PendingCell>,
    cell_file: Option<cells::PendingFile>,
    cell_error: Option<String>,
    characters: characters::Characters,
    pub server: AssetServer,
    pub live: SceneLeases,
    mesh_work: crate::mesh_runtime::MeshWork,
    registry: AssetRegistry,
    reading: Option<ReadJob>,
    candidate: Option<Candidate>,
    pose_limit: usize,
    watched: watched::WatchedWorld,
}
impl RuntimeAssets {
    pub fn new(
        root: AssetRoot,
        registry: AssetRegistry,
        mut config: AssetServerConfig,
    ) -> Result<Self, ServerError> {
        if root.is_packed() || root.is_captured() {
            config.development_watch = None;
        }
        let watch_enabled = config.development_watch.is_some();
        let mut server = AssetServer::new(root, registry.clone(), config)?;
        crate::audio_runtime::register_sound_loader(&mut server);
        cells::register_file_loader(&mut server);
        Ok(Self {
            cell: None,
            cell_file: None,
            cell_error: None,
            characters: Default::default(),
            server,
            live: SceneLeases {
                scoped_live: watch_enabled,
                ..Default::default()
            },
            registry,
            mesh_work: Default::default(),
            reading: None,
            candidate: None,
            pose_limit: 64 * 1024 * 1024,
            watched: watched::WatchedWorld::new(watch_enabled),
        })
    }
    pub fn set_pose_limit(&mut self, limit: usize) {
        self.pose_limit = limit;
        self.live.pose_limit = limit;
    }
    #[cfg(all(
        test,
        feature = "asset-tools",
        feature = "resource-churn",
        feature = "playtest-headless"
    ))]
    pub(crate) fn pause_mesh_completion_for_test(&mut self) -> crate::mesh_runtime::CompletionGate {
        self.mesh_work.pause_completion()
    }
    pub fn refresh_live_poses(&mut self, scene: &Scene) {
        let _ = self.live.refresh_poses(scene, &self.server, false);
    }
    pub fn refresh_live_materials(&mut self, scene: &Scene) {
        let _ = self.live.refresh_materials(scene, &self.server, false);
    }
    pub fn refresh_live_meshes(&mut self, scene: &mut Scene) {
        let _ = self
            .live
            .meshes
            .refresh(scene, &self.server, false, &mut self.mesh_work);
    }
    pub fn registry(&self) -> &AssetRegistry {
        &self.registry
    }
    #[cfg(test)]
    pub fn begin_reload(&mut self, root: AssetRoot, path: PathBuf) -> Result<(), String> {
        self.begin_reload_with_registry(root, path, Default::default())
    }
    pub fn begin_reload_with_registry(
        &mut self,
        root: AssetRoot,
        path: PathBuf,
        components: std::sync::Arc<engine_scene::ComponentRegistry>,
    ) -> Result<(), String> {
        if self.reading.is_some() || self.candidate.is_some() {
            return Err("A scene reload is already pending".into());
        }
        self.watched.candidate_reset();
        let (sender, receiver) = mpsc::channel();
        let worker = thread::Builder::new()
            .name("ube-scene-reload".into())
            .spawn(move || {
                let result = (|| {
                    let registry = if root.is_packed() || root.path().is_dir() {
                        AssetRegistry::scan_legacy(&root)
                            .map_err(|e| format!("asset registry refresh failed: {e}"))?
                    } else {
                        AssetRegistry::default()
                    };
                    let mut scene =
                        load_scene_file_from_asset_root(&root, &registry, &path, components)
                            .map_err(|e| describe_error(&e))?;
                    enrich_scene(&mut scene, &registry).map_err(|e| e.to_string())?;
                    Ok(ReloadSource {
                        scene,
                        registry: std::sync::Arc::new(registry),
                        path,
                    })
                })();
                let _ = sender.send(result);
            })
            .map_err(|e| format!("could not start scene reload worker: {e}"))?;
        self.reading = Some(ReadJob {
            thread: worker,
            receiver,
        });
        Ok(())
    }
    pub fn poll_reload(&mut self) -> Option<ReloadOutcome> {
        if self
            .reading
            .as_ref()
            .is_some_and(|job| job.thread.is_finished())
        {
            let job = self.reading.take().unwrap();
            if job.thread.join().is_err() {
                return Some(ReloadOutcome::Rejected(
                    "scene reload worker terminated unexpectedly".into(),
                ));
            }
            let source = match job.receiver.try_recv() {
                Ok(Ok(source)) => source,
                Ok(Err(error)) => return Some(ReloadOutcome::Rejected(error)),
                Err(error) => {
                    return Some(ReloadOutcome::Rejected(format!(
                        "scene reload worker disconnected: {error}"
                    )));
                }
            };
            let scope = match self
                .server
                .create_scope_with_registry(source.registry.clone())
            {
                Ok(scope) => scope,
                Err(error) => return Some(ReloadOutcome::Rejected(error)),
            };
            let mut leases = SceneLeases {
                pose_limit: self.pose_limit,
                scoped_live: self.watched.enabled,
                ..Default::default()
            };
            if let Err(error) = leases.sync_scoped(&source.scene, &mut self.server, &scope) {
                return Some(ReloadOutcome::Rejected(error));
            }
            self.candidate = Some(Candidate {
                source,
                leases,
                scope,
            });
        }
        if let Some(candidate) = &mut self.candidate {
            let readiness = if candidate.scope.is_invalidated() {
                Err("scene reload candidate was invalidated".into())
            } else {
                candidate.leases.all_ready(&self.server)
            }
            .and_then(|ready| {
                if ready {
                    candidate
                        .leases
                        .refresh_poses(&candidate.source.scene, &self.server, true)?;
                    candidate.leases.refresh_materials(
                        &candidate.source.scene,
                        &self.server,
                        true,
                    )?;
                    return candidate.leases.meshes.refresh(
                        &mut candidate.source.scene,
                        &self.server,
                        true,
                        &mut self.mesh_work,
                    );
                }
                Ok(ready)
            });
            match readiness {
                Err(error) => {
                    self.candidate = None;
                    return Some(ReloadOutcome::Rejected(error));
                }
                Ok(true) => {
                    let candidate = self.candidate.take().unwrap();
                    if let Err(error) = self.server.adopt_scope_registry(&candidate.scope) {
                        return Some(ReloadOutcome::Rejected(error));
                    }
                    self.registry = candidate.source.registry.as_ref().clone();
                    self.live = candidate.leases;
                    self.watched = watched::WatchedWorld::new(self.watched.enabled);
                    return Some(ReloadOutcome::Ready {
                        scene: candidate.source.scene,
                        path: candidate.source.path,
                    });
                }
                Ok(false) => {}
            }
        }
        None
    }
    #[cfg(any(test, feature = "resource-churn"))]
    pub fn clear(&mut self, uploader: &mut impl engine_assets::AssetUploader) {
        self.live.clear();
        self.cell = None;
        self.cell_file = None;
        self.cell_error = None;
        self.candidate = None;
        self.watched = watched::WatchedWorld::new(self.watched.enabled);
        self.server.clear(uploader);
    }
    pub fn shutdown(
        &mut self,
        uploader: &mut impl engine_assets::AssetUploader,
    ) -> Result<(), String> {
        self.live.clear();
        self.cell = None;
        self.cell_file = None;
        self.cell_error = None;
        self.candidate = None;
        self.watched = watched::WatchedWorld::new(self.watched.enabled);
        self.mesh_work.shutdown()?;
        self.server.clear_and_wait(uploader)?;
        if let Some(job) = self.reading.take() {
            drop(job.receiver);
            job.thread
                .join()
                .map_err(|_| "scene reload worker terminated during shutdown")?;
        }
        Ok(())
    }
}
impl Drop for RuntimeAssets {
    fn drop(&mut self) {
        if let Err(error) = self.mesh_work.shutdown() {
            tracing::error!(%error);
        }
        if let Some(job) = self.reading.take()
            && job.thread.join().is_err()
        {
            tracing::error!("scene reload worker terminated during shutdown");
        }
    }
}
pub(crate) fn enrich_scene(
    scene: &mut Scene,
    registry: &AssetRegistry,
) -> Result<(), engine_assets::RegistryError> {
    // A district can place thousands of instances of a single model. The
    // registry is immutable for the whole candidate, including missing hints.
    let mut ids = std::collections::HashMap::new();
    let mut resolve = |path: &str| -> Result<_, engine_assets::RegistryError> {
        if let Some(id) = ids.get(path) {
            return Ok(*id);
        }
        let id = registry.metadata(path)?.map(|metadata| metadata.id);
        ids.insert(path.to_owned(), id);
        Ok(id)
    };
    // Resolve in slot and resource order, using the same registry for the whole
    // candidate. Only entries with newly discovered IDs need a second visit.
    let mut changes = Vec::new();
    {
        let model = scene.model_lookup();
        let material = scene.component_lookup::<engine_scene::MaterialReference>();
        let shape = scene.component_lookup::<engine_scene::ColliderShape>();
        for entity in scene.entities() {
            let model_id = match model(entity) {
                Some(reference) if reference.id().is_none() => resolve(reference.as_str())?,
                _ => None,
            };
            let material_id = match material(entity) {
                Some(reference) if reference.id().is_none() => resolve(reference.as_str())?,
                _ => None,
            };
            let mesh_id = match shape(entity) {
                Some(engine_scene::ColliderShape::CookedMesh { source })
                    if source.id().is_none() =>
                {
                    resolve(source.as_str())?
                }
                _ => None,
            };
            if model_id.is_some() || material_id.is_some() || mesh_id.is_some() {
                changes.push((entity, model_id, material_id, mesh_id));
            }
        }
    }
    for (entity, model_id, material_id, mesh_id) in changes {
        if let Some(id) = model_id {
            scene.enrich_model_reference_id(entity, id);
        }
        if let Some(id) = material_id {
            let material = scene
                .material(entity)
                .expect("collected material")
                .clone()
                .with_id(id);
            scene
                .try_set_material(entity, Some(material))
                .expect("existing material override");
        }
        if let Some(id) = mesh_id {
            scene
                .enrich_mesh_reference_id(entity, id)
                .expect("existing prepared geometry");
        }
    }
    scene.enrich_prefab_reference_ids(resolve)?;
    Ok(())
}
pub(crate) fn describe_error(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(error) = source {
        text.push_str(": ");
        text.push_str(&error.to_string());
        source = error.source();
    }
    text
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "resource-churn")]
    mod migration_tests;
    mod prefab_reload_tests;
    mod watched_world_tests;
    #[test]
    fn repeated_models_keep_asset_ids_actor_types_and_first_request_order() {
        use engine_assets::rig::playback::{Animator, Playback, PlaybackMode};
        let f = Fixture::new();
        let mut runtime = f.runtime();
        let mut scene = Scene::new();
        let entities: Vec<_> = (0..4).map(|_| scene.spawn(Transform::default())).collect();
        let a = ModelReference::new("a.glb").unwrap();
        let b_id = runtime.registry.metadata("b.glb").unwrap().unwrap().id;
        // Insert in reverse slot order. Two requests use the same hint but resolve different IDs.
        for &e in entities.iter().rev() {
            scene.set_model(e, Some(a.clone()));
        }
        scene.set_model(entities[1], Some(a.clone().with_id(b_id)));
        scene
            .try_set_animator(
                entities[2],
                Some(Animator::new(Playback::clip("Walk", PlaybackMode::Loop))),
            )
            .unwrap();
        let order: Vec<_> = scene
            .components_in_slot_order::<ModelReference>()
            .into_iter()
            .map(|(e, _)| e)
            .collect();
        assert_eq!(order, entities);
        runtime.live.sync(&scene, &mut runtime.server);
        let keys: Vec<_> = entities
            .iter()
            .map(|&e| runtime.live.model_handle(e).unwrap().key())
            .collect();
        assert_eq!(keys[0], keys[3]);
        assert_ne!(keys[0], keys[1]);
        assert_ne!(keys[0], keys[2]);
        assert!(
            runtime
                .live
                .model_handle(entities[2])
                .unwrap()
                .is_character()
        );
        assert!(
            !runtime
                .live
                .model_handle(entities[0])
                .unwrap()
                .is_character()
        );
    }

    #[test]
    fn shared_model_readiness_observes_pending_rebinding_removal_and_failures() {
        let fixture = Fixture::new();
        let mut runtime = fixture.runtime();
        let mut scene = Fixture::scene("a.glb");
        let first = scene.entities()[0];
        let second = scene.spawn(Transform::default());
        scene.set_model(second, scene.model(first).cloned());
        let check_indices = |runtime: &RuntimeAssets| {
            let frame = runtime.frame_model_indices();
            for entity in [first, second, Entity::INVALID] {
                assert_eq!(frame(entity), runtime.render_index(entity));
            }
        };
        let mut sink = Sink::default();
        runtime.live.sync(&scene, &mut runtime.server);
        assert_eq!(runtime.live.model_representatives.len(), 1);
        assert!(!runtime.live.scene_ready(&scene, &runtime.server).unwrap());
        check_indices(&runtime);
        complete(&mut runtime, &mut sink);
        check_indices(&runtime);
        assert!(runtime.live.scene_ready(&scene, &runtime.server).unwrap());
        let mut branch = scene.clone();
        branch.set_model(second, Some(ModelReference::new("b.glb").unwrap()));
        assert!(!runtime.live.scene_ready(&branch, &runtime.server).unwrap());
        runtime.live.sync(&branch, &mut runtime.server);
        assert_eq!(runtime.live.model_representatives.len(), 2);
        check_indices(&runtime);
        complete(&mut runtime, &mut sink);
        check_indices(&runtime);
        assert!(runtime.live.scene_ready(&branch, &runtime.server).unwrap());
        assert!(!runtime.live.scene_ready(&scene, &runtime.server).unwrap());
        branch.set_model(second, Some(ModelReference::new("missing.glb").unwrap()));
        runtime.live.sync(&branch, &mut runtime.server);
        check_indices(&runtime);
        complete(&mut runtime, &mut sink);
        check_indices(&runtime);
        assert!(
            runtime
                .live
                .scene_ready(&branch, &runtime.server)
                .unwrap_err()
                .contains("missing.glb")
        );
        branch.despawn(second);
        runtime.live.sync(&branch, &mut runtime.server);
        assert_eq!(runtime.live.model_representatives.len(), 1);
        assert!(runtime.live.scene_ready(&branch, &runtime.server).unwrap());
        check_indices(&runtime);
        runtime.live.clear();
        check_indices(&runtime);
        assert!(!runtime.live.scene_ready(&branch, &runtime.server).unwrap());
    }

    #[test]
    fn registered_scene_reload_uses_schema_and_rejection_preserves_live_leases() {
        use engine_scene::Component as _;
        #[derive(Clone, serde::Serialize, serde::Deserialize)]
        struct Inventory(u32);
        impl engine_scene::Component for Inventory {
            const TYPE_NAME: &'static str = "test.reload.inventory";
        }
        let mut components = engine_scene::ComponentRegistry::new();
        components
            .register_serde::<Inventory>(Default::default(), |_| Ok(()))
            .unwrap();
        let components = std::sync::Arc::new(components);
        let f = Fixture::new();
        let mut runtime = f.runtime();
        let live = Fixture::scene("a.glb");
        runtime.live.sync(&live, &mut runtime.server);
        let mut sink = Sink::default();
        complete(&mut runtime, &mut sink);
        let old = runtime.live.entries.values().next().unwrap().handle.key();
        let mut candidate = Scene::with_component_registry(components.clone());
        let entity = candidate.spawn(Transform::default());
        candidate.insert_component(entity, Inventory(7)).unwrap();
        let path = f.dir.join("component.scene.json");
        save_scene(&path, &candidate).unwrap();
        runtime
            .begin_reload_with_registry(f.root.clone(), path.clone(), Default::default())
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            assert!(Instant::now() < deadline);
            match runtime.poll_reload() {
                Some(ReloadOutcome::Rejected(error)) => {
                    assert!(error.contains(Inventory::TYPE_NAME));
                    break;
                }
                Some(ReloadOutcome::Ready { .. }) => panic!("unknown component was published"),
                None => thread::sleep(Duration::from_millis(1)),
            }
        }
        assert_eq!(
            runtime.live.entries.values().next().unwrap().handle.key(),
            old
        );
        runtime
            .begin_reload_with_registry(f.root.clone(), path, components.clone())
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            assert!(Instant::now() < deadline);
            match runtime.poll_reload() {
                Some(ReloadOutcome::Ready { scene, .. }) => {
                    assert_eq!(
                        scene.component::<Inventory>(scene.entities()[0]).unwrap().0,
                        7
                    );
                    assert!(std::sync::Arc::ptr_eq(
                        scene.component_registry(),
                        &components
                    ));
                    break;
                }
                Some(ReloadOutcome::Rejected(error)) => panic!("{error}"),
                None => thread::sleep(Duration::from_millis(1)),
            }
        }
        assert!(runtime.live.entries.is_empty());
    }
    use super::*;
    use engine_assets::{
        AssetKey, AssetPayload, AssetUploader, CommitBudget, ResidentAsset, UploadAllowance,
        UploadStep, create_metadata,
    };
    use engine_scene::{Transform, save_scene};
    use std::time::{Duration, Instant};
    #[test]
    #[ignore = "explicit source-free packed worker/scene/font proof; no windows/output devices"]
    fn packed_resources_worker_scene_font_and_cleanup() {
        use engine_assets::{MaterialAsset, TextureAsset};
        let path = PathBuf::from(std::env::var_os("UBE_PACK_PROOF").expect("pack proof"));
        let root = AssetRoot::discover(Some(&path)).unwrap();
        let registry = AssetRegistry::scan(&root).unwrap();
        assert_eq!(registry.len(), 13);
        let mut scene = load_scene_from_asset_root(&root, "world.scene.json").unwrap();
        enrich_scene(&mut scene, &registry).unwrap();
        assert_eq!(scene.entities().len(), 1);
        let font = crate::ui::load_asset_font(&root, Some("font.ttf"))
            .unwrap()
            .unwrap();
        assert!(font.len() > 1000);
        drop(font);
        let mut server = AssetServer::new(
            root.clone(),
            registry.clone(),
            AssetServerConfig {
                cache_bytes: 0,
                ..Default::default()
            },
        )
        .unwrap();
        crate::audio_runtime::register_sound_loader(&mut server);
        cells::register_file_loader(&mut server);
        let id = registry.metadata("model.glb").unwrap().unwrap().id;
        let model = server.load::<StaticModel>(engine_assets::AssetRequest::Id {
            id,
            path_hint: "stale-model.glb".into(),
        });
        let alias = server.load::<StaticModel>("model.glb");
        assert_eq!(model, alias);
        let texture = server.load::<TextureAsset>("image.png");
        let texture_alias = server.load::<TextureAsset>("bc7-a.png");
        let material = server.load::<MaterialAsset>("surface.material.json");
        let audio = server.load::<engine_audio::AudioClip>("clip.wav");
        let mut leases = SceneLeases::default();
        leases.sync(&scene, &mut server);
        struct Sink;
        impl AssetUploader for Sink {
            fn step(
                &mut self,
                _: AssetKey,
                p: &AssetPayload,
                a: UploadAllowance,
            ) -> Result<UploadStep, String> {
                assert!(a.bytes >= p.upload_bytes);
                Ok(UploadStep {
                    bytes: p.upload_bytes,
                    reused_bytes: 0,
                    pending_gpu_bytes: 0,
                    ready: Some(ResidentAsset {
                        token: 0,
                        gpu_bytes: 0,
                    }),
                })
            }
            fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {}
        }
        let until = Instant::now() + Duration::from_secs(8);
        while server.stats().pending > 0 {
            assert!(Instant::now() < until);
            server.commit(Default::default(), &mut Sink);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(server.stats().ready, 5);
        assert_eq!(server.stats().failed, 0);
        assert_ne!(
            server.decode_thread(&audio),
            Some(std::thread::current().id())
        );
        assert_eq!(
            server.with_ready(&audio, |a| (a.channels(), a.sample_rate(), a.frames())),
            Some((2, 48000, 24000))
        );
        let image = server.with_ready(&texture, |t| t.image.clone()).unwrap();
        assert!(
            server
                .with_ready(&texture_alias, |t| std::sync::Arc::ptr_eq(&image, &t.image))
                .unwrap()
        );
        drop(image);
        let weak = model.downgrade();
        drop((
            model,
            alias,
            texture,
            texture_alias,
            material,
            audio,
            leases,
        ));
        server.commit(Default::default(), &mut Sink);
        assert!(weak.upgrade().is_none());
        assert_eq!((server.stats().cpu_bytes, server.stats().gpu_bytes), (0, 0));
        assert!(server.stats().pack_mapped_bytes > 0);
        let bad = server.load::<StaticModel>("missing.glb");
        while server.state(&bad) == Some(AssetState::Pending) {
            assert!(Instant::now() < until);
            server.commit(Default::default(), &mut Sink);
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(matches!(server.state(&bad), Some(AssetState::Failed(_))));
        assert_eq!(server.development_cook_stats(), Default::default());
        println!(
            "PACK_WORKER_PASS source_ids=true shared_images=true scene=true font=true audio_frames=24000 final_cpu=0 final_gpu=0 mapped_separate=true missing_isolated=true window_created=false output_device_opened=false"
        );
    }
    struct Fixture {
        dir: PathBuf,
        root: AssetRoot,
    }
    impl Fixture {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "ube-runtime-assets-{}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos(),
                {
                    static NEXT: std::sync::atomic::AtomicU64 =
                        std::sync::atomic::AtomicU64::new(0);
                    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
                }
            ));
            std::fs::create_dir(&dir).unwrap();
            let dir = std::fs::canonicalize(dir).unwrap();
            let root = AssetRoot::select(Some(&dir), None, &dir, &dir).unwrap();
            let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../assets/models/BoxTextured.glb");
            for name in ["a.glb", "b.glb"] {
                std::fs::copy(&source, dir.join(name)).unwrap();
            }
            create_metadata(&root, &[]).unwrap();
            Self { dir, root }
        }
        fn materials(&self) {
            let bytes = std::fs::read(self.dir.join("a.glb")).unwrap();
            let length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
            let doc: serde_json::Value = serde_json::from_slice(&bytes[20..20 + length]).unwrap();
            let view =
                &doc["bufferViews"][doc["images"][0]["bufferView"].as_u64().unwrap() as usize];
            let start = 28 + length + view["byteOffset"].as_u64().unwrap_or(0) as usize;
            let end = start + view["byteLength"].as_u64().unwrap() as usize;
            std::fs::write(self.dir.join("base.png"), &bytes[start..end]).unwrap();
            for (name, doc) in [
                (
                    "green.material.json",
                    serde_json::json!({"version":1,"base_color_factor":[0.1,1,0.1,1]}),
                ),
                (
                    "uv0.material.json",
                    serde_json::json!({"version":1,"base_color_texture":{"asset":{"path":"base.png"}}}),
                ),
                (
                    "uv1.material.json",
                    serde_json::json!({"version":1,"base_color_texture":{"asset":{"path":"base.png"},"tex_coord":1}}),
                ),
            ] {
                std::fs::write(self.dir.join(name), serde_json::to_vec(&doc).unwrap()).unwrap();
            }
            create_metadata(
                &self.root,
                &[
                    "base.png".into(),
                    "green.material.json".into(),
                    "uv0.material.json".into(),
                    "uv1.material.json".into(),
                ],
            )
            .unwrap();
        }
        fn runtime(&self) -> RuntimeAssets {
            RuntimeAssets::new(
                self.root.clone(),
                AssetRegistry::scan(&self.root).unwrap(),
                AssetServerConfig {
                    cache_bytes: 0,
                    ..Default::default()
                },
            )
            .unwrap()
        }
        fn scene(path: &str) -> Scene {
            let mut scene = Scene::new();
            let e = scene.spawn(Transform::default());
            scene.set_model(e, Some(ModelReference::new(path).unwrap()));
            scene
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let temp = std::fs::canonicalize(std::env::temp_dir()).unwrap();
            if self.dir.parent() == Some(temp.as_path())
                && self
                    .dir
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("ube-runtime-assets-")
            {
                let _ = std::fs::remove_dir_all(&self.dir);
            }
        }
    }
    #[derive(Default)]
    struct Sink {
        progress: HashMap<AssetKey, usize>,
        next: u64,
        discarded: usize,
    }
    impl AssetUploader for Sink {
        fn step(
            &mut self,
            key: AssetKey,
            p: &AssetPayload,
            a: UploadAllowance,
        ) -> Result<UploadStep, String> {
            let done = self.progress.entry(key).or_default();
            let bytes = (p.upload_bytes - *done).min(a.bytes);
            *done += bytes;
            self.next += 1;
            Ok(UploadStep {
                reused_bytes: 0,
                bytes,
                pending_gpu_bytes: p.upload_bytes,
                ready: (*done == p.upload_bytes).then_some(ResidentAsset {
                    token: self.next,
                    gpu_bytes: p.upload_bytes,
                }),
            })
        }
        fn discard(&mut self, key: AssetKey, _: Option<ResidentAsset>) {
            self.progress.remove(&key);
            self.discarded += 1;
        }
    }
    fn complete(runtime: &mut RuntimeAssets, sink: &mut Sink) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while runtime.server.stats().pending > 0 {
            assert!(Instant::now() < deadline);
            runtime.server.commit(
                CommitBudget {
                    bytes: 1024 * 1024,
                    time: Duration::from_millis(20),
                },
                sink,
            );
            thread::sleep(Duration::from_millis(1));
        }
    }
    #[test]
    fn resource_context_default_dispatch_preserves_legacy_and_action_hooks_once() {
        use crate::{GameContext, GameFeedback, GamePlugin, PlayerSnapshot};
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        struct Legacy(Arc<AtomicUsize>);
        impl GamePlugin for Legacy {
            fn fixed_update(
                &mut self,
                _: &mut Scene,
                _: Duration,
                _: PlayerSnapshot,
            ) -> GameFeedback {
                self.0.fetch_add(1, Ordering::Relaxed);
                Default::default()
            }
        }
        struct Actions(Arc<AtomicUsize>, Arc<AtomicUsize>);
        impl GamePlugin for Actions {
            fn fixed_update_with_actions(
                &mut self,
                _: &mut Scene,
                _: Duration,
                _: PlayerSnapshot,
                _: &crate::input::ActionState,
            ) -> GameFeedback {
                self.0.fetch_add(1, Ordering::Relaxed);
                Default::default()
            }
            fn fixed_update(
                &mut self,
                _: &mut Scene,
                _: Duration,
                _: PlayerSnapshot,
            ) -> GameFeedback {
                self.1.fetch_add(1, Ordering::Relaxed);
                Default::default()
            }
        }
        let f = Fixture::new();
        let r = f.runtime();
        let mut scene = Scene::new();
        let actions = crate::input::InputSystem::new(crate::input::InputMap::default())
            .unwrap()
            .consume();
        let player = PlayerSnapshot {
            position: [0.; 3],
            yaw: 0.,
            pitch: 0.,
            camera_mode: crate::CameraMode::FirstPerson,
            stance: crate::PlayerStance::Standing,
            sprint_energy: 100.,
            sprinting: false,
            grounded: true,
        };
        let context = GameContext {
            player,
            simulation_tick: crate::SimulationTick::new(0, 1),
            actions: &actions,
            assets: crate::AssetView::read(&r.live, &r.server),
        };
        let legacy = Arc::new(AtomicUsize::new(0));
        let mut p = Legacy(legacy.clone());
        let plugin: &mut dyn GamePlugin = &mut p;
        plugin.fixed_update_with_context(&mut scene, Duration::from_secs_f32(1. / 60.), &context);
        assert_eq!(legacy.load(Ordering::Relaxed), 1);
        let count = Arc::new(AtomicUsize::new(0));
        let mut p = Actions(count.clone(), legacy.clone());
        let plugin: &mut dyn GamePlugin = &mut p;
        plugin.fixed_update_with_context(&mut scene, Duration::from_secs_f32(1. / 60.), &context);
        assert_eq!(count.load(Ordering::Relaxed), 1);
        assert_eq!(legacy.load(Ordering::Relaxed), 1);
    }
    #[test]
    fn pose_resource_validation_cache_lifetime_and_pressure_preserve_last_pose() {
        let f = Fixture::new();
        let mut r = f.runtime();
        let mut scene = Fixture::scene("a.glb");
        let entity = scene.entities()[0];
        r.live.sync(&scene, &mut r.server);
        let mut sink = Sink::default();
        complete(&mut r, &mut sink);
        let view = crate::AssetView::read(&r.live, &r.server);
        let selector = engine_core::ModelNodeSelector::SourceIndex(0);
        view.try_set_node_local(
            &mut scene,
            entity,
            selector.clone(),
            glam::Mat4::from_translation(glam::Vec3::X).to_cols_array_2d(),
        )
        .unwrap();
        let good = scene.model_pose(entity).unwrap().clone();
        let root = glam::Mat4::from_cols_array_2d(&scene.world_matrix(entity).unwrap());
        assert_eq!(
            view.node_world(&scene, entity, selector.clone()).unwrap(),
            (root * glam::Mat4::from_translation(glam::Vec3::X)).to_cols_array_2d()
        );
        assert!(
            view.try_set_node_local(
                &mut scene,
                entity,
                "unknown-node",
                glam::Mat4::IDENTITY.to_cols_array_2d()
            )
            .is_err()
        );
        assert_eq!(scene.model_pose(entity), Some(&good));
        let bytes = r
            .server
            .with_ready(&r.live.entry_handle(entity).unwrap(), |m| {
                m.graph.resolve_pose(&good).unwrap().retained_bytes()
            })
            .unwrap();
        r.live.pose_limit = bytes;
        r.refresh_live_poses(&scene);
        let stats = r.live.pose_stats();
        assert_eq!(stats.resolved, 1);
        assert_eq!(stats.retained_bytes, bytes);
        let other = scene.spawn(Transform::default());
        scene.set_model(other, Some(ModelReference::new("a.glb").unwrap()));
        scene.try_set_model_pose(other, good).unwrap();
        r.live.sync(&scene, &mut r.server);
        r.refresh_live_poses(&scene);
        assert_eq!(r.live.pose_stats().failed, 1);
        assert!(r.live.pose(entity, &r.server).is_some());
        assert!(r.live.pose(other, &r.server).is_none());
        assert_eq!(r.live.pose_stats().retained_bytes, bytes);
        scene.despawn(entity);
        scene.despawn(other);
        r.live.sync(&scene, &mut r.server);
        assert_eq!(r.live.pose_stats().retained_bytes, 0);
        assert_eq!(r.live.pose_stats().diagnostic_bytes, 0);
    }

    #[test]
    fn failed_candidate_pose_rejects_reload_and_preserves_live_cache() {
        let f = Fixture::new();
        let mut r = f.runtime();
        let mut scene = Fixture::scene("a.glb");
        let entity = scene.entities()[0];
        r.live.sync(&scene, &mut r.server);
        let mut sink = Sink::default();
        complete(&mut r, &mut sink);
        let mut pose = engine_core::ModelPose::new();
        pose.set_local(
            engine_core::ModelNodeSelector::SourceIndex(0),
            glam::Mat4::IDENTITY.to_cols_array_2d(),
        )
        .unwrap();
        scene.try_set_model_pose(entity, pose).unwrap();
        r.refresh_live_poses(&scene);
        let old = r.live.pose_stats().retained_bytes;
        let mut bad = engine_core::ModelPose::new();
        bad.set_local("no-such-node", glam::Mat4::IDENTITY.to_cols_array_2d())
            .unwrap();
        scene.try_set_model_pose(entity, bad).unwrap();
        let path = f.dir.join("bad-pose.scene.json");
        save_scene(&path, &scene).unwrap();
        r.begin_reload(f.root.clone(), path).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            assert!(Instant::now() < deadline);
            r.server.commit(Default::default(), &mut sink);
            match r.poll_reload() {
                Some(ReloadOutcome::Rejected(e)) => {
                    assert!(e.contains("unknown node"));
                    break;
                }
                Some(ReloadOutcome::Ready { .. }) => panic!("bad pose published"),
                None => thread::sleep(Duration::from_millis(1)),
            }
        }
        assert_eq!(r.live.pose_stats().retained_bytes, old);
        assert!(r.live.pose(entity, &r.server).is_some());
    }
    #[test]
    fn scene_leases_share_assets_release_on_despawn_and_failed_paths_draw_checker() {
        let f = Fixture::new();
        let mut r = f.runtime();
        let mut scene = Fixture::scene("a.glb");
        let a = scene.entities()[0];
        let b = scene.spawn(Transform::default());
        scene.set_model(b, Some(ModelReference::new("assets/a.glb").unwrap()));
        r.live.sync(&scene, &mut r.server);
        assert_eq!(r.live.entries[&a].handle, r.live.entries[&b].handle);
        let mut sink = Sink::default();
        complete(&mut r, &mut sink);
        assert_eq!(r.server.stats().ready, 1);
        scene.despawn(a);
        r.live.sync(&scene, &mut r.server);
        r.server.commit(Default::default(), &mut sink);
        // One cube, full 256-square color mip chain, white fallback and material uniform.
        assert_eq!(
            r.server.stats().gpu_bytes,
            24 * size_of::<engine_assets::ModelVertex>()
                + 36 * 4
                + 349_524
                + 4
                + engine_assets::MATERIAL_UNIFORM_BYTES
        );
        scene.set_model(b, Some(ModelReference::new("missing.glb").unwrap()));
        r.live.sync(&scene, &mut r.server);
        complete(&mut r, &mut sink);
        assert_eq!(r.live.index(b, &r.server, 999), 999);
        assert_eq!(r.server.stats().gpu_bytes, 0);
        scene.despawn(b);
        r.live.sync(&scene, &mut r.server);
        r.server.commit(Default::default(), &mut sink);
        assert_eq!(r.server.stats().live, 0);
        assert_eq!(r.server.stats().cpu_bytes, 0);
        assert_eq!(r.server.stats().failed, 0);
    }
    #[test]
    fn reload_reads_in_background_and_holds_candidate_until_gpu_ready() {
        let f = Fixture::new();
        let mut r = f.runtime();
        let live = Fixture::scene("a.glb");
        r.live.sync(&live, &mut r.server);
        let mut sink = Sink::default();
        complete(&mut r, &mut sink);
        let old = r.live.entries.values().next().unwrap().handle.key();
        let path = f.dir.join("replacement.scene.json");
        save_scene(&path, &Fixture::scene("b.glb")).unwrap();
        r.begin_reload(f.root.clone(), path).unwrap();
        assert!(
            r.begin_reload(f.root.clone(), f.dir.join("ignored"))
                .is_err()
        );
        let deadline = Instant::now() + Duration::from_secs(3);
        while r.server.stats().pending == 0 {
            assert!(Instant::now() < deadline);
            assert!(r.poll_reload().is_none());
            thread::sleep(Duration::from_millis(1));
        }
        r.server.commit(
            CommitBudget {
                bytes: 0,
                time: Duration::from_millis(20),
            },
            &mut sink,
        );
        assert!(r.poll_reload().is_none());
        assert_eq!(r.live.entries.values().next().unwrap().handle.key(), old);
        complete(&mut r, &mut sink);
        let Some(ReloadOutcome::Ready { scene, .. }) = r.poll_reload() else {
            panic!("ready candidate not published")
        };
        assert_eq!(scene.model(scene.entities()[0]).unwrap().as_str(), "b.glb");
        assert_ne!(r.live.entries.values().next().unwrap().handle.key(), old);
    }
    #[test]
    fn bad_candidate_model_or_registry_keeps_live_handles_and_registry() {
        let f = Fixture::new();
        let mut r = f.runtime();
        let live = Fixture::scene("a.glb");
        r.live.sync(&live, &mut r.server);
        let mut sink = Sink::default();
        complete(&mut r, &mut sink);
        let old = r.live.entries.values().next().unwrap().handle.key();
        let path = f.dir.join("bad.scene.json");
        save_scene(&path, &Fixture::scene("missing.glb")).unwrap();
        for registry_bad in [false, true] {
            if registry_bad {
                std::fs::copy(f.dir.join("a.glb.meta"), f.dir.join("b.glb.meta")).unwrap();
            }
            r.begin_reload(f.root.clone(), path.clone()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                assert!(Instant::now() < deadline);
                r.server.commit(Default::default(), &mut sink);
                match r.poll_reload() {
                    Some(ReloadOutcome::Rejected(error)) => {
                        assert!(error.contains(if registry_bad {
                            "duplicate asset ID"
                        } else {
                            "missing.glb"
                        }));
                        break;
                    }
                    Some(ReloadOutcome::Ready { .. }) => panic!("bad candidate published"),
                    None => thread::sleep(Duration::from_millis(1)),
                }
            }
            assert_eq!(r.live.entries.values().next().unwrap().handle.key(), old);
            assert_eq!(r.registry.len(), 2);
        }
    }
    #[test]
    fn manual_reload_retries_repaired_file_even_when_failed_entry_is_cached() {
        let f = Fixture::new();
        std::fs::write(f.dir.join("b.glb"), b"corrupt model").unwrap();
        let mut r = RuntimeAssets::new(
            f.root.clone(),
            AssetRegistry::scan(&f.root).unwrap(),
            Default::default(),
        )
        .unwrap();
        let live = Fixture::scene("a.glb");
        r.live.sync(&live, &mut r.server);
        let mut sink = Sink::default();
        complete(&mut r, &mut sink);
        let path = f.dir.join("repair.scene.json");
        save_scene(&path, &Fixture::scene("b.glb")).unwrap();
        for repaired in [false, true] {
            if repaired {
                std::fs::copy(f.dir.join("a.glb"), f.dir.join("b.glb")).unwrap();
                assert_eq!(r.server.stats().failed, 1);
            }
            r.begin_reload(f.root.clone(), path.clone()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                assert!(Instant::now() < deadline);
                r.server.commit(Default::default(), &mut sink);
                match r.poll_reload() {
                    Some(ReloadOutcome::Rejected(_)) if !repaired => break,
                    Some(ReloadOutcome::Ready { scene, .. }) if repaired => {
                        assert_eq!(scene.model(scene.entities()[0]).unwrap().as_str(), "b.glb");
                        break;
                    }
                    Some(_) => panic!("wrong repair outcome"),
                    None => thread::sleep(Duration::from_millis(1)),
                }
            }
        }
    }
    #[test]
    fn enrichment_preserves_explicit_ids_and_original_hints() {
        let mut scene = Fixture::scene("a.glb");
        let e = scene.entities()[0];
        let id = engine_assets::AssetId::random().unwrap();
        scene.set_model(e, Some(ModelReference::new("old.glb").unwrap().with_id(id)));
        enrich_scene(&mut scene, &AssetRegistry::default()).unwrap();
        assert_eq!(scene.model(e).unwrap().id(), Some(id));
        assert_eq!(scene.model(e).unwrap().as_str(), "old.glb");
    }
    #[test]
    fn scene_material_leases_share_read_committed_state_and_release_on_clear_despawn() {
        use engine_scene::MaterialReference;
        let f = Fixture::new();
        f.materials();
        let mut r = f.runtime();
        let mut scene = Fixture::scene("a.glb");
        let a = scene.entities()[0];
        let b = scene.spawn(Transform::default());
        scene.set_model(b, Some(ModelReference::new("a.glb").unwrap()));
        for e in [a, b] {
            scene
                .try_set_material(
                    e,
                    Some(MaterialReference::new("green.material.json").unwrap()),
                )
                .unwrap();
        }
        r.live.sync(&scene, &mut r.server);
        assert_eq!(r.live.material_handle(a), r.live.material_handle(b));
        assert_eq!(
            r.live.material_state(a, &r.server),
            Some(AssetState::Pending)
        );
        let mut sink = Sink::default();
        complete(&mut r, &mut sink);
        r.refresh_live_materials(&scene);
        assert_eq!(r.live.material_stats(&r.server).ready, 2);
        assert_eq!(r.server.stats().ready, 2);
        let view = crate::AssetView::read(&r.live, &r.server);
        assert!(view.validate_material(&scene, a).is_ok());
        assert_eq!(
            view.with_material(a, |m| m.base_color_factor),
            Some([0.1, 1., 0.1, 1.])
        );
        scene.try_set_material(a, None).unwrap();
        assert!(view.validate_material(&scene, a).is_err());
        r.live.sync(&scene, &mut r.server);
        r.server.commit(Default::default(), &mut sink);
        assert_eq!(r.live.material_stats(&r.server).requested, 1);
        assert_eq!(r.server.stats().ready, 2);
        scene.despawn(b);
        scene.set_model(a, None);
        r.live.sync(&scene, &mut r.server);
        r.server.commit(Default::default(), &mut sink);
        assert_eq!(
            (r.server.stats().cpu_bytes, r.server.stats().gpu_bytes),
            (0, 0)
        );
        assert_eq!(r.live.material_stats(&r.server).requested, 0);
    }
    #[test]
    fn material_validation_invalidates_on_model_key_even_when_graph_layout_is_cloned() {
        use engine_assets::{Decoded, MaterialAsset, MaterialData, TextureBinding, white_texture};
        use engine_scene::MaterialReference;
        let f = Fixture::new();
        let mut r = f.runtime();
        let base = engine_assets::load_static_gltf(f.dir.join("a.glb")).unwrap();
        let mut no_uv = base.clone();
        no_uv.meshes[0].uv_sets = 0;
        no_uv.meshes[0].material = std::sync::Arc::new(MaterialData::default());
        assert_eq!(base.graph.layout_id(), no_uv.graph.layout_id());
        r.server.register_loader::<StaticModel>(move |ctx| {
            let model = if ctx.path.as_str() == "no_uv.glb" {
                no_uv.clone()
            } else {
                base.clone()
            };
            let cpu = model.retained_bytes();
            let upload = model.upload_bytes();
            Ok(Decoded::new(model, cpu, upload))
        });
        r.server.register_loader::<MaterialAsset>(|_| {
            let material = std::sync::Arc::new(MaterialData {
                base_color_texture: Some(TextureBinding::new(white_texture())),
                ..Default::default()
            });
            Ok(Decoded::new(MaterialAsset { material }, 1024, 52))
        });
        let mut scene = Fixture::scene("a.glb");
        let e = scene.entities()[0];
        scene
            .try_set_material(
                e,
                Some(MaterialReference::new("paint.material.json").unwrap()),
            )
            .unwrap();
        let mut sink = Sink::default();
        for (path, valid) in [("a.glb", true), ("no_uv.glb", false), ("a.glb", true)] {
            scene.set_model(e, Some(ModelReference::new(path).unwrap()));
            r.live.sync(&scene, &mut r.server);
            complete(&mut r, &mut sink);
            r.refresh_live_materials(&scene);
            let view = crate::AssetView::read(&r.live, &r.server);
            assert_eq!(view.validate_material(&scene, e).is_ok(), valid, "{path}");
            if !valid {
                assert!(matches!(
                    view.material_state(e),
                    Some(AssetState::Failed(_))
                ));
                assert!(view.with_material(e, |_| ()).is_none());
            }
        }
    }
    #[test]
    fn failed_or_incompatible_material_reload_preserves_live_bindings_and_registry() {
        use engine_scene::MaterialReference;
        let f = Fixture::new();
        f.materials();
        let mut r = f.runtime();
        let mut live = Fixture::scene("a.glb");
        let e = live.entities()[0];
        live.try_set_material(
            e,
            Some(MaterialReference::new("green.material.json").unwrap()),
        )
        .unwrap();
        enrich_scene(&mut live, r.registry()).unwrap();
        let mut sink = Sink::default();
        r.live.sync(&live, &mut r.server);
        complete(&mut r, &mut sink);
        r.refresh_live_materials(&live);
        let old_model = r.live.entries[&e].handle.key();
        let old_material = r.live.material_handle(e).unwrap().key();
        let old_registry = r.registry.len();
        for path in ["missing.material.json", "uv1.material.json"] {
            let mut next = live.clone();
            next.try_set_material(e, Some(MaterialReference::new(path).unwrap()))
                .unwrap();
            let save = f.dir.join("candidate.scene.json");
            save_scene(&save, &next).unwrap();
            r.begin_reload(f.root.clone(), save).unwrap();
            let end = Instant::now() + Duration::from_secs(3);
            loop {
                assert!(Instant::now() < end);
                r.server.commit(Default::default(), &mut sink);
                match r.poll_reload() {
                    Some(ReloadOutcome::Rejected(error)) => {
                        assert!(
                            error.contains(if path.starts_with("missing") {
                                "missing.material.json"
                            } else {
                                "UV mask"
                            }),
                            "{error}"
                        );
                        break;
                    }
                    Some(ReloadOutcome::Ready { .. }) => panic!("bad material candidate published"),
                    None => thread::sleep(Duration::from_millis(1)),
                }
            }
            assert_eq!(r.live.entries[&e].handle.key(), old_model);
            assert_eq!(r.live.material_handle(e).unwrap().key(), old_material);
            assert_eq!(r.live.material_state(e, &r.server), Some(AssetState::Ready));
            assert_eq!(r.registry.len(), old_registry);
        }
    }
    #[test]
    fn material_reload_waits_for_gpu_then_publishes_and_identity_enrichment_preserves_pose() {
        use engine_scene::MaterialReference;
        let f = Fixture::new();
        f.materials();
        let mut r = f.runtime();
        let mut live = Fixture::scene("a.glb");
        let e = live.entities()[0];
        live.try_set_material(
            e,
            Some(MaterialReference::new("green.material.json").unwrap()),
        )
        .unwrap();
        let mut pose = engine_core::ModelPose::new();
        pose.set_local(
            engine_core::ModelNodeSelector::SourceIndex(0),
            glam::Mat4::IDENTITY.to_cols_array_2d(),
        )
        .unwrap();
        live.try_set_model_pose(e, pose.clone()).unwrap();
        let shared_pose = live.model_pose_handle(e).unwrap().clone();
        let revision = live.asset_binding_revision();
        enrich_scene(&mut live, r.registry()).unwrap();
        assert!(std::sync::Arc::ptr_eq(
            &shared_pose,
            live.model_pose_handle(e).unwrap()
        ));
        assert_ne!(revision, live.asset_binding_revision());
        assert_eq!(live.model_pose(e), Some(&pose));
        assert!(live.material(e).unwrap().id().is_some());
        let mut sink = Sink::default();
        r.live.sync(&live, &mut r.server);
        complete(&mut r, &mut sink);
        r.refresh_live_materials(&live);
        let old = r.live.material_handle(e).unwrap().key();
        let mut next = Fixture::scene("b.glb");
        next.try_set_material(
            next.entities()[0],
            Some(MaterialReference::new("uv0.material.json").unwrap()),
        )
        .unwrap();
        let save = f.dir.join("valid.scene.json");
        save_scene(&save, &next).unwrap();
        r.begin_reload(f.root.clone(), save).unwrap();
        let end = Instant::now() + Duration::from_secs(3);
        while r.candidate.is_none() {
            assert!(Instant::now() < end);
            assert!(r.poll_reload().is_none());
            thread::sleep(Duration::from_millis(1));
        }
        r.server.commit(
            CommitBudget {
                bytes: 0,
                time: Duration::from_millis(20),
            },
            &mut sink,
        );
        assert!(r.poll_reload().is_none());
        assert_eq!(r.live.material_handle(e).unwrap().key(), old);
        complete(&mut r, &mut sink);
        let Some(ReloadOutcome::Ready { scene, .. }) = r.poll_reload() else {
            panic!("valid material candidate not published")
        };
        let e = scene.entities()[0];
        assert_eq!(scene.material(e).unwrap().as_str(), "uv0.material.json");
        assert_eq!(r.live.material_state(e, &r.server), Some(AssetState::Ready));
        assert_ne!(r.live.material_handle(e).unwrap().key(), old);
    }
    #[test]
    fn scene_readiness_tracks_current_binding_pose_material_and_failure_instead_of_stale_cache() {
        let f = Fixture::new();
        f.materials();
        let mut r = f.runtime();
        let mut scene = Fixture::scene("a.glb");
        let e = scene.entities()[0];
        assert!(!r.live.scene_ready(&scene, &r.server).unwrap());
        scene
            .try_set_material(
                e,
                Some(engine_scene::MaterialReference::new("green.material.json").unwrap()),
            )
            .unwrap();
        r.live.sync(&scene, &mut r.server);
        assert!(!r.live.scene_ready(&scene, &r.server).unwrap());
        let mut sink = Sink::default();
        complete(&mut r, &mut sink);
        r.refresh_live_poses(&scene);
        r.refresh_live_materials(&scene);
        assert!(r.live.scene_ready(&scene, &r.server).unwrap());
        let mut bad = engine_core::ModelPose::new();
        bad.set_local("missing_node", glam::Mat4::IDENTITY.to_cols_array_2d())
            .unwrap();
        scene.try_set_model_pose(e, bad).unwrap();
        assert!(!r.live.scene_ready(&scene, &r.server).unwrap());
        r.refresh_live_poses(&scene);
        assert!(r.live.scene_ready(&scene, &r.server).is_err());
        scene
            .try_set_model_pose(e, engine_core::ModelPose::new())
            .unwrap();
        r.refresh_live_poses(&scene);
        assert!(r.live.scene_ready(&scene, &r.server).unwrap());
        scene
            .try_set_material(
                e,
                Some(engine_scene::MaterialReference::new("missing.material.json").unwrap()),
            )
            .unwrap();
        assert!(!r.live.scene_ready(&scene, &r.server).unwrap());
        r.live.sync(&scene, &mut r.server);
        complete(&mut r, &mut sink);
        r.refresh_live_materials(&scene);
        assert!(r.live.scene_ready(&scene, &r.server).is_err());
        r.clear(&mut sink);
    }
}
