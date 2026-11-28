//! Bounded, explicit typed scene migrations. Source-version constraints are
//! checked before promotion, and current documents are borrowed unchanged.
use crate::{
    MAX_SCENE_BYTES, SCENE_FORMAT_VERSION, SceneDataError, SceneDocument, SceneEntity,
    SceneIdentity,
};
use std::{
    borrow::Cow,
    io::{self, Write},
};
/// Consecutive supported schema steps. New versions need an explicit handler.
pub const SCENE_MIGRATION_STEPS: &[(u32, u32)] = &[(1, 2), (2, 3), (3, 4), (4, 5)];
/// Normalize an older typed document without mutating the caller or invoking
/// game codecs. Serde has already supplied defaults for newly introduced fields
/// and converted legacy uniform scales. Identity is assigned only at4→5.
/// This is a migration, not full scene validation: load with the game registry
/// and prefab/root policy afterward. Current-version values are never cloned.
pub fn migrate_scene_document(
    document: &SceneDocument,
) -> Result<Cow<'_, SceneDocument>, SceneDataError> {
    if !(1..=SCENE_FORMAT_VERSION).contains(&document.version) {
        return Err(SceneDataError::UnsupportedVersion(document.version));
    }
    if document.version == SCENE_FORMAT_VERSION {
        return Ok(Cow::Borrowed(document));
    }
    if !document.prefabs.is_empty()
        || document
            .entities
            .iter()
            .any(|e| e.parent_persistent.is_some())
    {
        return Err(SceneDataError::Invalid(
            "prefab instances/persistent parents require complete version5 identity metadata"
                .into(),
        ));
    }
    // Check legacy identities before allowing version5 identity metadata.
    let prepared = crate::identity::prepare_document(document)?;
    for saved in &document.entities {
        validate_source_entity(saved, document.version)?;
    }
    // Legacy documents cannot contain arbitrary registered JSON or prefab diffs;
    // the preceding guards reject those before serialization or Clone. Admit the
    // whole encoded input before cloning potentially large paths/entity vectors.
    struct Bytes(usize, &'static str);
    impl Write for Bytes {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 = self
                .0
                .checked_add(bytes.len())
                .filter(|n| *n <= MAX_SCENE_BYTES)
                .ok_or_else(|| io::Error::other(self.1))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Bytes(0, "scene migration input exceeds16MiB"), document)
        .map_err(|e| SceneDataError::Invalid(e.to_string()))?;
    let mut current = document.clone();
    while current.version < SCENE_FORMAT_VERSION {
        match current.version {
            1 => v1_to_v2(&mut current),
            2 => v2_to_v3(&mut current),
            3 => v3_to_v4(&mut current),
            4 => {
                for (saved, &id) in current.entities.iter_mut().zip(&prepared.ids) {
                    saved.persistent_id = Some(id);
                }
                current.identity = Some(SceneIdentity::new(prepared.next_ordinary)?);
                current.version = 5;
            }
            version => {
                return Err(SceneDataError::Invalid(format!(
                    "missing scene migration after version {version}"
                )));
            }
        }
    }
    serde_json::to_writer(Bytes(0, "scene migration output exceeds16MiB"), &current)
        .map_err(|e| SceneDataError::Invalid(e.to_string()))?;
    Ok(Cow::Owned(current))
}
// These typed schemas add optional/defaulted fields. Keep the steps explicit
// instead of jumping straight to5, so later data-changing steps cannot be lost.
fn v1_to_v2(document: &mut SceneDocument) {
    document.version = 2;
}
fn v2_to_v3(document: &mut SceneDocument) {
    document.version = 3;
}
fn v3_to_v4(document: &mut SceneDocument) {
    document.version = 4;
}

pub(crate) fn validate_source_entity(
    saved: &SceneEntity,
    version: u32,
) -> Result<(), SceneDataError> {
    if saved.parent.is_some() && saved.parent_persistent.is_some() {
        return Err(SceneDataError::Invalid(
            "ambiguous scene parent reference".into(),
        ));
    }
    if version < 5
        && (saved.transform.scale[0] != saved.transform.scale[1]
            || saved.transform.scale[0] != saved.transform.scale[2])
    {
        return Err(SceneDataError::Invalid(
            "per-axis scale requires scene format version 5".into(),
        ));
    }
    if version < 5 && !saved.components.is_empty() {
        return Err(SceneDataError::Invalid(
            "registered components require scene format version 5".into(),
        ));
    }
    if saved.model_id.is_some() && saved.model.is_none() {
        return Err(SceneDataError::Invalid(
            "model_id requires a model path hint".into(),
        ));
    }
    if version == 1 && saved.model_id.is_some() {
        return Err(SceneDataError::Invalid(
            "model_id requires scene format version 2".into(),
        ));
    }
    if !saved.model_pose.is_empty() && (version < 3 || saved.model.is_none()) {
        return Err(SceneDataError::Invalid(
            "model_pose requires scene format version 3 and a model reference".into(),
        ));
    }
    if saved.material_id.is_some() && saved.material.is_none() {
        return Err(SceneDataError::Invalid(
            "material_id requires a material path hint".into(),
        ));
    }
    if saved.material.is_some() && (version < 4 || saved.model.is_none()) {
        return Err(SceneDataError::Invalid(
            "material override requires scene format version 4 and a model reference".into(),
        ));
    }
    saved.transform.validate()?;
    Ok(())
}
#[cfg(test)]
mod tests;
