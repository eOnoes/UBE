use std::collections::HashMap;
use std::fs;
use std::io;
use std::io::{Read, Write};
mod workspace_file;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
pub use workspace_file::publish as publish_workspace_file;
#[cfg(test)]
mod registered_tests;

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::{BoxCollider, MaterialReference, Scene, SceneError, Transform};

/// A decoded file owns the identity checks for precisely the immutable rows it publishes.
pub(super) enum ImportDocument<'a> {
    Scene(&'a SceneDocument),
    File(&'a crate::DecodedCellFile),
}
impl<'a> ImportDocument<'a> {
    pub(super) fn document(&self) -> &'a SceneDocument {
        match self {
            Self::Scene(doc) => doc,
            Self::File(decoded) => decoded.import_data().0,
        }
    }
}

pub const SCENE_FORMAT_VERSION: u32 = 5;
pub const MAX_SCENE_BYTES: usize = 16 * 1024 * 1024;
use engine_core::AssetId;

/// A validated relative path to a model asset.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct ModelReference {
    path: Arc<str>,
    id: Option<AssetId>,
}

impl ModelReference {
    pub fn new(path: impl Into<String>) -> Result<Self, SceneDataError> {
        let path = path.into();
        if path.trim().is_empty() {
            return Err(SceneDataError::Invalid(
                "model reference must not be empty".into(),
            ));
        }
        let parsed = Path::new(&path);
        if parsed.is_absolute()
            || parsed.components().any(|component| {
                matches!(
                    component,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            return Err(SceneDataError::Invalid(format!(
                "model reference {path:?} must be a relative path without parent traversal"
            )));
        }
        Ok(Self {
            path: path.into(),
            id: None,
        })
    }

    pub fn with_id(mut self, id: AssetId) -> Self {
        self.id = Some(id);
        self
    }

    pub fn id(&self) -> Option<AssetId> {
        self.id
    }

    pub fn as_str(&self) -> &str {
        &self.path
    }
}

/// A document often repeats the same path thousands of times. Validate and own it
/// once per kind in this import. The optional saved asset ID still belongs to each row.
fn document_reference<'a, T: Clone>(
    pool: &mut HashMap<&'a str, T>,
    hint: &'a str,
    parse: impl FnOnce(&str) -> Result<T, SceneDataError>,
) -> Result<T, SceneDataError> {
    use std::collections::hash_map::Entry;
    Ok(match pool.entry(hint) {
        Entry::Occupied(entry) => entry.get().clone(),
        Entry::Vacant(entry) => entry.insert(parse(hint)?).clone(),
    })
}

/// Stable, serializable scene data independent of runtime slot generations.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SceneDocument {
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<crate::SceneIdentity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prefabs: Vec<crate::prefab::PrefabInstanceRecord>,
    pub entities: Vec<SceneEntity>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SceneEntity {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub persistent_id: Option<crate::PersistentId>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<crate::ComponentRecord>,
    pub id: u32,
    pub parent: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_persistent: Option<crate::PersistentId>,
    pub transform: Transform,
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_id: Option<AssetId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material_id: Option<AssetId>,
    #[serde(default, skip_serializing_if = "engine_core::ModelPose::is_empty")]
    pub model_pose: engine_core::ModelPose,
    #[serde(default)]
    pub collider: Option<BoxCollider>,
}

#[derive(Debug, Error, Eq, PartialEq)]
pub enum SceneDataError {
    #[error("invalid persistent identity: {0}")]
    Identity(#[from] crate::IdentityError),
    #[error(
        "unsupported scene format version {0}; supported versions are 1 through {SCENE_FORMAT_VERSION}"
    )]
    UnsupportedVersion(u32),
    #[error("invalid scene data: {0}")]
    Invalid(String),
    #[error("invalid scene hierarchy: {0}")]
    Hierarchy(#[from] SceneError),
    #[error("invalid scene component: {0}")]
    Component(#[from] crate::ComponentError),
}

#[derive(Debug, Error)]
pub enum SceneFileError {
    #[error("failed to read scene {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to write scene {path}: {source}")]
    Write {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to parse scene {path}: {source}")]
    Parse {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("failed to validate scene {path}: {source}")]
    Data {
        path: PathBuf,
        #[source]
        source: SceneDataError,
    },
}

impl Scene {
    pub fn to_document(&self) -> Result<SceneDocument, SceneDataError> {
        self.document_inner(true, None)
    }
    /// Only for normalized prefab data; never an active-world publication path.
    pub(crate) fn to_prefab_validation_document(&self) -> Result<SceneDocument, SceneDataError> {
        self.document_inner(false, None)
    }
    pub(super) fn cell_document(
        &self,
        branch: &[crate::Entity],
    ) -> Result<SceneDocument, SceneDataError> {
        // The subtree and the slot mask belong to this immutable scene snapshot.
        let mut members = vec![false; self.slots.len()];
        for entity in branch {
            members[entity.index() as usize] = true;
        }
        self.document_inner(true, Some((&members, branch.len())))
    }

    fn document_inner(
        &self,
        world: bool,
        selection: Option<(&[bool], usize)>,
    ) -> Result<SceneDocument, SceneDataError> {
        if world {
            self.component_registry().validate_bodies(self)?;
        } else {
            self.component_registry().validate_prefab_bodies(self)?;
        }
        self.validate_deferred_prefab_parents()?;
        let identity = self.validate_identity()?;
        let (mut prefabs, owned) = self.capture_prefabs()?;
        if let Some((members, _)) = selection {
            prefabs.retain(|record| {
                self.find_persistent(record.root)
                    .is_some_and(|entity| members[entity.index() as usize])
            });
        }
        let mut ordinary = self.entities();
        ordinary.retain(|entity| !owned.contains(entity));
        // Local IDs are ranks among all ordinary entities in slot order, including
        // neighboring cells. Sibling runs typically need just one parent lookup.
        let mut last_parent = None;
        let mut parent_id = |parent: crate::Entity| {
            if let Some((previous, id)) = last_parent
                && parent == previous
            {
                return id;
            }
            let slot = parent.index() as usize;
            let id = if ordinary.get(slot) == Some(&parent) {
                Some(parent.index())
            } else {
                ordinary
                    .binary_search_by_key(&parent.index(), |entity| entity.index())
                    .ok()
                    .filter(|&index| ordinary[index] == parent)
                    .map(|index| index as u32)
            };
            last_parent = Some((parent, id));
            id
        };
        let capture = self.component_registry().begin_document_capture(self)?;
        let models = self.runtime_components.store::<ModelReference>();
        let materials = self.runtime_components.store::<MaterialReference>();
        let colliders = self.runtime_components.store::<BoxCollider>();
        let poses = self.runtime_components.store::<Arc<crate::ModelPose>>();
        let mut entities = Vec::with_capacity(
            selection.map_or(ordinary.len(), |(_, count)| count.min(ordinary.len())),
        );
        for (id, entity) in ordinary.iter().copied().enumerate() {
            let node = self.node(entity).expect("live entity must have a node");
            // Preserve validation and error order for game-defined codecs in neighboring cells.
            let components = capture.capture(entity)?;
            if selection.is_some_and(|(members, _)| !members[entity.index() as usize]) {
                continue;
            }
            let model = models.and_then(|s| s.get(entity));
            let material = materials.and_then(|s| s.get(entity));
            let parent = node.parent.and_then(&mut parent_id);
            let parent_persistent = node
                .parent
                .filter(|_| parent.is_none())
                .and_then(|p| self.persistent_id(p))
                .or_else(|| self.deferred_prefab_parent(entity));
            entities.push(SceneEntity {
                persistent_id: Some(node.persistent_id),
                components,
                material: material.map(|m| m.as_str().to_owned()),
                material_id: material.and_then(MaterialReference::id),
                id: id as u32,
                parent,
                parent_persistent,
                transform: node.local,
                model: model.map(|m| m.as_str().to_owned()),
                model_id: model.and_then(ModelReference::id),
                collider: colliders.and_then(|s| s.get(entity)).copied(),
                model_pose: poses
                    .and_then(|s| s.get(entity))
                    .map(|pose| pose.as_ref().clone())
                    .unwrap_or_default(),
            });
        }
        Ok(SceneDocument {
            version: SCENE_FORMAT_VERSION,
            identity: Some(identity),
            prefabs,
            entities,
        })
    }

    pub fn from_document(document: &SceneDocument) -> Result<Self, SceneDataError> {
        Self::from_document_with_registry(document, Arc::default())
    }
    pub fn from_document_with_registry(
        document: &SceneDocument,
        registry: Arc<crate::ComponentRegistry>,
    ) -> Result<Self, SceneDataError> {
        Self::from_document_with_prefabs(
            document,
            registry.clone(),
            &crate::prefab::PrefabLibrary::new(registry),
        )
    }
    /// A prefab template has no instance transform yet. This remains private to
    /// the scene crate, requires intrinsic validity and rejects instance data.
    pub(crate) fn from_prefab_validation_document(
        document: &SceneDocument,
        registry: Arc<crate::ComponentRegistry>,
    ) -> Result<Self, SceneDataError> {
        if !document.prefabs.is_empty()
            || document
                .entities
                .iter()
                .any(|e| e.parent_persistent.is_some())
        {
            return Err(SceneDataError::Invalid(
                "prefab validation cannot load instance data".into(),
            ));
        }
        Self::from_document_with_resolver(document, registry, &Default::default(), false, |_| {
            Err(SceneDataError::Invalid(
                "prefab validation cannot resolve instances".into(),
            ))
        })
    }
    pub fn from_document_with_prefabs(
        document: &SceneDocument,
        registry: Arc<crate::ComponentRegistry>,
        library: &crate::prefab::PrefabLibrary,
    ) -> Result<Self, SceneDataError> {
        Self::from_document_with_prefab_fallbacks(document, registry, library, &Default::default())
    }
    /// Recover unavailable source definitions while retaining their complete
    /// bounded instance intent. Invalid scene data still rejects the candidate.
    /// Tooling and staged replacements should use the strict loader above.
    pub fn from_document_with_prefab_fallbacks(
        document: &SceneDocument,
        registry: Arc<crate::ComponentRegistry>,
        library: &crate::PrefabLibrary,
        unavailable: &std::collections::BTreeMap<AssetId, String>,
    ) -> Result<Self, SceneDataError> {
        Self::from_document_with_resolver(document, registry, unavailable, true, |id| {
            library
                .prepare(id)
                .map(std::sync::Arc::new)
                .map_err(|e| SceneDataError::Invalid(e.to_string()))
        })
    }
    /// Uses immutable, already prepared definitions without repeating asset IO.
    /// Every instance/diff/component still passes the ordinary scene guards.
    pub fn from_document_with_prefab_blueprints(
        document: &SceneDocument,
        registry: Arc<crate::ComponentRegistry>,
        blueprints: &std::collections::BTreeMap<AssetId, Arc<crate::PrefabBlueprint>>,
    ) -> Result<Self, SceneDataError> {
        Self::from_document_with_resolver(document, registry, &Default::default(), true, |id| {
            blueprints
                .get(&id)
                .filter(|b| b.asset() == id)
                .cloned()
                .ok_or_else(|| {
                    SceneDataError::Invalid(format!(
                        "prepared prefab {id} is missing or mismatched"
                    ))
                })
        })
    }
    fn from_document_with_resolver(
        document: &SceneDocument,
        registry: Arc<crate::ComponentRegistry>,
        unavailable: &std::collections::BTreeMap<AssetId, String>,
        validate_world: bool,
        resolve: impl FnMut(AssetId) -> Result<Arc<crate::PrefabBlueprint>, SceneDataError>,
    ) -> Result<Self, SceneDataError> {
        let mut scene = Scene::with_component_registry(registry);
        scene.insert_document(
            ImportDocument::Scene(document),
            unavailable,
            validate_world,
            resolve,
        )?;
        Ok(scene)
    }

    pub(super) fn insert_document(
        &mut self,
        source: ImportDocument,
        unavailable: &std::collections::BTreeMap<AssetId, String>,
        validate_world: bool,
        mut resolve: impl FnMut(AssetId) -> Result<Arc<crate::PrefabBlueprint>, SceneDataError>,
    ) -> Result<(), SceneDataError> {
        let document = source.document();
        if !(1..=SCENE_FORMAT_VERSION).contains(&document.version) {
            return Err(SceneDataError::UnsupportedVersion(document.version));
        }
        if document.prefabs.len() > 1024 {
            return Err(SceneDataError::Invalid(
                "prefab instance limit exceeded".into(),
            ));
        }
        if (!document.prefabs.is_empty()
            || document
                .entities
                .iter()
                .any(|e| e.parent_persistent.is_some()))
            && (document.version < 5 || document.identity.is_none())
        {
            return Err(SceneDataError::Invalid(
                "prefab instances/persistent parents require complete version5 identity metadata"
                    .into(),
            ));
        }

        let migrated = crate::migration::migrate_scene_document(document)?;
        let document = migrated.as_ref();
        let checked;
        let prepared = match source {
            ImportDocument::File(file) => file.import_data().1,
            ImportDocument::Scene(_) => {
                checked = crate::identity::prepare_document(document)?;
                &checked
            }
        };
        self.identities.next_ordinary = self.identities.next_ordinary.max(prepared.next_ordinary);
        let registry = self.component_registry().clone();
        let mut entities = HashMap::with_capacity(document.entities.len());
        let mut models = HashMap::new();
        let mut materials = HashMap::new();
        for (saved, &id) in document.entities.iter().zip(&prepared.ids) {
            crate::migration::validate_source_entity(saved, document.version)?;
            let entity = self.spawn_with_identity(saved.transform, id)?;
            if let Some(model) = &saved.model {
                let mut model =
                    document_reference(&mut models, model, |hint| ModelReference::new(hint))?;
                if let Some(id) = saved.model_id {
                    model = model.with_id(id);
                }
                assert!(self.set_model(entity, Some(model)));
            }
            if let Some(path) = &saved.material {
                let mut material =
                    document_reference(&mut materials, path, |hint| MaterialReference::new(hint))?;
                if let Some(id) = saved.material_id {
                    material = material.with_id(id);
                }
                self.try_set_material(entity, Some(material))
                    .map_err(|e| SceneDataError::Invalid(e.to_string()))?;
            }
            if !saved.model_pose.is_empty() {
                self.try_set_model_pose(entity, saved.model_pose.clone())
                    .map_err(|e| SceneDataError::Invalid(e.to_string()))?;
            }
            if let Some(collider) = saved.collider {
                let collider = BoxCollider::new(collider.half_extents())
                    .map_err(|error| SceneDataError::Invalid(error.to_string()))?;
                assert!(self.set_collider(entity, Some(collider)));
            }
            entities.insert(saved.id, entity);
        }
        for saved in &document.entities {
            if let Some(parent_id) = saved.parent {
                let parent = entities.get(&parent_id).copied().ok_or_else(|| {
                    SceneDataError::Invalid(format!(
                        "entity {} references missing parent {parent_id}",
                        saved.id
                    ))
                })?;
                self.set_parent(entities[&saved.id], Some(parent))?;
            }
        }
        for record in &document.prefabs {
            if let Some(reason) = unavailable.get(&record.asset) {
                self.install_unavailable_prefab(record, reason)?;
                continue;
            }
            let blueprint = resolve(record.asset)?;
            self.expand_prefab(&blueprint, record)?;
        }
        for (saved, &id) in document.entities.iter().zip(&prepared.ids) {
            if let Some(parent_id) = saved.parent_persistent {
                if let Some(parent) = self.find_persistent(parent_id) {
                    self.set_parent(entities[&saved.id], Some(parent))?;
                } else if parent_id.is_prefab() && self.unavailable_prefabs().next().is_some() {
                    self.prefab_instances.deferred_parents.insert(id, parent_id);
                } else {
                    return Err(SceneDataError::Invalid(
                        "missing persistent scene parent".into(),
                    ));
                }
            }
        }
        for saved in &document.entities {
            if !saved.components.is_empty() {
                let prepared = registry.prepare_record_refs(&saved.components)?;
                if validate_world {
                    prepared.apply(self, entities[&saved.id])?;
                } else {
                    prepared.apply_for_prefab_validation(self, entities[&saved.id])?;
                }
            }
        }
        if validate_world {
            registry.validate_bodies(self)?;
        } else {
            registry.validate_prefab_bodies(self)?;
        }
        Ok(())
    }
}

pub fn save_scene(path: impl AsRef<Path>, scene: &Scene) -> Result<(), SceneFileError> {
    let path = path.as_ref();
    let json = encode_scene(path, scene)?;
    fs::write(path, json).map_err(|source| SceneFileError::Write {
        path: path.into(),
        source,
    })
}

/// Publish a complete plain workspace scene by replacing its directory entry.
/// Existing leaf links and special files are rejected. Concurrent successful saves
/// publish in rename order. A killed writer may leave an unused sibling temp file.
pub fn save_scene_atomic(path: impl AsRef<Path>, scene: &Scene) -> Result<(), SceneFileError> {
    let path = path.as_ref();
    let json = encode_scene(path, scene)?;
    workspace_file::publish(path, |file| file.write_all(json.as_bytes())).map_err(|source| {
        SceneFileError::Write {
            path: path.into(),
            source,
        }
    })
}

fn encode_scene(path: &Path, scene: &Scene) -> Result<String, SceneFileError> {
    let document = scene.to_document().map_err(|source| SceneFileError::Data {
        path: path.to_owned(),
        source,
    })?;
    let mut json =
        serde_json::to_string_pretty(&document).map_err(|source| SceneFileError::Write {
            path: path.to_path_buf(),
            source: io::Error::new(io::ErrorKind::InvalidData, source),
        })?;
    if json.len() + 1 > MAX_SCENE_BYTES {
        return Err(SceneFileError::Data {
            path: path.to_owned(),
            source: SceneDataError::Invalid("scene exceeds16MiB".into()),
        });
    }
    json.push('\n');
    Ok(json)
}

pub fn load_scene(path: impl AsRef<Path>) -> Result<Scene, SceneFileError> {
    load_scene_with_registry(path, Arc::default())
}
/// Load a scene containing prefab references using an explicitly supplied library.
/// Ordinary loaders reject unresolved prefab instances instead of losing them.
pub fn load_scene_with_prefabs(
    path: impl AsRef<Path>,
    registry: Arc<crate::ComponentRegistry>,
    library: &crate::prefab::PrefabLibrary,
) -> Result<Scene, SceneFileError> {
    let path = path.as_ref();
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| {
            file.take(MAX_SCENE_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|source| SceneFileError::Read {
            path: path.to_owned(),
            source,
        })?;
    if bytes.len() > MAX_SCENE_BYTES {
        return Err(SceneFileError::Data {
            path: path.to_owned(),
            source: SceneDataError::Invalid("scene exceeds16MiB".into()),
        });
    }
    let document = serde_json::from_slice(&bytes).map_err(|source| SceneFileError::Parse {
        path: path.to_owned(),
        source,
    })?;
    Scene::from_document_with_prefabs(&document, registry, library).map_err(|source| {
        SceneFileError::Data {
            path: path.to_owned(),
            source,
        }
    })
}
pub fn load_scene_with_registry(
    path: impl AsRef<Path>,
    registry: Arc<crate::ComponentRegistry>,
) -> Result<Scene, SceneFileError> {
    let path = path.as_ref();
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| {
            file.take(MAX_SCENE_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
        })
        .map_err(|source| SceneFileError::Read {
            path: path.to_path_buf(),
            source,
        })?;
    load_scene_bytes_with_registry(&bytes, path, registry)
}
/// Parse captured scene bytes with the same validation and contextual errors as file loading.
pub fn load_scene_bytes(bytes: &[u8], path: impl AsRef<Path>) -> Result<Scene, SceneFileError> {
    load_scene_bytes_with_registry(bytes, path, Arc::default())
}
pub fn load_scene_bytes_with_registry(
    bytes: &[u8],
    path: impl AsRef<Path>,
    registry: Arc<crate::ComponentRegistry>,
) -> Result<Scene, SceneFileError> {
    let path = path.as_ref();
    if bytes.len() > MAX_SCENE_BYTES {
        return Err(SceneFileError::Data {
            path: path.to_owned(),
            source: SceneDataError::Invalid("scene exceeds16MiB".into()),
        });
    }
    let document = serde_json::from_slice(bytes).map_err(|source| SceneFileError::Parse {
        path: path.to_path_buf(),
        source,
    })?;
    Scene::from_document_with_registry(&document, registry).map_err(|source| SceneFileError::Data {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_document() -> SceneDocument {
        SceneDocument {
            version: SCENE_FORMAT_VERSION,
            identity: None,
            prefabs: Vec::new(),
            entities: vec![
                SceneEntity {
                    persistent_id: None,
                    components: Vec::new(),
                    material: None,
                    material_id: None,
                    id: 10,
                    parent: None,
                    parent_persistent: None,
                    transform: Transform::default().with_translation([1.0, 2.0, 3.0]),
                    model: None,
                    model_id: None,
                    model_pose: Default::default(),
                    collider: Some(BoxCollider::new([5.0, 0.1, 5.0]).unwrap()),
                },
                SceneEntity {
                    persistent_id: None,
                    components: Vec::new(),
                    material: None,
                    material_id: None,
                    id: 20,
                    parent: Some(10),
                    parent_persistent: None,
                    transform: Transform::default().with_translation([1.5, 0.0, 0.0]),
                    model: Some("assets/models/BoxTextured.glb".into()),
                    model_id: None,
                    model_pose: Default::default(),
                    collider: None,
                },
            ],
        }
    }

    #[test]
    fn pose_round_trip_legacy_v3_and_old_version_rejection_and_bounded_affine_data() {
        let mut document = sample_document();
        document.entities[1]
            .model_pose
            .set_local(
                "Door",
                glam::Mat4::from_translation(glam::Vec3::X).to_cols_array_2d(),
            )
            .unwrap();
        let scene = Scene::from_document(&document).unwrap();
        let saved = scene.to_document().unwrap();
        assert_eq!(saved.version, SCENE_FORMAT_VERSION);
        assert_eq!(
            Scene::from_document(
                &serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap()
            )
            .unwrap()
            .to_document()
            .unwrap(),
            saved
        );
        document.version = 3;
        assert!(Scene::from_document(&document).is_ok());
        for version in [1, 2] {
            document.version = version;
            assert!(Scene::from_document(&document).is_err());
        }
        let mut json = serde_json::to_value(&saved).unwrap();
        json["entities"][1]["model_pose"][0]["local"][0][0] = serde_json::json!(0.);
        assert!(serde_json::from_value::<SceneDocument>(json).is_err());
        let mut json = serde_json::to_value(&saved).unwrap();
        let edit = json["entities"][1]["model_pose"][0].clone();
        json["entities"][1]["model_pose"]
            .as_array_mut()
            .unwrap()
            .push(edit);
        assert!(serde_json::from_value::<SceneDocument>(json).is_err());
        let mut json = serde_json::to_value(&saved).unwrap();
        let edit = json["entities"][1]["model_pose"][0].clone();
        json["entities"][1]["model_pose"] = serde_json::Value::Array(
            (0..1025)
                .map(|i| {
                    let mut e = edit.clone();
                    e["node"] = serde_json::json!({"by":"source_index","value":i});
                    e
                })
                .collect(),
        );
        assert!(serde_json::from_value::<SceneDocument>(json).is_err());
    }
    #[test]
    fn asset_ids_survive_scene_and_file_round_trip_and_legacy_v1_migrates() {
        let mut document = sample_document();
        document.version = 1;
        let legacy = Scene::from_document(&document).unwrap();
        assert_eq!(legacy.to_document().unwrap().version, SCENE_FORMAT_VERSION);
        assert!(
            legacy
                .to_document()
                .unwrap()
                .entities
                .iter()
                .all(|e| e.model_id.is_none())
        );
        document.version = 2;
        let id = AssetId::random().unwrap();
        document.entities[1].model_id = Some(id);
        let scene = Scene::from_document(&document).unwrap();
        let json = serde_json::to_string(&scene.to_document().unwrap()).unwrap();
        assert!(json.contains(&id.to_string()));
        let loaded = Scene::from_document(&serde_json::from_str(&json).unwrap()).unwrap();
        assert_eq!(loaded.to_document().unwrap(), scene.to_document().unwrap());
        assert_eq!(loaded.to_document().unwrap().entities[1].model_id, Some(id));
        document.version = 1;
        assert!(
            Scene::from_document(&document)
                .unwrap_err()
                .to_string()
                .contains("version 2")
        );
        document.version = 2;
        document.entities[1].model = None;
        assert!(
            Scene::from_document(&document)
                .unwrap_err()
                .to_string()
                .contains("path hint")
        );
    }

    #[test]
    fn document_round_trip_preserves_hierarchy_and_model() {
        let scene = Scene::from_document(&sample_document()).unwrap();
        let loaded = Scene::from_document(&scene.to_document().unwrap()).unwrap();
        let model_entity = loaded
            .entities()
            .into_iter()
            .find(|entity| loaded.model(*entity).is_some())
            .unwrap();

        assert_eq!(
            loaded.model(model_entity).unwrap().as_str(),
            "assets/models/BoxTextured.glb"
        );
        let position = glam::Mat4::from_cols_array_2d(&loaded.world_matrix(model_entity).unwrap())
            .transform_point3(glam::Vec3::ZERO);
        assert!((position - glam::Vec3::new(2.5, 2.0, 3.0)).length() < 0.0001);
    }

    #[test]
    fn collider_round_trip_and_invalid_deserialized_extents_are_checked() {
        let scene = Scene::from_document(&sample_document()).unwrap();
        let loaded = Scene::from_document(&scene.to_document().unwrap()).unwrap();
        let floor = loaded
            .entities()
            .into_iter()
            .find(|entity| loaded.collider(*entity).is_some())
            .unwrap();
        assert_eq!(
            loaded.collider(floor).unwrap().half_extents(),
            [5.0, 0.1, 5.0]
        );

        let mut json = serde_json::to_value(scene.to_document().unwrap()).unwrap();
        json["entities"][0]["collider"]["half_extents"][1] = serde_json::Value::from(-0.1);
        let error = serde_json::from_value::<SceneDocument>(json).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("half-extents must be finite and positive")
        );
    }

    #[test]
    fn unsupported_version_is_rejected() {
        let mut document = sample_document();
        document.version += 1;

        assert_eq!(
            Scene::from_document(&document).unwrap_err(),
            SceneDataError::UnsupportedVersion(SCENE_FORMAT_VERSION + 1)
        );
    }

    #[test]
    fn missing_parent_is_rejected() {
        let mut document = sample_document();
        document.entities[1].parent = Some(999);

        let error = Scene::from_document(&document).unwrap_err();

        assert!(error.to_string().contains("missing parent 999"));
    }

    #[test]
    fn duplicate_ids_are_rejected() {
        let mut document = sample_document();
        document.entities[1].id = 10;

        let error = Scene::from_document(&document).unwrap_err();

        assert!(error.to_string().contains("duplicate entity id 10"));
    }

    #[test]
    fn unsafe_model_path_is_rejected() {
        let error = ModelReference::new("../outside.glb").unwrap_err();

        assert!(error.to_string().contains("without parent traversal"));
    }

    #[test]
    fn invalid_transform_is_rejected() {
        let mut document = sample_document();
        document.entities[0].transform.scale = [0.0; 3];

        let error = Scene::from_document(&document).unwrap_err();

        assert!(
            error
                .to_string()
                .contains("scale must be finite and positive")
        );
    }

    #[test]
    fn file_round_trip_and_missing_file_have_path_context() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/test-scenes");
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join(format!("round-trip-{}.json", std::process::id()));
        let scene = Scene::from_document(&sample_document()).unwrap();

        save_scene(&path, &scene).unwrap();
        let loaded = load_scene(&path).unwrap();
        assert_eq!(loaded.to_document().unwrap(), scene.to_document().unwrap());

        let missing = directory.join("missing.scene.json");
        let error = load_scene(&missing).unwrap_err();
        assert!(error.to_string().contains("missing.scene.json"));
        fs::remove_file(path).unwrap();
    }
}

#[cfg(test)]
mod material_document_tests {
    use super::*;
    #[test]
    fn v4_material_identity_round_trip_and_legacy_field_rejection() {
        let mut scene = Scene::new();
        let e = scene.spawn(Transform::default());
        scene.set_model(e, Some(ModelReference::new("models/a.glb").unwrap()));
        let id = AssetId::random().unwrap();
        scene
            .try_set_material(
                e,
                Some(
                    MaterialReference::new("materials/a.material.json")
                        .unwrap()
                        .with_id(id),
                ),
            )
            .unwrap();
        let saved = scene.to_document().unwrap();
        assert_eq!(saved.version, SCENE_FORMAT_VERSION);
        assert_eq!(saved.entities[0].material_id, Some(id));
        let json = serde_json::to_vec(&saved).unwrap();
        let doc: SceneDocument = serde_json::from_slice(&json).unwrap();
        assert_eq!(
            Scene::from_document(&doc).unwrap().to_document().unwrap(),
            saved
        );
        for version in [1, 2, 3] {
            let mut old = saved.clone();
            old.identity = None;
            for entity in &mut old.entities {
                entity.persistent_id = None;
            }
            old.version = version;
            assert!(
                Scene::from_document(&old)
                    .unwrap_err()
                    .to_string()
                    .contains("version 4")
            );
            old.entities[0].material = None;
            old.entities[0].material_id = None;
            assert!(Scene::from_document(&old).unwrap().material(e).is_none());
        }
        let mut invalid = saved.clone();
        invalid.entities[0].material = None;
        assert!(
            Scene::from_document(&invalid)
                .unwrap_err()
                .to_string()
                .contains("path hint")
        );
        let mut invalid = saved.clone();
        invalid.entities[0].model = None;
        assert!(
            Scene::from_document(&invalid)
                .unwrap_err()
                .to_string()
                .contains("model reference")
        );
        for path in ["", "../escape.material.json", "C:/escape.material.json"] {
            assert!(MaterialReference::new(path).is_err());
        }
    }
}
