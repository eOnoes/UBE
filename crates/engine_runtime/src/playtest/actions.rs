use super::*;
use crate::input::{ActionId, ActionValue};
use std::collections::{BTreeMap, HashSet};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordedActions {
    order: Vec<String>,
    contexts: Vec<Context>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Context {
    name: String,
    actions: Vec<Action>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    name: String,
    pressed: bool,
    released: bool,
    held: bool,
    value: f32,
}
impl RecordedActions {
    pub fn capture(state: &ActionState) -> Result<Self, PlaytestError> {
        let value = Self {
            order: state.order.iter().map(|id| id.as_str().into()).collect(),
            contexts: state
                .data
                .iter()
                .map(|(id, actions)| Context {
                    name: id.as_str().into(),
                    actions: actions
                        .iter()
                        .filter(|(_, v)| {
                            v.held || v.just_pressed || v.just_released || v.value.to_bits() != 0
                        })
                        .map(|(id, v)| Action {
                            name: id.as_str().into(),
                            pressed: v.just_pressed,
                            released: v.just_released,
                            held: v.held,
                            value: v.value,
                        })
                        .collect(),
                })
                .collect(),
        };
        value.validate()?;
        Ok(value)
    }
    pub fn restore(&self) -> Result<ActionState, PlaytestError> {
        self.validate()?;
        let mut data = BTreeMap::new();
        for context in &self.contexts {
            let mut actions = BTreeMap::new();
            for a in &context.actions {
                actions.insert(
                    ActionId::new(&a.name).map_err(|e| invalid(e.to_string()))?,
                    ActionValue {
                        just_pressed: a.pressed,
                        just_released: a.released,
                        held: a.held,
                        value: a.value,
                    },
                );
            }
            data.insert(
                ActionId::new(&context.name).map_err(|e| invalid(e.to_string()))?,
                actions,
            );
        }
        let order = self
            .order
            .iter()
            .map(|s| ActionId::new(s).map_err(|e| invalid(e.to_string())))
            .collect::<Result<_, _>>()?;
        Ok(ActionState { data, order })
    }
    pub(super) fn validate(&self) -> Result<(), PlaytestError> {
        if self.order.len() > 16 || self.contexts.len() > 16 {
            return Err(invalid("at most16action contexts"));
        }
        let mut order = HashSet::new();
        for name in &self.order {
            ActionId::new(name).map_err(|e| invalid(e.to_string()))?;
            if !order.insert(name) {
                return Err(invalid("duplicate context order"));
            }
        }
        let mut contexts = HashSet::new();
        let mut total = 0;
        for context in &self.contexts {
            ActionId::new(&context.name).map_err(|e| invalid(e.to_string()))?;
            if !contexts.insert(&context.name) {
                return Err(invalid("duplicate action context"));
            }
            let mut names = HashSet::new();
            if context.actions.len() > 256 {
                return Err(invalid("at most256actions per context"));
            }
            total += context.actions.len();
            for a in &context.actions {
                ActionId::new(&a.name).map_err(|e| invalid(e.to_string()))?;
                if !names.insert(&a.name) || !a.value.is_finite() || a.value.abs() > 1_000_000. {
                    return Err(invalid("duplicate action or invalid analog value"));
                }
            }
        }
        if total > 1024 {
            return Err(invalid("at most1024actions per tick"));
        }
        Ok(())
    }
}
