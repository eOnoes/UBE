use super::*;
use crate::EngineApplication;
use crate::asset_runtime::{ResourceAttempt, RuntimeAssets};
use crate::gameplay_context::invalid;
use engine_assets::{AssetId, AssetRequest, AssetScope, AssetState, Handle, PrefabAsset};
use engine_scene::{EntityRef, PrefabEditSnapshot};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct PrefabEditor {
    palette: Vec<(String, AssetId)>,
    index: usize,
    filter: String,
    matching: Vec<usize>,
    pending: Option<Pending>,
}

enum Prepared {
    Present(Entity),
    Removed(Arc<PrefabEditSnapshot>),
}
enum Operation {
    Place {
        world: Transform,
        district: Option<EntityRef>,
    },
    Restore(Arc<PrefabEditSnapshot>),
    Remove(Arc<PrefabEditSnapshot>),
}
struct Pending {
    operation: Operation,
    definition: Option<(AssetScope, Handle<PrefabAsset>)>,
    resources: Option<Box<ResourceAttempt>>,
    history: Option<HistoryStep>,
}

impl PrefabEditor {
    pub(super) fn browsing(&self) -> bool {
        !self.palette.is_empty()
    }
    fn filter_paths(&mut self) {
        let query = self.filter.to_lowercase();
        self.matching = self
            .palette
            .iter()
            .enumerate()
            .filter(|(_, (path, _))| query.is_empty() || path.to_lowercase().contains(&query))
            .map(|(i, _)| i)
            .collect();
        self.index = 0;
    }
    pub(super) fn active(&self) -> bool {
        self.browsing() || self.pending.is_some()
    }
    pub(super) fn draw(&self, context: &egui::Context) -> bool {
        if !self.active() {
            return false;
        }
        egui::Window::new("Prefab palette")
            .default_pos(egui::pos2(12., 12.))
            .show(context, |ui| {
                if self.browsing() {
                    ui.label(format!("Filter   {}", self.filter));
                    if self.matching.is_empty() {
                        ui.label("No matching prefabs");
                    } else {
                        let first = self.index / 8 * 8;
                        for (i, &row) in self.matching.iter().enumerate().skip(first).take(8) {
                            let path = &self.palette[row].0;
                            if i == self.index {
                                ui.strong(format!("> {path}"));
                            } else {
                                ui.label(path);
                            }
                        }
                        ui.label(format!(
                            "{} of {} matches",
                            self.index + 1,
                            self.matching.len()
                        ));
                    }
                    ui.label(
                        "Type to filter | Tab or arrows to browse | Enter to place | Esc to close",
                    );
                    ui.label(
                        "Places at the selected pivot, or at the player when selection is empty.",
                    );
                } else {
                    ui.label("Preparing prefab resources | Esc to cancel");
                }
            });
        true
    }
}

impl DebugInspector {
    pub(crate) fn prefab_filter_text(&mut self, text: &str) {
        if self.prefabs.browsing()
            && !text.is_empty()
            && !text.chars().any(char::is_control)
            && self.prefabs.filter.len().saturating_add(text.len()) <= 256
        {
            self.prefabs.filter.push_str(text);
            self.prefabs.filter_paths();
        }
    }
    pub(crate) fn prefabs_active(&self) -> bool {
        self.prefabs.active()
    }
    pub(crate) fn has_prefab_history(&self, step: HistoryStep) -> bool {
        self.history.prefab_step(step).is_some()
    }
}

impl EngineApplication {
    pub(crate) fn editor_prefab_command(&mut self, command: DebugCommand) {
        if let Err(e) = self.begin_editor_prefab(command) {
            self.debug.prefabs = Default::default();
            self.debug.set_status(e);
        }
    }
    fn begin_editor_prefab(&mut self, command: DebugCommand) -> Result<(), String> {
        let editor = &mut self.debug.prefabs;
        match command {
            DebugCommand::ClosePrefab => {
                *editor = Default::default();
                self.debug.set_status("Prefab action canceled");
                return Ok(());
            }
            DebugCommand::ErasePrefabFilter => {
                editor.filter.pop();
                editor.filter_paths();
                return Ok(());
            }
            DebugCommand::NextPrefab(back) => {
                let n = editor.matching.len();
                if n > 0 {
                    editor.index = (editor.index + if back { n - 1 } else { 1 }) % n;
                }
                return Ok(());
            }
            DebugCommand::PrefabPalette => {
                editor.palette = self
                    .assets
                    .registry()
                    .registered_assets()
                    .filter(|(_, m)| m.importer == "prefab")
                    .map(|(path, m)| (path.to_owned(), m.id))
                    .collect();
                editor.filter.clear();
                editor.filter_paths();
                self.debug.pending_pick = None;
                if editor.palette.is_empty() {
                    return Err("No registered prefabs in this asset root".into());
                }
                return Ok(());
            }
            _ => {}
        }
        if self.assets.reload_pending() || self.saves.as_ref().is_some_and(|s| s.loading()) {
            return Err("Wait for the scene load to finish".into());
        }
        let scene = self.simulation.as_ref().ok_or("Scene unavailable")?.scene();
        let mut history = None;
        let (operation, source) = match command {
            DebugCommand::PlacePrefab => {
                let Some(&row) = editor.matching.get(editor.index) else {
                    return Ok(());
                };
                let id = editor.palette[row].1;
                let pos = self
                    .debug
                    .selected
                    .last()
                    .and_then(|r| r.resolved(scene))
                    .and_then(|e| scene.world_matrix(e))
                    .map(|m| [m[3][0], m[3][1], m[3][2]])
                    .unwrap_or_else(|| self.camera_controller.position());
                let world = Transform::default().with_translation(pos);
                let district = placement(scene, world)?.0;
                (Operation::Place { world, district }, Some(id))
            }
            DebugCommand::RemovePrefab => {
                if self.debug.selected.len() != 1 {
                    return Err("Select one prefab to remove".into());
                }
                let anchor = self.debug.selected[0]
                    .resolved(scene)
                    .and_then(|e| scene.prefab_anchor(e))
                    .ok_or("Select a prefab anchor or member")?;
                let snapshot = scene
                    .capture_prefab_edit(anchor)
                    .map_err(|e| e.to_string())?;
                (Operation::Remove(Arc::new(snapshot)), None)
            }
            DebugCommand::History(step) => {
                let (snapshot, restore) = self
                    .debug
                    .history
                    .prefab_step(step)
                    .ok_or("Prefab history changed")?;
                history = Some(step);
                if restore {
                    let id = snapshot.asset();
                    (Operation::Restore(snapshot), Some(id))
                } else {
                    (Operation::Remove(snapshot), None)
                }
            }
            _ => return Err("Unrecognized prefab operation".into()),
        };
        let definition = if let Some(id) = source {
            let scope = self.assets.server.create_scope()?;
            let path_hint = scope
                .registry()
                .path(id)
                .ok_or("Prefab is no longer registered")?
                .as_str()
                .to_owned();
            let handle = self
                .assets
                .server
                .load_scoped::<PrefabAsset>(&scope, AssetRequest::Id { id, path_hint })?;
            Some((scope, handle))
        } else {
            None
        };
        *editor = Default::default();
        editor.pending = Some(Pending {
            operation,
            definition,
            history,
            resources: None,
        });
        self.poll_editor_prefab();
        Ok(())
    }
    pub(crate) fn poll_editor_prefab(&mut self) {
        let Some(mut pending) = self.debug.prefabs.pending.take() else {
            return;
        };
        if self.assets.reload_pending() || self.saves.as_ref().is_some_and(|s| s.loading()) {
            self.debug.set_status("Prefab edit canceled by scene load");
            return;
        }
        let Some(sim) = &mut self.simulation else {
            return;
        };
        match pending.poll(sim.scene_mut(), &mut self.assets) {
            Ok(None) => self.debug.prefabs.pending = Some(pending),
            Err(error) => self.debug.set_status(error),
            Ok(Some(snapshot)) => {
                let present = !matches!(pending.operation, Operation::Remove(_));
                self.debug.selected.clear();
                if present {
                    self.debug.selected.push(EntityRef::new(snapshot.root()));
                }
                self.debug.cleared_selection = !present;
                self.debug.reset_pointer();
                if let Some(step) = pending.history {
                    self.debug.history.finish_prefab(step, snapshot);
                } else {
                    self.debug.history.record_prefab(snapshot, present);
                }
                self.debug.set_status(if present {
                    "Prefab placed"
                } else {
                    "Prefab removed"
                });
                self.sync_physics();
            }
        }
    }
}

fn placement(scene: &Scene, world: Transform) -> Result<(Option<EntityRef>, Transform), String> {
    match scene
        .world_cell_placement(world)
        .map_err(|e| e.to_string())?
    {
        Some((anchor, local)) => Ok((Some(anchor), local)),
        None if scene.world_cells().is_some() => {
            Err("Placement requires a resident district".into())
        }
        None => Ok((None, world)),
    }
}

impl Pending {
    fn poll(
        &mut self,
        scene: &mut Scene,
        assets: &mut RuntimeAssets,
    ) -> Result<Option<Arc<PrefabEditSnapshot>>, String> {
        let blueprint = if let Some((scope, handle)) = &self.definition {
            if scope.is_invalidated() {
                return Err("Prefab source changed during preparation".into());
            }
            match assets.server.state(handle) {
                Some(AssetState::Ready) => Some(
                    assets
                        .server
                        .with_ready(handle, |a| a.shared_blueprint())
                        .ok_or("Missing prepared prefab")?,
                ),
                Some(AssetState::Failed(e)) => return Err(e.to_string()),
                None => return Err("Prefab request expired".into()),
                _ => return Ok(None),
            }
        } else {
            None
        };
        if self.resources.as_ref().is_some_and(|a| !a.loaded(assets)) {
            return Ok(None);
        }
        let operation = &self.operation;
        assets
            .prepare_editor_command(
                scene,
                &mut self.resources,
                |candidate| match operation {
                    Operation::Place { world, district } => {
                        let (parent, local) = placement(candidate, *world).map_err(invalid)?;
                        if parent != *district {
                            return Err(invalid("Placement district changed"));
                        }
                        let parent = parent.and_then(|r| r.resolved(candidate));
                        candidate
                            .instantiate_prefab(
                                blueprint.as_deref().expect("placement source"),
                                local,
                                parent,
                            )
                            .map(Prepared::Present)
                            .map_err(invalid)
                    }
                    Operation::Remove(snapshot) => candidate
                        .remove_prefab_edit(snapshot)
                        .map(|s| Prepared::Removed(Arc::new(s)))
                        .map_err(invalid),
                    Operation::Restore(snapshot) => candidate
                        .restore_prefab_edit(
                            snapshot,
                            blueprint.as_deref().expect("restore source"),
                        )
                        .map(Prepared::Present)
                        .map_err(invalid),
                },
                |candidate, anchor| match anchor {
                    Prepared::Present(anchor) => {
                        let actual = candidate.capture_prefab_edit(anchor).map_err(invalid)?;
                        if let Operation::Restore(expected) = operation
                            && !expected.matches(&actual)
                        {
                            return Err(invalid(
                                "The prefab source or authored state changed since removal",
                            ));
                        }
                        Ok(Arc::new(actual))
                    }
                    Prepared::Removed(old) => Ok(old),
                },
            )
            .map_err(|e| e.to_string())
    }
}
