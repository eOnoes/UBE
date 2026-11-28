use super::*;
use crate::EngineApplication;
use engine_assets::world_catalog;
impl DebugInspector {
    pub(crate) fn choosing_district(&self) -> bool {
        self.district_grid.is_some()
    }
    pub(super) fn draw_new_district(&self, ctx: &egui::Context, scene: &Scene) -> bool {
        let Some(grid) = self.district_grid else {
            return false;
        };
        egui::Window::new("Create district")
            .default_pos(egui::pos2(12., 12.))
            .show(ctx, |ui| {
                ui.heading(format!("Grid X {}   Z {}", grid[0], grid[1]));
                if let Some(catalog) = scene.world_cells() {
                    if catalog.contains_grid(grid) {
                        ui.label("Occupied district");
                    } else if let Ok([x, z]) = catalog.grid_center(grid) {
                        ui.label(format!("Anchor at X {x:.2}, Y 0, Z {z:.2}"));
                    }
                }
                ui.label("Arrows choose a grid square | Enter create and save | Esc cancel");
                if !self.status.is_empty() {
                    ui.label(&self.status);
                }
            });
        true
    }
}
impl EngineApplication {
    pub(crate) fn editor_district_command(&mut self, command: DebugCommand) {
        let result = self.edit_district(command);
        if let Err(e) = result {
            tracing::warn!(reason=%e,"district authoring failed");
            self.debug.set_status(e);
        }
    }
    fn edit_district(&mut self, command: DebugCommand) -> Result<(), String> {
        match command {
            DebugCommand::CancelDistrict => {
                self.debug.district_grid = None;
                self.debug.set_status("District creation canceled");
                return Ok(());
            }
            DebugCommand::ChooseGrid(offset) => {
                if let Some(grid) = self.debug.district_grid.as_mut() {
                    grid[0] = grid[0].saturating_add(offset[0]);
                    grid[1] = grid[1].saturating_add(offset[1]);
                    self.debug.set_status("");
                }
                return Ok(());
            }
            _ => {}
        }
        if self.assets.reload_pending() || self.saves.as_ref().is_some_and(|s| s.loading()) {
            return Err("Wait for the current scene load before authoring".into());
        }
        let path = self
            .config
            .world_catalog_path
            .as_deref()
            .ok_or("No authored world catalog configured")?;
        if self.asset_root.is_packed() || self.asset_root.is_captured() {
            return Err("District authoring requires a loose asset root".into());
        }
        let scene = self
            .simulation
            .as_mut()
            .ok_or("Scene unavailable")?
            .scene_mut();
        match command {
            DebugCommand::NewDistrict => {
                let [x, _, z] = self.camera_controller.position();
                self.debug.district_grid = Some(
                    scene
                        .world_cells()
                        .ok_or("Scene has no streaming catalog")?
                        .grid_at([x, z])
                        .map_err(|e| e.to_string())?,
                );
                self.debug.pending_pick = None;
                self.debug.set_status("");
            }
            DebugCommand::CreateDistrict => {
                let grid = self
                    .debug
                    .district_grid
                    .ok_or("Choose a grid square first")?;
                let file = world_catalog::create_district(scene, grid, &self.asset_root, path)?;
                let anchor = scene
                    .find_persistent(file.root)
                    .expect("published district anchor");
                self.debug.apply_pick(scene, Some(anchor), false);
                self.debug.district_grid = None;
                self.debug
                    .set_status(format!("Created district {:?} | P to place a prefab", grid));
            }
            DebugCommand::PublishDistrict => {
                let selected = self
                    .debug
                    .district_selection(scene)
                    .ok_or("Select one entity in the district")?;
                let file = world_catalog::publish_selected_district(
                    scene,
                    selected,
                    &self.asset_root,
                    path,
                )?;
                self.debug.set_status(format!(
                    "Published district {:?} to {}",
                    file.grid, file.path
                ));
            }
            _ => unreachable!("district command routing"),
        }
        Ok(())
    }
}
