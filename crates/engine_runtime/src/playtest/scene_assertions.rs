//! Bounded stable-identity assertions shared by native and headless live sessions.
use super::{PlaytestError, invalid};
use crate::{ComponentPolicy, ComponentValue, PersistentId, Scene};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SceneAssertion {
    pub label: String,
    pub tick: u64,
    pub check: SceneCheck,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum SceneCheck {
    Entity {
        id: PersistentId,
        exists: bool,
    },
    /// Presence is explicit so a persisted JSON null remains distinct from absence.
    Component {
        owner: PersistentId,
        type_name: String,
        present: bool,
        expected: ComponentValue,
    },
    /// JSON pointer to a canonical persistent-ID string in a registered record.
    Reference {
        owner: PersistentId,
        type_name: String,
        path: String,
        target: PersistentId,
        resolves: bool,
    },
}
// Programmatically supplied oversized/deep JSON must also drop without recursion.
impl Drop for SceneCheck {
    fn drop(&mut self) {
        if let Self::Component { expected, .. } = self {
            let mut pending = vec![std::mem::take(expected)];
            while let Some(value) = pending.pop() {
                match value {
                    ComponentValue::Array(values) => pending.extend(values),
                    ComponentValue::Object(values) => pending.extend(values.into_values()),
                    _ => {}
                }
            }
        }
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct SceneAssertionResult {
    pub label: String,
    pub tick: u64,
    pub checked: bool,
    pub passed: bool,
    pub detail: String,
}
pub(crate) struct Manager {
    checks: Vec<SceneAssertion>,
    by_tick: BTreeMap<u64, Vec<usize>>,
    results: Vec<SceneAssertionResult>,
}
impl Manager {
    pub(crate) fn new(checks: Vec<SceneAssertion>, ticks: usize) -> Result<Self, PlaytestError> {
        if checks.len() > 256 {
            return Err(invalid("at most256scene assertions"));
        }
        let mut by_tick: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
        let mut results = Vec::new();
        let mut total_bytes = 0;
        let mut labels = BTreeSet::new();
        for (i, check) in checks.iter().enumerate() {
            if !labels.insert(check.label.as_str())
                || check.label.is_empty()
                || check.label.len() > 128
                || check.tick > ticks as u64
            {
                return Err(invalid("invalid scene assertion label/tick"));
            }
            match &check.check {
                SceneCheck::Entity { .. } => {}
                SceneCheck::Component {
                    type_name,
                    expected,
                    present,
                    ..
                } => {
                    type_name_valid(type_name)?;
                    if !present && !expected.is_null() {
                        return Err(invalid(
                            "absent component assertion must use a null expected value",
                        ));
                    }
                    {
                        value_valid(expected)?;
                        let bytes = serde_json::to_vec(expected)?;
                        total_bytes += bytes.len();
                        if bytes.len() > 16 * 1024 || total_bytes > 256 * 1024 {
                            return Err(invalid("scene assertion expected-value byte limit"));
                        }
                    }
                }
                SceneCheck::Reference {
                    type_name, path, ..
                } => {
                    type_name_valid(type_name)?;
                    if !path.starts_with('/') || path.len() > 1024 || path.split('/').count() > 33 {
                        return Err(invalid("reference assertion needs a bounded JSON pointer"));
                    }
                    let mut chars = path.chars();
                    while let Some(ch) = chars.next() {
                        if ch == '~' && !matches!(chars.next(), Some('0' | '1')) {
                            return Err(invalid("invalid JSON pointer escape"));
                        }
                    }
                }
            }
            by_tick.entry(check.tick).or_default().push(i);
            results.push(SceneAssertionResult {
                label: check.label.clone(),
                tick: check.tick,
                checked: false,
                passed: false,
                detail: "not reached".into(),
            });
        }
        Ok(Self {
            checks,
            by_tick,
            results,
        })
    }
    pub(crate) fn check(&mut self, tick: u64, scene: &Scene) -> Result<(), PlaytestError> {
        let Some(indices) = self.by_tick.get(&tick) else {
            return Ok(());
        };
        let mut failed = None;
        for &index in indices {
            if self.results[index].checked {
                return Err(invalid("scene assertion boundary repeated"));
            }
            let result = evaluate(&self.checks[index].check, scene);
            let (passed, detail) = match result {
                Ok(true) => (true, "matched".into()),
                Ok(false) => (false, "state differs".into()),
                Err(e) => (false, e),
            };
            self.results[index].checked = true;
            self.results[index].passed = passed;
            self.results[index].detail = detail.chars().take(1024).collect();
            if !passed && failed.is_none() {
                failed = Some(format!(
                    "scene assertion {:?} failed at tick{tick}: {}",
                    self.checks[index].label, self.results[index].detail
                ));
            }
        }
        failed.map_or(Ok(()), |e| Err(invalid(e)))
    }
    pub(crate) fn all_passed(&self) -> bool {
        self.results.iter().all(|r| r.checked && r.passed)
    }
    pub(crate) fn results(&self) -> Vec<SceneAssertionResult> {
        self.results.clone()
    }
}
fn type_name_valid(name: &str) -> Result<(), PlaytestError> {
    if name.is_empty() || name.len() > 128 {
        Err(invalid("invalid assertion component type name"))
    } else {
        Ok(())
    }
}
fn value_valid(value: &ComponentValue) -> Result<(), PlaytestError> {
    let mut pending = vec![(value, 0usize)];
    let mut nodes = 0;
    let mut raw_bytes = 0;
    while let Some((value, depth)) = pending.pop() {
        nodes += 1;
        if nodes > 4096 || depth > 32 {
            return Err(invalid("scene assertion expected-value depth/node limit"));
        }
        match value {
            ComponentValue::Array(values) => pending.extend(values.iter().map(|v| (v, depth + 1))),
            ComponentValue::Object(values) => {
                raw_bytes += values.keys().map(String::len).sum::<usize>();
                pending.extend(values.values().map(|v| (v, depth + 1)))
            }
            ComponentValue::String(value) => raw_bytes += value.len(),
            _ => {}
        }
        if raw_bytes > 16 * 1024 {
            return Err(invalid("scene assertion expected-value string limit"));
        }
    }
    Ok(())
}
fn record(
    scene: &Scene,
    owner: PersistentId,
    name: &str,
) -> Result<Option<ComponentValue>, String> {
    let entity = scene
        .find_persistent(owner)
        .ok_or_else(|| format!("assertion owner {owner} is absent"))?;
    let descriptor = scene
        .component_registry()
        .descriptor(name)
        .ok_or_else(|| format!("unknown assertion component {name}"))?;
    if descriptor.policy != ComponentPolicy::Persistent {
        return Err("scene assertions require a registered persistent component".into());
    }
    let records = scene
        .component_registry()
        .capture_entity(scene, entity)
        .map_err(|e| e.to_string())?;
    Ok(records
        .into_iter()
        .find(|r| r.type_name == name)
        .map(|r| r.value))
}
fn evaluate(check: &SceneCheck, scene: &Scene) -> Result<bool, String> {
    match check {
        SceneCheck::Entity { id, exists } => Ok(scene.find_persistent(*id).is_some() == *exists),
        SceneCheck::Component {
            owner,
            type_name,
            expected,
            present,
        } => {
            let actual = record(scene, *owner, type_name)?;
            let matched = if *present {
                actual.as_ref() == Some(expected)
            } else {
                actual.is_none()
            };
            if matched {
                Ok(true)
            } else {
                Err(format!(
                    "entity {owner} component {type_name} differs: actual {actual:?}"
                ))
            }
        }
        SceneCheck::Reference {
            owner,
            type_name,
            path,
            target,
            resolves,
        } => {
            let value = record(scene, *owner, type_name)?
                .ok_or("reference assertion component is absent")?;
            let id = value
                .pointer(path)
                .and_then(ComponentValue::as_str)
                .ok_or("reference assertion pointer is not an ID string")?;
            Ok(id == target.to_string() && scene.find_persistent(*target).is_some() == *resolves)
        }
    }
}
#[cfg(test)]
mod tests;
