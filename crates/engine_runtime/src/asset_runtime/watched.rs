//! Frame-boundary publication, rebased on current game state, with isolated graphics.
use super::*;
use engine_assets::{AssetId, AssetKey, PrefabAsset, ReloadState};
use engine_scene::PrefabBlueprint;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    sync::Arc,
};

#[derive(Default)]
pub(super) struct WatchedWorld {
    pub(super) enabled: bool,
    registered: bool,
    inventory: Option<AssetScopeMonitor>,
    definitions: BTreeMap<AssetId, Definition>,
    candidate: Option<Attempt>,
    rejected: Option<Rejected>,
    blocked: Option<String>,
    refresh_definitions: BTreeSet<AssetId>,
}
struct Definition {
    handle: Handle<PrefabAsset>,
    applied: Option<[u8; 32]>,
}
#[derive(Clone, PartialEq, Eq)]
struct Stamp {
    definitions: Vec<(AssetId, [u8; 32])>,
    resources: Vec<(AssetKey, u64)>,
}
struct Attempt {
    stamp: Stamp,
    scope: AssetScope,
    leases: SceneLeases,
}
struct Rejected {
    stamp: Stamp,
    intent: [u8; 32],
    // Keep one bounded failed resource attempt observable. A newly introduced
    // resource's byte-only repair need not touch any working asset/definition.
    // These leases retain monitors, not the attempt's captured registry view.
    resources: SceneLeases,
}
impl WatchedWorld {
    pub(super) fn new(enabled: bool) -> Self {
        Self {
            enabled,
            ..Default::default()
        }
    }
    pub(super) fn candidate_reset(&mut self) {
        self.candidate = None;
    }
}
pub(crate) enum WatchedOutcome {
    Ready(Scene),
    Rejected(String),
}

// Hash persistent intent without allocating an unbounded serialized scene.
fn intent(scene: &Scene) -> Result<[u8; 32], String> {
    struct HashWriter {
        hash: Sha256,
        bytes: usize,
    }
    impl Write for HashWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if bytes.len() > engine_scene::MAX_SCENE_BYTES.saturating_sub(self.bytes) {
                return Err(std::io::Error::other(
                    "watched scene exceeds serialization limit",
                ));
            }
            self.hash.update(bytes);
            self.bytes += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut writer = HashWriter {
        hash: Sha256::new(),
        bytes: 0,
    };
    serde_json::to_writer(
        &mut writer,
        &scene.to_document().map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(writer.hash.finalize().into())
}
impl RuntimeAssets {
    #[cfg(all(
        test,
        feature = "asset-tools",
        feature = "playtest-headless",
        feature = "development-watch"
    ))]
    pub(crate) fn watched_rejection_for_test(&self) -> Option<Vec<(AssetKey, u64)>> {
        self.watched
            .rejected
            .as_ref()
            .map(|attempt| attempt.stamp.resources.clone())
    }
    pub(super) fn seed_saved_watching(&mut self, versions: Vec<(AssetId, [u8; 32])>) {
        self.watched = WatchedWorld::new(self.watched.enabled);
        if !self.watched.enabled {
            return;
        }
        for (id, version) in versions {
            let path_hint = self.registry.path(id).map_or_else(
                || format!("missing-{id}.prefab.json"),
                |p| p.as_str().to_owned(),
            );
            let handle = self.server.load(AssetRequest::Id { id, path_hint });
            self.watched.definitions.insert(
                id,
                Definition {
                    handle,
                    applied: Some(version),
                },
            );
            self.watched.refresh_definitions.insert(id);
        }
    }
    pub(crate) fn poll_watched(&mut self, scene: &Scene) -> Option<WatchedOutcome> {
        if !self.watched.enabled || self.reading.is_some() || self.candidate.is_some() {
            return None;
        }
        let result = self.prepare_watched(scene);
        match result {
            Err(error) => {
                self.watched.candidate = None;
                if self.watched.blocked.as_ref() == Some(&error) {
                    return None;
                }
                self.watched.blocked = Some(error.clone());
                Some(WatchedOutcome::Rejected(error))
            }
            Ok(value) => {
                self.watched.blocked = None;
                value
            }
        }
    }
    fn prepare_watched(&mut self, scene: &Scene) -> Result<Option<WatchedOutcome>, String> {
        if !self.watched.registered {
            self.server
                .register_prefab_loader(scene.component_registry().clone());
            self.watched.registered = true;
        }
        let ids = scene.prefab_assets().collect::<BTreeSet<_>>();
        if self
            .watched
            .inventory
            .as_ref()
            .is_none_or(AssetScopeMonitor::is_invalidated)
        {
            let scope = self.server.create_scope()?;
            for (id, definition) in &mut self.watched.definitions {
                if matches!(
                    self.server.state(&definition.handle),
                    Some(AssetState::Failed(_))
                ) && let Some(path) = scope.registry().path(*id)
                {
                    definition.handle = self.server.retry_failed(AssetRequest::Id {
                        id: *id,
                        path_hint: path.as_str().to_owned(),
                    });
                }
            }
            self.watched.inventory = Some(scope.monitor());
        }
        self.watched.definitions.retain(|id, _| ids.contains(id));
        for id in ids {
            self.watched
                .definitions
                .entry(id)
                .or_insert_with(|| Definition {
                    handle: self.server.load(AssetRequest::Id {
                        id,
                        path_hint: self.registry.path(id).map_or_else(
                            || format!("missing-{id}.prefab.json"),
                            |path| path.as_str().to_owned(),
                        ),
                    }),
                    applied: None,
                });
        }
        // A cached ordinary definition can predate a privately loaded save.
        // Wait for an admitted refresh instead of reverting the published base.
        for id in self.watched.refresh_definitions.clone() {
            let Some(definition) = self.watched.definitions.get(&id) else {
                self.watched.refresh_definitions.remove(&id);
                continue;
            };
            match self.server.state(&definition.handle) {
                Some(AssetState::Ready) => {}
                Some(AssetState::Failed(error)) => {
                    return Err(format!("saved watch handoff prefab {id}: {error}"));
                }
                _ => return Ok(None),
            }
            let version = self
                .server
                .with_ready(&definition.handle, |p| p.version())
                .ok_or("saved watch handoff payload missing")?;
            if definition.applied == Some(version) {
                self.watched.refresh_definitions.remove(&id);
                continue;
            }
            if self.server.reload_state(&definition.handle) == Some(ReloadState::Pending) {
                return Ok(None);
            }
            self.server.reload(&definition.handle)?;
            self.watched.refresh_definitions.remove(&id);
            return Ok(None);
        }
        if let Some(error) = self.server.development_watch_error() {
            return Err(format!("watched asset inventory: {error}"));
        }
        let mut prepared = Vec::<(AssetId, [u8; 32], Arc<PrefabBlueprint>)>::new();
        let unavailable = scene
            .unavailable_prefabs()
            .map(|(_, id, _)| id)
            .collect::<BTreeSet<_>>();
        for (id, definition) in &self.watched.definitions {
            match self.server.reload_state(&definition.handle) {
                Some(ReloadState::Pending) => {
                    if unavailable.contains(id) {
                        continue;
                    }
                    self.watched.candidate = None;
                    return Ok(None);
                }
                Some(ReloadState::Failed(error)) => {
                    if unavailable.contains(id) {
                        continue;
                    }
                    return Err(format!("watched prefab {id}: {error}"));
                }
                _ => {}
            }
            match self.server.state(&definition.handle) {
                Some(AssetState::Failed(error)) => {
                    if unavailable.contains(id) {
                        continue;
                    }
                    return Err(format!("watched prefab {id}: {error}"));
                }
                Some(AssetState::Ready) => {}
                _ => {
                    if unavailable.contains(id) {
                        continue;
                    }
                    self.watched.candidate = None;
                    return Ok(None);
                }
            }
            let (version, blueprint) = self
                .server
                .with_ready(&definition.handle, |p| (p.version(), p.shared_blueprint()))
                .ok_or("ready prefab payload missing")?;
            prepared.push((*id, version, blueprint));
        }
        let stamp = Stamp {
            definitions: prepared.iter().map(|(id, v, _)| (*id, *v)).collect(),
            resources: self.live.invalidation_tokens(),
        };
        let needs_update = prepared
            .iter()
            .any(|(id, v, _)| self.watched.definitions[id].applied != Some(*v))
            || stamp
                .resources
                .iter()
                .any(|(_, generation)| *generation != 0);
        if !needs_update {
            self.watched.candidate = None;
            self.watched.rejected = None;
            return Ok(None);
        }
        let fingerprint = intent(scene)?;
        if self.watched.rejected.as_ref().is_some_and(|rejected| {
            rejected.stamp == stamp
                && rejected.intent == fingerprint
                && rejected
                    .resources
                    .invalidation_tokens()
                    .iter()
                    .all(|(_, generation)| *generation == 0)
        }) {
            return Ok(None);
        }
        self.watched.rejected = None;
        if self
            .watched
            .candidate
            .as_ref()
            .is_some_and(|attempt| attempt.stamp != stamp || attempt.scope.is_invalidated())
        {
            self.watched.candidate = None;
        }
        if self.watched.candidate.is_none() {
            self.watched.candidate = Some(Attempt {
                stamp: stamp.clone(),
                scope: self.server.create_scope()?,
                leases: SceneLeases {
                    pose_limit: self.pose_limit,
                    scoped_live: true,
                    ..Default::default()
                },
            });
        }
        // Rebuild from the live scene on EVERY pending poll. No stale game
        // values, transient components, handles or hierarchy edits are restored.
        let attempt = self.watched.candidate.as_mut().unwrap();
        let staged = (|| {
            let mut staged = scene.resource_candidate();
            for (_, _, blueprint) in &prepared {
                staged
                    .update_prefab_instances(blueprint)
                    .map_err(|e| e.to_string())?;
            }
            enrich_scene(&mut staged, attempt.scope.registry()).map_err(|e| e.to_string())?;
            attempt
                .leases
                .sync_scoped(&staged, &mut self.server, &attempt.scope)?;
            if !attempt.leases.all_ready(&self.server)? {
                return Ok(None);
            }
            attempt
                .leases
                .refresh_poses(&staged, &self.server, true)
                .map_err(|error| format!("model pose: {error}"))?;
            attempt
                .leases
                .refresh_materials(&staged, &self.server, true)?;
            if !attempt.leases.meshes.refresh(
                &mut staged,
                &self.server,
                true,
                &mut self.mesh_work,
            )? {
                return Ok(None);
            }
            if !attempt.leases.scene_ready(&staged, &self.server)? {
                return Ok(None);
            }
            Ok::<_, String>(Some(staged))
        })();
        match staged {
            Err(error) => {
                let attempt = self.watched.candidate.take().unwrap();
                self.watched.rejected = Some(Rejected {
                    stamp,
                    intent: fingerprint,
                    resources: attempt.leases,
                });
                Ok(Some(WatchedOutcome::Rejected(error)))
            }
            Ok(None) => Ok(None),
            Ok(Some(staged)) => {
                let attempt = self.watched.candidate.take().unwrap();
                self.server.adopt_scope_registry(&attempt.scope)?;
                self.registry = attempt.scope.registry().clone();
                self.live = attempt.leases;
                for (id, version, _) in prepared {
                    self.watched.definitions.get_mut(&id).unwrap().applied = Some(version);
                }
                self.watched.rejected = None;
                Ok(Some(WatchedOutcome::Ready(staged)))
            }
        }
    }
}
