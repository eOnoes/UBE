//! A reversible edit owns one prefab instance and its authored overrides.
use super::*;

pub struct PrefabEditSnapshot {
    transient: Vec<(PersistentId, crate::component::RestoreComponent)>,
    document: SceneDocument,
    baseline: Arc<PrefabBlueprint>,
    root: PersistentId,
    count: usize,
}
impl PrefabEditSnapshot {
    pub fn root(&self) -> PersistentId {
        self.root
    }
    pub fn asset(&self) -> AssetId {
        self.baseline.asset()
    }
    pub fn entity_count(&self) -> usize {
        self.count
    }
    /// Ignore allocator high water and unrelated slot reuse. All local IDs in
    /// this single-anchor document were normalized when capturing the snapshot.
    pub fn matches(&self, other: &Self) -> bool {
        self.root == other.root
            && self.count == other.count
            && self.document.entities == other.document.entities
            && self.document.prefabs == other.document.prefabs
            && (Arc::ptr_eq(&self.baseline, &other.baseline) || self.baseline == other.baseline)
    }
}
impl Scene {
    pub fn prefab_anchor(&self, member: Entity) -> Option<Entity> {
        let id = self.persistent_id(member)?;
        self.find_persistent(*self.prefab_instances.owners.get(&id)?)
    }

    pub fn capture_prefab_edit(
        &self,
        anchor: Entity,
    ) -> Result<PrefabEditSnapshot, SceneDataError> {
        let root = self
            .persistent_id(anchor)
            .ok_or_else(|| invalid("missing prefab anchor"))?;
        let instance = self
            .prefab_instances
            .get(&root)
            .ok_or_else(|| invalid("select a prefab instance"))?;
        if instance.unavailable.is_some() {
            return Err(invalid("prefab source is unavailable"));
        }
        let branch = self.subtree(anchor);
        let members = &self.prefab_instances.members[&root];
        if members.len() != branch.len()
            || branch.iter().any(|&e| {
                self.persistent_id(e)
                    .is_none_or(|id| !members.contains(&id))
            })
        {
            return Err(invalid("prefab has external children or detached members"));
        }
        let mut document = self.cell_document(&branch)?;
        if document.prefabs.len() != 1 || document.entities.len() != 1 {
            return Err(invalid("expected one prefab anchor and its owned nodes"));
        }
        let row = &mut document.entities[0];
        row.id = 0;
        row.parent = None;
        row.parent_persistent = self.parent(anchor).and_then(|p| self.persistent_id(p));
        Ok(PrefabEditSnapshot {
            root,
            document,
            baseline: instance.blueprint.clone(),
            count: branch.len(),
            transient: Vec::new(),
        })
    }

    pub fn remove_prefab_edit(
        &mut self,
        expected: &PrefabEditSnapshot,
    ) -> Result<PrefabEditSnapshot, SceneDataError> {
        let anchor = self
            .find_persistent(expected.root)
            .ok_or_else(|| invalid("prefab is no longer resident"))?;
        let mut removed = self.capture_prefab_edit(anchor)?;
        if !expected.matches(&removed) {
            return Err(invalid("prefab changed since the edit"));
        }
        let mut staged = self.clone();
        removed.transient = self
            .runtime_components
            .capture_runtime_rows(self, &self.subtree(anchor));
        if staged.despawn_recursive(anchor) != expected.count {
            return Err(invalid("incomplete prefab removal"));
        }
        if let Some(catalog) = staged.world_cells() {
            catalog.validate_resident_anchors(&staged)?;
        }
        staged.component_registry().validate_bodies(&staged)?;
        *self = staged;
        Ok(removed)
    }

    /// Build the saved branch with a resolved source. Resource-owning callers
    /// stage this on a candidate, resolve its derived IDs and compare the new
    /// capture against the snapshot before publishing to the running world.
    pub fn restore_prefab_edit(
        &mut self,
        snapshot: &PrefabEditSnapshot,
        source: &PrefabBlueprint,
    ) -> Result<Entity, SceneDataError> {
        if source.asset() != snapshot.asset() {
            return Err(invalid("prefab source changed"));
        }
        if snapshot.document.entities[0]
            .parent_persistent
            .is_some_and(|p| self.find_persistent(p).is_none())
        {
            return Err(invalid("prefab parent is no longer resident"));
        }
        let mut staged = self.clone();
        staged.insert_document(
            crate::persistence::ImportDocument::Scene(&snapshot.document),
            &BTreeMap::new(),
            true,
            |_| Ok(Arc::new(source.clone())),
        )?;
        let anchor = staged
            .find_persistent(snapshot.root)
            .ok_or_else(|| invalid("prefab anchor failed to restore"))?;
        for (id, install) in &snapshot.transient {
            let entity = staged
                .find_persistent(*id)
                .ok_or_else(|| invalid("missing restored component owner"))?;
            install(&mut staged, entity)?;
        }
        *self = staged;
        Ok(anchor)
    }
}
