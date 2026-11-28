mod bindings;
use crate::{input::InputKey, settings::SettingsPreferences};
use egui::{Align2, Color32, FontId, Pos2, Rect, Vec2};

use engine_core::{AntiAliasing, PresentPreference, WindowMode};

#[derive(Clone, Copy)]
enum Setting {
    Sensitivity,
    InvertY,
    Master,
    Music,
    Effects,
    Ambient,
    Interface,
    Voice,
    WindowSize,
    DisplayMode,
    Presentation,
    EdgeSmoothing,
}
use Setting::*;
const ROWS: [(Setting, &str); 12] = [
    (Sensitivity, "Mouse sensitivity"),
    (InvertY, "Invert mouse Y"),
    (Master, "Master volume"),
    (Music, "Music volume"),
    (Effects, "Effects volume"),
    (Ambient, "Ambient volume"),
    (Interface, "Interface volume"),
    (Voice, "Voice volume"),
    (WindowSize, "Window size"),
    (DisplayMode, "Window mode"),
    (Presentation, "Frame presentation"),
    (EdgeSmoothing, "Anti-aliasing"),
];
fn cycle<T: Copy + Eq>(value: T, choices: &[T], step: i8) -> T {
    let index = choices
        .iter()
        .position(|v| *v == value)
        .expect("current setting included");
    let next = (index as isize + isize::from(step)).rem_euclid(choices.len() as isize);
    choices[next as usize]
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum MenuAction {
    Stay,
    Apply,
    Cancel,
}

#[derive(Clone, Copy)]
enum Button {
    Controls,
    Binding(bindings::Command),
    Adjust(usize, i8),
    Apply,
    Cancel,
    Previous,
    Next,
}

pub(super) struct SettingsMenu {
    pub draft: SettingsPreferences,
    pub error: Option<String>,
    selected: usize,
    opener: InputKey,
    editor: Option<bindings::Editor>,
    sizes: Vec<(u32, u32)>,
    fallback: bool,
    supports_msaa4: bool,
    pixel_scale: f32,
    buttons: Vec<(Rect, Button)>,
}

impl SettingsMenu {
    pub fn new(
        draft: SettingsPreferences,
        opener: InputKey,
        fallback: bool,
        supports_msaa4: bool,
    ) -> Self {
        let mut sizes = vec![
            (640, 480),
            (800, 600),
            (1024, 768),
            (1280, 720),
            (1600, 900),
            (1920, 1080),
            (2560, 1440),
            (3840, 2160),
        ];
        sizes.push((draft.window.width, draft.window.height));
        sizes.sort_unstable();
        sizes.dedup();
        Self {
            sizes,
            fallback,
            supports_msaa4,
            opener,
            editor: None,
            draft,
            selected: 0,
            error: None,
            pixel_scale: 1.,
            buttons: Vec::new(),
        }
    }

    fn adjust(&mut self, setting: Setting, step: i8) {
        let draft = &mut self.draft;
        let audio = &mut draft.audio;
        let pointer = &mut draft.input.pointer;
        let bump = |volume: &mut f32| *volume = (*volume + f32::from(step) * 0.05).clamp(0., 1.);
        match setting {
            Sensitivity => {
                pointer.sensitivity = (pointer.sensitivity + f32::from(step) * 0.0005).clamp(0., 1.)
            }
            InvertY => pointer.invert_y = !pointer.invert_y,
            Master => bump(&mut audio.master),
            Music => bump(&mut audio.music),
            Effects => bump(&mut audio.sfx),
            Ambient => bump(&mut audio.ambient),
            Interface => bump(&mut audio.ui),
            Voice => bump(&mut audio.voice),
            WindowSize => {
                (draft.window.width, draft.window.height) =
                    cycle((draft.window.width, draft.window.height), &self.sizes, step)
            }
            DisplayMode => {
                draft.window.mode = cycle(
                    draft.window.mode,
                    &[
                        WindowMode::Windowed,
                        WindowMode::Maximized,
                        WindowMode::BorderlessFullscreen,
                    ],
                    step,
                )
            }
            EdgeSmoothing => {
                draft.render.anti_aliasing = cycle(
                    draft.render.anti_aliasing,
                    &[AntiAliasing::Off, AntiAliasing::Fxaa, AntiAliasing::Msaa4],
                    step,
                )
            }
            Presentation => {
                draft.render.present_mode = cycle(
                    draft.render.present_mode,
                    &[
                        PresentPreference::Vsync,
                        PresentPreference::Uncapped,
                        PresentPreference::Mailbox,
                    ],
                    step,
                )
            }
        }
    }

    fn activate(&mut self, button: Button) -> MenuAction {
        match button {
            Button::Controls => {
                self.editor = if self.editor.is_some() {
                    None
                } else {
                    Some(bindings::Editor::new())
                };
                self.buttons.clear();
            }
            Button::Binding(cmd) => {
                if let Some(editor) = &mut self.editor {
                    editor.command(&mut self.draft.input.bindings, cmd);
                    self.buttons.clear();
                }
            }
            Button::Apply => return MenuAction::Apply,
            Button::Cancel => return MenuAction::Cancel,
            Button::Previous => self.selected = (self.selected + ROWS.len() - 1) % ROWS.len(),
            Button::Next => self.selected = (self.selected + 1) % ROWS.len(),
            Button::Adjust(row, step) => {
                self.selected = row;
                self.adjust(ROWS[row].0, step);
                self.error = None;
            }
        }
        MenuAction::Stay
    }

    pub fn gamepad_pressed(&mut self, button: crate::input::GamepadButton) {
        if let Some(editor) = &mut self.editor {
            editor.pad_pressed(&mut self.draft.input.bindings, button);
        }
    }
    pub fn key(&mut self, key: InputKey) -> MenuAction {
        if let Some(editor) = &mut self.editor
            && let Some(result) = editor.key(&mut self.draft.input.bindings, key, self.opener)
        {
            self.buttons.clear();
            return result;
        }
        let button = match key {
            InputKey::Tab => Button::Controls,
            InputKey::ArrowUp => Button::Previous,
            InputKey::ArrowDown => Button::Next,
            InputKey::ArrowLeft => Button::Adjust(self.selected, -1),
            InputKey::ArrowRight => Button::Adjust(self.selected, 1),
            InputKey::Enter => Button::Apply,
            InputKey::Escape => Button::Cancel,
            _ => return MenuAction::Stay,
        };
        self.activate(button)
    }

    pub fn click(&mut self, pixels: [f64; 2]) -> MenuAction {
        let pos = egui::pos2(pixels[0] as f32, pixels[1] as f32) / self.pixel_scale;
        let hit = self
            .buttons
            .iter()
            .find(|(rect, _)| rect.contains(pos))
            .map(|(_, b)| *b);
        hit.map_or(MenuAction::Stay, |b| self.activate(b))
    }

    pub fn draw(&mut self, context: &egui::Context) {
        let screen = context.content_rect();
        self.pixel_scale = context.pixels_per_point();
        self.buttons.clear();
        let painter = context.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("game_settings"),
        ));
        painter.rect_filled(screen, 0., Color32::from_black_alpha(175));
        let full_height = 135. + 34. * ROWS.len() as f32;
        let compact = screen.height() < full_height;
        let height = if self.editor.is_some() {
            302.
        } else if compact {
            204.
        } else {
            full_height
        };
        let size = Vec2::new(485., height).min(screen.size());
        let panel = Rect::from_center_size(screen.center(), size);
        let painter = painter.with_clip_rect(panel);
        painter.rect_filled(panel, 5., Color32::from_rgb(25, 32, 38));
        let text = |pos, align, value: &str, font| {
            painter.text(
                pos,
                align,
                value,
                FontId::proportional(font),
                Color32::WHITE,
            );
        };
        let mut button = |rect: Rect, label: &str, action| {
            painter.rect_filled(rect, 3., Color32::from_rgb(49, 70, 80));
            text(rect.center(), Align2::CENTER_CENTER, label, 14.);
            self.buttons.push((rect, action));
        };
        let x = panel.left() + 12.;
        let right = panel.right() - 12.;
        text(
            Pos2::new(x, panel.top() + 9.),
            Align2::LEFT_TOP,
            if self.editor.is_some() {
                "Controls"
            } else {
                "Game settings"
            },
            21.,
        );
        if self.editor.as_ref().is_none_or(bindings::Editor::browsing) {
            button(
                Rect::from_min_size(
                    Pos2::new(right - 124., panel.top() + 8.),
                    Vec2::new(124., 25.),
                ),
                if self.editor.is_some() {
                    "Settings (Tab)"
                } else {
                    "Controls (Tab)"
                },
                Button::Controls,
            );
        }
        let footer_y = panel.bottom() - 25.;
        if let Some(editor) = &self.editor {
            editor.draw(
                &self.draft.input.bindings,
                &painter,
                panel,
                |r, label, command| button(r, label, Button::Binding(command)),
            );
            if !editor.browsing() {
                return;
            }
        } else {
            let a = self.draft.audio;
            let pointer = self.draft.input.pointer;
            let percent = |value: f32| format!("{:.0}%", value * 100.);
            let rows = if compact {
                self.selected..self.selected + 1
            } else {
                0..ROWS.len()
            };
            for (offset, row) in rows.enumerate() {
                let y = panel.top() + 60. + 34. * offset as f32;
                let center = Pos2::new(x, y);
                if row == self.selected {
                    painter.rect_filled(
                        Rect::from_min_size(
                            center - Vec2::new(6., 15.),
                            Vec2::new(size.x - 12., 30.),
                        ),
                        3.,
                        Color32::from_rgb(39, 54, 61),
                    );
                }
                let (setting, label) = ROWS[row];
                text(center, Align2::LEFT_CENTER, label, 15.);
                let value = match setting {
                    Sensitivity => format!("{:.4}", pointer.sensitivity),
                    InvertY => if pointer.invert_y { "On" } else { "Off" }.into(),
                    Master => percent(a.master),
                    Music => percent(a.music),
                    Effects => percent(a.sfx),
                    Ambient => percent(a.ambient),
                    Interface => percent(a.ui),
                    Voice => percent(a.voice),
                    WindowSize => {
                        format!("{} × {}", self.draft.window.width, self.draft.window.height)
                    }
                    DisplayMode => match self.draft.window.mode {
                        WindowMode::Windowed => "Windowed",
                        WindowMode::Maximized => "Maximized",
                        WindowMode::BorderlessFullscreen => "Fullscreen",
                    }
                    .into(),
                    EdgeSmoothing => match self.draft.render.anti_aliasing {
                        AntiAliasing::Off => "Off",
                        AntiAliasing::Fxaa => "FXAA",
                        AntiAliasing::Msaa4 if self.supports_msaa4 => "4× MSAA",
                        AntiAliasing::Msaa4 => "4× MSAA → FXAA",
                    }
                    .into(),
                    Presentation => match self.draft.render.present_mode {
                        PresentPreference::Vsync => "VSync",
                        PresentPreference::Uncapped => "Uncapped",
                        PresentPreference::Mailbox => "Mailbox",
                    }
                    .into(),
                };
                text(
                    Pos2::new(right - 78., y),
                    Align2::CENTER_CENTER,
                    &value,
                    14.,
                );
                for (dx, label, step) in [(144., "−", -1), (12., "+", 1)] {
                    button(
                        Rect::from_center_size(Pos2::new(right - dx, y), Vec2::new(24., 26.)),
                        label,
                        Button::Adjust(row, step),
                    );
                }
            }
            if compact {
                for (dx, label, action) in [
                    (0., "Previous", Button::Previous),
                    (90., "Next", Button::Next),
                ] {
                    button(
                        Rect::from_min_size(
                            Pos2::new(x + dx, panel.top() + 82.),
                            Vec2::new(80., 24.),
                        ),
                        label,
                        action,
                    );
                }
            }
            if self.fallback && self.error.is_none() {
                text(
                    Pos2::new(x, footer_y - 32.),
                    Align2::LEFT_CENTER,
                    "VSync is active as the display fallback.",
                    12.,
                );
            }
        }
        if let Some(error) = &self.error {
            text(
                Pos2::new(x, footer_y - 30.),
                Align2::LEFT_CENTER,
                &format!("Save failed: {error}"),
                12.,
            );
        }
        button(
            Rect::from_center_size(Pos2::new(x + 64., footer_y), Vec2::new(126., 28.)),
            "Apply (Enter)",
            Button::Apply,
        );
        button(
            Rect::from_center_size(Pos2::new(right - 64., footer_y), Vec2::new(126., 28.)),
            "Cancel (Esc)",
            Button::Cancel,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_window_size_and_display_options_round_trip_before_apply() {
        let mut prefs = crate::AppConfig::new("display")
            .settings_preferences()
            .unwrap();
        prefs.window.width = 913;
        prefs.window.height = 607;
        let mut menu = SettingsMenu::new(prefs.clone(), InputKey::F2, false, true);
        menu.adjust(WindowSize, 1);
        assert_eq!(
            (menu.draft.window.width, menu.draft.window.height),
            (1024, 768)
        );
        menu.adjust(WindowSize, -1);
        for setting in [DisplayMode, Presentation, EdgeSmoothing] {
            menu.adjust(setting, -1);
            menu.adjust(setting, 1);
        }
        assert_eq!(menu.draft, prefs);
    }

    #[test]
    fn editing_draft_preserves_bindings_and_cancel_leaves_original_untouched() {
        let cfg = crate::AppConfig::new("test");
        let original = cfg.settings_preferences().unwrap();
        let mut menu = SettingsMenu::new(original.clone(), InputKey::F2, false, true);
        menu.key(InputKey::ArrowDown);
        menu.key(InputKey::ArrowRight);
        menu.key(InputKey::ArrowDown);
        menu.key(InputKey::ArrowLeft);
        assert_ne!(
            original.input.pointer.invert_y,
            menu.draft.input.pointer.invert_y
        );
        assert!(menu.draft.audio.master < original.audio.master);
        assert_eq!(menu.draft.input.bindings, original.input.bindings);
        assert_eq!(menu.key(InputKey::Escape), MenuAction::Cancel);
        assert_eq!(cfg.settings_preferences().unwrap(), original);
        menu.draft.validate().unwrap();
    }
}
