//! Strong model leases for collision-only references and immutable cooked data.
use engine_assets::{
    AssetKey, AssetRequest, AssetScope, AssetScopeMonitor, AssetServer, AssetState, Handle,
    StaticModel,
};
use engine_physics::{MeshPreparationBudget, PreparedMeshCollider};
use engine_scene::{ColliderShape, Entity, MeshColliderReference, MeshColliderSelection, Scene};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::{Arc, Mutex},
};
mod work;
use engine_scene::BodyKind;
#[cfg(all(
    test,
    feature = "asset-tools",
    feature = "resource-churn",
    feature = "playtest-headless"
))]
pub(crate) use work::CompletionGate;
pub(crate) use work::MeshWork;

#[derive(Clone, PartialEq, Eq)]
struct WorkKey {
    source: CacheKey,
    world: [[u32; 4]; 4],
    body: u8,
}
#[derive(Clone)]
struct PendingWork {
    key: WorkKey,
    ticket: work::Ticket,
}

type CacheKey = (AssetKey, u64, u64, MeshColliderSelection);
type PreparedCache = BTreeMap<CacheKey, Result<Arc<PreparedMeshCollider>, String>>;
pub(crate) type MeshBinding = (MeshColliderReference, Arc<PreparedMeshCollider>);
const SOURCE_BUFFER_LIMIT: usize = 64 * 1024 * 1024;
#[derive(Clone)]
struct Lease {
    reference: MeshColliderReference,
    handle: Handle<StaticModel>,
    monitor: Option<AssetScopeMonitor>,
    error: Option<String>,
}
#[derive(Default)]
pub(crate) struct MeshLeases {
    entries: HashMap<Entity, Lease>,
    cache: Mutex<PreparedCache>,
    budget: MeshPreparationBudget,
    pending: Option<PendingWork>,
    warm: HashMap<Entity, Arc<engine_physics::PreparedMeshGeometry>>,
    completed_warm: Option<Arc<engine_physics::PreparedMeshGeometry>>,
    failed: Option<(WorkKey, String)>,
}
fn reference(scene: &Scene, e: Entity) -> Option<MeshColliderReference> {
    match scene.collider_shape(e) {
        Some(ColliderShape::CookedMesh { source }) => Some(source),
        _ => None,
    }
}
fn mesh_references(scene: &Scene) -> impl Iterator<Item = (Entity, &MeshColliderReference)> {
    scene
        .components_in_slot_order::<ColliderShape>()
        .into_iter()
        .filter_map(|(entity, shape)| match shape {
            ColliderShape::CookedMesh { source } => Some((entity, source)),
            _ => None,
        })
}
impl MeshLeases {
    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    #[cfg(all(
        test,
        feature = "asset-tools",
        feature = "resource-churn",
        feature = "playtest-headless"
    ))]
    pub(crate) fn preparation_budget_for_test(&self) -> MeshPreparationBudget {
        self.budget.clone()
    }
    pub(crate) fn rebase(&self, live: &Self) -> Result<Self, String> {
        let mut entries = self.entries.clone();
        entries.extend(live.entries.clone());
        let mut cache = self
            .cache
            .lock()
            .map_err(|_| "mesh preparation cache is unavailable")?
            .clone();
        cache.retain(|_, result| match result {
            Ok(data) => data.uses_preparation_budget(&live.budget),
            Err(_) => true,
        });
        cache.extend(
            live.cache
                .lock()
                .map_err(|_| "mesh preparation cache is unavailable")?
                .clone(),
        );
        Ok(Self {
            entries,
            cache: Mutex::new(cache),
            budget: live.budget.clone(),
            pending: self.pending.clone(),
            completed_warm: self.completed_warm.clone(),
            warm: {
                let mut warm = if self.budget.same_owner(&live.budget) {
                    self.warm.clone()
                } else {
                    HashMap::new()
                };
                warm.extend(live.warm.clone());
                warm
            },
            failed: self.failed.clone(),
        })
    }
    pub fn needs_sync(&self, scene: &Scene) -> bool {
        mesh_references(scene).any(|(e, r)| self.entries.get(&e).is_none_or(|l| &l.reference != r))
    }
    pub fn sync(
        &mut self,
        scene: &Scene,
        server: &mut AssetServer,
        retry: bool,
        scope: Option<&AssetScope>,
        live: bool,
    ) -> Result<(), String> {
        self.entries.retain(|e, _| reference(scene, *e).is_some());
        let monitor = scope.map(AssetScope::monitor);
        let reusable = if live {
            self.entries
                .values()
                .filter(|l| l.monitor.as_ref().is_none_or(|m| !m.is_invalidated()))
                .map(|l| {
                    (
                        (l.reference.id(), l.reference.as_str().to_owned()),
                        (l.handle.clone(), l.monitor.clone()),
                    )
                })
                .collect::<HashMap<_, _>>()
        } else {
            HashMap::new()
        };
        for (e, reference) in mesh_references(scene) {
            if self.entries.get(&e).is_some_and(|l| {
                &l.reference == reference && (scope.is_none() || live || l.monitor == monitor)
            }) {
                continue;
            }
            let request = match reference.id() {
                Some(id) => AssetRequest::Id {
                    id,
                    path_hint: reference.as_str().into(),
                },
                None => reference.as_str().into(),
            };
            let (handle, selected) = if let Some(existing) =
                reusable.get(&(reference.id(), reference.as_str().to_owned()))
            {
                existing.clone()
            } else if let Some(scope) = scope {
                (server.load_scoped(scope, request)?, monitor.clone())
            } else {
                (
                    if retry {
                        server.retry_failed(request)
                    } else {
                        server.load(request)
                    },
                    None,
                )
            };
            self.entries.insert(
                e,
                Lease {
                    reference: reference.clone(),
                    handle,
                    monitor: selected,
                    error: None,
                },
            );
        }
        Ok(())
    }
    pub fn invalidation_tokens(&self) -> Vec<(AssetKey, u64)> {
        self.entries
            .values()
            .filter_map(|l| {
                l.monitor
                    .as_ref()
                    .map(|m| (l.handle.key(), m.invalidation_generation()))
            })
            .collect()
    }
    pub fn all_loaded(&self, server: &AssetServer) -> Result<bool, String> {
        let mut ready = true;
        for l in self.entries.values() {
            match server.state(&l.handle) {
                Some(AssetState::Ready) => {}
                Some(AssetState::Failed(e)) => {
                    return Err(format!("mesh {}: {e}", l.reference.as_str()));
                }
                _ => ready = false,
            }
        }
        Ok(ready)
    }
    pub fn ready(&self, scene: &Scene, server: &AssetServer) -> Result<bool, String> {
        let mut ready = true;
        for (e, reference) in mesh_references(scene) {
            let Some(l) = self.entries.get(&e).filter(|l| &l.reference == reference) else {
                ready = false;
                continue;
            };
            if let Some(error) = &l.error {
                return Err(format!("mesh {}: {error}", l.reference.as_str()));
            }
            match server.state(&l.handle) {
                Some(AssetState::Ready) => {}
                Some(AssetState::Failed(error)) => {
                    return Err(format!("mesh {}: {error}", l.reference.as_str()));
                }
                _ => ready = false,
            }
            if reference.geometry().is_none() {
                ready = false
            }
        }
        Ok(ready)
    }
    pub fn prepared(
        &self,
        source: &MeshColliderReference,
        server: &AssetServer,
    ) -> Option<MeshBinding> {
        let l = self.entries.values().find(|l| {
            l.reference.selection() == source.selection()
                && l.error.is_none()
                && match source.id() {
                    Some(id) => l.reference.id() == Some(id),
                    None => l.reference.as_str() == source.as_str(),
                }
        })?;
        let layout = server.with_ready(&l.handle, |m| m.graph.layout_id())?;
        self.cache
            .lock()
            .ok()?
            .get(&(
                l.handle.key(),
                server.ready_revision(&l.handle)?,
                layout,
                source.selection().clone(),
            ))?
            .as_ref()
            .ok()
            .cloned()
            .map(|data| (l.reference.clone(), data))
    }
    fn cached(
        cache: &Mutex<PreparedCache>,
        handle: &Handle<StaticModel>,
        selection: &MeshColliderSelection,
        server: &AssetServer,
        budget: &MeshPreparationBudget,
    ) -> Result<Arc<PreparedMeshCollider>, String> {
        let layout = server
            .with_ready(handle, |m| m.graph.layout_id())
            .ok_or("mesh resource is not ready")?;
        let key = (
            handle.key(),
            server
                .ready_revision(handle)
                .ok_or("mesh CPU revision is not ready")?,
            layout,
            selection.clone(),
        );
        let mut cache = cache
            .lock()
            .map_err(|_| "mesh preparation cache is unavailable")?;
        if let Some(result) = cache.get(&key) {
            return result.clone();
        }
        let prepared = server
            .with_ready(handle, |m| {
                PreparedMeshCollider::from_model_with_budget(m, selection, budget.clone())
                    .map(Arc::new)
                    .map_err(|e| e.to_string())
            })
            .ok_or("mesh resource disappeared before preparation")?;
        if let Ok(data) = &prepared {
            let used = cache
                .values()
                .filter_map(|v| v.as_ref().ok())
                .map(|v| v.source_bytes())
                .sum::<usize>();
            if data.source_bytes() > SOURCE_BUFFER_LIMIT.saturating_sub(used) {
                return Err("mesh preparation source buffers exceed64MiB budget".into());
            }
        }
        cache.insert(key, prepared.clone());
        prepared
    }
    pub fn prepare_ready(
        &self,
        handle: &Handle<StaticModel>,
        selection: &MeshColliderSelection,
        server: &AssetServer,
    ) -> Result<Arc<PreparedMeshCollider>, String> {
        Self::cached(&self.cache, handle, selection, server, &self.budget)
    }
    fn collect_preparation(
        &mut self,
    ) -> Result<Option<Arc<engine_physics::PreparedMeshGeometry>>, String> {
        let Some(result) = self
            .pending
            .as_ref()
            .and_then(|pending| pending.ticket.take())
        else {
            return Ok(None);
        };
        let pending = self.pending.take().expect("completed preparation");
        match result {
            Ok(done) => {
                tracing::trace!(worker=?done.worker,"cold mesh preparation completed");
                let mut cache = self
                    .cache
                    .lock()
                    .map_err(|_| "mesh preparation cache unavailable")?;
                let used = cache
                    .values()
                    .filter_map(|v| v.as_ref().ok())
                    .map(|v| v.source_bytes())
                    .sum::<usize>();
                if !cache.contains_key(&pending.key.source)
                    && done.source.source_bytes() > SOURCE_BUFFER_LIMIT.saturating_sub(used)
                {
                    self.failed = Some((
                        pending.key,
                        "mesh preparation source buffers exceed64MiB budget".into(),
                    ));
                } else {
                    cache.insert(pending.key.source, Ok(done.source));
                    self.failed = None;
                    self.completed_warm = Some(done.warm.clone());
                    return Ok(Some(done.warm));
                }
            }
            Err(error) => self.failed = Some((pending.key, error)),
        }
        Ok(None)
    }
    fn prepare_async(
        &mut self,
        handle: &Handle<StaticModel>,
        selection: &MeshColliderSelection,
        server: &AssetServer,
        work: &mut MeshWork,
        pose: ([[f32; 4]; 4], BodyKind),
    ) -> Result<
        Option<(
            Arc<PreparedMeshCollider>,
            engine_physics::PreparedMeshGeometry,
        )>,
        String,
    > {
        let (world, body) = pose;
        let layout = server
            .with_ready(handle, |model| model.graph.layout_id())
            .ok_or("mesh resource is not ready")?;
        let source = (
            handle.key(),
            server
                .ready_revision(handle)
                .ok_or("mesh CPU revision is not ready")?,
            layout,
            selection.clone(),
        );
        let key = WorkKey {
            source: source.clone(),
            world: world.map(|column| column.map(f32::to_bits)),
            body: match body {
                BodyKind::Static => 0,
                BodyKind::Dynamic => 1,
                BodyKind::KinematicPosition => 2,
            },
        };
        if let Some((failed, error)) = &self.failed
            && *failed == key
        {
            return Err(error.clone());
        }
        let cached = self
            .cache
            .lock()
            .map_err(|_| "mesh preparation cache unavailable")?
            .get(&source)
            .cloned();
        let data = match cached {
            Some(data) => Some(data?),
            None => None,
        };
        if let Some(data) = &data
            && let Some(warm) = data
                .try_prepare_cached(world, body)
                .map_err(|e| e.to_string())?
        {
            return Ok(Some((data.clone(), warm)));
        }
        if self.pending.is_some() {
            return Ok(None);
        }
        let input = match data {
            Some(data) => work::Input::Prepared(data),
            None => {
                let Some(model) = server.ready_snapshot(handle)? else {
                    return Ok(None);
                };
                work::Input::Model(model, selection.clone(), self.budget.clone())
            }
        };
        if let Some(ticket) = work.submit(input, world, body)? {
            self.pending = Some(PendingWork { key, ticket });
        }
        Ok(None)
    }
    pub fn refresh(
        &mut self,
        scene: &mut Scene,
        server: &AssetServer,
        strict: bool,
        work: &mut MeshWork,
    ) -> Result<bool, String> {
        self.warm.retain(|e, _| reference(scene, *e).is_some());
        let planned = self
            .entries
            .iter()
            .filter_map(|(e, lease)| {
                let source = reference(scene, *e).filter(|r| *r == lease.reference)?;
                let layout = server.with_ready(&lease.handle, |m| m.graph.layout_id())?;
                Some((
                    lease.handle.key(),
                    server.ready_revision(&lease.handle)?,
                    layout,
                    source.selection().clone(),
                ))
            })
            .collect::<BTreeSet<_>>();
        if self
            .pending
            .as_ref()
            .is_some_and(|p| !planned.contains(&p.key.source))
        {
            self.pending = None;
        }
        // Collect once per owner pass. A fast worker must not feed several new
        // variants through this loop before their entities receive strong
        // ownership: the four-entry source cache could evict an unbound result.
        // Keep the genuine completed geometry alive through every entity visit.
        let _completed_warm = self.collect_preparation()?;
        self.cache
            .lock()
            .map_err(|_| "mesh preparation cache unavailable")?
            .retain(|key, _| planned.contains(key));
        let mut ready = true;
        let mut failure = None;
        for e in scene.entities() {
            let Some(lease) = self.entries.get(&e).cloned() else {
                continue;
            };
            let Some(source) = reference(scene, e).filter(|r| *r == lease.reference) else {
                continue;
            };
            if server.state(&lease.handle) != Some(AssetState::Ready) {
                ready = false;
                continue;
            }
            let world = scene
                .world_matrix(e)
                .ok_or("mesh entity world transform is absent")?;
            let body = scene.rigid_body(e).map_or(BodyKind::Static, |b| b.kind);
            let result = self
                .prepare_async(
                    &lease.handle,
                    source.selection(),
                    server,
                    work,
                    (world, body),
                )
                .and_then(|prepared| {
                    let Some((data, warm)) = prepared else {
                        return Ok(false);
                    };
                    self.warm.insert(e, Arc::new(warm));
                    let geometry: Arc<dyn engine_scene::MeshColliderGeometry> = data;
                    if source.resolved_identity() != Arc::as_ptr(&geometry).cast::<()>() as usize {
                        scene
                            .try_set_resolved_mesh_collider(e, source, geometry)
                            .map_err(|e| e.to_string())?;
                    }
                    Ok(true)
                });
            let lease = self
                .entries
                .get_mut(&e)
                .expect("lease retained during preparation");
            match result {
                Ok(done) => {
                    lease.error = None;
                    ready &= done;
                }
                Err(error) => {
                    if lease.error.as_ref() != Some(&error) && !strict {
                        tracing::warn!(?e,%error,"mesh collider binding rejected");
                    }
                    lease.error = Some(error.clone());
                    failure.get_or_insert(error);
                    ready = false;
                }
            }
        }
        if strict && let Some(error) = failure {
            return Err(error);
        }
        if ready && scene.mesh_colliders_resolved() {
            scene
                .require_resolved_mesh_colliders()
                .map_err(|e| e.to_string())?;
        } else {
            ready = false;
        }
        Ok(ready)
    }
    pub(crate) fn work_ready(&self) -> bool {
        self.pending
            .as_ref()
            .is_none_or(|pending| pending.ticket.ready())
    }
    pub fn clear(&mut self) {
        self.pending = None;
        self.failed = None;
        self.warm.clear();
        self.completed_warm = None;
        self.entries.clear();
        self.cache
            .get_mut()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
    }
}
