//! Persistent bindings and conditioning only. Context policy belongs to game code.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
pub(crate) const MAX_ACTION_BINDINGS: usize = 16;
#[derive(Serialize, Deserialize)]
#[serde(remote = "InputKey")]
pub(super) enum KeyDef {
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    Space,
    ShiftLeft,
    ShiftRight,
    ControlLeft,
    ControlRight,
    AltLeft,
    AltRight,
    Enter,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    Escape,
    Tab,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    PageUp,
    PageDown,
    BracketLeft,
    BracketRight,
    Minus,
    Equal,
    Comma,
    Period,
    Slash,
    Backslash,
    Semicolon,
    Quote,
    Backquote,
}
#[derive(Serialize, Deserialize)]
#[serde(remote = "InputMouseButton")]
pub(super) enum MouseDef {
    Left,
    Right,
    Middle,
    Back,
    Forward,
    Other(u16),
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BindingPreference {
    pub context: String,
    pub action: String,
    pub bindings: Vec<InputBinding>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InputPreferences {
    pub pointer: PointerSettings,
    pub gamepad: GamepadSettings,
    pub bindings: Vec<BindingPreference>,
}
impl InputPreferences {
    pub fn capture(map: &InputMap) -> Result<Self, String> {
        let value = Self {
            pointer: map.pointer,
            gamepad: map.gamepad,
            bindings: map
                .bindings
                .iter()
                .flat_map(|(context, actions)| {
                    actions.iter().map(|(action, bindings)| BindingPreference {
                        context: context.as_str().into(),
                        action: action.as_str().into(),
                        bindings: bindings.clone(),
                    })
                })
                .collect(),
        };
        value.validate()?;
        Ok(value)
    }
    pub fn validate(&self) -> Result<(), String> {
        InputMap::empty()
            .with_pointer_settings(self.pointer)
            .with_gamepad_settings(self.gamepad)
            .validate()
            .map_err(|e| e.to_string())?;
        if self.bindings.len() > 4096 {
            return Err("settings exceed4096 binding rows".into());
        }
        let mut seen = BTreeSet::new();
        for row in &self.bindings {
            ActionId::new(&row.context)
                .and_then(|_| ActionId::new(&row.action))
                .map_err(|e| e.to_string())?;
            if row.context == contexts::INSPECTOR
                || row.bindings.len() > MAX_ACTION_BINDINGS
                || !seen.insert((&row.context, &row.action))
            {
                return Err("reserved, duplicate or oversized settings binding row".into());
            }
            if row
                .bindings
                .iter()
                .enumerate()
                .any(|(i, b)| row.bindings[..i].contains(b))
            {
                return Err("duplicate physical binding".into());
            }
        }
        Ok(())
    }
    /// Prepare against the game's registered map, preserving new actions and
    /// context routing. Unknown/removed actions reject the whole candidate.
    pub fn prepare(&self, baseline: &InputMap) -> Result<InputMap, String> {
        self.validate()?;
        let mut candidate = baseline.clone();
        for row in &self.bindings {
            candidate
                .rebind_in(&row.context, &row.action, row.bindings.clone())
                .map_err(|e| e.to_string())?;
        }
        candidate.pointer = self.pointer;
        candidate.gamepad = self.gamepad;
        candidate.validate().map_err(|e| e.to_string())?;
        Ok(candidate)
    }
}
