use super::MenuAction;
use crate::input::{
    AxisDirection, GamepadAxis, GamepadButton, InputBinding, InputKey,
    preferences::{BindingPreference, MAX_ACTION_BINDINGS},
};
use egui::{Align2, Color32, FontId, Painter, Pos2, Rect, Vec2};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Edit {
    Browse,
    Key,
    Pad(usize),
}

#[derive(Clone, Copy)]
pub(super) enum Command {
    Action(i8),
    Slot(i8),
    Key,
    Pad,
    Remove,
    Choose,
    Back,
}

pub(super) struct Editor {
    row: usize,
    slot: usize,
    edit: Edit,
    notice: Option<String>,
    pad_choices: Vec<InputBinding>,
}

fn wrap(index: usize, count: usize, step: i8) -> usize {
    (index as isize + isize::from(step)).rem_euclid(count as isize) as usize
}

impl Editor {
    pub fn new() -> Self {
        use GamepadButton::*;
        let mut choices: Vec<_> = [
            South,
            East,
            North,
            West,
            LeftShoulder,
            RightShoulder,
            LeftTrigger,
            RightTrigger,
            Select,
            Start,
            LeftStick,
            RightStick,
            DpadUp,
            DpadDown,
            DpadLeft,
            DpadRight,
        ]
        .into_iter()
        .map(InputBinding::GamepadButton)
        .collect();
        for axis in [
            GamepadAxis::LeftX,
            GamepadAxis::LeftY,
            GamepadAxis::RightX,
            GamepadAxis::RightY,
            GamepadAxis::LeftTrigger,
            GamepadAxis::RightTrigger,
        ] {
            for direction in [
                AxisDirection::Both,
                AxisDirection::Positive,
                AxisDirection::Negative,
            ] {
                if matches!(axis, GamepadAxis::LeftTrigger | GamepadAxis::RightTrigger)
                    && direction == AxisDirection::Negative
                {
                    continue;
                }
                choices.push(InputBinding::GamepadAxis { axis, direction });
            }
        }
        Self {
            row: 0,
            slot: 0,
            edit: Edit::Browse,
            notice: None,
            pad_choices: choices,
        }
    }

    pub fn browsing(&self) -> bool {
        self.edit == Edit::Browse
    }

    fn assign(&mut self, rows: &mut [BindingPreference], value: InputBinding) {
        let row = &mut rows[self.row];
        if row
            .bindings
            .iter()
            .enumerate()
            .any(|(n, b)| n != self.slot && *b == value)
        {
            self.notice = Some("This action already has that input.".into());
            return;
        }
        if self.slot == row.bindings.len() {
            row.bindings.push(value);
        } else {
            row.bindings[self.slot] = value;
        }
        self.edit = Edit::Browse;
        self.notice = rows
            .iter()
            .enumerate()
            .find(|(i, other)| {
                *i != self.row
                    && other.context == rows[self.row].context
                    && other.bindings.contains(&value)
            })
            .map(|(_, other)| format!("Also used by {}", other.action));
    }

    pub fn pad_pressed(&mut self, rows: &mut [BindingPreference], button: GamepadButton) {
        if matches!(self.edit, Edit::Pad(_)) {
            self.assign(rows, InputBinding::GamepadButton(button));
        }
    }

    pub fn command(&mut self, rows: &mut [BindingPreference], cmd: Command) {
        if rows.is_empty() {
            return;
        }
        self.notice = None;
        if !self.browsing() {
            match (self.edit, cmd) {
                (_, Command::Back) => self.edit = Edit::Browse,
                (Edit::Pad(n), Command::Slot(step)) => {
                    self.edit = Edit::Pad(wrap(n, self.pad_choices.len(), step))
                }
                (Edit::Pad(n), Command::Choose) => self.assign(rows, self.pad_choices[n]),
                _ => {}
            }
            return;
        }
        let row = &mut rows[self.row];
        match cmd {
            Command::Action(step) => {
                self.row = wrap(self.row, rows.len(), step);
                self.slot = 0;
            }
            Command::Slot(step) => {
                self.slot = wrap(
                    self.slot,
                    (row.bindings.len() + 1).min(MAX_ACTION_BINDINGS),
                    step,
                )
            }
            Command::Key => self.edit = Edit::Key,
            Command::Pad => {
                self.edit = Edit::Pad(
                    row.bindings
                        .get(self.slot)
                        .and_then(|current| self.pad_choices.iter().position(|b| b == current))
                        .unwrap_or(0),
                )
            }
            Command::Remove if self.slot < row.bindings.len() => {
                row.bindings.remove(self.slot);
            }
            _ => {}
        }
    }

    /// None leaves the general menu to handle Tab, Apply or Cancel.
    pub fn key(
        &mut self,
        rows: &mut [BindingPreference],
        key: InputKey,
        opener: InputKey,
    ) -> Option<MenuAction> {
        if self.edit == Edit::Key && key != InputKey::Escape {
            if key == opener || key == InputKey::F3 {
                self.notice = Some("Reserved for an engine menu. Choose another key.".into());
            } else {
                self.assign(rows, InputBinding::Key(key));
            }
        } else {
            let command = match key {
                InputKey::Escape if !self.browsing() => Command::Back,
                InputKey::Enter if !self.browsing() => Command::Choose,
                InputKey::Tab | InputKey::Enter | InputKey::Escape if self.browsing() => {
                    return None;
                }
                InputKey::ArrowUp => Command::Action(-1),
                InputKey::ArrowDown => Command::Action(1),
                InputKey::ArrowLeft => Command::Slot(-1),
                InputKey::ArrowRight => Command::Slot(1),
                InputKey::K => Command::Key,
                InputKey::G => Command::Pad,
                InputKey::Delete => Command::Remove,
                _ => return Some(MenuAction::Stay),
            };
            self.command(rows, command);
        }
        Some(MenuAction::Stay)
    }

    pub fn draw(
        &self,
        rows: &[BindingPreference],
        painter: &Painter,
        panel: Rect,
        mut button: impl FnMut(Rect, &str, Command),
    ) {
        let x = panel.left() + 12.;
        let w = panel.width() - 24.;
        let y = panel.top() + 51.;
        let line = |dy, text: &str| {
            painter.text(
                Pos2::new(x, y + dy),
                Align2::LEFT_CENTER,
                text,
                FontId::proportional(14.),
                Color32::WHITE,
            );
        };
        let Some(row) = rows.get(self.row) else {
            line(0., "No registered actions.");
            return;
        };
        let mut control = |column: usize, count: usize, dy: f32, title: &str, command| {
            let width = w / count as f32;
            button(
                Rect::from_min_size(
                    Pos2::new(x + width * column as f32, y + dy),
                    Vec2::new(width - 4., 25.),
                ),
                title,
                command,
            );
        };
        line(0., &format!("{} / {}", row.context, row.action));
        let value = row
            .bindings
            .get(self.slot)
            .copied()
            .map(InputBinding::label)
            .unwrap_or_else(|| "Add input".into());
        line(28., &format!("Input {}   {}", self.slot + 1, value));
        match self.edit {
            Edit::Browse => {
                control(0, 2, 49., "Previous action ↑", Command::Action(-1));
                control(1, 2, 49., "Next action ↓", Command::Action(1));
                control(0, 2, 80., "Previous input ←", Command::Slot(-1));
                control(1, 2, 80., "Next input →", Command::Slot(1));
                control(0, 3, 111., "Set key (K)", Command::Key);
                control(1, 3, 111., "Controller (G)", Command::Pad);
                if self.slot < row.bindings.len() {
                    control(2, 3, 111., "Remove (Del)", Command::Remove);
                }
            }
            Edit::Key => {
                line(61., "Press the key to assign.");
                control(0, 1, 88., "Back (Esc)", Command::Back);
            }
            Edit::Pad(n) => {
                line(57., "Press a controller button or choose an input.");
                line(83., &self.pad_choices[n].label());
                control(0, 4, 105., "Previous", Command::Slot(-1));
                control(1, 4, 105., "Next", Command::Slot(1));
                control(2, 4, 105., "Use (Enter)", Command::Choose);
                control(3, 4, 105., "Back (Esc)", Command::Back);
            }
        }
        if let Some(message) = &self.notice {
            line(155., message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::{InputMap, InputSystem, contexts, preferences::InputPreferences};

    #[test]
    fn replaced_key_captured_button_and_untouched_analog_alternates_reach_live_actions() {
        let mut baseline = InputMap::default();
        let key = InputBinding::Key(InputKey::H);
        let stick = InputBinding::GamepadAxis {
            axis: GamepadAxis::RightY,
            direction: AxisDirection::Negative,
        };
        for binding in [key, stick, InputBinding::Key(InputKey::J)] {
            baseline.bind("demo.signal", binding).unwrap();
        }
        let mut prefs = InputPreferences::capture(&baseline).unwrap();
        let original = prefs.clone();
        let mut editor = Editor::new();
        editor.row = prefs
            .bindings
            .iter()
            .position(|r| r.action == "demo.signal")
            .unwrap();
        let rows = &mut prefs.bindings;
        editor.command(rows, Command::Key);
        editor.key(rows, InputKey::F2, InputKey::F2);
        assert!(!editor.browsing());
        editor.key(rows, InputKey::J, InputKey::F2);
        assert_eq!(
            rows[editor.row].bindings,
            original.bindings[editor.row].bindings
        );
        editor.key(rows, InputKey::L, InputKey::F2);
        editor.command(rows, Command::Slot(-1)); // Add another input.
        editor.command(rows, Command::Pad);
        editor.pad_pressed(rows, GamepadButton::West);
        assert_eq!(
            rows[editor.row].bindings,
            [
                InputBinding::Key(InputKey::L),
                stick,
                InputBinding::Key(InputKey::J),
                InputBinding::GamepadButton(GamepadButton::West)
            ]
        );
        for (i, (old, new)) in original.bindings.iter().zip(rows.iter()).enumerate() {
            if i != editor.row {
                assert_eq!(old, new);
            }
        }
        let mut system = InputSystem::new(baseline.clone()).unwrap();
        system.key(InputKey::H, true, false);
        system.adopt_settings_map(prefs.prepare(&baseline).unwrap());
        assert!(!system.consume().just_pressed("demo.signal"));
        system.key(InputKey::H, true, false);
        assert!(!system.consume().held("demo.signal"));
        system.key(InputKey::L, true, false);
        assert!(system.consume().just_pressed("demo.signal"));
        system.key(InputKey::L, false, false);
        system.gamepad_button(1, GamepadButton::West, true);
        assert!(system.consume().just_pressed("demo.signal"));
        system.gamepad_button(1, GamepadButton::West, false);
        system.gamepad_axis(1, GamepadAxis::RightY, -0.8);
        assert!(system.value_in(contexts::GAMEPLAY, "demo.signal") > 0.7);
    }

    #[test]
    fn full_row_can_remove_and_replace_the_last_slot_and_cancel_capture() {
        let mut editor = Editor::new();
        let mut rows = [BindingPreference {
            context: contexts::GAMEPLAY.into(),
            action: "demo.use".into(),
            bindings: editor.pad_choices[..MAX_ACTION_BINDINGS].to_vec(),
        }];
        editor.command(&mut rows, Command::Slot(-1));
        assert_eq!(editor.slot, MAX_ACTION_BINDINGS - 1);
        editor.command(&mut rows, Command::Remove);
        assert_eq!(rows[0].bindings.len(), editor.slot);
        editor.command(&mut rows, Command::Pad);
        editor.key(&mut rows, InputKey::Escape, InputKey::F2);
        assert_eq!(rows[0].bindings.len(), MAX_ACTION_BINDINGS - 1);
        editor.command(&mut rows, Command::Pad);
        editor.command(&mut rows, Command::Slot(-1));
        editor.command(&mut rows, Command::Choose);
        assert!(matches!(
            rows[0].bindings.last(),
            Some(InputBinding::GamepadAxis { .. })
        ));
        assert_eq!(rows[0].bindings.len(), MAX_ACTION_BINDINGS);
    }
}
