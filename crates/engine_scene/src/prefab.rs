//! Portable prefab source trees and bounded, deterministic expansion preparation.
//! Live instance ownership/diffs belong to the scene integration, not to model names.
use crate::{
    BoxCollider, ComponentRecord, ComponentRegistry, PersistentId, Scene, SceneDataError,
    SceneDocument, SceneEntity, Transform,
};
use engine_core::{AssetId, ModelPose};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    io::{self, Write},
    sync::Arc,
};

mod instance;
#[cfg(test)]
mod tests;
pub(crate) use instance::InstanceStore;
pub use instance::{
    PrefabAddedNode, PrefabComponentEdit, PrefabComponentPatch, PrefabEditSnapshot,
    PrefabInstanceRecord, PrefabUpdateReport,
};

pub const PREFAB_FORMAT_VERSION: u32 = 1;
pub const MAX_PREFAB_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_PREFAB_NODES: usize = 16_384;
pub const MAX_PREFAB_NESTING: usize = 16;
const MAX_LIBRARY_BYTES: usize = 64 * 1024 * 1024;
const MAX_LIBRARY_ASSETS: usize = 1024;

/// Asset-local keys are stable authoring identities; names and parent order are not.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefabDocument {
    pub version: u32,
    pub id: AssetId,
    pub nodes: Vec<PrefabNode>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mounts: Vec<PrefabMount>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefabNode {
    pub key: String,
    #[serde(default)]
    pub name: String,
    /// Another node key in this definition; None attaches to the instance anchor.
    pub parent: Option<String>,
    pub data: PrefabNodeData,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefabMount {
    pub key: String,
    pub asset: AssetId,
    /// A node key in this definition, independent of the nested asset's own keys.
    pub parent: Option<String>,
    #[serde(default)]
    pub transform: Transform,
}

/// Model and material values retain normal scene reference/codec validation.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefabNodeData {
    #[serde(default)]
    pub transform: Transform,
    pub model: Option<String>,
    pub model_id: Option<AssetId>,
    pub material: Option<String>,
    pub material_id: Option<AssetId>,
    #[serde(default)]
    pub model_pose: ModelPose,
    pub collider: Option<BoxCollider>,
    #[serde(default)]
    pub components: Vec<ComponentRecord>,
}
impl PrefabNodeData {
    fn entity(&self, id: u32, parent: Option<u32>) -> SceneEntity {
        SceneEntity {
            id,
            parent,
            parent_persistent: None,
            persistent_id: None,
            transform: self.transform,
            model: self.model.clone(),
            model_id: self.model_id,
            material: self.material.clone(),
            material_id: self.material_id,
            model_pose: self.model_pose.clone(),
            collider: self.collider,
            components: self.components.clone(),
        }
    }
    fn from_entity(entity: SceneEntity) -> Self {
        Self {
            transform: entity.transform,
            model: entity.model,
            model_id: entity.model_id,
            material: entity.material,
            material_id: entity.material_id,
            model_pose: entity.model_pose,
            collider: entity.collider,
            components: entity.components,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PrefabError {
    #[error("prefab preparation limit exceeded: {0}")]
    Limit(&'static str),
    #[error("unsupported prefab format version {0}")]
    Version(u32),
    #[error("invalid prefab key or display name")]
    InvalidKey,
    #[error("duplicate prefab key in {0}")]
    DuplicateKey(AssetId),
    #[error("prefab {0} contains a missing local parent")]
    MissingParent(AssetId),
    #[error("prefab asset {0} is already registered")]
    DuplicateAsset(AssetId),
    #[error("prefab dependency {0} is missing")]
    MissingAsset(AssetId),
    #[error("prefab dependency cycle at {0}")]
    Cycle(AssetId),
    #[error("invalid prefab JSON: {0}")]
    Parse(#[from] serde_json::Error),
    #[error("invalid prefab scene data: {0}")]
    Data(#[from] SceneDataError),
    #[error("invalid prefab component data: {0}")]
    Component(#[from] crate::ComponentError),
    #[error("invalid prefab child identity: {0}")]
    Identity(#[from] crate::IdentityError),
}

#[derive(Clone, Debug)]
struct Definition {
    document: PrefabDocument,
    bytes: usize,
}

/// Immutable validated definitions, loaded in any order. Root-aware asset IO is
/// deliberately supplied by the asset layer; this mechanism does not read files.
#[derive(Clone, Debug)]
pub struct PrefabLibrary {
    registry: Arc<ComponentRegistry>,
    definitions: BTreeMap<AssetId, Arc<Definition>>,
    bytes: usize,
}
impl PrefabLibrary {
    pub fn new(registry: Arc<ComponentRegistry>) -> Self {
        Self {
            registry,
            definitions: BTreeMap::new(),
            bytes: 0,
        }
    }
    pub fn len(&self) -> usize {
        self.definitions.len()
    }
    pub fn is_empty(&self) -> bool {
        self.definitions.is_empty()
    }
    pub fn component_registry(&self) -> &Arc<ComponentRegistry> {
        &self.registry
    }
    /// Default serde recursion limits remain enabled. Failed inserts retain the
    /// old library. Duplicate IDs are errors, never implicit replacements.
    pub fn insert_json(&mut self, bytes: &[u8]) -> Result<AssetId, PrefabError> {
        if bytes.len() > MAX_PREFAB_BYTES {
            return Err(PrefabError::Limit("source bytes"));
        }
        let document: PrefabDocument = serde_json::from_slice(bytes)?;
        self.insert(&document)?;
        Ok(document.id)
    }
    pub fn insert(&mut self, document: &PrefabDocument) -> Result<(), PrefabError> {
        if self.definitions.contains_key(&document.id) {
            return Err(PrefabError::DuplicateAsset(document.id));
        }
        if self.definitions.len() >= MAX_LIBRARY_ASSETS {
            return Err(PrefabError::Limit("library assets"));
        }
        let definition = validate_definition(document, self.registry.clone())?;
        let bytes = self
            .bytes
            .checked_add(definition.bytes)
            .filter(|size| *size <= MAX_LIBRARY_BYTES)
            .ok_or(PrefabError::Limit("library bytes"))?;
        self.definitions.insert(document.id, Arc::new(definition));
        self.bytes = bytes;
        Ok(())
    }

    /// Expands nested references without recursion, then validates the complete
    /// hierarchy under a virtual instance root. This does not mutate a live world
    /// or claim that the resulting tree is a saved prefab instance.
    pub fn prepare(&self, asset: AssetId) -> Result<PrefabBlueprint, PrefabError> {
        struct Pending {
            asset: AssetId,
            prefix: String,
            anchor: Option<String>,
            ancestry: Vec<AssetId>,
        }
        let mut pending = vec![Pending {
            asset,
            prefix: String::new(),
            anchor: None,
            ancestry: Vec::new(),
        }];
        let mut nodes = BTreeMap::new();
        let mut bytes = 0usize;
        while let Some(mut next) = pending.pop() {
            if next.ancestry.contains(&next.asset) {
                return Err(PrefabError::Cycle(next.asset));
            }
            if next.ancestry.len() >= MAX_PREFAB_NESTING {
                return Err(PrefabError::Limit("nested assets"));
            }
            let definition = self
                .definitions
                .get(&next.asset)
                .ok_or(PrefabError::MissingAsset(next.asset))?;
            bytes = bytes
                .checked_add(definition.bytes)
                .filter(|size| *size <= MAX_LIBRARY_BYTES)
                .ok_or(PrefabError::Limit("expanded bytes"))?;
            if nodes.len() + definition.document.nodes.len() + definition.document.mounts.len()
                > MAX_PREFAB_NODES
            {
                return Err(PrefabError::Limit("expanded nodes"));
            }
            next.ancestry.push(next.asset);
            let parent = |key: &Option<String>| {
                key.as_ref()
                    .map(|key| format!("{}nodes/{key}", next.prefix))
                    .or_else(|| next.anchor.clone())
            };
            for node in &definition.document.nodes {
                let path = format!("{}nodes/{}", next.prefix, node.key);
                check_path(&path)?;
                nodes.insert(
                    path.clone(),
                    PrefabBlueprintNode {
                        path,
                        parent: parent(&node.parent),
                        source_asset: next.asset,
                        name: node.name.clone(),
                        data: node.data.clone(),
                    },
                );
            }
            for mount in &definition.document.mounts {
                let path = format!("{}mounts/{}", next.prefix, mount.key);
                check_path(&path)?;
                nodes.insert(
                    path.clone(),
                    PrefabBlueprintNode {
                        path: path.clone(),
                        parent: parent(&mount.parent),
                        source_asset: next.asset,
                        name: String::new(),
                        data: PrefabNodeData {
                            transform: mount.transform,
                            ..Default::default()
                        },
                    },
                );
                pending.push(Pending {
                    asset: mount.asset,
                    prefix: format!("{path}/"),
                    anchor: Some(path),
                    ancestry: next.ancestry.clone(),
                });
            }
        }
        // Deterministic key order, independent of source array order or friendly
        // names. Scene validation enforces depth64, cycles and all data adapters.
        let ids: BTreeMap<_, _> = nodes
            .keys()
            .enumerate()
            .map(|(index, path)| (path.clone(), index as u32 + 1))
            .collect();
        let mut entities = vec![PrefabNodeData::default().entity(0, None)];
        for (path, node) in &nodes {
            let parent = node.parent.as_ref().map_or(0, |path| ids[path]);
            entities.push(node.data.entity(ids[path], Some(parent)));
        }
        let scene = Scene::from_prefab_validation_document(
            &scene_document(entities),
            self.registry.clone(),
        )?;
        let canonical = scene.to_prefab_validation_document()?;
        for (node, saved) in nodes
            .values_mut()
            .zip(canonical.entities.into_iter().skip(1))
        {
            node.data = PrefabNodeData::from_entity(saved);
        }
        Ok(PrefabBlueprint { asset, nodes })
    }
}

/// Preparation output is read-only and owns its validated values. Live instance
/// publication will use these stable paths rather than source array positions.
#[derive(Clone, Debug, PartialEq)]
pub struct PrefabBlueprint {
    asset: AssetId,
    nodes: BTreeMap<String, PrefabBlueprintNode>,
}
impl PrefabBlueprint {
    pub fn asset(&self) -> AssetId {
        self.asset
    }
    pub fn nodes(&self) -> impl ExactSizeIterator<Item = &PrefabBlueprintNode> {
        self.nodes.values()
    }
    pub fn node(&self, path: &str) -> Option<&PrefabBlueprintNode> {
        self.nodes.get(path)
    }
    /// Detects collisions within the proposed expansion. Live-world collisions
    /// and allocator/publication checks remain the instantiation layer's job.
    pub fn persistent_ids(
        &self,
        instance: PersistentId,
    ) -> Result<BTreeMap<String, PersistentId>, PrefabError> {
        let mut used = HashSet::from([instance]);
        let mut ids = BTreeMap::new();
        for path in self.nodes.keys() {
            let id = PersistentId::prefab_child(instance, path)?;
            if !used.insert(id) {
                return Err(crate::IdentityError::Collision(id).into());
            }
            ids.insert(path.clone(), id);
        }
        Ok(ids)
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct PrefabBlueprintNode {
    path: String,
    parent: Option<String>,
    source_asset: AssetId,
    name: String,
    data: PrefabNodeData,
}
impl PrefabBlueprintNode {
    pub fn path(&self) -> &str {
        &self.path
    }
    pub fn parent(&self) -> Option<&str> {
        self.parent.as_deref()
    }
    pub fn source_asset(&self) -> AssetId {
        self.source_asset
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn data(&self) -> &PrefabNodeData {
        &self.data
    }
}

fn check_path(path: &str) -> Result<(), PrefabError> {
    PersistentId::prefab_child(PersistentId::new(1)?, path)?;
    Ok(())
}
fn check_key(key: &str) -> Result<(), PrefabError> {
    if key.contains('/') {
        return Err(PrefabError::InvalidKey);
    }
    check_path(key).map_err(|_| PrefabError::InvalidKey)
}
fn scene_document(entities: Vec<SceneEntity>) -> SceneDocument {
    SceneDocument {
        version: crate::SCENE_FORMAT_VERSION,
        identity: None,
        prefabs: Vec::new(),
        entities,
    }
}
struct ByteLimit(usize);
impl Write for ByteLimit {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0 = self
            .0
            .checked_add(bytes.len())
            .filter(|size| *size <= MAX_PREFAB_BYTES)
            .ok_or_else(|| io::Error::other("prefab byte limit"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn validate_definition(
    document: &PrefabDocument,
    registry: Arc<ComponentRegistry>,
) -> Result<Definition, PrefabError> {
    if document.version != PREFAB_FORMAT_VERSION {
        return Err(PrefabError::Version(document.version));
    }
    if document.nodes.len() + document.mounts.len() > MAX_PREFAB_NODES {
        return Err(PrefabError::Limit("definition nodes"));
    }
    let mut ids = BTreeMap::new();
    for (index, node) in document.nodes.iter().enumerate() {
        check_key(&node.key)?;
        if node.name.len() > 256 || node.name.chars().any(char::is_control) {
            return Err(PrefabError::InvalidKey);
        }
        if ids.insert(node.key.as_str(), index as u32 + 1).is_some() {
            return Err(PrefabError::DuplicateKey(document.id));
        }
        // Borrowed JSON must be bounded before serde recursion or Clone. Preserve
        // the registry's iterative rejection path for malicious programmatic data.
        registry.prepare_record_refs(&node.data.components)?;
    }
    let parent = |key: &Option<String>| -> Result<u32, PrefabError> {
        key.as_ref().map_or(Ok(0), |key| {
            ids.get(key.as_str())
                .copied()
                .ok_or(PrefabError::MissingParent(document.id))
        })
    };
    let mut mounts = HashSet::new();
    for mount in &document.mounts {
        check_key(&mount.key)?;
        if !mounts.insert(&mount.key) {
            return Err(PrefabError::DuplicateKey(document.id));
        }
        mount.transform.validate()?;
        parent(&mount.parent)?;
    }
    let mut counter = ByteLimit(0);
    serde_json::to_writer(&mut counter, document)
        .map_err(|_| PrefabError::Limit("definition bytes"))?;
    let mut entities = vec![PrefabNodeData::default().entity(0, None)];
    for node in &document.nodes {
        entities.push(
            node.data
                .entity(ids[node.key.as_str()], Some(parent(&node.parent)?)),
        );
    }
    // Include mount anchors in depth/cycle validation even before dependencies
    // arrive. Namespace separation permits the same node key and mount key.
    for mount in &document.mounts {
        entities.push(
            PrefabNodeData {
                transform: mount.transform,
                ..Default::default()
            }
            .entity(entities.len() as u32, Some(parent(&mount.parent)?)),
        );
    }
    let scene = Scene::from_prefab_validation_document(&scene_document(entities), registry)?;
    let canonical = scene.to_prefab_validation_document()?;
    let mut normalized = document.clone();
    for (node, saved) in normalized
        .nodes
        .iter_mut()
        .zip(canonical.entities.into_iter().skip(1))
    {
        node.data = PrefabNodeData::from_entity(saved);
    }
    let mut counter = ByteLimit(0);
    serde_json::to_writer(&mut counter, &normalized)
        .map_err(|_| PrefabError::Limit("normalized definition bytes"))?;
    Ok(Definition {
        document: normalized,
        bytes: counter.0,
    })
}
