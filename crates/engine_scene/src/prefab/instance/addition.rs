use super::*;

/// An instance-owned child, addressed by `added/<key>` independently of its
/// display name, parent or insertion order. Parent paths may name base or added
/// members; None attaches to the instance anchor.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrefabAddedNode {
    #[serde(default)]
    pub name: String,
    pub parent: Option<String>,
    pub data: PrefabNodeData,
}

struct DiffBytes<'a>(&'a mut usize);
impl Write for DiffBytes<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        *self.0 = self
            .0
            .checked_add(bytes.len())
            .filter(|size| *size <= crate::MAX_SCENE_BYTES)
            .ok_or_else(|| io::Error::other("prefab diff byte limit"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Bound borrowed values before serialization/Clone, including all additions as
/// one admission budget. The caller shares this budget with ordinary diffs.
pub(super) fn validate(
    blueprint: &PrefabBlueprint,
    added: &BTreeMap<String, PrefabAddedNode>,
    budget: &mut usize,
) -> Result<(), SceneDataError> {
    if blueprint.nodes.len().saturating_add(added.len()) > MAX_PREFAB_NODES {
        return Err(invalid("prefab combined node limit exceeded"));
    }
    for key in added.keys() {
        check_key(key).map_err(error)?;
        if blueprint.node(&format!("added/{key}")).is_some() {
            return Err(invalid("prefab added key is already reserved"));
        }
    }
    validate_payload(added, budget)
}

pub(super) fn validate_payload(
    added: &BTreeMap<String, PrefabAddedNode>,
    budget: &mut usize,
) -> Result<(), SceneDataError> {
    if added.len() > MAX_PREFAB_NODES {
        return Err(invalid("prefab added node limit exceeded"));
    }
    for (key, node) in added {
        check_key(key).map_err(error)?;
        if node.name.len() > 256 || node.name.chars().any(char::is_control) {
            return Err(invalid("invalid prefab added display name"));
        }
        if let Some(parent) = &node.parent {
            check_path(parent).map_err(error)?;
        }
        if node.data.components.len() > 1024 {
            return Err(invalid("prefab added component limit exceeded"));
        }
        for component in &node.data.components {
            crate::registry::charge(&component.value, &component.type_name, budget)?;
        }
    }
    serde_json::to_writer(DiffBytes(budget), added)
        .map_err(|_| invalid("prefab added diff byte limit exceeded"))?;
    Ok(())
}

pub(super) fn append(blueprint: &mut PrefabBlueprint, added: &BTreeMap<String, PrefabAddedNode>) {
    for (key, node) in added {
        let path = format!("added/{key}");
        blueprint.nodes.insert(
            path.clone(),
            PrefabBlueprintNode {
                path,
                parent: node.parent.clone(),
                source_asset: blueprint.asset(),
                name: node.name.clone(),
                data: node.data.clone(),
            },
        );
    }
}

impl Scene {
    /// Atomically add stable keyed members, including forward parent references
    /// within this batch. Existing live entities and transient components retain
    /// their handles. A deleted added key stays reserved until the instance is
    /// removed; use a new key for a different logical object.
    pub fn add_prefab_children(
        &mut self,
        root: Entity,
        added: &BTreeMap<String, PrefabAddedNode>,
    ) -> Result<BTreeMap<String, EntityRef>, SceneDataError> {
        let root_id = self
            .persistent_id(root)
            .ok_or_else(|| invalid("prefab anchor is missing"))?;
        let instance = self
            .prefab_instances
            .get(&root_id)
            .ok_or_else(|| invalid("entity is not a prefab anchor"))?;
        if instance.unavailable.is_some() {
            return Err(invalid(
                "restore the unavailable prefab before adding members",
            ));
        }
        let mut budget = 0;
        validate(&instance.blueprint, added, &mut budget)?;
        // Include existing generated edits and tombstones in aggregate admission.
        // This also rejects an already inconsistent active hierarchy.
        let (records, _) = self.capture_prefabs()?;
        let current = records
            .iter()
            .find(|record| record.root == root_id)
            .ok_or_else(|| invalid("prefab anchor is missing"))?;
        serde_json::to_writer(DiffBytes(&mut budget), current)
            .map_err(|_| invalid("prefab added diff byte limit exceeded"))?;
        let mut staged = self.clone();
        let mut entities = BTreeMap::new();
        let mut normalized = BTreeMap::new();
        for (key, node) in added {
            // Use exactly the same protected builtin and schema validation as
            // source expansion. Never install an unchecked game payload.
            let checked = Scene::from_prefab_validation_document(
                &scene_document(vec![node.data.entity(0, None)]),
                staged.component_registry().clone(),
            )?;
            let data = PrefabNodeData::capture(&checked, checked.entities()[0])?;
            let id = PersistentId::prefab_child(root_id, &format!("added/{key}"))?;
            let entity = staged.spawn_with_identity(data.transform, id)?;
            data.install(&mut staged, entity)?;
            entities.insert(format!("added/{key}"), entity);
            normalized.insert(
                key.clone(),
                PrefabAddedNode {
                    name: node.name.clone(),
                    parent: node.parent.clone(),
                    data,
                },
            );
        }
        for (key, node) in &normalized {
            let parent = match &node.parent {
                None => root,
                Some(path) => entities
                    .get(path)
                    .copied()
                    .or_else(|| staged.prefab_member(root, path)?.resolved(&staged))
                    .ok_or_else(|| invalid("prefab added child references a missing parent"))?,
            };
            staged.set_parent(entities[&format!("added/{key}")], Some(parent))?;
        }
        for (key, node) in &normalized {
            node.data
                .install_components(&mut staged, entities[&format!("added/{key}")])?;
        }
        let instance = staged
            .prefab_instances
            .get_mut(&root_id)
            .expect("checked anchor");
        append(Arc::make_mut(&mut instance.blueprint), &normalized);
        instance.original.added.extend(normalized);
        staged.index_runtime_prefab(root_id)?;
        // Codec output and complete generated snapshots must fit loader limits.
        staged.to_document()?;
        let result = entities
            .into_iter()
            .map(|(path, entity)| {
                (
                    path["added/".len()..].to_owned(),
                    staged.entity_ref(entity).expect("new member"),
                )
            })
            .collect();
        *self = staged;
        Ok(result)
    }
}
