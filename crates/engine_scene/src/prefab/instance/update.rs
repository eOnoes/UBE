use super::*;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PrefabUpdateReport {
    pub instances: usize,
    /// Existing owned members, excluding anchors, whose runtime handles survive.
    pub retained: usize,
    pub spawned: usize,
    pub removed: usize,
}

impl Scene {
    /// Merge a prepared base into every matching instance as one scene
    /// transaction. Current edits are captured at this call, not at asset-load
    /// time. Surviving handles/runtime-only components and ordinary children
    /// remain intact. Orphaned edits/removals/parents reject rather than disappear.
    ///
    /// This is the CPU merge boundary. Callers must stage resource readiness
    /// before publishing a resource-changing candidate in a running renderer.
    /// Arbitrary game Clone/codec/validator external effects are not rollbackable.
    pub fn update_prefab_instances(
        &mut self,
        blueprint: &PrefabBlueprint,
    ) -> Result<PrefabUpdateReport, SceneDataError> {
        if !self
            .prefab_instances
            .values()
            .any(|instance| instance.blueprint.asset() == blueprint.asset())
        {
            return Ok(PrefabUpdateReport::default());
        }
        let (records, _) = self.capture_prefabs()?;
        let mut staged = self.clone();
        let mut report = PrefabUpdateReport::default();
        for record in records
            .into_iter()
            .filter(|record| record.asset == blueprint.asset())
        {
            staged
                .merge_prefab(blueprint, &record, &mut report)
                .map_err(|e| invalid(&format!("prefab instance {}: {e}", record.root)))?;
        }
        // Revalidate generated intent and the whole active hierarchy before
        // publishing, including canonical codec expansion and external links.
        staged.resolve_deferred_prefab_parents()?;
        staged.to_document()?;
        *self = staged;
        Ok(report)
    }

    fn merge_prefab(
        &mut self,
        blueprint: &PrefabBlueprint,
        record: &PrefabInstanceRecord,
        report: &mut PrefabUpdateReport,
    ) -> Result<(), SceneDataError> {
        let root = self
            .find_persistent(record.root)
            .ok_or_else(|| invalid("missing anchor"))?;
        let previous = self
            .prefab_instances
            .get(&record.root)
            .ok_or_else(|| invalid("missing instance"))?;
        let old_ids = previous
            .blueprint
            .persistent_ids(record.root)
            .map_err(error)?;
        let owned: HashSet<_> = old_ids
            .values()
            .filter_map(|id| self.find_persistent(*id))
            .collect();
        // Validate the new source plus the complete captured intent through the
        // same bounded loader. This temporary scene never replaces live handles.
        let mut target = Scene::with_component_registry(self.component_registry().clone());
        target.spawn_with_identity(
            self.local_transform(root)
                .ok_or_else(|| invalid("missing anchor"))?,
            record.root,
        )?;
        target.expand_prefab(blueprint, record)?;
        let members: Vec<_> = target
            .entities()
            .into_iter()
            .filter(|entity| target.persistent_id(*entity) != Some(record.root))
            .map(|entity| {
                Ok((
                    target
                        .persistent_id(entity)
                        .ok_or_else(|| invalid("missing target identity"))?,
                    target
                        .parent(entity)
                        .and_then(|parent| target.persistent_id(parent))
                        .ok_or_else(|| invalid("missing target parent"))?,
                    target
                        .hierarchy_depth(entity)
                        .ok_or_else(|| invalid("missing target depth"))?,
                    PrefabNodeData::capture(&target, entity)?,
                ))
            })
            .collect::<Result<_, SceneDataError>>()?;
        let desired_ids: HashSet<_> = members.iter().map(|(id, ..)| *id).collect();
        let mut removed: Vec<_> = owned
            .iter()
            .copied()
            .filter(|entity| {
                !self
                    .persistent_id(*entity)
                    .is_some_and(|id| desired_ids.contains(&id))
            })
            .collect();
        removed.sort_by_key(|entity| self.persistent_id(*entity));
        for entity in &removed {
            if self
                .children(*entity)
                .is_some_and(|children| children.iter().any(|child| !owned.contains(child)))
            {
                return Err(invalid(
                    "removed source member has external children; reparent them explicitly before updating",
                ));
            }
        }
        let mut entities = BTreeMap::from([(record.root, root)]);
        for (id, _, _, data) in &members {
            let entity = if let Some(existing) = self.find_persistent(*id) {
                if !owned.contains(&existing) {
                    return Err(crate::IdentityError::Collision(*id).into());
                }
                report.retained += 1;
                existing
            } else {
                report.spawned += 1;
                self.spawn_with_identity(data.transform, *id)?
            };
            entities.insert(*id, entity);
        }
        // Detach only changed edges before adding new ones. This permits valid
        // parent reversals without an intermediate cycle/depth overflow, and
        // leaves unchanged graphs/cache/physics notifications alone.
        for (id, _, _, _) in &members {
            self.try_set_rigid_body(entities[id], None).map_err(error)?;
            // Old round geometry may forbid an intermediate transform even
            // when the prepared replacement is valid (e.g. capsule -> box).
            // This is a private staged scene; restore final intent below and
            // validate the complete hierarchy before publishing it.
            if self.has_runtime_component::<crate::ColliderShape>(entities[id]) {
                self.try_set_collider_shape(entities[id], None)
                    .map_err(error)?;
            }
        }
        for (id, parent, _, _) in &members {
            let entity = entities[id];
            if self.parent(entity) != Some(entities[parent]) {
                self.set_parent(entity, None)?;
            }
        }
        for entity in &removed {
            // All surviving children have detached; remaining branches consist
            // only of members already selected for removal.
            if self.contains(*entity) {
                self.despawn_recursive(*entity);
            }
        }
        let mut members = members;
        members.sort_by_key(|(id, _, depth, _)| (*depth, *id));
        for (id, parent, _, data) in members {
            let entity = entities[&id];
            self.try_set_local_transform(entity, data.transform)
                .map_err(error)?;
            data.replace(self, entity)?;
            self.set_parent(entity, Some(entities[&parent]))?;
            data.install_components(self, entity)?;
        }
        let instance = target
            .prefab_instances
            .take_instance(record.root)
            .ok_or_else(|| invalid("missing prepared instance"))?;
        self.install_runtime_prefab(record.root, instance)?;
        report.instances += 1;
        report.removed += removed.len();
        Ok(())
    }
}

impl PrefabNodeData {
    /// Full builtin/persistent replacement on a surviving entity. Unlike initial
    /// installation this also removes absent old model/material/pose/collider
    /// values; persistent replacement deliberately preserves runtime-only stores.
    fn replace(&self, scene: &mut Scene, entity: Entity) -> Result<(), SceneDataError> {
        scene.try_set_rigid_body(entity, None).map_err(error)?;
        let model = self
            .model
            .as_ref()
            .map(|path| {
                let mut model = ModelReference::new(path.clone())?;
                if let Some(id) = self.model_id {
                    model = model.with_id(id);
                }
                Ok::<_, SceneDataError>(model)
            })
            .transpose()?;
        scene.set_model(entity, model);
        let material = self
            .material
            .as_ref()
            .map(|path| {
                let mut material = MaterialReference::new(path.clone())?;
                if let Some(id) = self.material_id {
                    material = material.with_id(id);
                }
                Ok::<_, SceneDataError>(material)
            })
            .transpose()?;
        scene.try_set_material(entity, material).map_err(error)?;
        scene
            .try_set_model_pose(entity, self.model_pose.clone())
            .map_err(error)?;
        scene.set_collider(entity, self.collider);
        Ok(())
    }
}
