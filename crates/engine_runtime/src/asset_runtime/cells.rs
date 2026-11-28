use super::{RuntimeAssets, saved::SavedAssets};
use engine_assets::{AssetServer, AssetState, Decoded, Handle};
use engine_scene::{CellTransition, DecodedCellFile, Scene, SceneDocument, WorldCellFile};
use std::sync::Arc;

/// Identifying by document allocation also invalidates a pending attempt when
/// a save or whole-world reload replaces a different cell at the same coordinate.
pub(super) struct PendingCell {
    document: Arc<SceneDocument>,
    assets: Result<SavedAssets, String>,
    publication_error: Option<String>,
}

pub(super) struct PendingFile {
    source: Arc<WorldCellFile>,
    handle: Handle<Arc<DecodedCellFile>>,
    scope: engine_assets::AssetScope,
}
pub(super) fn register_file_loader(server: &mut AssetServer) {
    let budget = server.decoded_byte_limit();
    server.register_loader::<Arc<DecodedCellFile>>(move |context| {
        // JSON trees retain node storage in addition to their wire bytes.
        // Apply the conservative expansion allowance before parsing or reading.
        let limit = engine_scene::MAX_SCENE_BYTES.min(budget / 64);
        let bytes = context.read_dependency(context.path.as_str(), limit as u64)?;
        let decoded = DecodedCellFile::decode(&bytes).map_err(|e| e.to_string())?;
        Ok(Decoded::new(Arc::new(decoded), bytes.len() * 64, 0))
    });
}
impl RuntimeAssets {
    pub(crate) fn stream_cells(
        &mut self,
        scene: &mut Scene,
        position: [f32; 3],
        publish: bool,
        strict: bool,
    ) -> Result<bool, String> {
        let position = [position[0], position[2]];
        let result = self.poll_cell(scene, position, publish, strict);
        match result {
            Ok(ready) => {
                self.cell_error = None;
                Ok(ready)
            }
            Err(error) if strict => Err(error),
            Err(error) => {
                if self.cell_error.as_ref() != Some(&error) {
                    tracing::warn!(%error,"world cell rejected; resident neighborhood preserved");
                    self.cell_error = Some(error);
                }
                Ok(true)
            }
        }
    }
    fn read_cell_file(
        &mut self,
        source: &Arc<WorldCellFile>,
    ) -> Result<Option<Arc<DecodedCellFile>>, String> {
        if self
            .cell_file
            .as_ref()
            .is_none_or(|f| !Arc::ptr_eq(source, &f.source) || f.scope.is_invalidated())
        {
            self.cell_file = None;
            self.cell = None;
            let scope = self.server.create_scope()?;
            let handle = self
                .server
                .load_scoped::<Arc<DecodedCellFile>>(&scope, source.path.as_str())?;
            self.cell_file = Some(PendingFile {
                source: source.clone(),
                scope,
                handle,
            });
        }
        let handle = &self.cell_file.as_ref().expect("requested").handle;
        match self.server.state(handle) {
            Some(AssetState::Failed(reason)) => {
                Err(format!("district file {}: {reason}", source.path))
            }
            Some(AssetState::Ready) => self
                .server
                .with_ready(handle, Arc::clone)
                .map(Some)
                .ok_or_else(|| "ready district file is missing".to_owned()),
            _ => Ok(None),
        }
    }
    fn poll_cell(
        &mut self,
        scene: &mut Scene,
        position: [f32; 2],
        publish: bool,
        strict: bool,
    ) -> Result<bool, String> {
        let transition = scene
            .world_cells()
            .map(|s| s.next_transition(position))
            .transpose()
            .map_err(|e| e.to_string())?
            .flatten();
        let mut decoded_file = None;
        let blueprints = match transition {
            Some(CellTransition::Loaded(grid)) => {
                // A full-world replacement owns its own immutable scope.
                if self.reload_pending() {
                    self.cell_file = None;
                    self.cell = None;
                    return Ok(true);
                }
                let catalog = scene.world_cells().expect("selected catalog");
                let current = catalog.grid_at(position).map_err(|e| e.to_string())?;
                let allow_movement = publish && !strict && grid != current;
                let document = if let Some(source) = catalog.pending_file(grid) {
                    let Some(decoded) = self.read_cell_file(source)? else {
                        return Ok(allow_movement);
                    };
                    let doc = decoded
                        .checked_document(source)
                        .map_err(|e| e.to_string())?;
                    decoded_file = Some(decoded);
                    doc
                } else {
                    self.cell_file = None;
                    catalog
                        .dormant_document(grid)
                        .expect("selected dormant cell")
                        .clone()
                };
                if self.cell.as_ref().is_none_or(|p| {
                    !Arc::ptr_eq(&document, &p.document)
                        || p.assets.as_ref().is_ok_and(SavedAssets::invalidated)
                }) {
                    self.cell = Some(PendingCell {
                        document: document.clone(),
                        publication_error: None,
                        assets: self.begin_saved_assets(&document, Arc::new(self.registry.clone())),
                    });
                }
                let attempt = self.cell.as_ref().expect("requested");
                if let Some(error) = &attempt.publication_error {
                    return Err(error.clone());
                }
                let attempt = attempt.assets.as_ref().map_err(Clone::clone)?;
                let Some(definitions) = self.saved_blueprints(attempt)? else {
                    // Keep ordinary movement running while a neighboring cell prefetches.
                    // The controller waits before entering a cell without ready collision.
                    return Ok(allow_movement);
                };
                definitions
            }
            Some(CellTransition::Unloaded(_)) => {
                self.cell_file = None;
                self.cell = None;
                Default::default()
            }
            None => {
                self.cell_file = None;
                self.cell = None;
                return Ok(true);
            }
        };
        if publish {
            let prepare = |candidate: &mut Scene| {
                super::enrich_scene(candidate, &self.registry)
                    .map_err(|e| engine_scene::SceneDataError::Invalid(e.to_string()))
            };
            let result = match decoded_file {
                Some(decoded) => {
                    scene.publish_world_cell_file(position, &decoded, &blueprints, prepare)
                }
                None => scene
                    .advance_world_cells_with(position, &blueprints, prepare)
                    .map(|_| ()),
            };
            if let Err(error) = result {
                let reason = error.to_string();
                if let Some(attempt) = &mut self.cell {
                    attempt.publication_error = Some(reason.clone());
                }
                return Err(reason);
            }
            self.cell_file = None;
            self.cell = None;
            self.live.sync(scene, &mut self.server);
        }
        Ok(true)
    }
}
