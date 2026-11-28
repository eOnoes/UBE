mod districts;
mod fields;
mod gizmo;
#[cfg(test)]
mod group_tests;
mod history;
mod prefabs;
use engine_platform::{Key, KeyInput};
use engine_scene::{Entity, Scene, Transform};
use gizmo::Gizmo;
use history::EditHistory;
pub use history::HistoryStep;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DebugEdit {
    Translate([f32; 3]),
    RotateY(f32),
    MultiplyScale(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DebugCommand {
    Toggle,
    SelectNext,
    ExtendNext,
    MoveHandles,
    RotateHandles,
    CancelDrag,
    OpenFields,
    PrefabPalette,
    RemovePrefab,
    NextPrefab(bool),
    PlacePrefab,
    ErasePrefabFilter,
    ClosePrefab,
    Edit(DebugEdit),
    History(HistoryStep),
    Save,
    PublishDistrict,
    NewDistrict,
    ChooseGrid([i32; 2]),
    CreateDistrict,
    CancelDistrict,
    Load,
}

/// Runtime-owned selected-entity inspection state and immediate-mode overlay.
pub struct DebugInspector {
    visible: bool,
    render: Option<crate::FrameDrawStats>,
    pub(crate) gpu_sample: Option<engine_render::GpuPassSample>,
    pub(crate) timing: Option<engine_core::FrameTimeDistribution>,
    audio: Option<crate::AudioStats>,
    memory: Option<[crate::MemoryCounter; 3]>,
    selected: Vec<engine_scene::EntityRef>,
    cleared_selection: bool,
    gizmo: Gizmo,
    pub(crate) pending_pick: Option<([u32; 2], bool)>,
    pub(crate) viewport: Option<[u32; 2]>,
    history: EditHistory,
    fields: Option<fields::FieldEditor>,
    district_grid: Option<[i32; 2]>,
    prefabs: prefabs::PrefabEditor,
    status: String,
    assets: Option<(engine_assets::AssetStats, engine_assets::CommitReport)>,
    navigation_cells: bool,
    navigation_paths: bool,
    navigation: Option<crate::NavigationDebugStats>,
}

impl Default for DebugInspector {
    fn default() -> Self {
        Self {
            visible: false,
            render: None,
            timing: None,
            gpu_sample: None,
            audio: None,
            memory: None,
            assets: None,
            navigation_cells: false,
            navigation_paths: false,
            navigation: None,
            selected: Vec::new(),
            cleared_selection: false,
            gizmo: Gizmo::default(),
            pending_pick: None,
            viewport: None,
            history: EditHistory::default(),
            fields: None,
            district_grid: None,
            prefabs: Default::default(),
            status: "F3 close | arrows X/Z | PgUp/PgDn height".into(),
        }
    }
}

impl DebugInspector {
    pub fn navigation_options(&self) -> crate::NavigationDebugOptions {
        crate::NavigationDebugOptions {
            cells: self.visible && self.navigation_cells,
            paths: self.visible && self.navigation_paths,
            ..Default::default()
        }
    }
    pub fn set_navigation_stats(&mut self, stats: crate::NavigationDebugStats) {
        self.navigation = Some(stats);
    }
    fn navigation_controls(&mut self, ui: &mut egui::Ui) {
        ui.checkbox(&mut self.navigation_cells, "Navigation cells");
        ui.checkbox(&mut self.navigation_paths, "NPC routes");
        if let Some(s) = self.navigation {
            ui.label(format!(
                "Nav: {} ready, {} stale | {} cells, {} route segments",
                s.ready_profiles, s.stale_profiles, s.drawn_cells, s.drawn_path_segments
            ));
            if s.dropped_cells + s.dropped_path_segments > 0 {
                ui.label(format!(
                    "Debug limit: {} cells and {} segments omitted",
                    s.dropped_cells, s.dropped_path_segments
                ));
            }
        }
    }
    pub fn set_render_stats(&mut self, stats: crate::FrameDrawStats) {
        self.render = Some(stats);
    }

    pub(crate) fn update_memory(
        &mut self,
        budgets: crate::MemoryBudgets,
    ) -> Option<[crate::MemoryCounter; 3]> {
        if let (Some((assets, _)), Some(draw), Some(audio)) = (self.assets, self.render, self.audio)
        {
            // A skipped surface frame has no measured shadow pass.
            if !draw.presented {
                return None;
            }
            let counters = budgets.measure(assets, draw.memory(), audio);
            for (index, counter) in counters.iter().enumerate() {
                if counter.over_budget()
                    && !self.memory.is_some_and(|last| last[index].over_budget())
                {
                    tracing::warn!(
                        pool = counter.pool,
                        used_bytes = counter.used_bytes,
                        budget_bytes = counter.budget_bytes,
                        "tracked memory over budget"
                    );
                }
            }
            self.memory = Some(counters);
            return Some(counters);
        }
        None
    }

    pub fn set_audio_stats(&mut self, stats: crate::AudioStats) {
        self.audio = Some(stats);
    }

    pub fn set_asset_stats(
        &mut self,
        stats: engine_assets::AssetStats,
        report: engine_assets::CommitReport,
    ) {
        self.assets = Some((stats, report));
    }

    pub fn visible(&self) -> bool {
        self.visible
    }

    pub fn toggle(&mut self) -> bool {
        self.reset_pointer();
        self.fields = None;
        self.prefabs = Default::default();
        self.district_grid = None;
        self.visible = !self.visible;
        self.visible
    }

    pub(crate) fn reset_pointer(&mut self) {
        self.pending_pick = None;
        self.viewport = None;
        self.gizmo.clear();
    }

    pub(crate) fn request_pick(&mut self, position: [f64; 2], toggle: bool) {
        if let Some([width, height]) = self.viewport
            && position[0] >= 0.
            && position[0] < f64::from(width)
            && position[1] >= 0.
            && position[1] < f64::from(height)
        {
            self.pending_pick = Some((position.map(|v| v.floor() as u32), toggle));
        }
    }

    pub(crate) fn apply_pick(&mut self, scene: &Scene, hit: Option<Entity>, toggle: bool) {
        let reference = hit.and_then(|e| scene.entity_ref(e));
        if toggle {
            let Some(reference) = reference else {
                return;
            };
            if let Some(index) = self.selected.iter().position(|r| r == &reference) {
                self.selected.remove(index);
            } else {
                self.selected.push(reference);
            }
        } else {
            self.selected.clear();
            self.selected.extend(reference);
        }
        self.gizmo.clear();
        self.cleared_selection = self.selected.is_empty();
        self.set_status(if self.cleared_selection {
            "Selection cleared"
        } else {
            "Selected with mouse"
        });
    }

    pub fn scene_replaced(&mut self) {
        self.reset_pointer();
        self.cleared_selection = false;
        self.selected.clear();
        self.prefabs = Default::default();
        self.district_grid = None;
        self.history = EditHistory::default();
        self.fields = None;
    }

    pub fn set_status(&mut self, status: impl Into<String>) {
        self.status = status.into();
    }

    pub fn command(
        &self,
        input: KeyInput,
        keys: &crate::input::InputSystem,
    ) -> Option<DebugCommand> {
        if !input.pressed || input.repeat {
            return None;
        }
        if input.key == Key::F3 {
            return Some(DebugCommand::Toggle);
        }
        if !self.visible {
            return None;
        }
        if self.district_grid.is_some() {
            return match input.key {
                Key::Escape => Some(DebugCommand::CancelDistrict),
                Key::Enter => Some(DebugCommand::CreateDistrict),
                Key::ArrowUp => Some(DebugCommand::ChooseGrid([0, -1])),
                Key::ArrowDown => Some(DebugCommand::ChooseGrid([0, 1])),
                Key::ArrowLeft => Some(DebugCommand::ChooseGrid([-1, 0])),
                Key::ArrowRight => Some(DebugCommand::ChooseGrid([1, 0])),
                _ => None,
            };
        }
        if self.prefabs.active() {
            return match input.key {
                Key::Escape => Some(DebugCommand::ClosePrefab),
                Key::Backspace if self.prefabs.browsing() => Some(DebugCommand::ErasePrefabFilter),
                Key::Tab | Key::ArrowDown | Key::ArrowUp if self.prefabs.browsing() => {
                    Some(DebugCommand::NextPrefab(
                        input.key == Key::ArrowUp
                            || keys.key_down(Key::ShiftLeft)
                            || keys.key_down(Key::ShiftRight),
                    ))
                }
                Key::Enter if self.prefabs.browsing() => Some(DebugCommand::PlacePrefab),
                _ => None,
            };
        }
        if keys.key_down(Key::ControlLeft) || keys.key_down(Key::ControlRight) {
            match input.key {
                Key::N if keys.key_down(Key::ShiftLeft) || keys.key_down(Key::ShiftRight) => {
                    return Some(DebugCommand::NewDistrict);
                }
                Key::S if keys.key_down(Key::ShiftLeft) || keys.key_down(Key::ShiftRight) => {
                    return Some(DebugCommand::PublishDistrict);
                }
                Key::Z if keys.key_down(Key::ShiftLeft) || keys.key_down(Key::ShiftRight) => {
                    return Some(DebugCommand::History(HistoryStep::Redo));
                }
                Key::Z => return Some(DebugCommand::History(HistoryStep::Undo)),
                Key::Y => return Some(DebugCommand::History(HistoryStep::Redo)),
                _ => {}
            }
        }
        match input.key {
            Key::P => Some(DebugCommand::PrefabPalette),
            Key::Delete => Some(DebugCommand::RemovePrefab),
            Key::K => Some(DebugCommand::OpenFields),
            Key::G => Some(DebugCommand::MoveHandles),
            Key::R => Some(DebugCommand::RotateHandles),
            Key::Escape if self.gizmo.drag.is_some() => Some(DebugCommand::CancelDrag),
            Key::Tab if keys.key_down(Key::ShiftLeft) || keys.key_down(Key::ShiftRight) => {
                Some(DebugCommand::ExtendNext)
            }
            Key::Tab => Some(DebugCommand::SelectNext),
            Key::F5 => Some(DebugCommand::Save),
            Key::F9 => Some(DebugCommand::Load),
            Key::ArrowLeft => Some(DebugCommand::Edit(DebugEdit::Translate([-0.1, 0.0, 0.0]))),
            Key::ArrowRight => Some(DebugCommand::Edit(DebugEdit::Translate([0.1, 0.0, 0.0]))),
            Key::ArrowUp => Some(DebugCommand::Edit(DebugEdit::Translate([0.0, 0.0, -0.1]))),
            Key::ArrowDown => Some(DebugCommand::Edit(DebugEdit::Translate([0.0, 0.0, 0.1]))),
            Key::PageUp => Some(DebugCommand::Edit(DebugEdit::Translate([0.0, 0.1, 0.0]))),
            Key::PageDown => Some(DebugCommand::Edit(DebugEdit::Translate([0.0, -0.1, 0.0]))),
            Key::BracketLeft => Some(DebugCommand::Edit(DebugEdit::RotateY(
                -15.0_f32.to_radians(),
            ))),
            Key::BracketRight => Some(DebugCommand::Edit(DebugEdit::RotateY(
                15.0_f32.to_radians(),
            ))),
            Key::Minus => Some(DebugCommand::Edit(DebugEdit::MultiplyScale(1.0 / 1.1))),
            Key::Equal => Some(DebugCommand::Edit(DebugEdit::MultiplyScale(1.1))),
            _ => None,
        }
    }

    pub(crate) fn cycle_selection(&mut self, scene: &Scene, extend: bool) -> Option<Entity> {
        let entities = scene.entities();
        if entities.is_empty() {
            self.selected.clear();
            return None;
        }
        let current = self
            .selected
            .last()
            .and_then(|r| r.resolved(scene))
            .and_then(|selected| entities.iter().position(|entity| *entity == selected));
        let entity = entities[current.map_or(0, |index| (index + 1) % entities.len())];
        if !extend {
            self.selected.clear();
        }
        if let Some(r) = scene.entity_ref(entity) {
            self.selected.retain(|existing| existing != &r);
            self.selected.push(r);
        }
        self.cleared_selection = false;
        Some(entity)
    }

    pub fn apply_edit(
        &mut self,
        scene: &mut Scene,
        edit: DebugEdit,
    ) -> Result<(Entity, Transform), String> {
        let entity = self
            .selected_entity(scene)
            .ok_or_else(|| "select an available entity to edit".to_owned())?;
        if self.selected.len() > 1 {
            return self.edit_group(scene, edit);
        }
        let current = scene
            .local_transform(entity)
            .ok_or_else(|| "selected entity no longer exists".to_owned())?;
        let transform = match edit {
            DebugEdit::Translate(offset) => Transform {
                translation: [
                    current.translation[0] + offset[0],
                    current.translation[1] + offset[1],
                    current.translation[2] + offset[2],
                ],
                ..current
            },
            DebugEdit::RotateY(radians) => current.rotated_y(radians),
            DebugEdit::MultiplyScale(factor) => {
                current.with_scale_xyz(current.scale.map(|axis| (axis * factor).clamp(0.1, 10.0)))
            }
        };
        scene
            .try_set_local_transform(entity, transform)
            .map_err(|e| e.to_string())?;
        self.history.record(scene, &[(entity, current)]);
        self.status = format!("Edited entity {}:{}", entity.index(), entity.generation());
        Ok((entity, transform))
    }

    #[cfg(test)]
    pub fn apply_history(
        &mut self,
        scene: &mut Scene,
        step: HistoryStep,
    ) -> Result<(Entity, Transform), String> {
        self.apply_history_with_assets(scene, step, |_| false)
    }

    pub(crate) fn apply_history_with_assets(
        &mut self,
        scene: &mut Scene,
        step: HistoryStep,
        registered: impl FnOnce(engine_core::AssetId) -> bool,
    ) -> Result<(Entity, Transform), String> {
        self.selected = self.history.apply(scene, step, registered)?;
        let entity = self
            .selected
            .last()
            .and_then(|r| r.resolved(scene))
            .expect("restored selection");
        let transform = scene.local_transform(entity).expect("restored transform");
        self.cleared_selection = false;
        self.status = format!(
            "{step:?} on entity {}:{}",
            entity.index(),
            entity.generation()
        );
        Ok((entity, transform))
    }

    fn history_controls(&self, ui: &mut egui::Ui) {
        let (undo, redo) = self.history.counts();
        ui.label(self.handle_hint());
        ui.label(format!("Ctrl+Z undo ({undo}) | Ctrl+Y redo ({redo})"));
    }

    pub fn draw(
        &mut self,
        context: &egui::Context,
        scene: &Scene,
        registry: &engine_assets::AssetRegistry,
    ) {
        if !self.visible {
            return;
        }
        if self.draw_new_district(context, scene) {
            return;
        }
        if self.prefabs.draw(context) {
            return;
        }
        if let Some(fields) = &mut self.fields {
            fields.draw(context, registry);
            return;
        }
        let Some(selected) = self.selected_entity(scene) else {
            egui::Window::new("Scene Debug Inspector")
                .default_pos(egui::pos2(12., 12.))
                .vscroll(true)
                .show(context, |ui| {
                    ui.label(if self.cleared_selection {
                        "No entity selected"
                    } else if !self.selected.is_empty() {
                        "Active selection unavailable"
                    } else {
                        "Empty scene | P prefab palette"
                    });
                    self.history_controls(ui);
                    if scene.world_cells().is_some() {
                        ui.label("Ctrl+Shift+N new district");
                    }
                    ui.label(&self.status);
                    memory_counters(ui, self.memory);
                    self.navigation_controls(ui);
                    if let Some(timing) = self.timing {
                        frame_timing(ui, timing, self.gpu_sample);
                    }
                    if let Some(render) = self.render {
                        render_counters(ui, render);
                    }
                    if let Some((stats, report)) = self.assets {
                        asset_counters(ui, stats, report);
                        if let Some(audio) = self.audio {
                            audio_counters(ui, audio);
                        }
                    }
                });
            return;
        };
        let Some(transform) = scene.local_transform(selected) else {
            return;
        };
        let parent = scene.parent(selected);
        let model = scene.model(selected).map(|model| model.as_str().to_owned());
        let collider = scene.collider(selected);
        let status = self.status.clone();
        let assets = self.assets;
        let audio = self.audio;
        let render = self.render;
        egui::Window::new("Scene Debug Inspector")
            .default_pos(egui::pos2(12.0, 12.0))
            .default_width(410.0)
            .vscroll(true)
            .collapsible(false)
            .resizable(false)
            .show(context, |ui| {
                ui.label(format!(
                    "Entity {}:{} | parent {} | {} selected",
                    selected.index(),
                    selected.generation(),
                    parent
                        .map(|entity| format!("{}:{}", entity.index(), entity.generation()))
                        .unwrap_or_else(|| "none".into()),self.selected.len()
                ));
                ui.label(format!("Model: {}", model.as_deref().unwrap_or("none")));
                if scene.has_component::<engine_scene::animator::AttachToJoint>(selected) {
                    ui.label("Model follows an animated joint. Handles edit the scene transform used by physics.");
                }
                ui.label(match collider {
                    Some(collider) => format!("Box collider: {:?}", collider.half_extents()),
                    None => "Box collider: none".into(),
                });
                ui.separator();
                ui.monospace(format!("Translation: {:.3?}", transform.translation));
                ui.monospace(format!("Rotation xyzw: {:.3?}", transform.rotation));
                ui.monospace(format!("Scale XYZ: {:.3?}", transform.scale));
                ui.separator();
                ui.label("Tab select | Shift+Tab add | Shift+click toggle");
                ui.label("[ ] rotate Y | - = scale | F5 save | F9 reload | K fields | P prefabs");
                self.history_controls(ui);
                ui.label(&status);
                if scene.world_cells().is_some() { ui.label("Ctrl+Shift+N new district | Ctrl+Shift+S publish district"); }
                memory_counters(ui, self.memory);
                self.navigation_controls(ui);
                if let Some(timing) = self.timing {
                    frame_timing(ui, timing, self.gpu_sample);
                }
                if let Some(render) = render {
                    render_counters(ui, render);
                }
                if let Some((stats, report)) = assets {
                    asset_counters(ui, stats, report);
                    if let Some(audio) = audio {
                        audio_counters(ui, audio);
                    }
                }
            });
    }

    pub(crate) fn district_selection(&self, scene: &Scene) -> Option<Entity> {
        match self.selected.as_slice() {
            [selection] => selection.resolved(scene),
            _ => None,
        }
    }
    fn selected_entity(&mut self, scene: &Scene) -> Option<Entity> {
        if let Some(entity) = self.selected.last_mut().and_then(|r| r.resolve(scene)) {
            return Some(entity);
        }
        if self.cleared_selection || self.selected.len() > 1 {
            return None;
        }
        let entities = scene.entities();
        let entity = entities
            .iter()
            .copied()
            .find(|entity| scene.model(*entity).is_some())
            .or_else(|| entities.first().copied())?;
        self.selected.clear();
        self.selected.extend(scene.entity_ref(entity));
        Some(entity)
    }
}

fn memory_counters(ui: &mut egui::Ui, counters: Option<[crate::MemoryCounter; 3]>) {
    if let Some(counters) = counters {
        ui.label("Tracked memory (used / budget)");
        for counter in counters {
            let line = format!(
                "{} {:.2} / {:.2} MiB",
                counter.pool,
                counter.used_bytes as f64 / 1048576.0,
                counter.budget_bytes as f64 / 1048576.0
            );
            let label = if counter.over_budget() {
                ui.colored_label(ui.visuals().warn_fg_color, format!("{line}  OVER"))
            } else {
                ui.label(line)
            };
            label.on_hover_text(format!(
                "{} of {} bytes",
                counter.used_bytes, counter.budget_bytes
            ));
        }
    }
}

fn asset_counters(
    ui: &mut egui::Ui,
    stats: engine_assets::AssetStats,
    report: engine_assets::CommitReport,
) {
    ui.separator();
    ui.monospace(format!(
        "Assets: {} pending | {} ready | {} failed",
        stats.pending, stats.ready, stats.failed
    ));
    ui.monospace(format!(
        "CPU {} KiB | queued {} KiB | GPU {} KiB",
        stats.cpu_bytes / 1024,
        stats.queued_cpu_bytes / 1024,
        stats.gpu_bytes / 1024
    ));
    ui.monospace(format!(
        "Cached {} / {} KiB | uploads {} / {} B",
        stats.cached,
        stats.cached_bytes / 1024,
        report.uploads,
        report.uploaded_bytes
    ));
}
fn audio_counters(ui: &mut egui::Ui, s: crate::AudioStats) {
    ui.monospace(format!(
        "Audio {:?} | opens {}/{} | losses {} | silent skips {}",
        s.device.state,
        s.device.successful_opens,
        s.device.attempted_opens,
        s.device.stream_losses,
        s.skipped_no_output
    ));
    ui.monospace(format!(
        "Sound bindings: {} pending / {} ready / {} failed",
        s.pending_bindings, s.ready_bindings, s.failed_bindings
    ));
    ui.monospace(format!(
        "Voices {} | consumed {} | signal {}",
        s.playback.active_voices, s.playback.consumed_samples, s.playback.nonzero_samples
    ));
    ui.monospace(format!(
        "Controlled {} | stolen {} | rejected {} | retained {} KiB",
        s.voices.active,
        s.voices.stolen,
        s.voices.rejected,
        s.voices.source_bytes_upper_bound / 1024
    ));
    ui.monospace(format!(
        "Streams {} | reserved {} MiB | cleanup errors {}",
        s.voices.resident_streams,
        s.voices.stream_reserved_bytes / (1024 * 1024),
        s.voices.stream_cleanup_failures
    ));
    ui.monospace(format!(
        "Master {:.0}% | Music {:.0}% | SFX {:.0}% | music duck {:.0}%",
        s.mix.settings.master * 100.,
        s.mix.settings.music * 100.,
        s.mix.settings.sfx * 100.,
        s.mix.music_duck_gain * 100.
    ));
}
fn frame_timing(
    ui: &mut egui::Ui,
    timing: engine_core::FrameTimeDistribution,
    gpu: Option<engine_render::GpuPassSample>,
) {
    let ms = |duration: std::time::Duration| duration.as_secs_f64() * 1000.;
    ui.monospace(format!(
        "Frame ms   p50 {:.2}   p95 {:.2}   p99 {:.2}   max {:.2}",
        ms(timing.p50),
        ms(timing.p95),
        ms(timing.p99),
        ms(timing.maximum)
    ));
    if let Some(sample) = gpu {
        ui.horizontal_wrapped(|ui| {
            ui.label("GPU ms");
            for (name, duration) in sample.passes() {
                ui.monospace(format!("{name} {:.2}", ms(duration)));
            }
        });
    }
    egui::Grid::new("frame_time_histogram")
        .min_col_width(0.)
        .show(ui, |ui| {
            let mut lower = 0.;
            for &us in &engine_core::FRAME_BUDGET_LIMITS_US {
                let upper = us as f64 / 1000.;
                ui.small(format!("{lower:.1}–{upper:.1} ms"));
                lower = upper;
            }
            ui.small(format!(">{lower:.1} ms"));
            ui.end_row();
            for count in timing.bins {
                ui.monospace(count.to_string());
            }
            ui.end_row();
        });
}

fn render_counters(ui: &mut egui::Ui, s: crate::FrameDrawStats) {
    ui.label(format!(
        "{} draws | {} instances | {} triangles | {} culled",
        s.draw_calls, s.staged_draws, s.triangles, s.culled_instances
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine_scene::{BoxCollider, ModelReference};

    fn scene() -> (Scene, Entity) {
        let mut scene = Scene::new();
        let root = scene.spawn(Transform::default());
        let model = scene.spawn(Transform::default().with_translation([1.0, 2.0, 3.0]));
        scene.set_parent(model, Some(root)).unwrap();
        scene.set_model(
            model,
            Some(ModelReference::new("assets/models/BoxTextured.glb").unwrap()),
        );
        scene.set_collider(model, Some(BoxCollider::new([0.5; 3]).unwrap()));
        (scene, model)
    }

    #[test]
    fn memory_warning_edges_and_inspector_rows_cover_empty_and_populated_scenes() {
        let path =
            std::env::temp_dir().join(format!("ube-memory-warnings-{}.log", std::process::id()));
        let log = std::fs::File::create(&path).unwrap();
        let subscriber = tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_writer(log)
            .finish();
        let budgets = crate::AppConfig::new("test")
            .with_memory_budgets(crate::MemoryBudgets {
                cpu_bytes: 12,
                gpu_bytes: 0,
                audio_bytes: 7,
            })
            .memory_budgets();
        let mut inspector = DebugInspector::default();
        let draw = crate::FrameDrawStats {
            presented: true,
            retained_staging_bytes: 2,
            gpu_uniform_bytes: 1,
            ..Default::default()
        };
        inspector.set_render_stats(draw);
        let mut audio = crate::AudioStats::default();
        audio.voices.source_bytes_upper_bound = 3;
        audio.voices.stream_reserved_bytes = 4;
        inspector.set_audio_stats(audio);
        let assets = engine_assets::AssetStats {
            cpu_bytes: 9,
            queued_cpu_bytes: 1,
            ..Default::default()
        };
        tracing::subscriber::with_default(subscriber, || {
            inspector.set_asset_stats(assets, Default::default());
            inspector.update_memory(budgets);
            assert_eq!(inspector.update_memory(budgets), inspector.memory);
            assert!(!inspector.visible());
            let rows = inspector.memory.unwrap();
            assert_eq!(rows.map(|r| r.used_bytes), [12, 1, 7]);
            assert_eq!(rows.map(|r| r.over_budget()), [false, true, false]);
            inspector.set_render_stats(Default::default());
            assert_eq!(inspector.update_memory(budgets), None);
            assert_eq!(inspector.memory.unwrap(), rows);
            inspector.set_render_stats(crate::FrameDrawStats {
                gpu_uniform_bytes: 0,
                ..draw
            });
            inspector.update_memory(budgets);
            inspector.set_render_stats(draw);
            inspector.update_memory(budgets);
        });
        let logged = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(
            logged.matches("tracked memory over budget").count(),
            2,
            "{logged}"
        );
        inspector.toggle();
        for world in [Scene::new(), scene().0] {
            let mut ui = crate::ui::UiContext::default();
            let mut labels = Vec::new();
            for _ in 0..3 {
                let (_, mut output) = ui.frame(1200, 1080, 1.0, |context| {
                    inspector.draw(context, &world, &Default::default())
                });
                output.textures_delta.clear();
                for clipped in output.shapes {
                    if let egui::Shape::Text(shape) = clipped.shape {
                        labels.push(shape.galley.text().to_owned());
                    }
                }
            }
            assert!(
                labels.iter().any(|l| l == "Tracked memory (used / budget)"),
                "{labels:?}"
            );
            for (pool, over) in [("CPU ", false), ("GPU ", true), ("Audio ", false)] {
                assert!(
                    labels.iter().any(|l| l.starts_with(pool)
                        && l.contains("MiB")
                        && l.ends_with("OVER") == over),
                    "{labels:?}"
                );
            }
        }
    }

    #[test]
    fn selection_prefers_models_and_cycles_through_live_entities() {
        let (scene, model) = scene();
        let mut inspector = DebugInspector::default();
        let mut ui = crate::ui::UiContext::default();
        let (_, mut hidden) = ui.frame(800, 600, 1.0, |context| {
            inspector.draw(context, &scene, &Default::default())
        });
        assert!(hidden.shapes.is_empty());
        hidden.textures_delta.clear();
        inspector.toggle();
        let (_, mut output) = ui.frame(800, 600, 1.0, |context| {
            inspector.draw(context, &scene, &Default::default())
        });
        assert!(!output.shapes.is_empty());
        output.textures_delta.clear();
        assert_eq!(
            inspector
                .apply_edit(&mut scene.clone(), DebugEdit::RotateY(0.0))
                .unwrap()
                .0,
            model
        );
        assert_ne!(inspector.cycle_selection(&scene, false), Some(model));
        assert_eq!(inspector.cycle_selection(&scene, false), Some(model));
    }

    #[test]
    fn visible_inspector_paints_frame_timings_for_empty_and_populated_scenes() {
        let mut times = engine_core::FrameStats::default();
        for _ in 0..99 {
            times.record(std::time::Duration::from_millis(10));
        }
        times.record(std::time::Duration::from_millis(60)).unwrap();
        for scene in [Scene::new(), scene().0] {
            let mut inspector = DebugInspector {
                timing: times.latest_distribution(),
                ..Default::default()
            };
            inspector.toggle();
            let mut ui = crate::ui::UiContext::default();
            let mut paint = || {
                ui.frame(800, 600, 1., |context| {
                    inspector.draw(context, &scene, &Default::default())
                })
            };
            let (_, mut initial) = paint();
            initial.textures_delta.clear();
            let (_, mut output) = paint();
            output.textures_delta.clear();
            let labels: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| {
                    if let egui::Shape::Text(text) = &shape.shape {
                        return Some(text.galley.job.text.as_str());
                    }
                    None
                })
                .collect();
            assert!(
                labels
                    .iter()
                    .any(|label| label.contains("p95 10.00") && label.contains("p99 60.00")),
                "{labels:?}"
            );
            assert!(
                labels.contains(&">50.0 ms") && labels.contains(&"99") && labels.contains(&"1"),
                "{labels:?}"
            );
        }
    }

    #[test]
    fn edits_update_translation_rotation_and_bounded_scale() {
        let (mut scene, model) = scene();
        let mut inspector = DebugInspector::default();
        let (_, translated) = inspector
            .apply_edit(&mut scene, DebugEdit::Translate([0.5, -1.0, 2.0]))
            .unwrap();
        assert_eq!(translated.translation, [1.5, 1.0, 5.0]);

        let (_, rotated) = inspector
            .apply_edit(&mut scene, DebugEdit::RotateY(90.0_f32.to_radians()))
            .unwrap();
        assert!((rotated.rotation[1] - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.0001);

        for _ in 0..100 {
            inspector
                .apply_edit(&mut scene, DebugEdit::MultiplyScale(1.1))
                .unwrap();
        }
        assert_eq!(scene.local_transform(model).unwrap().scale, [10.0; 3]);
        let transform = scene
            .local_transform(model)
            .unwrap()
            .with_scale_xyz([1., 2., 3.]);
        scene.set_local_transform(model, transform);
        inspector
            .apply_edit(&mut scene, DebugEdit::MultiplyScale(2.))
            .unwrap();
        assert_eq!(scene.local_transform(model).unwrap().scale, [2., 4., 6.]);
    }

    #[test]
    fn history_shortcuts_follow_physical_modifiers_visibility_and_focus_reset() {
        let mut inspector = DebugInspector::default();
        let mut keys = crate::input::InputSystem::new(Default::default()).unwrap();
        let z = KeyInput {
            key: Key::Z,
            pressed: true,
            repeat: false,
        };
        keys.key(Key::ControlLeft, true, false);
        assert_eq!(inspector.command(z, &keys), None);
        inspector.toggle();
        assert_eq!(
            inspector.command(z, &keys),
            Some(DebugCommand::History(HistoryStep::Undo))
        );
        for ignored in [
            KeyInput {
                pressed: false,
                ..z
            },
            KeyInput { repeat: true, ..z },
        ] {
            assert_eq!(inspector.command(ignored, &keys), None);
        }
        keys.clear();
        assert_eq!(inspector.command(z, &keys), None);
        keys.key(Key::ShiftRight, true, false);
        keys.key(Key::ControlRight, true, false);
        assert_eq!(
            inspector.command(z, &keys),
            Some(DebugCommand::History(HistoryStep::Redo))
        );
        keys.key(Key::ShiftRight, false, false);
        keys.key(Key::ControlRight, false, false);
        assert_eq!(
            inspector.command(KeyInput { key: Key::Y, ..z }, &keys),
            None
        );
    }

    #[test]
    fn commands_require_pressed_keys_and_a_visible_inspector() {
        let mut inspector = DebugInspector::default();
        let keys = crate::input::InputSystem::new(Default::default()).unwrap();
        let input = |key| KeyInput {
            key,
            pressed: true,
            repeat: false,
        };
        assert_eq!(inspector.command(input(Key::ArrowRight), &keys), None);
        assert_eq!(
            inspector.command(input(Key::F3), &keys),
            Some(DebugCommand::Toggle)
        );
        inspector.toggle();
        assert_eq!(
            inspector.command(input(Key::ArrowRight), &keys),
            Some(DebugCommand::Edit(DebugEdit::Translate([0.1, 0.0, 0.0])))
        );
        assert_eq!(
            inspector.command(input(Key::F5), &keys),
            Some(DebugCommand::Save)
        );
    }
}
