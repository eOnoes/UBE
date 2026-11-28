//! Windows WGI adapter plus engine-owned conditioning and focus safety.
use super::InputError;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GamepadSettings {
    pub enabled: bool,
    /// Radial stick dead zone. Triggers remain linear 0..=1.
    pub dead_zone: f32,
    pub response_exponent: f32,
    pub look_radians_per_second: f32,
}
impl Default for GamepadSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            dead_zone: 0.2,
            response_exponent: 1.5,
            look_radians_per_second: 2.5,
        }
    }
}
impl GamepadSettings {
    pub(super) fn validate(self) -> Result<(), InputError> {
        if !self.dead_zone.is_finite()
            || !(0.0..=0.95).contains(&self.dead_zone)
            || !self.response_exponent.is_finite()
            || !(0.25..=4.0).contains(&self.response_exponent)
            || !self.look_radians_per_second.is_finite()
            || !(0.0..=20.0).contains(&self.look_radians_per_second)
        {
            return Err(InputError::Gamepad);
        }
        Ok(())
    }
}

#[cfg(any(target_os = "windows", test))]
mod routing {
    use super::GamepadSettings;
    use crate::input::{
        GamepadAxis as Axis, GamepadButton as Button, InputSystem, actions, contexts,
    };
    use glam::Vec2;
    use std::collections::{BTreeMap, BTreeSet};

    pub(super) fn stick(x: f32, y: f32, settings: GamepadSettings) -> [f32; 2] {
        if !x.is_finite() || !y.is_finite() {
            return [0.0; 2];
        }
        let value = Vec2::new(x.clamp(-1.0, 1.0), y.clamp(-1.0, 1.0));
        let length = value.length();
        if length <= settings.dead_zone || length == 0.0 {
            return [0.0; 2];
        }
        let magnitude = ((length.min(1.0) - settings.dead_zone) / (1.0 - settings.dead_zone))
            .powf(settings.response_exponent);
        (value / length * magnitude).to_array()
    }
    #[derive(Default)]
    struct Pad {
        axes: BTreeMap<Axis, f32>,
        buttons: BTreeSet<Button>,
        armed: bool,
    }
    pub(super) struct Router {
        settings: GamepadSettings,
        focused: bool,
        pads: BTreeMap<u32, Pad>,
        // First new button per controller, in event order for this poll.
        presses: Vec<(u32, Button)>,
    }
    impl Router {
        pub(super) fn new(settings: GamepadSettings, focused: bool) -> Self {
            Self {
                settings,
                focused,
                pads: BTreeMap::new(),
                presses: Vec::new(),
            }
        }
        pub(super) fn connect(&mut self, id: u32) {
            self.pads.entry(id).or_default();
        }
        pub(super) fn disconnect(&mut self, id: u32, input: &mut InputSystem) {
            self.pads.remove(&id);
            self.presses.retain(|(device, _)| *device != id);
            input.disconnect_gamepad(id);
        }
        pub(super) fn focus(&mut self, focused: bool, input: &mut InputSystem) {
            self.focused = focused;
            self.presses.clear();
            if !focused {
                for (id, pad) in &mut self.pads {
                    pad.armed = false;
                    input.disconnect_gamepad(*id);
                }
            }
        }
        pub(super) fn axis(&mut self, id: u32, axis: Axis, value: f32, input: &mut InputSystem) {
            let Some(pad) = self.pads.get_mut(&id) else {
                return;
            };
            let value = if value.is_finite() {
                value.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            pad.axes.insert(axis, value);
            if !self.focused || !pad.armed {
                return;
            }
            match axis {
                Axis::LeftX | Axis::LeftY | Axis::RightX | Axis::RightY => {
                    let (x, y) = match axis {
                        Axis::LeftX | Axis::LeftY => (Axis::LeftX, Axis::LeftY),
                        _ => (Axis::RightX, Axis::RightY),
                    };
                    let value = stick(
                        *pad.axes.get(&x).unwrap_or(&0.0),
                        *pad.axes.get(&y).unwrap_or(&0.0),
                        self.settings,
                    );
                    input.gamepad_axis(id, x, value[0]);
                    input.gamepad_axis(id, y, value[1]);
                }
                _ => {
                    let button = if axis == Axis::LeftTrigger {
                        Button::LeftTrigger
                    } else {
                        Button::RightTrigger
                    };
                    let pressed = if pad.buttons.contains(&button) {
                        value > 0.65
                    } else {
                        value >= 0.75
                    };
                    input.gamepad_axis(id, axis, value.max(0.0));
                    self.button(id, button, pressed, input);
                }
            }
        }
        pub(super) fn button(
            &mut self,
            id: u32,
            button: Button,
            pressed: bool,
            input: &mut InputSystem,
        ) {
            let Some(pad) = self.pads.get_mut(&id) else {
                return;
            };
            if pressed {
                if pad.buttons.insert(button)
                    && self.focused
                    && pad.armed
                    && !self.presses.iter().any(|(device, _)| *device == id)
                {
                    self.presses.push((id, button));
                }
            } else {
                pad.buttons.remove(&button);
            }
            if self.focused && pad.armed {
                input.gamepad_button(id, button, pressed);
                if input.event_pressed_in(contexts::GAMEPLAY, actions::BACK) {
                    input.cancel_engine_controls();
                }
            }
        }
        /// Arm only after a complete poll observes neutral controls, never mid-event-batch.
        pub(super) fn finish_poll(&mut self) -> Option<Button> {
            if !self.focused {
                return None;
            }
            for pad in self.pads.values_mut() {
                let value = |a| *pad.axes.get(&a).unwrap_or(&0.0);
                if pad.buttons.is_empty()
                    && stick(value(Axis::LeftX), value(Axis::LeftY), self.settings) == [0.0; 2]
                    && stick(value(Axis::RightX), value(Axis::RightY), self.settings) == [0.0; 2]
                    && value(Axis::LeftTrigger) <= 0.05
                    && value(Axis::RightTrigger) <= 0.05
                {
                    pad.armed = true;
                }
            }
            let first = self.presses.first().map(|&(_, button)| button);
            self.presses.clear();
            first
        }
    }
}

#[cfg(target_os = "windows")]
mod native {
    use super::{GamepadSettings, routing::Router};
    use crate::input::{GamepadAxis as Axis, GamepadButton as Button, InputSystem};
    use gilrs::{Axis as NativeAxis, Button as NativeButton, EventType, Gilrs, GilrsBuilder};
    use tracing::{info, warn};

    pub(crate) struct Backend {
        gilrs: Gilrs,
        router: Router,
    }
    impl Backend {
        /// Call only after creating the native window (WGI associates input with it).
        pub(crate) fn new(settings: GamepadSettings, focused: bool) -> Option<Self> {
            if !settings.enabled {
                return None;
            }
            match GilrsBuilder::new()
                .with_default_filters(false)
                .with_force_feedback(false)
                .build()
            {
                Ok(gilrs) => {
                    let mut router = Router::new(settings, focused);
                    for (id, _) in gilrs.gamepads() {
                        if let Ok(id) = u32::try_from(usize::from(id)) {
                            router.connect(id);
                        }
                    }
                    info!(
                        backend = "gilrs-wgi",
                        connected = gilrs.gamepads().count(),
                        "gamepad backend initialized"
                    );
                    Some(Self { gilrs, router })
                }
                Err(error) => {
                    warn!(%error, "gamepad backend unavailable; keyboard/mouse remain active");
                    None
                }
            }
        }
        pub(crate) fn focus(&mut self, focused: bool, input: &mut InputSystem) {
            self.router.focus(focused, input);
        }
        pub(crate) fn poll(
            &mut self,
            input: &mut InputSystem,
        ) -> Option<crate::input::GamepadButton> {
            // Preserve down/up taps even if both arrive before one fixed step.
            while let Some(event) = self.gilrs.next_event() {
                let Ok(id) = u32::try_from(usize::from(event.id)) else {
                    continue;
                };
                route_event(&mut self.router, id, event.event, input);
            }
            self.router.finish_poll()
        }
    }
    fn route_event(router: &mut Router, id: u32, event: EventType, input: &mut InputSystem) {
        match event {
            EventType::Connected => {
                router.connect(id);
                info!(id, "gamepad connected");
            }
            EventType::Disconnected => {
                router.disconnect(id, input);
                info!(id, "gamepad disconnected");
            }
            EventType::AxisChanged(axis, value, _) => route_axis(router, id, axis, value, input),
            EventType::ButtonChanged(button, value, _) => {
                // Gilrs maps analog trigger axes to ButtonChanged on WGI.
                let axis = match button {
                    NativeButton::LeftTrigger2 => Some(Axis::LeftTrigger),
                    NativeButton::RightTrigger2 => Some(Axis::RightTrigger),
                    _ => None,
                };
                if let Some(axis) = axis {
                    router.axis(id, axis, value, input);
                }
            }
            EventType::ButtonPressed(button, _) | EventType::ButtonReleased(button, _) => {
                let pressed = matches!(event, EventType::ButtonPressed(..));
                if let Some(button) = button_mapping(button) {
                    router.button(id, button, pressed, input);
                }
            }
            _ => {}
        }
    }
    fn route_axis(
        router: &mut Router,
        id: u32,
        axis: NativeAxis,
        value: f32,
        input: &mut InputSystem,
    ) {
        let mapped = match axis {
            NativeAxis::LeftStickX => Some((Axis::LeftX, value)),
            NativeAxis::LeftStickY => Some((Axis::LeftY, -value)),
            NativeAxis::RightStickX => Some((Axis::RightX, value)),
            NativeAxis::RightStickY => Some((Axis::RightY, -value)),
            NativeAxis::LeftZ => Some((Axis::LeftTrigger, (value + 1.0) * 0.5)),
            NativeAxis::RightZ => Some((Axis::RightTrigger, (value + 1.0) * 0.5)),
            _ => None,
        };
        if let Some((axis, value)) = mapped {
            router.axis(id, axis, value, input);
        }
        // Default gilrs filters are off to avoid applying a second dead zone.
        // Hat axes therefore need explicit button conversion (including direct reversal).
        if matches!(axis, NativeAxis::DPadX | NativeAxis::DPadY) {
            let (negative, positive) = if axis == NativeAxis::DPadX {
                (Button::DpadLeft, Button::DpadRight)
            } else {
                (Button::DpadDown, Button::DpadUp)
            };
            router.button(id, negative, value < -0.5, input);
            router.button(id, positive, value > 0.5, input);
        }
    }
    fn button_mapping(button: NativeButton) -> Option<Button> {
        Some(match button {
            NativeButton::South => Button::South,
            NativeButton::East => Button::East,
            NativeButton::North => Button::North,
            NativeButton::West => Button::West,
            NativeButton::LeftTrigger => Button::LeftShoulder,
            NativeButton::RightTrigger => Button::RightShoulder,
            NativeButton::LeftTrigger2 => Button::LeftTrigger,
            NativeButton::RightTrigger2 => Button::RightTrigger,
            NativeButton::Select => Button::Select,
            NativeButton::Start => Button::Start,
            NativeButton::LeftThumb => Button::LeftStick,
            NativeButton::RightThumb => Button::RightStick,
            NativeButton::DPadUp => Button::DpadUp,
            NativeButton::DPadDown => Button::DpadDown,
            NativeButton::DPadLeft => Button::DpadLeft,
            NativeButton::DPadRight => Button::DpadRight,
            _ => return None,
        })
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::input::{InputMap, actions, contexts};
        #[test]
        fn native_pad_capture_requires_a_fresh_press_and_drives_the_saved_action() {
            use crate::input::{InputBinding, InputKey};
            use crate::settings_menu::SettingsMenu;
            let mut map = InputMap::default();
            map.bind("demo.save", InputBinding::Key(InputKey::F6))
                .unwrap();
            let config = crate::AppConfig::new("pad").with_input_map(map.clone());
            let mut menu = SettingsMenu::new(
                config.settings_preferences().unwrap(),
                InputKey::F2,
                false,
                true,
            );
            let mut input = InputSystem::new(map.clone()).unwrap();
            let mut router = Router::new(GamepadSettings::default(), true);
            route_event(&mut router, 0, EventType::Connected, &mut input);
            let code = NativeButton::West.to_nec().unwrap();
            let down = EventType::ButtonPressed(NativeButton::West, code);
            let up = EventType::ButtonReleased(NativeButton::West, code);
            route_event(&mut router, 0, down, &mut input);
            assert_eq!(router.finish_poll(), None);
            route_event(&mut router, 0, up, &mut input);
            router.finish_poll();
            // The first registered action is demo.save. Retain its key in slot one.
            for key in [InputKey::Tab, InputKey::ArrowRight, InputKey::G] {
                menu.key(key);
            }
            route_event(&mut router, 0, down, &mut input);
            menu.gamepad_pressed(router.finish_poll().unwrap());
            route_event(&mut router, 0, down, &mut input);
            assert_eq!(router.finish_poll(), None);
            input.adopt_settings_map(menu.draft.input.prepare(&map).unwrap());
            route_event(&mut router, 0, up, &mut input);
            route_event(&mut router, 0, down, &mut input);
            assert!(input.consume().just_pressed("demo.save"));
            route_event(&mut router, 0, up, &mut input);
            input.key(InputKey::F6, true, false);
            assert!(input.consume().just_pressed("demo.save"));
        }

        #[test]
        fn hotplug_rejects_late_stick_events_until_reconnected_and_neutral() {
            use crate::{CameraMode, camera_controller::CameraController};
            use engine_physics::PhysicsWorld;
            let mut router = Router::new(GamepadSettings::default(), true);
            let mut input = InputSystem::new(InputMap::default()).unwrap();
            let mut player = CameraController::new(CameraMode::FirstPerson);
            let mut physics =
                PhysicsWorld::from_scene(&engine_scene::Scene::new(), player.position());
            let mut travel = |input: &mut InputSystem| {
                let start = player.position()[2];
                for _ in 0..30 {
                    player.apply_actions(&input.consume());
                    player.update(std::time::Duration::from_nanos(16_666_667), &mut physics);
                }
                start - player.position()[2]
            };
            route_event(&mut router, 1, EventType::Connected, &mut input);
            router.finish_poll();
            route_axis(&mut router, 1, NativeAxis::LeftStickY, 1., &mut input);
            let normal = travel(&mut input);
            assert!(normal > 1.);
            route_event(&mut router, 1, EventType::Disconnected, &mut input);
            // A neutral report followed by a deflection belongs to the old connection.
            route_axis(&mut router, 1, NativeAxis::LeftStickY, 0., &mut input);
            router.finish_poll();
            route_axis(&mut router, 1, NativeAxis::LeftStickY, 1., &mut input);
            assert_eq!(travel(&mut input), 0.);
            route_event(&mut router, 1, EventType::Connected, &mut input);
            route_axis(&mut router, 1, NativeAxis::LeftStickY, 1., &mut input);
            router.finish_poll();
            assert_eq!(travel(&mut input), 0.);
            route_axis(&mut router, 1, NativeAxis::LeftStickY, 0., &mut input);
            router.finish_poll();
            route_axis(&mut router, 1, NativeAxis::LeftStickY, 1., &mut input);
            assert!((travel(&mut input) - normal).abs() < 0.001);
        }

        #[test]
        fn hotplug_capture_selects_the_first_press_from_a_still_connected_pad() {
            let mut router = Router::new(GamepadSettings::default(), true);
            let mut input = InputSystem::new(InputMap::default()).unwrap();
            for id in [0, 1] {
                route_event(&mut router, id, EventType::Connected, &mut input);
            }
            router.finish_poll();
            for (id, button) in [(0, NativeButton::West), (1, NativeButton::East)] {
                let code = button.to_nec().unwrap();
                route_event(
                    &mut router,
                    id,
                    EventType::ButtonPressed(button, code),
                    &mut input,
                );
                route_event(
                    &mut router,
                    id,
                    EventType::ButtonReleased(button, code),
                    &mut input,
                );
            }
            route_event(&mut router, 0, EventType::Disconnected, &mut input);
            assert_eq!(router.finish_poll(), Some(Button::East));
            assert_eq!(router.finish_poll(), None);
        }

        #[test]
        fn native_event_dispatch_retains_taps_trigger_values_and_disconnects() {
            use crate::input::{AxisDirection, InputBinding};
            let mut map = InputMap::default();
            map.bind(
                "trigger",
                InputBinding::GamepadAxis {
                    axis: Axis::RightTrigger,
                    direction: AxisDirection::Positive,
                },
            )
            .unwrap();
            map.bind(
                "trigger_button",
                InputBinding::GamepadButton(Button::RightTrigger),
            )
            .unwrap();
            let mut input = InputSystem::new(map).unwrap();
            let mut router = Router::new(GamepadSettings::default(), true);
            route_event(&mut router, 0, EventType::Connected, &mut input);
            router.finish_poll();
            let code = NativeButton::South.to_nec().unwrap();
            route_event(
                &mut router,
                0,
                EventType::ButtonPressed(NativeButton::South, code),
                &mut input,
            );
            route_event(
                &mut router,
                0,
                EventType::ButtonReleased(NativeButton::South, code),
                &mut input,
            );
            let state = input.consume();
            assert!(state.just_pressed(actions::JUMP));
            assert!(state.just_released(actions::JUMP));
            route_event(
                &mut router,
                0,
                EventType::ButtonChanged(NativeButton::RightTrigger2, 0.8, code),
                &mut input,
            );
            assert!((input.value_in(contexts::GAMEPLAY, "trigger") - 0.8).abs() < 0.00001);
            assert!(input.consume().just_pressed("trigger_button"));
            route_event(
                &mut router,
                0,
                EventType::ButtonChanged(NativeButton::RightTrigger2, 0.7, code),
                &mut input,
            );
            assert!(input.consume().held("trigger_button"));
            route_event(
                &mut router,
                0,
                EventType::ButtonChanged(NativeButton::RightTrigger2, 0.6, code),
                &mut input,
            );
            assert!(input.consume().just_released("trigger_button"));
            route_event(&mut router, 0, EventType::Disconnected, &mut input);
            assert_eq!(input.value_in(contexts::GAMEPLAY, "trigger"), 0.0);
        }
        #[test]
        fn native_axis_signs_triggers_hat_reversal_and_button_names() {
            let mut router = Router::new(GamepadSettings::default(), true);
            router.connect(0);
            router.finish_poll();
            let mut input = InputSystem::new(InputMap::default()).unwrap();
            route_axis(&mut router, 0, NativeAxis::LeftStickY, 1.0, &mut input);
            assert_eq!(input.value_in(contexts::GAMEPLAY, actions::FORWARD), 1.0);
            route_axis(&mut router, 0, NativeAxis::RightStickY, 1.0, &mut input);
            assert_eq!(input.value_in(contexts::GAMEPLAY, actions::LOOK_Y), -1.0);
            route_axis(&mut router, 0, NativeAxis::DPadY, 1.0, &mut input);
            assert!(input.consume().just_pressed(actions::CYCLE_CAMERA));
            route_axis(&mut router, 0, NativeAxis::DPadY, -1.0, &mut input);
            let state = input.consume();
            assert!(!state.held(actions::CYCLE_CAMERA));
            assert!(state.just_pressed(actions::PRONE));
            assert_eq!(
                button_mapping(NativeButton::LeftTrigger),
                Some(Button::LeftShoulder)
            );
            assert_eq!(
                button_mapping(NativeButton::LeftTrigger2),
                Some(Button::LeftTrigger)
            );
            assert!(
                Backend::new(
                    GamepadSettings {
                        enabled: false,
                        ..Default::default()
                    },
                    true
                )
                .is_none()
            );
        }
    }
}
#[cfg(target_os = "windows")]
pub(crate) use native::Backend;
#[cfg(not(target_os = "windows"))]
pub(crate) struct Backend;
#[cfg(not(target_os = "windows"))]
impl Backend {
    pub(crate) fn new(_: GamepadSettings, _: bool) -> Option<Self> {
        None
    }
    pub(crate) fn focus(&mut self, _: bool, _: &mut super::InputSystem) {}
    pub(crate) fn poll(&mut self, _: &mut super::InputSystem) -> Option<super::GamepadButton> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::{
        GamepadSettings,
        routing::{Router, stick},
    };
    use crate::input::{
        GamepadAxis as Axis, GamepadButton as Button, InputCommand, InputMap, InputSystem, actions,
        contexts,
    };
    fn fixture() -> (Router, InputSystem) {
        let mut router = Router::new(GamepadSettings::default(), true);
        router.connect(0);
        router.finish_poll();
        (router, InputSystem::new(InputMap::default()).unwrap())
    }
    #[test]
    fn settings_reject_invalid_numbers_before_input_startup() {
        for value in [f32::NAN, f32::INFINITY, -0.01, 1.0] {
            assert!(
                InputSystem::new(InputMap::default().with_gamepad_settings(GamepadSettings {
                    dead_zone: value,
                    ..Default::default()
                }))
                .is_err()
            );
        }
        for value in [f32::NAN, 0.0, 4.1] {
            assert!(
                GamepadSettings {
                    response_exponent: value,
                    ..Default::default()
                }
                .validate()
                .is_err()
            );
        }
        for value in [f32::NAN, -1.0, 20.1] {
            assert!(
                GamepadSettings {
                    look_radians_per_second: value,
                    ..Default::default()
                }
                .validate()
                .is_err()
            );
        }
    }
    #[test]
    fn radial_dead_zone_rescales_curves_and_caps_diagonal() {
        let settings = GamepadSettings {
            response_exponent: 1.0,
            ..Default::default()
        };
        assert_eq!(stick(0.1, 0.1, settings), [0.0; 2]);
        assert!((stick(0.6, 0.0, settings)[0] - 0.5).abs() < 0.00001);
        let diagonal = stick(1.0, -1.0, settings);
        assert!((diagonal[0].hypot(diagonal[1]) - 1.0).abs() < 0.00001);
        assert!(diagonal[1] < 0.0);
        assert!(stick(0.6, 0.0, GamepadSettings::default())[0] < 0.5);
        assert_eq!(stick(f32::NAN, 0.0, settings), [0.0; 2]);
    }
    #[test]
    fn default_pad_bindings_keep_analog_and_short_button_edges() {
        let (mut router, mut input) = fixture();
        router.axis(0, Axis::LeftY, -0.6, &mut input);
        assert!(input.value_in(contexts::GAMEPLAY, actions::FORWARD) > 0.3);
        router.button(0, Button::South, true, &mut input);
        router.button(0, Button::South, false, &mut input);
        let state = input.consume();
        assert!(state.just_pressed(actions::JUMP));
        assert!(state.just_released(actions::JUMP));
        assert!(!input.consume().just_pressed(actions::JUMP));
        router.disconnect(0, &mut input);
        assert_eq!(input.value_in(contexts::GAMEPLAY, actions::FORWARD), 0.0);
    }
    #[test]
    fn lost_focus_requires_neutral_and_disconnect_retains_other_device() {
        let (mut router, mut input) = fixture();
        router.axis(0, Axis::LeftY, -1.0, &mut input);
        router.focus(false, &mut input);
        assert!(!input.consume().held(actions::FORWARD));
        router.axis(0, Axis::LeftY, -0.8, &mut input);
        router.focus(true, &mut input);
        router.finish_poll();
        router.axis(0, Axis::LeftY, -0.7, &mut input);
        assert!(!input.consume().held(actions::FORWARD));
        router.axis(0, Axis::LeftY, 0.0, &mut input);
        router.finish_poll();
        router.axis(0, Axis::LeftY, -1.0, &mut input);
        router.connect(1);
        router.finish_poll();
        router.axis(1, Axis::LeftY, -1.0, &mut input);
        router.disconnect(0, &mut input);
        assert!(input.consume().held(actions::FORWARD));
        router.disconnect(1, &mut input);
        assert!(!input.consume().held(actions::FORWARD));
    }
    #[test]
    fn connecting_held_controller_waits_for_all_controls_to_neutral() {
        let (mut router, mut input) = fixture();
        router.connect(2);
        router.button(2, Button::South, true, &mut input);
        router.axis(2, Axis::RightTrigger, 0.8, &mut input);
        router.finish_poll();
        router.button(2, Button::South, false, &mut input);
        router.finish_poll();
        router.button(2, Button::South, true, &mut input);
        assert!(!input.consume().just_pressed(actions::JUMP));
        router.button(2, Button::South, false, &mut input);
        router.axis(2, Axis::RightTrigger, 0.0, &mut input);
        router.finish_poll();
        router.button(2, Button::South, true, &mut input);
        assert!(input.consume().just_pressed(actions::JUMP));
    }
    #[test]
    fn menu_inspector_and_rebinding_protect_controller_actions() {
        let (mut router, mut input) = fixture();
        router.axis(0, Axis::RightX, 1.0, &mut input);
        input
            .apply(InputCommand::push_context(contexts::UI).unwrap())
            .unwrap();
        assert_eq!(input.value_in(contexts::GAMEPLAY, actions::LOOK_X), 0.0);
        input.apply(InputCommand::PopContext).unwrap();
        assert_eq!(input.value_in(contexts::GAMEPLAY, actions::LOOK_X), 0.0);
        router.axis(0, Axis::RightX, 0.0, &mut input);
        router.axis(0, Axis::RightX, 0.8, &mut input);
        assert!(input.value_in(contexts::GAMEPLAY, actions::LOOK_X) > 0.0);
        input.set_inspector_active(true);
        router.button(0, Button::South, true, &mut input);
        assert!(!input.consume().just_pressed(actions::JUMP));
        input.set_inspector_active(false);
        assert!(!input.consume().just_pressed(actions::JUMP));
        input
            .apply(
                InputCommand::rebind(
                    actions::JUMP,
                    crate::input::InputBinding::GamepadButton(Button::West),
                )
                .unwrap(),
            )
            .unwrap();
        router.button(0, Button::West, true, &mut input);
        assert!(input.consume().just_pressed(actions::JUMP));
    }
}
