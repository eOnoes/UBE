use super::*;
use crate::input::InputSystem;
use engine_scene::{ComponentFieldKind, ComponentValue, EntityRef, InspectedField};

use engine_assets::AssetRegistry;
use engine_core::AssetId;

#[derive(Default)]
struct AssetPicker {
    choices: Vec<(Option<AssetId>, String)>,
    index: usize,
    reveal_selection: bool,
}

impl AssetPicker {
    fn search(&mut self, query: &str, registry: &AssetRegistry) {
        self.reveal_selection = true;
        self.choices.clear();
        self.index = 0;
        if query.is_empty() {
            self.choices.push((None, "Clear asset reference".into()));
        }
        if let Ok(id) = query.parse::<AssetId>() {
            if let Some(path) = registry.path(id) {
                self.choices.push((Some(id), path.as_str().to_owned()));
            }
            return;
        }
        let query = query.to_lowercase();
        self.choices.extend(
            registry
                .registered_assets()
                .filter(|(path, _)| path.to_lowercase().contains(&query))
                .map(|(path, meta)| (Some(meta.id), path.to_owned())),
        );
    }

    fn advance(&mut self, backwards: bool) {
        let count = self.choices.len();
        if count > 0 {
            self.reveal_selection = true;
            self.index = (self.index + if backwards { count - 1 } else { 1 }) % count;
        }
    }

    fn value(&self) -> Result<ComponentValue, String> {
        let (id, _) = self
            .choices
            .get(self.index)
            .ok_or("No registered asset matches")?;
        Ok(id.map_or(ComponentValue::Null, |id| {
            ComponentValue::String(id.to_string())
        }))
    }

    fn draw(&mut self, ui: &mut egui::Ui) {
        ui.label("Type to filter. Click a result or use the arrow keys.");
        if self.choices.is_empty() {
            ui.label("No registered asset matches");
            return;
        }
        let height = ui.spacing().interact_size.y;
        let pitch = height + ui.spacing().item_spacing.y;
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("asset_results")
            .max_height(pitch * 7.0);
        if std::mem::take(&mut self.reveal_selection) {
            scroll = scroll.vertical_scroll_offset(self.index.saturating_sub(3) as f32 * pitch);
        }
        scroll.show_rows(ui, height, self.choices.len(), |ui, rows| {
            for i in rows {
                let path = &self.choices[i].1;
                let row = egui::Button::selectable(i == self.index, path).truncate();
                if ui
                    .add_sized([ui.available_width(), height], row)
                    .on_hover_text(path)
                    .clicked()
                {
                    self.index = i;
                }
            }
        });
    }
}

const MAX_DRAFT_BYTES: usize = 16 * 1024;

pub(super) struct FieldEditor {
    target: EntityRef,
    fields: Vec<InspectedField>,
    index: usize,
    draft: Option<String>,
    assets: Option<AssetPicker>,
    replace: bool,
    error: String,
}
impl FieldEditor {
    fn picking_entity(&self) -> bool {
        self.draft.is_some()
            && self.fields[self.index].field.kind == ComponentFieldKind::EntityReference
    }

    fn display(field: &InspectedField) -> String {
        match field.value.as_str() {
            Some(s) => s.to_owned(),
            None => field.value.to_string(),
        }
    }
    pub(super) fn draw(&mut self, ctx: &egui::Context, registry: &AssetRegistry) {
        let picking_entity = self.picking_entity();
        let field = &self.fields[self.index];
        egui::Window::new("Game component fields")
            .default_pos(egui::pos2(12., 12.))
            .show(ctx, |ui| {
                ui.label(format!(
                    "{} of {}   {}",
                    self.index + 1,
                    self.fields.len(),
                    field.type_name
                ));
                ui.heading(if field.field.label.is_empty() {
                    &field.field.name
                } else {
                    &field.field.label
                });
                if let Some(draft) = &self.draft {
                    if picking_entity {
                        ui.label(
                            "Click an object or type its persistent ID. Leave empty to clear.",
                        );
                    }
                    ui.monospace(draft);
                    if let Some(picker) = &mut self.assets {
                        picker.draw(ui);
                    }
                    if self.replace {
                        ui.label("Typing replaces the current value");
                    }
                    ui.label("Enter apply | Backspace delete | Ctrl+A select all | Esc cancel");
                } else {
                    if field.field.kind == ComponentFieldKind::AssetReference {
                        if field.value.is_null() {
                            ui.label("No asset assigned");
                        } else {
                            let value = Self::display(field);
                            let path = value
                                .parse::<AssetId>()
                                .ok()
                                .and_then(|id| registry.path(id));
                            ui.label(path.map_or("Asset missing from registry", |p| p.as_str()));
                            ui.monospace(value);
                        }
                    } else {
                        ui.monospace(Self::display(field));
                    }
                    ui.label("Tab next | Shift+Tab previous | Enter edit | Esc close");
                }
                if !self.error.is_empty() {
                    ui.label(&self.error);
                }
            });
    }
}

impl DebugInspector {
    pub(crate) fn open_fields(&mut self, scene: &Scene) {
        if self.selected.len() > 1 {
            self.set_status("Select one entity to edit its component fields");
            return;
        }
        let Some(entity) = self.selected_entity(scene) else {
            self.set_status("Select an entity first");
            return;
        };
        let fields = match scene.inspect_game_fields(entity) {
            Ok(fields) if !fields.is_empty() => fields,
            Ok(_) => {
                self.set_status("No editable game fields on this entity");
                return;
            }
            Err(e) => {
                self.set_status(e.to_string());
                return;
            }
        };
        self.pending_pick = None;
        self.fields = Some(FieldEditor {
            target: scene.entity_ref(entity).expect("selected entity"),
            fields,
            index: 0,
            draft: None,
            assets: None,
            replace: false,
            error: String::new(),
        });
    }
    pub(crate) fn picking_field_entity(&self) -> bool {
        self.fields
            .as_ref()
            .is_some_and(FieldEditor::picking_entity)
    }

    pub(crate) fn apply_viewport_pick(&mut self, scene: &Scene, hit: Option<Entity>, toggle: bool) {
        if let Some(editor) = &mut self.fields {
            if editor.picking_entity() {
                if let Some(id) = hit.and_then(|entity| scene.persistent_id(entity)) {
                    editor.draft = Some(id.to_string());
                    editor.replace = true;
                    editor.error.clear();
                } else {
                    editor.error = "No object at that point".into();
                }
            }
            return;
        }
        self.apply_pick(scene, hit, toggle);
    }

    pub(crate) fn fields_open(&self) -> bool {
        self.fields.is_some()
    }
    pub(crate) fn field_text(&mut self, text: &str, keys: &InputSystem, registry: &AssetRegistry) {
        // Preserve AltGr text on layouts where native input also holds Control.
        if (keys.key_down(Key::ControlLeft) || keys.key_down(Key::ControlRight))
            && !keys.key_down(Key::AltRight)
        {
            return;
        }
        let Some(editor) = &mut self.fields else {
            return;
        };
        let Some(draft) = &mut editor.draft else {
            return;
        };
        if text.is_empty() || text.chars().any(char::is_control) {
            return;
        }
        let used = if editor.replace { 0 } else { draft.len() };
        if text.len() > MAX_DRAFT_BYTES.saturating_sub(used) {
            editor.error = "Field editor limit is 16 KiB".into();
            return;
        }
        if editor.replace {
            draft.clear();
            editor.replace = false;
        }
        draft.push_str(text);
        if let Some(picker) = &mut editor.assets {
            picker.search(draft, registry);
        }
        editor.error.clear();
    }

    pub(crate) fn field_key(
        &mut self,
        input: KeyInput,
        keys: &InputSystem,
        scene: &mut Scene,
        registry: &AssetRegistry,
    ) {
        if !input.pressed || (input.repeat && input.key != Key::Backspace) {
            return;
        }
        let Some(editor) = &mut self.fields else {
            return;
        };
        self.pending_pick = None;
        let field = &editor.fields[editor.index];
        if let Some(draft) = &mut editor.draft {
            match input.key {
                Key::A if keys.key_down(Key::ControlLeft) || keys.key_down(Key::ControlRight) => {
                    editor.replace = true
                }
                Key::ArrowDown | Key::ArrowUp => {
                    if let Some(picker) = &mut editor.assets {
                        picker.advance(input.key == Key::ArrowUp);
                    }
                }
                Key::Escape => {
                    editor.assets = None;
                    editor.draft = None;
                    editor.error.clear();
                }
                Key::Backspace => {
                    if editor.replace {
                        draft.clear();
                    } else {
                        draft.pop();
                    }
                    editor.replace = false;
                    if let Some(picker) = &mut editor.assets {
                        picker.search(draft, registry);
                    }
                }
                Key::Enter => {
                    let result = (|| {
                        let entity = editor
                            .target
                            .resolved(scene)
                            .ok_or("Entity is no longer available")?;
                        let next = match field.field.kind {
                            ComponentFieldKind::AssetReference => editor
                                .assets
                                .as_ref()
                                .ok_or("Asset picker is closed")?
                                .value()?,
                            ComponentFieldKind::EntityReference if draft.is_empty() => {
                                ComponentValue::Null
                            }
                            ComponentFieldKind::Text | ComponentFieldKind::EntityReference => {
                                ComponentValue::String(draft.clone())
                            }
                            _ => serde_json::from_str(draft).map_err(|e| e.to_string())?,
                        };
                        scene
                            .edit_game_field_with_assets(
                                entity,
                                field.type_name,
                                &field.field.name,
                                &field.value,
                                &next,
                                |id| registry.path(id).is_some(),
                            )
                            .map_err(|e| e.to_string())
                    })();
                    match result {
                        Err(e) => editor.error = e,
                        Ok(after) => {
                            self.history
                                .record_field(editor.target.clone(), field, after.clone());
                            editor.fields[editor.index].value = after;
                            editor.assets = None;
                            editor.draft = None;
                            editor.error = "Applied".into();
                        }
                    }
                }
                _ => {}
            }
        } else {
            match input.key {
                Key::Escape => self.fields = None,
                Key::Enter => {
                    let value = if field.field.kind == ComponentFieldKind::AssetReference {
                        let current = field.value.as_str().unwrap_or_default();
                        let id = current.parse::<AssetId>().ok();
                        let query = id
                            .and_then(|id| registry.path(id))
                            .map_or(current, |p| p.as_str())
                            .to_owned();
                        let mut picker = AssetPicker::default();
                        picker.search(&query, registry);
                        if let Some(index) = picker.choices.iter().position(|(key, _)| *key == id) {
                            picker.index = index;
                        }
                        editor.assets = Some(picker);
                        query
                    } else if field.field.kind == ComponentFieldKind::EntityReference {
                        field.value.as_str().unwrap_or_default().to_owned()
                    } else {
                        FieldEditor::display(field)
                    };
                    if value.len() > MAX_DRAFT_BYTES {
                        editor.error = "Value exceeds the 16 KiB editor limit".into();
                    } else {
                        editor.draft = Some(value);
                        editor.replace = true;
                        editor.error.clear();
                    }
                }
                Key::Tab => {
                    let n = editor.fields.len();
                    let back = keys.key_down(Key::ShiftLeft) || keys.key_down(Key::ShiftRight);
                    editor.index = (editor.index + if back { n - 1 } else { 1 }) % n;
                    editor.error.clear();
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_asset_id_cannot_select_a_filename_containing_a_missing_id() {
        let missing = AssetId::random().unwrap();
        let actual = AssetId::random().unwrap();
        let path = format!("sound-{missing}.wav");
        let dir = std::env::temp_dir().join(format!("ube-field-picker-{actual}"));
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join(&path), []).unwrap();
        std::fs::write(
            dir.join(format!("{path}.meta")),
            serde_json::to_vec(&serde_json::json!({"id":actual,"importer":"audio","settings":{}}))
                .unwrap(),
        )
        .unwrap();
        let root = engine_assets::AssetRoot::discover(Some(&dir)).unwrap();
        let registry = AssetRegistry::scan(&root).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        let mut picker = AssetPicker::default();
        picker.search(&missing.to_string(), &registry);
        assert!(
            picker.value().is_err(),
            "a missing ID must never resolve through a filename"
        );
        for query in [actual.to_string(), path, "SOUND".into()] {
            picker.search(&query, &registry);
            assert_eq!(
                picker.value().unwrap(),
                ComponentValue::String(actual.to_string())
            );
        }
        picker.search("", &registry);
        assert_eq!(picker.value().unwrap(), ComponentValue::Null);
    }
}
