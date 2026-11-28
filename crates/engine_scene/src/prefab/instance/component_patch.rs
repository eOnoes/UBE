//! Typed component edits. Object keys are addressable; arrays are atomic values.
use super::*;
use std::cmp::Ordering;

const MAX_PATCHES: usize = 65_536;
const MAX_POINTER: usize = 4096;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefabComponentPatch {
    pub type_name: String,
    /// RFC6901 object-key pointer relative to the payload; empty means component.
    pub pointer: String,
    pub change: PrefabComponentEdit,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum PrefabComponentEdit {
    Set { was_present: bool, value: Value },
    Remove,
}

fn segments(pointer: &str) -> Result<Vec<String>, SceneDataError> {
    if pointer.len() > MAX_POINTER || (!pointer.is_empty() && !pointer.starts_with('/')) {
        return Err(invalid("invalid or oversized component patch pointer"));
    }
    if pointer.is_empty() {
        return Ok(Vec::new());
    }
    if pointer.split('/').count() > 65 {
        return Err(invalid("component patch pointer depth exceeds64"));
    }
    pointer[1..]
        .split('/')
        .map(|segment| {
            let mut result = String::new();
            let mut chars = segment.chars();
            while let Some(ch) = chars.next() {
                if ch != '~' {
                    result.push(ch);
                } else {
                    match chars.next() {
                        Some('0') => result.push('~'),
                        Some('1') => result.push('/'),
                        _ => return Err(invalid("invalid component patch pointer escape")),
                    }
                }
            }
            Ok(result)
        })
        .collect()
}
fn order(a: &PrefabComponentPatch, b: &PrefabComponentPatch) -> Ordering {
    a.type_name
        .cmp(&b.type_name)
        .then_with(|| a.pointer.split('/').cmp(b.pointer.split('/')))
}
pub(super) fn validate(
    patches: &[PrefabComponentPatch],
    count: &mut usize,
    budget: &mut usize,
) -> Result<(), SceneDataError> {
    *count = count
        .checked_add(patches.len())
        .filter(|count| *count <= MAX_PATCHES)
        .ok_or_else(|| invalid("prefab component patch count exceeds65536"))?;
    for patch in patches {
        crate::component::validate_type_name(&patch.type_name)?;
        segments(&patch.pointer)?;
        let label = format!("{}{}", patch.type_name, patch.pointer);
        let value = match &patch.change {
            PrefabComponentEdit::Set { value, .. } => value,
            PrefabComponentEdit::Remove => &Value::Null,
        };
        crate::registry::charge(value, &label, budget)?;
        *budget = budget
            .checked_add(96)
            .filter(|bytes| *bytes <= 16 * 1024 * 1024)
            .ok_or_else(|| invalid("prefab component patch bytes exceed16MiB"))?;
    }
    let mut ordered = patches.iter().collect::<Vec<_>>();
    ordered.sort_unstable_by(|a, b| order(a, b));
    for pair in ordered.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if a.type_name == b.type_name
            && (a.pointer == b.pointer
                || b.pointer
                    .strip_prefix(&a.pointer)
                    .is_some_and(|tail| tail.starts_with('/')))
        {
            return Err(invalid("duplicate or overlapping component patch paths"));
        }
    }
    Ok(())
}

pub(super) fn apply(
    records: &mut Vec<ComponentRecord>,
    patches: &[PrefabComponentPatch],
) -> Result<(), SceneDataError> {
    let mut values = std::mem::take(records)
        .into_iter()
        .map(|record| (record.type_name, record.value))
        .collect::<BTreeMap<_, _>>();
    for patch in patches {
        let keys = segments(&patch.pointer)?;
        if keys.is_empty() {
            match &patch.change {
                PrefabComponentEdit::Set { was_present, value } => {
                    if *was_present && !values.contains_key(&patch.type_name) {
                        return Err(invalid("orphaned component payload override"));
                    }
                    values.insert(patch.type_name.clone(), value.clone());
                }
                PrefabComponentEdit::Remove => {
                    if values.remove(&patch.type_name).is_none() {
                        return Err(invalid("orphaned component removal"));
                    }
                }
            }
            continue;
        }
        let mut target = values
            .get_mut(&patch.type_name)
            .ok_or_else(|| invalid("component patch target is missing"))?;
        for key in &keys[..keys.len() - 1] {
            target = target
                .as_object_mut()
                .and_then(|object| object.get_mut(key))
                .ok_or_else(|| invalid("component patch parent is missing or is not an object"))?;
        }
        let object = target.as_object_mut().ok_or_else(|| {
            invalid("component patch parent is not an object; arrays must be replaced whole")
        })?;
        let key = &keys[keys.len() - 1];
        match &patch.change {
            PrefabComponentEdit::Set { was_present, value } => {
                if *was_present && !object.contains_key(key) {
                    return Err(invalid("orphaned component property override"));
                }
                object.insert(key.clone(), value.clone());
            }
            PrefabComponentEdit::Remove => {
                if object.remove(key).is_none() {
                    return Err(invalid("orphaned component property removal"));
                }
            }
        }
    }
    *records = values
        .into_iter()
        .map(|(type_name, value)| ComponentRecord { type_name, value })
        .collect();
    Ok(())
}

/// A codec may normalize values, but it cannot silently erase a targeted Set
/// or recreate a removed property. Pointers name the codec's canonical payload.
pub(super) fn validate_retained(
    records: &[ComponentRecord],
    patches: &[PrefabComponentPatch],
) -> Result<(), SceneDataError> {
    let values = records
        .iter()
        .map(|record| (record.type_name.as_str(), &record.value))
        .collect::<BTreeMap<_, _>>();
    for patch in patches {
        let mut target = values.get(patch.type_name.as_str()).copied();
        for key in segments(&patch.pointer)? {
            target = target
                .and_then(Value::as_object)
                .and_then(|object| object.get(&key));
        }
        let expected = matches!(patch.change, PrefabComponentEdit::Set { .. });
        if target.is_some() != expected {
            let pointer = patch.pointer.chars().take(64).collect::<String>();
            return Err(invalid(&format!(
                "component codec changed patched target presence: {} {pointer:?}",
                patch.type_name
            )));
        }
    }
    Ok(())
}

#[derive(Default)]
struct Intent<'a> {
    change: Option<&'a PrefabComponentEdit>,
    children: BTreeMap<String, Intent<'a>>,
}
struct Pending<'a> {
    type_name: &'a str,
    pointer: String,
    base: Option<&'a Value>,
    current: Option<&'a Value>,
    intent: Option<&'a Intent<'a>>,
}
pub(super) fn capture(
    base: &[ComponentRecord],
    current: &[ComponentRecord],
    original: &[PrefabComponentPatch],
) -> Result<Vec<PrefabComponentPatch>, SceneDataError> {
    let mut intents: BTreeMap<&str, Intent<'_>> = BTreeMap::new();
    for patch in original {
        let mut intent = intents.entry(&patch.type_name).or_default();
        for key in segments(&patch.pointer)? {
            intent = intent.children.entry(key).or_default();
        }
        intent.change = Some(&patch.change);
    }
    let base = base
        .iter()
        .map(|record| (record.type_name.as_str(), &record.value))
        .collect::<BTreeMap<_, _>>();
    let current = current
        .iter()
        .map(|record| (record.type_name.as_str(), &record.value))
        .collect::<BTreeMap<_, _>>();
    let types = base
        .keys()
        .chain(current.keys())
        .chain(intents.keys())
        .copied()
        .collect::<std::collections::BTreeSet<_>>();
    let mut pending = types
        .into_iter()
        .map(|type_name| Pending {
            type_name,
            pointer: String::new(),
            base: base.get(type_name).copied(),
            current: current.get(type_name).copied(),
            intent: intents.get(type_name),
        })
        .collect::<Vec<_>>();
    let mut patches = Vec::new();
    while let Some(next) = pending.pop() {
        let forced = match (next.intent.and_then(|intent| intent.change), next.current) {
            (Some(PrefabComponentEdit::Set { was_present, .. }), Some(value)) => {
                Some(PrefabComponentEdit::Set {
                    was_present: *was_present,
                    value: value.clone(),
                })
            }
            (Some(PrefabComponentEdit::Remove), None) if next.base.is_some() => {
                Some(PrefabComponentEdit::Remove)
            }
            _ => None,
        };
        if let Some(change) = forced {
            patches.push(PrefabComponentPatch {
                type_name: next.type_name.into(),
                pointer: next.pointer,
                change,
            });
        } else if let (Some(Value::Object(a)), Some(Value::Object(b))) = (next.base, next.current) {
            if a == b && next.intent.is_none() {
                continue;
            }
            let keys = a
                .keys()
                .chain(b.keys())
                .collect::<std::collections::BTreeSet<_>>();
            for key in keys {
                let intent = next.intent.and_then(|intent| intent.children.get(key));
                if a.get(key) == b.get(key) && intent.is_none() {
                    continue;
                }
                let escaped = key.replace('~', "~0").replace('/', "~1");
                let pointer = format!("{}/{escaped}", next.pointer);
                segments(&pointer)?;
                pending.push(Pending {
                    type_name: next.type_name,
                    pointer,
                    base: a.get(key),
                    current: b.get(key),
                    intent,
                });
            }
        } else if next.base != next.current {
            let change = match next.current {
                Some(value) => PrefabComponentEdit::Set {
                    was_present: next.base.is_some(),
                    value: value.clone(),
                },
                None => PrefabComponentEdit::Remove,
            };
            patches.push(PrefabComponentPatch {
                type_name: next.type_name.into(),
                pointer: next.pointer,
                change,
            });
        }
        if patches.len() + pending.len() > MAX_PATCHES {
            return Err(invalid("prefab component diff work exceeds65536"));
        }
    }
    patches.sort_unstable_by(order);
    Ok(patches)
}
