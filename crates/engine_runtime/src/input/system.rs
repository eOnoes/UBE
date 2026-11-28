use super::*;
use std::collections::{BTreeMap, BTreeSet};
const EPS: f32 = 0.0001;
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
enum Source {
    Key(InputKey),
    Mouse(InputMouseButton),
    PadButton(u32, GamepadButton),
    PadAxis(u32, GamepadAxis),
}
#[derive(Clone, Copy, Debug, Default)]
struct Pending {
    held: bool,
    value: f32,
    pressed: bool,
    released: bool,
    pulse: f32,
}
/// Owns physical contributors, context routing and fixed-step edge latches.
pub struct InputSystem {
    map: InputMap,
    stack: Vec<ActionId>,
    inspector: bool,
    raw: BTreeMap<Source, f32>,
    blocked: BTreeMap<(ActionId, ActionId), BTreeSet<Source>>,
    pending: BTreeMap<ActionId, BTreeMap<ActionId, Pending>>,
    event_pressed: BTreeSet<(ActionId, ActionId)>,
}
impl InputSystem {
    pub fn new(map: InputMap) -> Result<Self, InputError> {
        map.validate()?;
        Ok(Self {
            map,
            stack: vec![ActionId(Arc::from(contexts::GAMEPLAY))],
            inspector: false,
            raw: BTreeMap::new(),
            blocked: BTreeMap::new(),
            pending: BTreeMap::new(),
            event_pressed: BTreeSet::new(),
        })
    }
    /// Captures rebindings/conditioning without any physical contributor or edge.
    pub fn preferences(&self) -> Result<super::preferences::InputPreferences, String> {
        super::preferences::InputPreferences::capture(&self.map)
    }
    pub(crate) fn adopt_settings_map(&mut self, map: InputMap) {
        self.map = map;
        self.clear_physical_history();
    }
    pub(crate) fn map(&self) -> &InputMap {
        &self.map
    }
    pub fn pointer_settings(&self) -> PointerSettings {
        self.map.pointer
    }
    pub fn gamepad_settings(&self) -> GamepadSettings {
        self.map.gamepad
    }
    /// Current routed analog value without consuming fixed-step edges.
    pub fn value_in(&self, context: &str, action: &str) -> f32 {
        self.pending
            .get(context)
            .and_then(|m| m.get(action))
            .map_or(0.0, |p| p.value)
    }
    fn order(&self) -> Vec<ActionId> {
        let mut order = self.stack.clone();
        if self.inspector {
            order.push(ActionId(Arc::from(contexts::INSPECTOR)));
        }
        order
    }
    pub fn cursor_policy(&self) -> CursorPolicy {
        self.order()
            .last()
            .and_then(|id| self.map.contexts.get(id))
            .map_or(CursorPolicy::Release, |c| c.cursor)
    }
    pub(crate) fn key_down(&self, key: InputKey) -> bool {
        self.raw.contains_key(&Source::Key(key))
    }
    pub fn key(&mut self, key: InputKey, pressed: bool, repeat: bool) {
        if pressed && repeat {
            self.event_pressed.clear();
            return;
        }
        self.set(Source::Key(key), if pressed { 1.0 } else { 0.0 });
    }
    pub fn mouse_button(&mut self, button: InputMouseButton, pressed: bool) {
        self.set(Source::Mouse(button), if pressed { 1.0 } else { 0.0 });
    }
    pub fn gamepad_button(&mut self, device: u32, button: GamepadButton, pressed: bool) {
        self.set(
            Source::PadButton(device, button),
            if pressed { 1.0 } else { 0.0 },
        );
    }
    pub fn gamepad_axis(&mut self, device: u32, axis: GamepadAxis, value: f32) {
        if value.is_finite() {
            self.set(Source::PadAxis(device, axis), value.clamp(-1.0, 1.0));
        }
    }
    pub fn disconnect_gamepad(&mut self, device: u32) {
        self.raw.retain(|source,_|!matches!(source,Source::PadButton(id,_)|Source::PadAxis(id,_) if *id==device));
        for blocked in self.blocked.values_mut() {
            blocked.retain(|source|!matches!(source,Source::PadButton(id,_)|Source::PadAxis(id,_) if *id==device));
        }
        self.event_pressed.clear();
        self.recompute();
    }
    fn set(&mut self, source: Source, value: f32) {
        self.event_pressed.clear();
        if value.abs() <= EPS {
            self.raw.remove(&source);
            for blocked in self.blocked.values_mut() {
                blocked.remove(&source);
            }
        } else {
            self.raw.insert(source, value);
        }
        self.recompute();
    }
    fn binding_value(binding: InputBinding, source: Source, value: f32) -> Option<f32> {
        match (binding, source) {
            (InputBinding::Key(a), Source::Key(b)) if a == b => Some(value),
            (InputBinding::MouseButton(a), Source::Mouse(b)) if a == b => Some(value),
            (InputBinding::GamepadButton(a), Source::PadButton(_, b)) if a == b => Some(value),
            (InputBinding::GamepadAxis { axis, direction }, Source::PadAxis(_, b)) if axis == b => {
                Some(match direction {
                    AxisDirection::Both => value,
                    AxisDirection::Positive => value.max(0.0),
                    AxisDirection::Negative => (-value).max(0.0),
                })
            }
            _ => None,
        }
    }
    fn matching_sources(&self, context: &str, action: &str) -> BTreeSet<Source> {
        let mut result = BTreeSet::new();
        if let Some(bindings) = self
            .map
            .bindings
            .get(context)
            .and_then(|actions| actions.get(action))
        {
            for binding in bindings {
                for (source, value) in &self.raw {
                    if Self::binding_value(*binding, *source, *value).is_some_and(|v| v.abs() > EPS)
                    {
                        result.insert(*source);
                    }
                }
            }
        }
        result
    }
    fn effective(&self) -> BTreeMap<ActionId, BTreeMap<ActionId, f32>> {
        let mut result = BTreeMap::new();
        let mut sources = BTreeSet::new();
        let mut claimed = BTreeSet::new();
        for id in self.order().iter().rev() {
            let Some(context) = self.map.contexts.get(id) else {
                continue;
            };
            let mut used = BTreeSet::new();
            if let Some(actions) = self.map.bindings.get(id) {
                for (action, bindings) in actions {
                    if claimed.contains(action) {
                        continue;
                    }
                    let mut value = 0.0_f32;
                    for binding in bindings {
                        for (source, raw) in &self.raw {
                            if sources.contains(source) {
                                continue;
                            }
                            if let Some(v) = Self::binding_value(*binding, *source, *raw) {
                                if v.abs() > EPS {
                                    used.insert(*source);
                                }
                                if !self
                                    .blocked
                                    .get(&(id.clone(), action.clone()))
                                    .is_some_and(|set| set.contains(source))
                                    && v.abs() > value.abs()
                                {
                                    value = v;
                                }
                            }
                        }
                    }
                    result
                        .entry(id.clone())
                        .or_insert_with(BTreeMap::new)
                        .insert(action.clone(), value);
                }
            }
            if context.consumes {
                sources.extend(used);
                if let Some(actions) = self.map.bindings.get(id) {
                    claimed.extend(actions.keys().cloned());
                }
            }
            if context.block_lower {
                break;
            }
        }
        result
    }
    fn recompute(&mut self) {
        let mut effective = self.effective();
        for (context, actions) in &mut self.pending {
            for (action, pending) in actions {
                let value = effective
                    .get_mut(context)
                    .and_then(|a| a.remove(action))
                    .unwrap_or(0.0);
                let held = value.abs() > EPS;
                if held && !pending.held {
                    pending.pressed = true;
                    self.event_pressed.insert((context.clone(), action.clone()));
                }
                if !held && pending.held {
                    pending.released = true;
                }
                pending.held = held;
                pending.value = value;
            }
        }
        for (context, actions) in effective {
            for (action, value) in actions {
                let held = value.abs() > EPS;
                let pending = self
                    .pending
                    .entry(context.clone())
                    .or_default()
                    .entry(action.clone())
                    .or_default();
                if held {
                    pending.pressed = true;
                    self.event_pressed.insert((context.clone(), action));
                }
                pending.held = held;
                pending.value = value;
            }
        }
    }
    fn transition(&mut self) {
        self.event_pressed.clear();
        // Newly exposed bindings must not manufacture a press from an already
        // held physical key; unchanged contributors keep working in overlays.
        let effective = self.effective();
        for (context, actions) in effective {
            for (action, value) in actions {
                let was_held = self
                    .pending
                    .get(&context)
                    .and_then(|m| m.get(&action))
                    .is_some_and(|p| p.held);
                if value.abs() > EPS && !was_held {
                    let sources = self.matching_sources(context.as_str(), action.as_str());
                    self.blocked
                        .entry((context.clone(), action))
                        .or_default()
                        .extend(sources);
                }
            }
        }
        for actions in self.pending.values_mut() {
            for p in actions.values_mut() {
                p.pressed = false;
                p.pulse = 0.0;
            }
        }
        self.recompute();
    }
    pub fn set_inspector_active(&mut self, active: bool) {
        if self.inspector != active {
            self.inspector = active;
            self.transition();
        }
    }
    pub fn apply(&mut self, command: InputCommand) -> Result<(), InputError> {
        match command {
            InputCommand::PushContext(id) => {
                if id.as_str() == contexts::INSPECTOR
                    || !self.map.contexts.contains_key(&id)
                    || self.stack.contains(&id)
                {
                    return Err(InputError::Context(id.as_str().into()));
                }
                self.stack.push(id);
                self.transition();
            }
            InputCommand::PopContext => {
                if self.stack.len() <= 1 {
                    return Err(InputError::Context("cannot pop gameplay root".into()));
                }
                self.stack.pop();
                self.transition();
            }
            InputCommand::Rebind {
                context,
                action,
                bindings,
            } => {
                self.map
                    .rebind_in(context.as_str(), action.as_str(), bindings)?;
                let sources = self.matching_sources(context.as_str(), action.as_str());
                self.blocked
                    .insert((context.clone(), action.clone()), sources);
                if let Some(p) = self
                    .pending
                    .get_mut(&context)
                    .and_then(|m| m.get_mut(&action))
                {
                    p.pressed = false;
                    p.pulse = 0.0;
                }
                self.event_pressed.clear();
                self.recompute();
            }
        }
        Ok(())
    }
    /// Successful world publication discards the previous game's routing and all
    /// edges, including releases. Keep the owner-controlled inspector visibility.
    pub(crate) fn reset_for_session(&mut self) {
        self.clear_physical_history();
        self.stack.clear();
        self.stack.push(ActionId(Arc::from(contexts::GAMEPLAY)));
    }
    pub(crate) fn clear_physical_history(&mut self) {
        self.raw.clear();
        self.blocked.clear();
        self.pending.clear();
        self.event_pressed.clear();
    }
    pub fn clear(&mut self) {
        self.raw.clear();
        self.blocked.clear();
        self.event_pressed.clear();
        for actions in self.pending.values_mut() {
            for p in actions.values_mut() {
                p.pressed = false;
                p.pulse = 0.0;
            }
        }
        self.recompute();
    }
    pub fn cancel_engine_controls(&mut self) {
        let entries = self
            .map
            .bindings
            .get(contexts::GAMEPLAY)
            .map(|a| {
                a.keys()
                    .filter(|a| a.as_str().starts_with("engine.") && a.as_str() != actions::BACK)
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for action in entries {
            let sources = self.matching_sources(contexts::GAMEPLAY, action.as_str());
            self.blocked
                .entry((ActionId(Arc::from(contexts::GAMEPLAY)), action.clone()))
                .or_default()
                .extend(sources);
            if let Some(p) = self
                .pending
                .get_mut(contexts::GAMEPLAY)
                .and_then(|m| m.get_mut(&action))
            {
                p.pressed = false;
                p.pulse = 0.0;
            }
        }
        self.recompute();
    }
    pub fn held_in(&self, context: &str, action: &str) -> bool {
        self.pending
            .get(context)
            .and_then(|m| m.get(action))
            .is_some_and(|p| p.held)
    }
    pub fn event_pressed_in(&self, context: &str, action: &str) -> bool {
        self.event_pressed
            .contains(&(ActionId(Arc::from(context)), ActionId(Arc::from(action))))
    }
    pub fn wheel(&mut self, horizontal: f32, vertical: f32) {
        self.event_pressed.clear();
        if !horizontal.is_finite() || !vertical.is_finite() {
            return;
        }
        let mut consumed = BTreeSet::new();
        let mut claimed = BTreeSet::new();
        for id in self.order().iter().rev() {
            let Some(context) = self.map.contexts.get(id) else {
                continue;
            };
            let mut used = BTreeSet::new();
            if let Some(actions) = self.map.bindings.get(id) {
                for (action, bindings) in actions {
                    if claimed.contains(action) {
                        continue;
                    }
                    let mut amount = 0.0_f32;
                    for binding in bindings {
                        if let InputBinding::Wheel(direction) = binding {
                            if consumed.contains(direction) {
                                continue;
                            }
                            let value = match direction {
                                WheelDirection::Up => vertical.max(0.0),
                                WheelDirection::Down => (-vertical).max(0.0),
                                WheelDirection::Left => (-horizontal).max(0.0),
                                WheelDirection::Right => horizontal.max(0.0),
                            };
                            if value > 0.0 {
                                used.insert(*direction);
                                amount += value;
                            }
                        }
                    }
                    if amount > 0.0 {
                        let p = self
                            .pending
                            .entry(id.clone())
                            .or_default()
                            .entry(action.clone())
                            .or_default();
                        p.pulse = (p.pulse + amount).min(32.0);
                        self.event_pressed.insert((id.clone(), action.clone()));
                    }
                }
            }
            if context.consumes {
                consumed.extend(used);
                if let Some(actions) = self.map.bindings.get(id) {
                    claimed.extend(actions.keys().cloned());
                }
            }
            if context.block_lower {
                break;
            }
        }
    }
    #[cfg_attr(
        feature = "profiling",
        tracing::instrument(level = "trace", target = "ube::frame", name = "input", skip_all)
    )]
    pub fn consume(&mut self) -> ActionState {
        let mut state = ActionState {
            data: BTreeMap::new(),
            order: self.order(),
        };
        for (context, actions) in &mut self.pending {
            for (action, p) in actions {
                let pulse = p.pulse > 0.0;
                state.data.entry(context.clone()).or_default().insert(
                    action.clone(),
                    ActionValue {
                        held: p.held,
                        value: if pulse { p.pulse } else { p.value },
                        just_pressed: p.pressed || pulse,
                        just_released: p.released || pulse,
                    },
                );
                p.pressed = false;
                p.released = false;
                p.pulse = 0.0;
            }
        }
        state
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn configured() -> InputSystem {
        let mut map = InputMap::default();
        map.bind("fire", InputBinding::Key(InputKey::E)).unwrap();
        InputSystem::new(map).unwrap()
    }
    #[test]
    fn transparent_context_keeps_existing_movement_and_held_rebind_does_not_fire() {
        let mut map = InputMap::default();
        map.add_context(
            InputContext::new("overlay")
                .unwrap()
                .with_block_lower(false)
                .with_consuming(false),
        )
        .unwrap();
        map.bind("fire", InputBinding::Key(InputKey::E)).unwrap();
        let mut system = InputSystem::new(map).unwrap();
        system.key(InputKey::W, true, false);
        system.consume();
        system
            .apply(InputCommand::push_context("overlay").unwrap())
            .unwrap();
        assert!(system.consume().held(actions::FORWARD));
        system.key(InputKey::F, true, false);
        system
            .apply(InputCommand::rebind("fire", InputBinding::Key(InputKey::F)).unwrap())
            .unwrap();
        assert!(!system.consume().just_pressed("fire"));
        system.key(InputKey::F, false, false);
        system.key(InputKey::F, true, false);
        assert!(system.consume().just_pressed("fire"));
    }
    #[test]
    fn tap_and_repeat_edges_survive_until_one_consumption() {
        let mut s = configured();
        s.key(InputKey::E, true, false);
        s.key(InputKey::E, true, true);
        s.key(InputKey::E, false, false);
        let a = s.consume();
        assert!(a.just_pressed("fire") && a.just_released("fire") && !a.held("fire"));
        assert!(!s.consume().just_pressed("fire"));
    }
    #[test]
    fn contributors_and_rebinding_do_not_cancel_unrelated_actions() {
        let mut map = InputMap::default();
        map.bind("fire", InputBinding::Key(InputKey::E)).unwrap();
        map.bind("fire", InputBinding::Key(InputKey::F)).unwrap();
        let mut s = InputSystem::new(map).unwrap();
        s.key(InputKey::W, true, false);
        s.key(InputKey::E, true, false);
        s.key(InputKey::F, true, false);
        s.consume();
        s.key(InputKey::E, false, false);
        assert!(s.consume().held("fire"));
        s.apply(InputCommand::rebind("fire", InputBinding::Key(InputKey::Q)).unwrap())
            .unwrap();
        let a = s.consume();
        assert!(!a.held("fire") && a.held(actions::FORWARD));
        s.key(InputKey::Q, true, false);
        assert!(s.consume().just_pressed("fire"));
    }
    #[test]
    fn contexts_consume_and_do_not_leak_held_keys_on_return() {
        let mut map = InputMap::default();
        map.bind("fire", InputBinding::Key(InputKey::E)).unwrap();
        let menu = InputContext::new("menu").unwrap();
        map.add_context(menu).unwrap();
        map.bind_in("menu", "confirm", InputBinding::Key(InputKey::E))
            .unwrap();
        let mut s = InputSystem::new(map).unwrap();
        s.apply(InputCommand::push_context("menu").unwrap())
            .unwrap();
        s.key(InputKey::E, true, false);
        let a = s.consume();
        assert!(
            a.in_context("menu").just_pressed("confirm")
                && !a.in_context(contexts::GAMEPLAY).held("fire")
        );
        s.apply(InputCommand::PopContext).unwrap();
        assert!(!s.consume().just_pressed("fire"));
        s.key(InputKey::E, false, false);
        s.key(InputKey::E, true, false);
        assert!(s.consume().just_pressed("fire"));
        s.set_inspector_active(true);
        assert!(!s.consume().held("fire"));
        s.set_inspector_active(false);
        assert!(!s.consume().just_pressed("fire"));
    }
    #[test]
    fn focus_loss_cancels_pending_press_and_axes_have_per_device_contributors() {
        let mut s = configured();
        s.key(InputKey::E, true, false);
        s.clear();
        let a = s.consume();
        assert!(!a.just_pressed("fire") && !a.held("fire"));
        let mut map = InputMap::empty();
        map.bind(
            "aim",
            InputBinding::GamepadAxis {
                axis: GamepadAxis::RightX,
                direction: AxisDirection::Both,
            },
        )
        .unwrap();
        let mut s = InputSystem::new(map).unwrap();
        s.gamepad_axis(1, GamepadAxis::RightX, 0.4);
        s.gamepad_axis(2, GamepadAxis::RightX, -0.8);
        assert_eq!(s.consume().value("aim"), -0.8);
        s.disconnect_gamepad(2);
        assert_eq!(s.consume().value("aim"), 0.4);
    }
    #[test]
    fn wheel_is_a_latched_impulse_and_default_map_has_no_game_bindings() {
        let mut map = InputMap::default();
        assert!(
            map.bindings
                .values()
                .flat_map(|a| a.keys())
                .all(|id| id.as_str().starts_with("engine."))
        );
        map.bind("zoom", InputBinding::Wheel(WheelDirection::Up))
            .unwrap();
        let mut s = InputSystem::new(map).unwrap();
        s.wheel(0.0, 2.0);
        let a = s.consume();
        assert!(a.just_pressed("zoom") && a.just_released("zoom") && !a.held("zoom"));
        assert_eq!(a.value("zoom"), 2.0);
        assert_eq!(s.consume().value("zoom"), 0.0);
    }
}

#[cfg(test)]
mod session_reset_tests {
    use super::*;
    #[test]
    fn replacement_discards_releases_contexts_and_physical_history_but_keeps_preferences() {
        let mut map = InputMap::default();
        map.bind("game.fire", InputBinding::Key(InputKey::E))
            .unwrap();
        let mut input = InputSystem::new(map).unwrap();
        input.key(InputKey::W, true, false);
        input.key(InputKey::E, true, false);
        input.consume();
        input.key(InputKey::E, false, false);
        input
            .apply(InputCommand::push_context(contexts::UI).unwrap())
            .unwrap();
        input.wheel(0., 1.);
        input.set_inspector_active(true);
        let preferences = input.preferences().unwrap();
        input.reset_for_session();
        let state = input.consume();
        for action in [actions::FORWARD, "game.fire", actions::JUMP] {
            assert_eq!(state.get(action), ActionValue::default());
        }
        assert_eq!(
            state.order.iter().map(ActionId::as_str).collect::<Vec<_>>(),
            [contexts::GAMEPLAY, contexts::INSPECTOR]
        );
        assert_eq!(input.preferences().unwrap(), preferences);
        input.set_inspector_active(false);
        input.key(InputKey::E, true, false);
        assert!(input.consume().just_pressed("game.fire"));
    }
}
