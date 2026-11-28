//! Lossless unresolved instance intent; the renderer supplies a temporary marker.
use super::*;

impl Scene {
    /// An unavailable instance keeps its original source identity and saved diff.
    /// Its anchor remains a normal editable entity; no fake child IDs are made.
    pub fn unavailable_prefabs(&self) -> impl Iterator<Item = (Entity, AssetId, &str)> + '_ {
        self.prefab_instances.iter().filter_map(|(root, instance)| {
            Some((
                self.find_persistent(*root)?,
                instance.blueprint.asset(),
                instance.unavailable.as_deref()?,
            ))
        })
    }
    pub fn prefab_unavailable(&self, root: Entity) -> Option<&str> {
        self.prefab_instances
            .get(&self.persistent_id(root)?)?
            .unavailable
            .as_deref()
    }
    /// While the target prefab is unavailable, this entity is presented as a
    /// temporary world root. Its transform remains local to the saved parent.
    /// An explicit successful set_parent (including None) cancels the deferral.
    pub fn deferred_prefab_parent(&self, entity: Entity) -> Option<PersistentId> {
        self.prefab_instances
            .deferred_parents
            .get(&self.persistent_id(entity)?)
            .copied()
    }
    pub(crate) fn clear_deferred_prefab_parent(&mut self, entity: Entity) {
        if let Some(id) = self.persistent_id(entity) {
            self.prefab_instances.deferred_parents.remove(&id);
        }
    }
    pub(crate) fn resolve_deferred_prefab_parents(&mut self) -> Result<(), SceneDataError> {
        let links = self
            .prefab_instances
            .deferred_parents
            .iter()
            .map(|(a, b)| (*a, *b))
            .collect::<Vec<_>>();
        for (child, parent) in links {
            if let (Some(child), Some(parent)) =
                (self.find_persistent(child), self.find_persistent(parent))
            {
                self.set_parent(child, Some(parent))?;
            }
        }
        self.validate_deferred_prefab_parents()
    }
    pub(crate) fn validate_deferred_prefab_parents(&self) -> Result<(), SceneDataError> {
        if self.unavailable_prefabs().next().is_none()
            && self
                .prefab_instances
                .deferred_parents
                .keys()
                .any(|id| self.find_persistent(*id).is_some())
        {
            return Err(invalid(
                "unresolved prefab attachment; restore the missing member or explicitly reparent the entity",
            ));
        }
        Ok(())
    }
    pub(crate) fn install_unavailable_prefab(
        &mut self,
        record: &PrefabInstanceRecord,
        reason: &str,
    ) -> Result<(), SceneDataError> {
        if record.root.is_prefab() || self.find_persistent(record.root).is_none() {
            return Err(invalid(
                "unavailable prefab requires an ordinary live anchor",
            ));
        }
        if self.prefab_instances.contains_key(&record.root) {
            return Err(invalid("duplicate prefab instance anchor"));
        }
        if self.prefab_instances.len() >= MAX_LIBRARY_ASSETS {
            return Err(invalid("prefab instance limit exceeded"));
        }
        validate_intent(self, record)?;
        self.install_runtime_prefab(
            record.root,
            RuntimePrefab {
                blueprint: Arc::new(PrefabBlueprint {
                    asset: record.asset,
                    nodes: BTreeMap::new(),
                }),
                original: record.clone(),
                unavailable: Some(reason.chars().take(512).collect()),
            },
        )?;
        Ok(())
    }
}

fn validate_intent(scene: &Scene, record: &PrefabInstanceRecord) -> Result<(), SceneDataError> {
    if record.overrides.len() > MAX_PREFAB_NODES
        || record.removed.len() > MAX_PREFAB_NODES
        || record.component_patches.len() > MAX_PREFAB_NODES
    {
        return Err(invalid("prefab diff node limit exceeded"));
    }
    let mut budget = 0;
    addition::validate_payload(&record.added, &mut budget)?;
    for node in record.added.values() {
        let checked = Scene::from_prefab_validation_document(
            &scene_document(vec![node.data.entity(0, None)]),
            scene.component_registry().clone(),
        )?;
        for component in checked.to_prefab_validation_document()?.entities[0]
            .components
            .iter()
        {
            crate::registry::charge(&component.value, &component.type_name, &mut budget)?;
        }
    }
    for (path, fields) in &record.overrides {
        check_path(path).map_err(error)?;
        if record.removed.contains(path) || fields.len() > 16 {
            return Err(invalid("conflicting prefab override"));
        }
        // A source-dependent model may exist when its definition is absent.
        // A dummy relative reference enables normal pose/material validation
        // without claiming any real resource is available or reading assets.
        let base = PrefabNodeData {
            model: Some("__ube_validation__/model.glb".into()),
            ..Default::default()
        };
        let mut state = state_value(None, &base)?;
        for (field, value) in fields {
            crate::registry::charge(value, field, &mut budget)?;
            *state
                .get_mut(field)
                .ok_or_else(|| invalid("unknown prefab override field"))? = value.clone();
        }
        let parent: Option<String> =
            serde_json::from_value(state["parent"].clone()).map_err(error)?;
        if let Some(parent) = parent {
            check_path(&parent).map_err(error)?;
        }
        let object = state
            .as_object_mut()
            .ok_or_else(|| invalid("invalid prefab state"))?;
        object.remove("parent");
        let transform = ["translation", "rotation", "scale"]
            .into_iter()
            .map(|key| (key.to_owned(), object.remove(key).unwrap()))
            .collect::<serde_json::Map<_, _>>();
        object.insert("transform".into(), Value::Object(transform));
        let data: PrefabNodeData = serde_json::from_value(state).map_err(error)?;
        Scene::from_prefab_validation_document(
            &scene_document(vec![data.entity(0, None)]),
            scene.component_registry().clone(),
        )?;
    }
    for path in &record.removed {
        check_path(path).map_err(error)?;
    }
    let mut count = 0;
    for (path, patches) in &record.component_patches {
        check_path(path).map_err(error)?;
        if record.removed.contains(path)
            || record
                .overrides
                .get(path)
                .is_some_and(|fields| fields.contains_key("components"))
        {
            return Err(invalid("conflicting component patches"));
        }
        component_patch::validate(patches, &mut count, &mut budget)?;
        for patch in patches {
            let descriptor = scene
                .component_registry()
                .descriptor(&patch.type_name)
                .ok_or_else(|| crate::ComponentError::UnknownType(patch.type_name.clone()))?;
            if descriptor.policy != crate::ComponentPolicy::Persistent {
                return Err(invalid("prefab patches require persistent game components"));
            }
        }
    }
    struct Bytes(usize);
    impl Write for Bytes {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 = self
                .0
                .checked_add(bytes.len())
                .filter(|n| *n <= crate::MAX_SCENE_BYTES)
                .ok_or_else(|| io::Error::other("prefab diff exceeds16MiB"))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    serde_json::to_writer(Bytes(0), record).map_err(error)?;
    Ok(())
}
