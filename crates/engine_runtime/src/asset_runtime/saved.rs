//! Private immutable prefab/resource attempts for whole saved-session publication.
use super::*;
use engine_assets::{AssetId, PrefabAsset};
use engine_scene::{PrefabBlueprint, SceneDocument};
use std::{collections::BTreeMap, sync::Arc};

pub(crate) struct SavedAssets {
    scope: AssetScope,
    definitions: BTreeMap<AssetId, Handle<PrefabAsset>>,
    leases: Option<SceneLeases>,
}
impl SavedAssets {
    pub(crate) fn invalidated(&self) -> bool {
        self.scope.is_invalidated()
    }
}
impl RuntimeAssets {
    #[cfg(test)]
    pub(crate) fn enable_saved_watch_for_test(&mut self) {
        self.watched = watched::WatchedWorld::new(true);
        self.live.scoped_live = true;
    }
    pub(crate) fn reload_pending(&self) -> bool {
        self.reading.is_some() || self.candidate.is_some()
    }
    pub(crate) fn begin_saved_assets(
        &mut self,
        document: &SceneDocument,
        registry: Arc<AssetRegistry>,
    ) -> Result<SavedAssets, String> {
        if self.reload_pending() {
            return Err("developer scene reload is pending".into());
        }
        if document.prefabs.len() > 1024 {
            return Err("prefab instance limit exceeded".into());
        }
        let scope = self.server.create_scope_with_registry(registry)?;
        let mut definitions = BTreeMap::new();
        for record in &document.prefabs {
            if definitions.contains_key(&record.asset) {
                continue;
            }
            let id = record.asset;
            let path_hint = scope.registry().path(id).map_or_else(
                || format!("missing-{id}.prefab.json"),
                |p| p.as_str().to_owned(),
            );
            let handle = self
                .server
                .load_scoped::<PrefabAsset>(&scope, AssetRequest::Id { id, path_hint })?;
            definitions.insert(id, handle);
        }
        Ok(SavedAssets {
            scope,
            definitions,
            leases: None,
        })
    }
    pub(crate) fn saved_blueprints(
        &self,
        attempt: &SavedAssets,
    ) -> Result<Option<BTreeMap<AssetId, Arc<PrefabBlueprint>>>, String> {
        if attempt.scope.is_invalidated() {
            return Err("saved prefab/resource scope was invalidated".into());
        }
        let mut blueprints = BTreeMap::new();
        for (id, handle) in &attempt.definitions {
            match self.server.state(handle) {
                Some(AssetState::Ready) => {}
                Some(AssetState::Failed(error)) => {
                    return Err(format!("saved prefab {id}: {error}"));
                }
                _ => return Ok(None),
            }
            let blueprint = self
                .server
                .with_ready(handle, |p| p.shared_blueprint())
                .ok_or("ready saved prefab missing")?;
            blueprints.insert(*id, blueprint);
        }
        Ok(Some(blueprints))
    }
    pub(crate) fn bind_saved_assets(
        &mut self,
        attempt: &mut SavedAssets,
        scene: &mut Scene,
    ) -> Result<(), String> {
        if scene
            .prefab_assets()
            .any(|id| !attempt.definitions.contains_key(&id))
        {
            return Err("game load hook introduced an unpinned prefab source".into());
        }
        enrich_scene(scene, attempt.scope.registry()).map_err(|e| e.to_string())?;
        let mut leases = SceneLeases {
            pose_limit: self.pose_limit,
            scoped_live: self.watched.enabled,
            ..Default::default()
        };
        leases.sync_scoped(scene, &mut self.server, &attempt.scope)?;
        attempt.leases = Some(leases);
        Ok(())
    }
    pub(crate) fn saved_assets_ready(
        &mut self,
        attempt: &mut SavedAssets,
        scene: &mut Scene,
    ) -> Result<bool, String> {
        if attempt.scope.is_invalidated() {
            return Err("saved resource scope was invalidated".into());
        }
        let leases = attempt
            .leases
            .as_mut()
            .ok_or("saved resources are not bound")?;
        let ready = leases.all_ready(&self.server)?;
        if ready {
            leases
                .refresh_poses(scene, &self.server, true)
                .map_err(|e| format!("saved model pose: {e}"))?;
            leases
                .refresh_materials(scene, &self.server, true)
                .map_err(|e| format!("saved material: {e}"))?;
            return leases
                .meshes
                .refresh(scene, &self.server, true, &mut self.mesh_work);
        }
        Ok(ready)
    }
    pub(crate) fn publish_saved_assets(&mut self, attempt: SavedAssets) -> Result<(), String> {
        let versions = attempt
            .definitions
            .iter()
            .map(|(id, handle)| {
                self.server
                    .with_ready(handle, |p| (*id, p.version()))
                    .ok_or_else(|| "saved prefab disappeared before publication".to_owned())
            })
            .collect::<Result<Vec<_>, _>>()?;
        let leases = attempt.leases.ok_or("saved resources were not prepared")?;
        // The final fallible operation precedes all active state replacement.
        self.server.adopt_scope_registry(&attempt.scope)?;
        self.registry = attempt.scope.registry().clone();
        self.live = leases;
        self.seed_saved_watching(versions);
        Ok(())
    }
}
