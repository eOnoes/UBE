//! Scene-owned prefab provenance and staged initial publication/restoration.
use super::*;
use crate::{Entity, EntityRef, MaterialReference, ModelReference};
use serde_json::Value;
mod addition;
mod component_patch;
mod edit;
pub use edit::PrefabEditSnapshot;
mod unavailable;
mod update;
pub use addition::PrefabAddedNode;
pub use update::PrefabUpdateReport;
#[cfg(test)]
mod tests;
pub use component_patch::{PrefabComponentEdit, PrefabComponentPatch};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefabInstanceRecord {
    pub root: PersistentId,
    pub asset: AssetId,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub added: BTreeMap<String, PrefabAddedNode>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub overrides: BTreeMap<String, BTreeMap<String, Value>>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub component_patches: BTreeMap<String, Vec<PrefabComponentPatch>>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub removed: std::collections::BTreeSet<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct RuntimePrefab {
    blueprint: Arc<PrefabBlueprint>,
    original: PrefabInstanceRecord,
    unavailable: Option<String>,
}
#[derive(Clone, Debug, Default)]
pub(crate) struct InstanceStore {
    instances: BTreeMap<PersistentId, RuntimePrefab>,
    owners: std::collections::HashMap<PersistentId, PersistentId>,
    members: std::collections::HashMap<PersistentId, HashSet<PersistentId>>,
    pub(crate) deferred_parents: BTreeMap<PersistentId, PersistentId>,
}
impl InstanceStore {
    fn reindex(&mut self, root: PersistentId, members: HashSet<PersistentId>) {
        if let Some(previous) = self.members.remove(&root) {
            for id in previous {
                self.owners.remove(&id);
            }
        }
        for id in &members {
            let previous = self.owners.insert(*id, root);
            debug_assert!(
                previous.is_none(),
                "prefab member already indexed by another owner"
            );
        }
        self.members.insert(root, members);
    }

    fn take_instance(&mut self, root: PersistentId) -> Option<RuntimePrefab> {
        let instance = self.instances.remove(&root)?;
        if let Some(members) = self.members.remove(&root) {
            for id in members {
                self.owners.remove(&id);
            }
        }
        Some(instance)
    }

    pub(crate) fn remove_identity(&mut self, id: PersistentId) -> (u64, bool, bool) {
        self.deferred_parents.remove(&id);
        let Some(root) = self.owners.remove(&id) else {
            return (1, false, false);
        };
        let members = self.members.get_mut(&root).expect("indexed prefab owner");
        let removed = members.remove(&id);
        debug_assert!(removed);
        if members.is_empty() {
            self.members.remove(&root);
            self.instances.remove(&root);
            (5, true, true)
        } else {
            (3, true, false)
        }
    }
}
impl std::ops::Deref for InstanceStore {
    type Target = BTreeMap<PersistentId, RuntimePrefab>;
    fn deref(&self) -> &Self::Target {
        &self.instances
    }
}
impl std::ops::DerefMut for InstanceStore {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.instances
    }
}

fn invalid(message: &str) -> SceneDataError {
    SceneDataError::Invalid(message.into())
}
fn error(error: impl std::fmt::Display) -> SceneDataError {
    SceneDataError::Invalid(error.to_string())
}

impl Scene {
    /// Source identities used by live instances (may contain duplicates).
    /// Does not serialize components or capture instance overrides.
    pub fn prefab_assets(&self) -> impl Iterator<Item = AssetId> + '_ {
        self.prefab_instances
            .values()
            .map(|instance| instance.blueprint.asset())
    }
    /// Resolve derived baseline asset IDs after runtime identity binding, so it
    /// does not become an accidental user override. All lookups finish first.
    /// Resolves the original source path, never an edited instance path/ID.
    #[doc(hidden)]
    pub fn enrich_prefab_reference_ids<E>(
        &mut self,
        mut resolve: impl FnMut(&str) -> Result<Option<AssetId>, E>,
    ) -> Result<(), E> {
        let mut updates = Vec::new();
        for (root, instance) in self.prefab_instances.iter() {
            let mut nodes = Vec::new();
            for node in instance.blueprint.nodes() {
                let model = if node.data().model_id.is_none() {
                    match &node.data().model {
                        Some(path) => resolve(path)?,
                        None => None,
                    }
                } else {
                    None
                };
                let material = if node.data().material_id.is_none() {
                    match &node.data().material {
                        Some(path) => resolve(path)?,
                        None => None,
                    }
                } else {
                    None
                };
                let mut meshes = Vec::new();
                for (index, record) in node.data().components.iter().enumerate() {
                    if record.type_name == <crate::ColliderShape as crate::Component>::TYPE_NAME
                        && let crate::ColliderShape::CookedMesh { source } =
                            serde_json::from_value::<crate::ColliderShape>(record.value.clone())
                                .expect("prepared engine geometry record")
                        && source.id().is_none()
                        && let Some(id) = resolve(source.as_str())?
                    {
                        meshes.push((index, id));
                    }
                }
                if model.is_some() || material.is_some() || !meshes.is_empty() {
                    nodes.push((node.path().to_owned(), model, material, meshes));
                }
            }
            if !nodes.is_empty() {
                updates.push((*root, nodes));
            }
        }
        for (root, nodes) in updates {
            let instance = self
                .prefab_instances
                .get_mut(&root)
                .expect("preflighted instance");
            let blueprint = Arc::make_mut(&mut instance.blueprint);
            for (path, model, material, meshes) in nodes {
                let data = &mut blueprint
                    .nodes
                    .get_mut(&path)
                    .expect("preflighted source path")
                    .data;
                if let Some(id) = model {
                    data.model_id = Some(id);
                }
                if let Some(id) = material {
                    data.material_id = Some(id);
                }
                for (index, id) in meshes {
                    let record = &mut data.components[index];
                    if let crate::ColliderShape::CookedMesh { source } =
                        serde_json::from_value::<crate::ColliderShape>(record.value.clone())
                            .expect("prepared engine geometry record")
                    {
                        record.value = serde_json::to_value(crate::ColliderShape::CookedMesh {
                            source: source.with_id(id),
                        })
                        .expect("validated engine geometry record");
                    }
                }
            }
        }
        Ok(())
    }
    /// Stages allocation, typed values, child identities and parenting on an
    /// independent scene clone. Failure leaves active semantic state unchanged.
    /// Arbitrary game Clone/codec external effects or panics are outside rollback.
    pub fn instantiate_prefab(
        &mut self,
        blueprint: &PrefabBlueprint,
        transform: Transform,
        parent: Option<Entity>,
    ) -> Result<Entity, SceneDataError> {
        if self.prefab_instances.len() >= MAX_LIBRARY_ASSETS {
            return Err(invalid("prefab instance limit exceeded"));
        }
        let mut staged = self.clone();
        let root = staged.try_spawn(transform)?;
        staged.set_parent(root, parent)?;
        let record = PrefabInstanceRecord {
            root: staged
                .persistent_id(root)
                .ok_or(crate::IdentityError::InvalidIndex)?,
            asset: blueprint.asset(),
            added: BTreeMap::new(),
            overrides: BTreeMap::new(),
            component_patches: BTreeMap::new(),
            removed: Default::default(),
        };
        staged.expand_prefab(blueprint, &record)?;
        staged.component_registry().validate_bodies(&staged)?;
        *self = staged;
        Ok(root)
    }

    pub fn prefab_member(&self, root: Entity, path: &str) -> Option<EntityRef> {
        let id = self.persistent_id(root)?;
        let instance = self.prefab_instances.get(&id)?;
        instance.blueprint.node(path)?;
        let id = PersistentId::prefab_child(id, path).ok()?;
        self.find_persistent(id).map(|_| EntityRef::new(id))
    }

    fn index_runtime_prefab(&mut self, root: PersistentId) -> Result<(), SceneDataError> {
        let instance = self
            .prefab_instances
            .get(&root)
            .expect("installed instance");
        let mut members: HashSet<_> = instance
            .blueprint
            .persistent_ids(root)
            .map_err(error)?
            .into_values()
            .filter(|id| self.find_persistent(*id).is_some())
            .collect();
        if self.find_persistent(root).is_some() {
            members.insert(root);
        }
        self.prefab_instances.reindex(root, members);
        Ok(())
    }

    fn install_runtime_prefab(
        &mut self,
        root: PersistentId,
        instance: RuntimePrefab,
    ) -> Result<(), SceneDataError> {
        self.prefab_instances.insert(root, instance);
        self.index_runtime_prefab(root)
    }

    pub(crate) fn expand_prefab(
        &mut self,
        blueprint: &PrefabBlueprint,
        record: &PrefabInstanceRecord,
    ) -> Result<(), SceneDataError> {
        if record.asset != blueprint.asset() || record.root.is_prefab() {
            return Err(invalid(
                "prefab instance requires a matching asset and ordinary anchor ID",
            ));
        }
        let root = self
            .find_persistent(record.root)
            .ok_or_else(|| invalid("prefab anchor is missing"))?;
        if self.prefab_instances.contains_key(&record.root) {
            return Err(invalid("duplicate prefab instance anchor"));
        }
        if self.prefab_instances.len() >= MAX_LIBRARY_ASSETS {
            return Err(invalid("prefab instance limit exceeded"));
        }
        if record.overrides.len() > MAX_PREFAB_NODES
            || record.removed.len() > MAX_PREFAB_NODES
            || record.component_patches.len() > MAX_PREFAB_NODES
        {
            return Err(invalid("prefab diff node limit exceeded"));
        }
        let mut budget = 0;
        addition::validate(blueprint, &record.added, &mut 0)?;
        for (path, fields) in &record.overrides {
            if blueprint.node(path).is_none() || record.removed.contains(path) || fields.len() > 16
            {
                return Err(invalid("orphaned or conflicting prefab override"));
            }
            for (field, value) in fields {
                if field.len() > 128 {
                    return Err(invalid("prefab override field is too long"));
                }
                crate::registry::charge(value, field, &mut budget)?;
            }
        }
        let mut combined = blueprint.clone();
        let mut normalized_added = BTreeMap::new();
        for (key, node) in &record.added {
            let checked = Scene::from_prefab_validation_document(
                &scene_document(vec![node.data.entity(0, None)]),
                self.component_registry().clone(),
            )?;
            normalized_added.insert(
                key.clone(),
                PrefabAddedNode {
                    name: node.name.clone(),
                    parent: node.parent.clone(),
                    data: PrefabNodeData::capture(&checked, checked.entities()[0])?,
                },
            );
        }
        addition::validate_payload(&normalized_added, &mut budget)?;
        addition::append(&mut combined, &normalized_added);
        for path in &record.removed {
            if combined.node(path).is_none() {
                return Err(invalid("orphaned prefab removal"));
            }
        }
        let mut patch_count = 0;
        for (path, patches) in &record.component_patches {
            if blueprint.node(path).is_none()
                || record.removed.contains(path)
                || record
                    .overrides
                    .get(path)
                    .is_some_and(|fields| fields.contains_key("components"))
            {
                return Err(invalid("orphaned or conflicting component patches"));
            }
            component_patch::validate(patches, &mut patch_count, &mut budget)?;
        }
        let blueprint = &combined;
        let ids = blueprint.persistent_ids(record.root).map_err(error)?;
        let mut prepared = BTreeMap::new();
        for node in blueprint.nodes() {
            if record.removed.contains(node.path()) {
                continue;
            }
            let mut state = state_value(node.parent(), node.data())?;
            if let Some(fields) = record.overrides.get(node.path()) {
                for (field, value) in fields {
                    let target = state
                        .get_mut(field)
                        .ok_or_else(|| invalid("unknown prefab override field"))?;
                    *target = value.clone();
                }
            }
            let parent: Option<String> =
                serde_json::from_value(state["parent"].clone()).map_err(error)?;
            state
                .as_object_mut()
                .ok_or_else(|| invalid("invalid prefab state"))?
                .remove("parent");
            let object = state
                .as_object_mut()
                .ok_or_else(|| invalid("invalid prefab state"))?;
            let transform = ["translation", "rotation", "scale"]
                .into_iter()
                .map(|field| {
                    object
                        .remove(field)
                        .map(|value| (field.to_owned(), value))
                        .ok_or_else(|| invalid("missing prefab transform field"))
                })
                .collect::<Result<serde_json::Map<_, _>, _>>()?;
            object.insert("transform".into(), Value::Object(transform));
            let mut data: PrefabNodeData = serde_json::from_value(state).map_err(error)?;
            if let Some(patches) = record.component_patches.get(node.path()) {
                component_patch::apply(&mut data.components, patches)?;
            }
            let validated = Scene::from_prefab_validation_document(
                &scene_document(vec![data.entity(0, None)]),
                self.component_registry().clone(),
            )?;
            let saved = validated
                .to_prefab_validation_document()?
                .entities
                .into_iter()
                .next()
                .ok_or_else(|| invalid("empty prefab validation"))?;
            if let Some(patches) = record.component_patches.get(node.path()) {
                component_patch::validate_retained(&saved.components, patches)
                    .map_err(|error| invalid(&format!("prefab node {}: {error}", node.path())))?;
            }
            prepared.insert(
                node.path().to_owned(),
                (parent, PrefabNodeData::from_entity(saved)),
            );
        }
        // Check all parent references before publishing even into the candidate.
        for (parent, _) in prepared.values() {
            if parent
                .as_ref()
                .is_some_and(|path| !prepared.contains_key(path))
            {
                return Err(invalid(
                    "prefab child references a missing or removed parent",
                ));
            }
        }
        let mut entities = BTreeMap::new();
        for (path, (_, data)) in &prepared {
            let entity = self.spawn_with_identity(data.transform, ids[path])?;
            data.install(self, entity)?;
            entities.insert(path.clone(), entity);
        }
        for (path, (parent, _)) in &prepared {
            self.set_parent(
                entities[path],
                Some(parent.as_ref().map_or(root, |path| entities[path])),
            )?;
        }
        for (path, (_, data)) in &prepared {
            data.install_components(self, entities[path])?;
        }
        let mut original = record.clone();
        original.added = normalized_added;
        self.install_runtime_prefab(
            record.root,
            RuntimePrefab {
                blueprint: Arc::new(blueprint.clone()),
                original,
                unavailable: None,
            },
        )?;
        Ok(())
    }

    pub(crate) fn capture_prefabs(
        &self,
    ) -> Result<(Vec<PrefabInstanceRecord>, HashSet<Entity>), SceneDataError> {
        let mut records = Vec::new();
        let mut owned = HashSet::new();
        for (id, instance) in self.prefab_instances.iter() {
            if instance.unavailable.is_some() {
                if self.find_persistent(*id).is_some() {
                    records.push(instance.original.clone());
                }
                continue;
            }
            let ids = instance.blueprint.persistent_ids(*id).map_err(error)?;
            let root = self.find_persistent(*id);
            if root.is_none() && ids.values().all(|id| self.find_persistent(*id).is_none()) {
                continue;
            }
            let root = root.ok_or_else(|| {
                invalid(
                    "prefab anchor removed while owned children remain; remove the whole branch",
                )
            })?;
            let paths: std::collections::HashMap<_, _> = ids
                .iter()
                .filter_map(|(path, id)| {
                    self.find_persistent(*id)
                        .map(|entity| (entity, path.as_str()))
                })
                .collect();
            let mut record = PrefabInstanceRecord {
                root: *id,
                asset: instance.blueprint.asset(),
                added: instance.original.added.clone(),
                overrides: BTreeMap::new(),
                component_patches: BTreeMap::new(),
                removed: Default::default(),
            };
            for node in instance.blueprint.nodes() {
                let Some(entity) = self.find_persistent(ids[node.path()]) else {
                    record.removed.insert(node.path().into());
                    continue;
                };
                if !owned.insert(entity) {
                    return Err(invalid("overlapping prefab child ownership"));
                }
                let parent = self
                    .parent(entity)
                    .ok_or_else(|| invalid("owned prefab child is detached from its instance"))?;
                let parent = if parent == root {
                    None
                } else {
                    Some(*paths.get(&parent).ok_or_else(|| {
                        invalid("owned prefab child parent is outside its instance")
                    })?)
                };
                let current_data = PrefabNodeData::capture(self, entity)?;
                let current = state_value(parent, &current_data)?;
                if let Some(added) = node
                    .path()
                    .strip_prefix("added/")
                    .and_then(|key| record.added.get_mut(key))
                {
                    added.parent = parent.map(str::to_owned);
                    added.data = current_data;
                    continue;
                }
                let baseline = state_value(node.parent(), node.data())?;
                let explicit = instance.original.overrides.get(node.path());
                let mut fields = BTreeMap::new();
                for (field, value) in current
                    .as_object()
                    .ok_or_else(|| invalid("invalid prefab state"))?
                {
                    if field == "components"
                        && !explicit.is_some_and(|fields| fields.contains_key("components"))
                    {
                        continue;
                    }
                    if baseline.get(field) != Some(value)
                        || explicit.is_some_and(|fields| fields.contains_key(field))
                    {
                        fields.insert(field.clone(), value.clone());
                    }
                }
                if !fields.is_empty() {
                    record.overrides.insert(node.path().into(), fields);
                }
                if !explicit.is_some_and(|fields| fields.contains_key("components")) {
                    let original = instance
                        .original
                        .component_patches
                        .get(node.path())
                        .map(Vec::as_slice)
                        .unwrap_or_default();
                    let patches = component_patch::capture(
                        &node.data().components,
                        &current_data.components,
                        original,
                    )?;
                    if !patches.is_empty() {
                        record.component_patches.insert(node.path().into(), patches);
                    }
                }
            }
            // Never write a snapshot whose generated diff exceeds the loader's
            // bounded-value policy, even when a game codec is otherwise valid.
            let mut budget = 0;
            addition::validate_payload(&record.added, &mut budget)?;
            for fields in record.overrides.values() {
                for (field, value) in fields {
                    crate::registry::charge(value, field, &mut budget)?;
                }
            }
            let mut patch_count = 0;
            for patches in record.component_patches.values() {
                component_patch::validate(patches, &mut patch_count, &mut budget)?;
            }
            records.push(record);
        }
        Ok((records, owned))
    }
}

fn state_value(parent: Option<&str>, data: &PrefabNodeData) -> Result<Value, SceneDataError> {
    let mut state = serde_json::to_value(data).map_err(error)?;
    let object = state
        .as_object_mut()
        .ok_or_else(|| invalid("invalid prefab data"))?;
    let transform = object
        .remove("transform")
        .ok_or_else(|| invalid("missing prefab transform"))?;
    for (field, value) in transform
        .as_object()
        .ok_or_else(|| invalid("invalid prefab transform"))?
    {
        object.insert(field.clone(), value.clone());
    }
    state
        .as_object_mut()
        .ok_or_else(|| invalid("invalid prefab data"))?
        .insert(
            "parent".into(),
            serde_json::to_value(parent).map_err(error)?,
        );
    Ok(state)
}
impl PrefabNodeData {
    fn capture(scene: &Scene, entity: Entity) -> Result<Self, SceneDataError> {
        Ok(Self {
            transform: scene
                .local_transform(entity)
                .ok_or_else(|| invalid("missing prefab child"))?,
            model: scene.model(entity).map(|m| m.as_str().into()),
            model_id: scene.model(entity).and_then(ModelReference::id),
            material: scene.material(entity).map(|m| m.as_str().into()),
            material_id: scene.material(entity).and_then(MaterialReference::id),
            model_pose: scene
                .model_pose_handle(entity)
                .map(|p| p.as_ref().clone())
                .unwrap_or_default(),
            collider: scene.collider(entity),
            components: scene.component_registry().capture_entity(scene, entity)?,
        })
    }
    fn install(&self, scene: &mut Scene, entity: Entity) -> Result<(), SceneDataError> {
        if let Some(path) = &self.model {
            let mut model = ModelReference::new(path.clone())?;
            if let Some(id) = self.model_id {
                model = model.with_id(id);
            }
            scene.set_model(entity, Some(model));
        }
        if let Some(path) = &self.material {
            let mut material = MaterialReference::new(path.clone())?;
            if let Some(id) = self.material_id {
                material = material.with_id(id);
            }
            scene
                .try_set_material(entity, Some(material))
                .map_err(error)?;
        }
        scene
            .try_set_model_pose(entity, self.model_pose.clone())
            .map_err(error)?;
        scene.set_collider(entity, self.collider);
        Ok(())
    }
    fn install_components(&self, scene: &mut Scene, entity: Entity) -> Result<(), SceneDataError> {
        scene
            .component_registry()
            .prepare_record_refs(&self.components)?
            .apply(scene, entity)?;
        Ok(())
    }
}
