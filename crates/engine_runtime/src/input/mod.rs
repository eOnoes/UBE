//! Engine-owned action mapping; no platform/backend library types in the game API.
pub(crate) mod gamepad;
pub mod preferences;
mod system;
pub use engine_platform::{InputMouseButton, Key as InputKey};
pub use gamepad::GamepadSettings;
use std::{borrow::Borrow, collections::BTreeMap, sync::Arc};
pub use system::InputSystem;
use thiserror::Error;

pub mod actions {
    pub const FORWARD: &str = "engine.forward";
    pub const BACKWARD: &str = "engine.backward";
    pub const LEFT: &str = "engine.left";
    pub const RIGHT: &str = "engine.right";
    pub const JUMP: &str = "engine.jump";
    pub const SPRINT: &str = "engine.sprint";
    pub const CROUCH: &str = "engine.crouch";
    pub const PRONE: &str = "engine.prone";
    pub const CYCLE_CAMERA: &str = "engine.cycle_camera";
    pub const LOOK_X: &str = "engine.look_x";
    pub const LOOK_Y: &str = "engine.look_y";
    pub const LOOK: &str = "engine.look";
    pub const BACK: &str = "engine.back";
}
pub mod contexts {
    pub const GAMEPLAY: &str = "gameplay";
    pub const UI: &str = "ui";
    pub const INSPECTOR: &str = "inspector";
}

/// Canonical name keys are shared within each map; clones are inexpensive.
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub struct ActionId(Arc<str>);
impl ActionId {
    pub fn new(name: impl AsRef<str>) -> Result<Self, InputError> {
        let name = name.as_ref();
        if name.is_empty()
            || name.len() > 128
            || !name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-/".contains(c))
        {
            return Err(InputError::InvalidName(name.into()));
        }
        Ok(Self(Arc::from(name)))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl Borrow<str> for ActionId {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

#[derive(Clone, Debug, Error, PartialEq)]
pub enum InputError {
    #[error("invalid input name: {0}")]
    InvalidName(String),
    #[error("input context is unknown, reserved or already registered: {0}")]
    Context(String),
    #[error("action is not bound in the requested context: {0}")]
    Action(String),
    #[error("invalid pointer settings: sensitivity must be finite in 0..=1")]
    Pointer,
    #[error(
        "invalid gamepad settings: dead zone 0..=0.95, response exponent 0.25..=4, look speed 0..=20 radians/second; all finite"
    )]
    Gamepad,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CursorPolicy {
    Release,
    HoldToLook,
}
#[derive(
    Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(deny_unknown_fields)]
pub enum WheelDirection {
    Up,
    Down,
    Left,
    Right,
}
#[derive(
    Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(deny_unknown_fields)]
pub enum GamepadButton {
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
}
#[derive(
    Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(deny_unknown_fields)]
pub enum GamepadAxis {
    LeftX,
    LeftY,
    RightX,
    RightY,
    LeftTrigger,
    RightTrigger,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum AxisDirection {
    Both,
    Positive,
    Negative,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum InputBinding {
    Key(#[serde(with = "preferences::KeyDef")] InputKey),
    MouseButton(#[serde(with = "preferences::MouseDef")] InputMouseButton),
    Wheel(WheelDirection),
    GamepadButton(GamepadButton),
    GamepadAxis {
        axis: GamepadAxis,
        direction: AxisDirection,
    },
}
impl InputBinding {
    /// Short player-facing label suitable for a HUD action prompt.
    pub fn label(self) -> String {
        match self {
            InputBinding::Key(key) => format!("{key:?}"),
            InputBinding::GamepadButton(button) => format!("Pad {button:?}"),
            InputBinding::GamepadAxis { axis, direction } => format!("Pad {axis:?} {direction:?}"),
            InputBinding::MouseButton(button) => format!("Mouse {button:?}"),
            InputBinding::Wheel(direction) => format!("Wheel {direction:?}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PointerSettings {
    pub sensitivity: f32,
    pub invert_y: bool,
}
impl Default for PointerSettings {
    fn default() -> Self {
        Self {
            sensitivity: 0.003,
            invert_y: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct InputContext {
    pub(super) id: ActionId,
    pub(super) block_lower: bool,
    pub(super) consumes: bool,
    pub(super) cursor: CursorPolicy,
}
impl InputContext {
    pub fn new(name: impl AsRef<str>) -> Result<Self, InputError> {
        Ok(Self {
            id: ActionId::new(name)?,
            block_lower: true,
            consumes: true,
            cursor: CursorPolicy::Release,
        })
    }
    pub fn with_block_lower(mut self, block: bool) -> Self {
        self.block_lower = block;
        self
    }
    pub fn with_consuming(mut self, consumes: bool) -> Self {
        self.consumes = consumes;
        self
    }
    pub fn with_cursor_policy(mut self, policy: CursorPolicy) -> Self {
        self.cursor = policy;
        self
    }
}
#[derive(Clone, Debug)]
pub struct InputMap {
    pub(super) contexts: BTreeMap<ActionId, InputContext>,
    pub(super) bindings: BTreeMap<ActionId, BTreeMap<ActionId, Vec<InputBinding>>>,
    pub(super) pointer: PointerSettings,
    pub(super) gamepad: GamepadSettings,
}
impl InputMap {
    pub fn empty() -> Self {
        let mut map = Self {
            contexts: BTreeMap::new(),
            bindings: BTreeMap::new(),
            pointer: PointerSettings::default(),
            gamepad: GamepadSettings::default(),
        };
        for (name, block, cursor) in [
            (contexts::GAMEPLAY, false, CursorPolicy::HoldToLook),
            (contexts::UI, true, CursorPolicy::Release),
            (contexts::INSPECTOR, true, CursorPolicy::Release),
        ] {
            let id = ActionId(Arc::from(name));
            map.contexts.insert(
                id.clone(),
                InputContext {
                    id,
                    block_lower: block,
                    consumes: true,
                    cursor,
                },
            );
        }
        map
    }
    pub fn with_pointer_settings(mut self, settings: PointerSettings) -> Self {
        self.pointer = settings;
        self
    }
    pub fn with_gamepad_settings(mut self, settings: GamepadSettings) -> Self {
        self.gamepad = settings;
        self
    }
    pub fn validate(&self) -> Result<(), InputError> {
        self.gamepad.validate()?;
        if !self.pointer.sensitivity.is_finite() || !(0.0..=1.0).contains(&self.pointer.sensitivity)
        {
            Err(InputError::Pointer)
        } else {
            Ok(())
        }
    }
    pub fn add_context(&mut self, context: InputContext) -> Result<(), InputError> {
        if self.contexts.contains_key(context.id.as_str()) {
            return Err(InputError::Context(context.id.as_str().into()));
        }
        self.contexts.insert(context.id.clone(), context);
        Ok(())
    }
    pub fn bind(
        &mut self,
        action: impl AsRef<str>,
        binding: InputBinding,
    ) -> Result<ActionId, InputError> {
        self.bind_in(contexts::GAMEPLAY, action, binding)
    }
    pub fn bind_in(
        &mut self,
        context: &str,
        action: impl AsRef<str>,
        binding: InputBinding,
    ) -> Result<ActionId, InputError> {
        if context == contexts::INSPECTOR {
            return Err(InputError::Context(
                "inspector bindings are engine-owned".into(),
            ));
        }
        let key = self
            .contexts
            .get_key_value(context)
            .ok_or_else(|| InputError::Context(context.into()))?
            .0
            .clone();
        let id = ActionId::new(action)?;
        let actions = self.bindings.entry(key).or_default();
        let bindings = actions.entry(id.clone()).or_default();
        if !bindings.contains(&binding) {
            bindings.push(binding);
        }
        Ok(actions
            .get_key_value(id.as_str())
            .map(|(key, _)| key.clone())
            .unwrap_or(id))
    }
    /// Physical inputs for one registered action in their configured order.
    pub fn bindings_for(&self, context: &str, action: &str) -> &[InputBinding] {
        self.bindings
            .get(context)
            .and_then(|actions| actions.get(action))
            .map_or(&[], Vec::as_slice)
    }
    pub fn rebind(&mut self, action: &str, binding: InputBinding) -> Result<(), InputError> {
        self.rebind_in(contexts::GAMEPLAY, action, vec![binding])
    }
    pub fn rebind_in(
        &mut self,
        context: &str,
        action: &str,
        bindings: Vec<InputBinding>,
    ) -> Result<(), InputError> {
        let value = self
            .bindings
            .get_mut(context)
            .and_then(|m| m.get_mut(action))
            .ok_or_else(|| InputError::Action(action.into()))?;
        let mut unique = Vec::new();
        for binding in bindings {
            if !unique.contains(&binding) {
                unique.push(binding);
            }
        }
        *value = unique;
        Ok(())
    }
}
impl Default for InputMap {
    fn default() -> Self {
        let mut map = Self::empty();
        let bindings = [
            (actions::FORWARD, InputBinding::Key(InputKey::W)),
            (actions::BACKWARD, InputBinding::Key(InputKey::S)),
            (actions::LEFT, InputBinding::Key(InputKey::A)),
            (actions::RIGHT, InputBinding::Key(InputKey::D)),
            (actions::JUMP, InputBinding::Key(InputKey::Space)),
            (actions::SPRINT, InputBinding::Key(InputKey::ShiftLeft)),
            (actions::CROUCH, InputBinding::Key(InputKey::ControlLeft)),
            (actions::PRONE, InputBinding::Key(InputKey::Z)),
            (actions::CYCLE_CAMERA, InputBinding::Key(InputKey::V)),
            (
                actions::LOOK,
                InputBinding::MouseButton(InputMouseButton::Right),
            ),
            (actions::BACK, InputBinding::Key(InputKey::Escape)),
        ];
        for (name, binding) in bindings {
            let context = ActionId(Arc::from(contexts::GAMEPLAY));
            map.bindings
                .entry(context)
                .or_default()
                .insert(ActionId(Arc::from(name)), vec![binding]);
        }
        for (action, axis, direction) in [
            (
                actions::FORWARD,
                GamepadAxis::LeftY,
                AxisDirection::Negative,
            ),
            (
                actions::BACKWARD,
                GamepadAxis::LeftY,
                AxisDirection::Positive,
            ),
            (actions::LEFT, GamepadAxis::LeftX, AxisDirection::Negative),
            (actions::RIGHT, GamepadAxis::LeftX, AxisDirection::Positive),
            (actions::LOOK_X, GamepadAxis::RightX, AxisDirection::Both),
            (actions::LOOK_Y, GamepadAxis::RightY, AxisDirection::Both),
        ] {
            map.bind(action, InputBinding::GamepadAxis { axis, direction })
                .expect("engine default binding");
        }
        for (action, button) in [
            (actions::JUMP, GamepadButton::South),
            (actions::SPRINT, GamepadButton::LeftStick),
            (actions::CROUCH, GamepadButton::East),
            (actions::PRONE, GamepadButton::DpadDown),
            (actions::CYCLE_CAMERA, GamepadButton::DpadUp),
            (actions::BACK, GamepadButton::Select),
        ] {
            map.bind(action, InputBinding::GamepadButton(button))
                .expect("engine default binding");
        }
        map
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum InputCommand {
    Rebind {
        context: ActionId,
        action: ActionId,
        bindings: Vec<InputBinding>,
    },
    PushContext(ActionId),
    PopContext,
}
impl InputCommand {
    pub fn rebind(action: &str, binding: InputBinding) -> Result<Self, InputError> {
        Ok(Self::Rebind {
            context: ActionId::new(contexts::GAMEPLAY)?,
            action: ActionId::new(action)?,
            bindings: vec![binding],
        })
    }
    pub fn push_context(name: &str) -> Result<Self, InputError> {
        Ok(Self::PushContext(ActionId::new(name)?))
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ActionValue {
    pub just_pressed: bool,
    pub held: bool,
    pub just_released: bool,
    pub value: f32,
}
#[derive(Clone, Debug, Default)]
pub struct ActionState {
    pub(super) data: BTreeMap<ActionId, BTreeMap<ActionId, ActionValue>>,
    pub(super) order: Vec<ActionId>,
}
impl ActionState {
    pub fn in_context<'a>(&'a self, context: &'a str) -> ActionView<'a> {
        ActionView {
            state: self,
            context,
        }
    }
    pub fn get(&self, action: &str) -> ActionValue {
        for context in self.order.iter().rev() {
            let value = self.in_context(context.as_str()).get(action);
            if value.held || value.just_pressed || value.just_released || value.value != 0.0 {
                return value;
            }
        }
        ActionValue::default()
    }
    pub fn just_pressed(&self, action: &str) -> bool {
        self.get(action).just_pressed
    }
    pub fn held(&self, action: &str) -> bool {
        self.get(action).held
    }
    pub fn just_released(&self, action: &str) -> bool {
        self.get(action).just_released
    }
    pub fn value(&self, action: &str) -> f32 {
        self.get(action).value
    }
}
pub struct ActionView<'a> {
    state: &'a ActionState,
    context: &'a str,
}
impl ActionView<'_> {
    pub fn get(&self, action: &str) -> ActionValue {
        self.state
            .data
            .get(self.context)
            .and_then(|m| m.get(action))
            .copied()
            .unwrap_or_default()
    }
    pub fn just_pressed(&self, action: &str) -> bool {
        self.get(action).just_pressed
    }
    pub fn held(&self, action: &str) -> bool {
        self.get(action).held
    }
    pub fn just_released(&self, action: &str) -> bool {
        self.get(action).just_released
    }
    pub fn value(&self, action: &str) -> f32 {
        self.get(action).value
    }
}

#[cfg(test)]
mod map_tests {
    use super::*;
    #[test]
    fn batch_rebind_deduplicates_one_physical_wheel_contributor() {
        let mut map = InputMap::default();
        map.bind("zoom", InputBinding::Wheel(WheelDirection::Up))
            .unwrap();
        map.rebind_in(
            contexts::GAMEPLAY,
            "zoom",
            vec![InputBinding::Wheel(WheelDirection::Up); 2],
        )
        .unwrap();
        let mut system = InputSystem::new(map).unwrap();
        system.wheel(0.0, 1.0);
        assert_eq!(system.consume().value("zoom"), 1.0);
    }
    #[test]
    fn validation_and_invalid_rebinds_leave_existing_map_usable() {
        assert!(ActionId::new("").is_err());
        assert!(ActionId::new("bad name").is_err());
        assert!(
            InputMap::default()
                .with_pointer_settings(PointerSettings {
                    sensitivity: f32::NAN,
                    invert_y: false
                })
                .validate()
                .is_err()
        );
        let mut map = InputMap::default();
        map.bind("fire", InputBinding::Key(InputKey::E)).unwrap();
        assert!(
            map.rebind("missing", InputBinding::Key(InputKey::Q))
                .is_err()
        );
        assert!(
            map.bind_in(contexts::INSPECTOR, "fire", InputBinding::Key(InputKey::E))
                .is_err()
        );
        let mut input = InputSystem::new(map).unwrap();
        input.key(InputKey::E, true, false);
        assert!(input.consume().just_pressed("fire"));
    }
}
