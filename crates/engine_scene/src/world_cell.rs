//! Additive publication of a district subtree in a running scene.
use crate::persistence::ImportDocument;
use crate::{
    Entity, PersistentId, PrefabBlueprint, SCENE_FORMAT_VERSION, Scene, SceneDataError,
    SceneDocument,
};
mod files;
use engine_core::AssetId;
use files::CellOrigin;
pub use files::{DecodedCellFile, WorldCellFile};
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};

fn invalid(reason: &str) -> SceneDataError {
    SceneDataError::Invalid(reason.into())
}

impl Scene {
    /// Remove a top-level cell and return its current saveable state, including
    /// placed entities, removed prefab members and component/transform overrides.
    /// The world-wide allocation counter never rewinds. Neighboring runtime
    /// handles stay valid. A rejected change leaves the complete scene untouched.
    pub fn unload_cell(&mut self, root: PersistentId) -> Result<SceneDocument, SceneDataError> {
        let mut staged = self.clone();
        let document = staged.remove_cell_from_candidate(root)?;
        *self = staged;
        Ok(document)
    }

    fn remove_cell_from_candidate(
        &mut self,
        root: PersistentId,
    ) -> Result<SceneDocument, SceneDataError> {
        let (entity, count, document) = self.capture_cell(root)?;
        if self.despawn_recursive(entity) != count {
            return Err(invalid("incomplete cell removal"));
        }
        self.component_registry().validate_bodies(self)?;
        Ok(document)
    }
    fn capture_cell(
        &self,
        root: PersistentId,
    ) -> Result<(Entity, usize, SceneDocument), SceneDataError> {
        let entity = self
            .find_persistent(root)
            .ok_or(crate::IdentityError::MissingTarget(root))?;
        if self.parent(entity).is_some() || root.is_prefab() {
            return Err(invalid("a cell requires an ordinary top-level anchor"));
        }
        // Recovery placeholders can have detached children awaiting their missing
        // source. Ownership cannot be inferred from their current hierarchy.
        if !self.prefab_instances.deferred_parents.is_empty() {
            return Err(invalid(
                "resolve deferred prefab parenting before unloading cells",
            ));
        }
        let branch = self.subtree(entity);
        let document = self.cell_document(&branch)?;
        Ok((entity, branch.len(), document))
    }

    /// Publish a saved or authored cell into an existing world. All cell files
    /// in a world use a common persistent-ID namespace and allocator high-water
    /// mark. Resolve prefab assets before publication. The returned handle is
    /// valid in this scene until the cell is unloaded.
    pub fn load_cell(
        &mut self,
        root: PersistentId,
        document: &SceneDocument,
        blueprints: &BTreeMap<AssetId, Arc<PrefabBlueprint>>,
    ) -> Result<Entity, SceneDataError> {
        self.load_cell_with(
            root,
            ImportDocument::Scene(document),
            blueprints,
            |_| Ok(()),
        )
    }

    fn load_cell_with(
        &mut self,
        root: PersistentId,
        source: ImportDocument,
        blueprints: &BTreeMap<AssetId, Arc<PrefabBlueprint>>,
        prepare: impl FnOnce(&mut Scene) -> Result<(), SceneDataError>,
    ) -> Result<Entity, SceneDataError> {
        let document = source.document();
        if document.version != SCENE_FORMAT_VERSION
            || document.identity.is_none()
            || root.is_prefab()
        {
            return Err(invalid(
                "a cell requires current scene format and persistent identities",
            ));
        }
        let anchors_present = match &source {
            ImportDocument::File(decoded) => {
                decoded.contains_id(root)
                    && document.prefabs.iter().all(|p| decoded.contains_id(p.root))
            }
            _ if document.prefabs.is_empty() => document
                .entities
                .iter()
                .any(|e| e.persistent_id == Some(root)),
            _ => {
                let ids: HashSet<_> = document
                    .entities
                    .iter()
                    .filter_map(|e| e.persistent_id)
                    .collect();
                ids.contains(&root) && document.prefabs.iter().all(|p| ids.contains(&p.root))
            }
        };
        if !anchors_present {
            return Err(invalid("cell or prefab anchor missing from cell document"));
        }
        let mut staged = self.clone();
        staged.insert_document(source, &BTreeMap::new(), true, |id| {
            blueprints
                .get(&id)
                .filter(|b| b.asset() == id)
                .cloned()
                .ok_or_else(|| {
                    SceneDataError::Invalid(format!("cell prefab {id} missing or mismatched"))
                })
        })?;
        let anchor = staged
            .find_persistent(root)
            .ok_or(crate::IdentityError::MissingTarget(root))?;
        // Guard the ownership boundary, including persistent parents attached
        // to prefab members. Detached and externally parented entities cannot
        // silently escape the next unload.
        if staged.parent(anchor).is_some()
            || staged.subtree(anchor).len()
                != staged.identities.live.len() - self.identities.live.len()
        {
            return Err(invalid(
                "cell entities must form one subtree under its anchor",
            ));
        }
        if staged.prefab_instances.deferred_parents.len()
            != self.prefab_instances.deferred_parents.len()
        {
            return Err(invalid("cell has an unresolved persistent parent"));
        }
        prepare(&mut staged)?;
        *self = staged;
        Ok(anchor)
    }
}

/// One saved cell, located on the world's X/Z grid. Entities and transforms
/// use world coordinates. A file contains one complete anchored scene subtree.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldCell {
    pub grid: [i32; 2],
    pub root: PersistentId,
    pub scene: SceneDocument,
}

#[derive(Clone, Debug)]
struct CellSlot {
    root: PersistentId,
    contents: CellContents,
}

#[derive(Clone, Debug)]
enum CellContents {
    File(Arc<WorldCellFile>),
    Document(Arc<SceneDocument>, Option<Arc<CellOrigin>>),
    Resident(Option<Arc<CellOrigin>>),
}

/// Advances only one cell publication per call, with separate arrival and
/// departure distances. Dormant cells retain their latest serialized state.
#[derive(Clone, Debug)]
pub struct WorldStreamer {
    size: f32,
    load_radius: u32,
    retain_radius: u32,
    cells: BTreeMap<[i32; 2], CellSlot>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CellTransition {
    Loaded([i32; 2]),
    Unloaded([i32; 2]),
}

impl WorldStreamer {
    /// Install a saved/authored cell catalog alongside the always-resident
    /// scene. Reserve IDs even for distant cells before gameplay can spawn.
    pub fn new(
        resident: &mut Scene,
        cells: Vec<WorldCell>,
        size: f32,
        load_radius: u32,
        retain_radius: u32,
    ) -> Result<Self, SceneDataError> {
        if !size.is_finite() || size <= 0.0 || load_radius >= retain_radius {
            return Err(invalid(
                "cell size must be positive and retain radius greater than load radius",
            ));
        }
        let mut catalog = BTreeMap::new();
        let mut claimed = HashSet::new();
        let mut next = resident.identity_state().next_ordinary;
        for cell in cells {
            if cell.scene.version != SCENE_FORMAT_VERSION || cell.scene.identity.is_none() {
                return Err(invalid(
                    "world catalog requires current cell identity metadata",
                ));
            }
            let prepared = crate::identity::prepare_document(&cell.scene)?;
            if !prepared.ids.contains(&cell.root) || cell.root.is_prefab() {
                return Err(invalid(
                    "world catalog has a missing or invalid cell anchor",
                ));
            }
            for id in &prepared.ids {
                if resident.find_persistent(*id).is_some() || !claimed.insert(*id) {
                    return Err(crate::IdentityError::Collision(*id).into());
                }
            }
            next = next.max(prepared.next_ordinary);
            if catalog
                .insert(
                    cell.grid,
                    CellSlot {
                        root: cell.root,
                        contents: CellContents::Document(Arc::new(cell.scene), None),
                    },
                )
                .is_some()
            {
                return Err(invalid("duplicate world grid coordinate"));
            }
        }
        resident.identities.next_ordinary = next;
        Ok(Self {
            size,
            load_radius,
            retain_radius,
            cells: catalog,
        })
    }

    fn install_files(
        &mut self,
        resident: &Scene,
        files: Vec<WorldCellFile>,
        mut claimed: HashSet<PersistentId>,
    ) -> Result<u64, SceneDataError> {
        let mut next = resident.identity_state().next_ordinary;
        for file in files {
            file.validate()?;
            for &id in &file.ordinary_ids {
                if resident.find_persistent(id).is_some() || !claimed.insert(id) {
                    return Err(crate::IdentityError::Collision(id).into());
                }
            }
            next = next.max(file.identity.next_ordinary);
            if self
                .cells
                .insert(
                    file.grid,
                    CellSlot {
                        root: file.root,
                        contents: CellContents::File(Arc::new(file)),
                    },
                )
                .is_some()
            {
                return Err(invalid("duplicate world grid coordinate"));
            }
        }
        Ok(next)
    }
    /// Apply the nearest requested arrival first, or evict the most distant
    /// resident outside the retention ring. Coordinate order breaks ties.
    pub fn advance(
        &mut self,
        scene: &mut Scene,
        position: [f32; 2],
        blueprints: &BTreeMap<AssetId, Arc<PrefabBlueprint>>,
    ) -> Result<Option<CellTransition>, SceneDataError> {
        self.advance_with(scene, position, blueprints, |_| Ok(()))
    }

    fn advance_with(
        &mut self,
        scene: &mut Scene,
        position: [f32; 2],
        blueprints: &BTreeMap<AssetId, Arc<PrefabBlueprint>>,
        prepare: impl FnOnce(&mut Scene) -> Result<(), SceneDataError>,
    ) -> Result<Option<CellTransition>, SceneDataError> {
        let transition = self.next_transition(position)?;
        if let Some(CellTransition::Loaded(grid)) = transition {
            let slot = self.cells.get_mut(&grid).expect("catalog entry");
            let CellContents::Document(doc, origin) = &slot.contents else {
                return Err(invalid("district file awaits background decode"));
            };
            scene.load_cell_with(slot.root, ImportDocument::Scene(doc), blueprints, prepare)?;
            slot.contents = CellContents::Resident(origin.clone());
        } else if let Some(CellTransition::Unloaded(grid)) = transition {
            self.validate_resident_anchors(scene)?;
            let slot = self.cells.get_mut(&grid).expect("catalog entry");
            let mut staged = scene.clone();
            let mut doc = staged.remove_cell_from_candidate(slot.root)?;
            let clean = match &slot.contents {
                CellContents::Resident(Some(origin))
                    if files::signature(&mut doc)? == origin.baseline =>
                {
                    Some(origin.file.clone())
                }
                _ => None,
            };
            slot.contents = match clean {
                Some(file) => CellContents::File(Arc::new(file)),
                None => CellContents::Document(
                    Arc::new(doc),
                    match &slot.contents {
                        CellContents::Resident(origin) => origin.clone(),
                        _ => None,
                    },
                ),
            };
            *scene = staged;
        }
        Ok(transition)
    }

    pub fn grid_at(&self, position: [f32; 2]) -> Result<[i32; 2], SceneDataError> {
        let point = position.map(|v| (f64::from(v) / f64::from(self.size)).floor());
        if point
            .iter()
            .any(|&v| !v.is_finite() || v < f64::from(i32::MIN) || v > f64::from(i32::MAX))
        {
            return Err(invalid("world position is outside the cell grid"));
        }
        Ok(point.map(|v| v as i32))
    }

    pub fn next_transition(
        &self,
        position: [f32; 2],
    ) -> Result<Option<CellTransition>, SceneDataError> {
        let point = self.grid_at(position)?;
        let mut arrival = None;
        let mut departure = None;
        for (&grid, slot) in &self.cells {
            let distance = point[0].abs_diff(grid[0]).max(point[1].abs_diff(grid[1]));
            if !matches!(slot.contents, CellContents::Resident(_)) && distance <= self.load_radius {
                arrival = Some(arrival.map_or((distance, grid), |best: (u32, [i32; 2])| {
                    best.min((distance, grid))
                }));
            } else if matches!(slot.contents, CellContents::Resident(_))
                && distance > self.retain_radius
            {
                departure = Some(departure.map_or((distance, grid), |best: (u32, [i32; 2])| {
                    best.max((distance, grid))
                }));
            }
        }
        Ok(arrival
            .map(|(_, grid)| CellTransition::Loaded(grid))
            .or_else(|| departure.map(|(_, grid)| CellTransition::Unloaded(grid))))
    }

    pub fn dormant_document(&self, grid: [i32; 2]) -> Option<&Arc<SceneDocument>> {
        match &self.cells.get(&grid)?.contents {
            CellContents::Document(doc, _) => Some(doc),
            _ => None,
        }
    }

    pub fn pending_file(&self, grid: [i32; 2]) -> Option<&Arc<WorldCellFile>> {
        match &self.cells.get(&grid)?.contents {
            CellContents::File(f) => Some(f),
            _ => None,
        }
    }

    pub(crate) fn validate_resident_anchors(&self, scene: &Scene) -> Result<(), SceneDataError> {
        for slot in self
            .cells
            .values()
            .filter(|s| matches!(s.contents, CellContents::Resident(_)))
        {
            let entity = scene
                .find_persistent(slot.root)
                .ok_or(crate::IdentityError::MissingTarget(slot.root))?;
            if scene.parent(entity).is_some() {
                return Err(invalid("resident cell anchor was reparented"));
            }
        }
        Ok(())
    }

    /// Capture a consistent global scene plus every cell, including edits in
    /// resident and dormant cells. The live world and its handles are untouched.
    pub fn snapshot(
        &self,
        scene: &Scene,
    ) -> Result<(SceneDocument, Vec<WorldCell>), SceneDataError> {
        self.validate_resident_anchors(scene)?;
        let mut global = scene.clone();
        let mut cells = Vec::with_capacity(self.cells.len());
        for (&grid, slot) in &self.cells {
            let document = match &slot.contents {
                CellContents::Document(saved, _) => saved.as_ref().clone(),
                CellContents::Resident(_) => global.remove_cell_from_candidate(slot.root)?,
                CellContents::File(_) => {
                    return Err(invalid("use a game save to retain unopened district files"));
                }
            };
            cells.push(WorldCell {
                grid,
                root: slot.root,
                scene: document,
            });
        }
        Ok((global.to_document()?, cells))
    }
}

/// Ordinary save slots already contain the live entities. This section adds
/// the grid policy, resident anchors and documents omitted from the live scene.
#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavedWorldCells {
    size: f32,
    load_radius: u32,
    retain_radius: u32,
    resident: Vec<([i32; 2], PersistentId)>,
    dormant: Vec<WorldCell>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    files: Vec<WorldCellFile>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    origins: Vec<CellOrigin>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    dormant_origins: Vec<CellOrigin>,
}

impl SavedWorldCells {
    pub fn uses_files(&self) -> bool {
        !self.files.is_empty() || !self.origins.is_empty() || !self.dormant_origins.is_empty()
    }
}

impl Scene {
    /// Enable player-driven streaming for this world. A full scene replacement
    /// can opt into its own layout independently.
    pub fn configure_world_cells(
        &mut self,
        cells: Vec<WorldCell>,
        size: f32,
        load_radius: u32,
        retain_radius: u32,
    ) -> Result<(), SceneDataError> {
        if self.world_cells.is_some() {
            return Err(invalid("world already has a cell catalog"));
        }
        self.world_cells = Some(Arc::new(WorldStreamer::new(
            self,
            cells,
            size,
            load_radius,
            retain_radius,
        )?));
        Ok(())
    }
    /// Reserve IDs from a file manifest without opening any district documents.
    pub fn configure_world_cell_files(
        &mut self,
        files: Vec<WorldCellFile>,
        size: f32,
        load_radius: u32,
        retain_radius: u32,
    ) -> Result<(), SceneDataError> {
        if self.world_cells.is_some() {
            return Err(invalid("world already has a cell catalog"));
        }
        let mut catalog = WorldStreamer::new(self, Vec::new(), size, load_radius, retain_radius)?;
        let next = catalog.install_files(self, files, HashSet::new())?;
        self.identities.next_ordinary = next;
        self.world_cells = Some(Arc::new(catalog));
        Ok(())
    }

    /// Publish only if this immutable decode still matches the selected file.
    pub fn publish_world_cell_file(
        &mut self,
        position: [f32; 2],
        decoded: &DecodedCellFile,
        blueprints: &BTreeMap<AssetId, Arc<PrefabBlueprint>>,
        prepare: impl FnOnce(&mut Scene) -> Result<(), SceneDataError>,
    ) -> Result<(), SceneDataError> {
        let catalog = self
            .world_cells
            .as_ref()
            .ok_or_else(|| invalid("missing world catalog"))?;
        let Some(CellTransition::Loaded(grid)) = catalog.next_transition(position)? else {
            return Err(invalid("district file no longer requested"));
        };
        let file = catalog
            .pending_file(grid)
            .ok_or_else(|| invalid("district source no longer requested"))?
            .clone();
        decoded.checked_document(&file)?;
        let mut catalog = self.world_cells.as_ref().expect("selected catalog").clone();
        self.load_cell_with(
            file.root,
            ImportDocument::File(decoded),
            blueprints,
            |candidate| {
                prepare(candidate)?;
                let (_, _, mut contents) = candidate.capture_cell(file.root)?;
                let baseline = files::signature(&mut contents)?;
                let slot = Arc::make_mut(&mut catalog)
                    .cells
                    .get_mut(&grid)
                    .expect("selected file");
                slot.contents = CellContents::Resident(Some(Arc::new(CellOrigin {
                    file: file.as_ref().clone(),
                    baseline,
                })));
                candidate.world_cells = Some(catalog);
                Ok(())
            },
        )?;
        Ok(())
    }

    /// Resolve a world-space placement to the resident district anchor and a local transform.
    /// The stable parent and transform can be passed to a prefab placement command. A
    /// missing catalog, uncharted grid, or dormant cell yields None without loading it.
    pub fn world_cell_placement(
        &self,
        world: crate::Transform,
    ) -> Result<Option<(crate::EntityRef, crate::Transform)>, SceneDataError> {
        world.validate()?;
        let Some(catalog) = self.world_cells() else {
            return Ok(None);
        };
        let [x, _, z] = world.translation;
        let grid = catalog.grid_at([x, z])?;
        let Some(slot) = catalog.cells.get(&grid) else {
            return Ok(None);
        };
        if !matches!(slot.contents, CellContents::Resident(_)) {
            return Ok(None);
        }
        let root = self
            .find_persistent(slot.root)
            .ok_or(crate::IdentityError::MissingTarget(slot.root))?;
        if self.parent(root).is_some() {
            return Err(invalid("resident cell anchor was reparented"));
        }
        let local = self.local_from_world(Some(root), world.matrix())?;
        Ok(Some((crate::EntityRef::new(slot.root), local)))
    }

    pub fn world_grid_settings(&self) -> Option<(f32, u32, u32)> {
        self.world_cells()
            .map(|s| (s.size, s.load_radius, s.retain_radius))
    }
    pub fn world_cells(&self) -> Option<&WorldStreamer> {
        self.world_cells.as_deref()
    }

    pub fn advance_world_cells(
        &mut self,
        position: [f32; 2],
        blueprints: &BTreeMap<AssetId, Arc<PrefabBlueprint>>,
    ) -> Result<Option<CellTransition>, SceneDataError> {
        self.advance_world_cells_with(position, blueprints, |_| Ok(()))
    }

    /// Run fallible resource preparation on the private arrival candidate before publishing it.
    pub fn advance_world_cells_with(
        &mut self,
        position: [f32; 2],
        blueprints: &BTreeMap<AssetId, Arc<PrefabBlueprint>>,
        prepare: impl FnOnce(&mut Scene) -> Result<(), SceneDataError>,
    ) -> Result<Option<CellTransition>, SceneDataError> {
        let Some(mut stream) = self.world_cells.take() else {
            return Ok(None);
        };
        let answer = Arc::make_mut(&mut stream).advance_with(self, position, blueprints, prepare);
        self.world_cells = Some(stream);
        answer
    }

    pub fn saved_world_cells(&self) -> Result<Option<SavedWorldCells>, SceneDataError> {
        let Some(catalog) = self.world_cells() else {
            return Ok(None);
        };
        catalog.validate_resident_anchors(self)?;
        let mut resident = Vec::new();
        let mut dormant = Vec::new();
        let mut files = Vec::new();
        let mut origins = Vec::new();
        let mut dormant_origins = Vec::new();
        for (&grid, slot) in &catalog.cells {
            match &slot.contents {
                CellContents::Document(doc, origin) => {
                    if let Some(o) = origin {
                        dormant_origins.push(o.as_ref().clone());
                    }
                    dormant.push(WorldCell {
                        grid,
                        root: slot.root,
                        scene: doc.as_ref().clone(),
                    });
                }
                CellContents::File(file) => files.push(file.as_ref().clone()),
                CellContents::Resident(origin) => {
                    resident.push((grid, slot.root));
                    if let Some(origin) = origin {
                        origins.push(origin.as_ref().clone());
                    }
                }
            }
        }
        Ok(Some(SavedWorldCells {
            size: catalog.size,
            load_radius: catalog.load_radius,
            retain_radius: catalog.retain_radius,
            resident,
            dormant,
            files,
            origins,
            dormant_origins,
        }))
    }

    pub fn restore_world_cells(&mut self, state: SavedWorldCells) -> Result<(), SceneDataError> {
        if self.world_cells.is_some() {
            return Err(invalid("world already has a cell catalog"));
        }
        if state.dormant.iter().any(|cell| {
            cell.scene
                .identity
                .is_some_and(|id| id.next_ordinary > self.identity_state().next_ordinary)
        }) {
            return Err(invalid("saved world allocator is behind a dormant cell"));
        }
        let mut roots = HashSet::new();
        let mut grids: HashSet<_> = state.dormant.iter().map(|c| c.grid).collect();
        for &(grid, root) in &state.resident {
            let entity = self
                .find_persistent(root)
                .ok_or(crate::IdentityError::MissingTarget(root))?;
            if !roots.insert(root)
                || !grids.insert(grid)
                || root.is_prefab()
                || self.parent(entity).is_some()
            {
                return Err(invalid("invalid resident cell anchor or coordinate"));
            }
        }
        if state
            .files
            .iter()
            .any(|f| f.identity.next_ordinary > self.identity_state().next_ordinary)
        {
            return Err(invalid("saved world allocator is behind a district file"));
        }
        let claimed = state
            .dormant
            .iter()
            .flat_map(|cell| cell.scene.entities.iter().filter_map(|e| e.persistent_id))
            .collect();
        let mut stream = WorldStreamer::new(
            self,
            state.dormant,
            state.size,
            state.load_radius,
            state.retain_radius,
        )?;
        for (grid, root) in state.resident {
            stream.cells.insert(
                grid,
                CellSlot {
                    root,
                    contents: CellContents::Resident(None),
                },
            );
        }
        stream.install_files(self, state.files, claimed)?;
        let origins = state
            .origins
            .into_iter()
            .map(|o| (o, false))
            .chain(state.dormant_origins.into_iter().map(|o| (o, true)));
        for (origin, dormant) in origins {
            origin.file.validate()?;
            let slot = stream
                .cells
                .get_mut(&origin.file.grid)
                .ok_or_else(|| invalid("unknown resident district file"))?;
            if slot.root != origin.file.root
                || !matches!(
                    (&slot.contents, dormant),
                    (CellContents::Resident(None), false) | (CellContents::Document(_, None), true)
                )
                || origin.file.identity.next_ordinary > self.identity_state().next_ordinary
            {
                return Err(invalid("invalid district file origin or residency"));
            }
            match &mut slot.contents {
                CellContents::Resident(o) | CellContents::Document(_, o) => {
                    *o = Some(Arc::new(origin))
                }
                _ => unreachable!("checked origin"),
            }
        }
        self.world_cells = Some(Arc::new(stream));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Transform;

    fn catalog_cell(scene: &mut Scene, grid: [i32; 2]) -> WorldCell {
        let e = scene.spawn(Transform::default());
        let root = scene.persistent_id(e).unwrap();
        WorldCell {
            grid,
            root,
            scene: scene.unload_cell(root).unwrap(),
        }
    }

    #[test]
    fn placement_uses_the_resident_grid_and_preserves_the_world_transform() {
        let mut scene = Scene::new();
        let anchor = scene.spawn(
            Transform::default()
                .with_translation([9., 2., -3.])
                .with_rotation_y(0.6)
                .with_scale(2.),
        );
        let id = scene.persistent_id(anchor).unwrap();
        let desired = Transform::default()
            .with_translation([-0.01, 1., 7.])
            .with_rotation_y(-0.8)
            .with_scale_xyz([1., 2., 3.]);
        let cell = WorldCell {
            grid: [-1, 0],
            root: id,
            scene: scene.unload_cell(id).unwrap(),
        };
        assert!(scene.world_cell_placement(desired).unwrap().is_none());
        scene.configure_world_cells(vec![cell], 8., 0, 1).unwrap();
        assert!(scene.world_cell_placement(desired).unwrap().is_none());
        scene
            .advance_world_cells([-0.01, 7.], &BTreeMap::new())
            .unwrap();
        let (parent, local) = scene.world_cell_placement(desired).unwrap().unwrap();
        assert_eq!(parent.id(), id);
        let root = parent.resolved(&scene).unwrap();
        let child = scene.try_spawn(local).unwrap();
        scene.set_parent(child, Some(root)).unwrap();
        let actual = glam::Mat4::from_cols_array_2d(&scene.world_matrix(child).unwrap());
        assert!(actual.abs_diff_eq(desired.matrix(), 0.0001));
        assert!(
            scene
                .world_cell_placement(desired.with_translation([0., 1., 7.]))
                .unwrap()
                .is_none()
        );
        assert!(
            scene
                .world_cell_placement(desired.with_translation([f32::NAN, 0., 0.]))
                .is_err()
        );
        scene
            .try_set_local_transform(root, Transform::default().with_scale_xyz([2., 1., 3.]))
            .unwrap();
        assert!(scene.world_cell_placement(desired).is_err());
    }

    #[test]
    fn decoded_identity_keeps_source_order_and_rechecks_live_hierarchy() {
        let mut authored = Scene::new();
        let anchor = authored.spawn(Transform::default());
        let child = authored.spawn(Transform::default().with_translation([0., 3., 0.]));
        authored.set_parent(child, Some(anchor)).unwrap();
        let root = authored.persistent_id(anchor).unwrap();
        let child_id = authored.persistent_id(child).unwrap();
        let mut cell = WorldCell {
            grid: [0, 0],
            root,
            scene: authored.unload_cell(root).unwrap(),
        };
        cell.scene.entities.reverse();
        // Local keys can be sparse and a child may precede its parent on disk.
        cell.scene.entities[0].id = u32::MAX;
        cell.scene.entities[0].parent = Some(17);
        cell.scene.entities[1].id = 17;
        for valid in [true, false] {
            if !valid {
                cell.scene.entities[0].parent = Some(99);
            }
            let (file, bytes) = cell.encode_file("west.scene.json".into()).unwrap();
            let decoded = DecodedCellFile::decode(&bytes).unwrap();
            let mut live = Scene::new();
            live.configure_world_cell_files(vec![file], 32., 0, 1)
                .unwrap();
            let before = live.to_document().unwrap();
            let loaded =
                live.publish_world_cell_file([0., 0.], &decoded, &BTreeMap::new(), |_| Ok(()));
            if valid {
                loaded.unwrap();
                let child = live.find_persistent(child_id).unwrap();
                assert_eq!(
                    live.parent(child),
                    Some(live.find_persistent(root).unwrap())
                );
                assert_eq!(
                    live.local_transform(child).unwrap().translation,
                    [0., 3., 0.]
                );
            } else {
                assert!(loaded.is_err());
                assert_eq!(live.to_document().unwrap(), before);
                assert!(live.world_cells().unwrap().pending_file([0, 0]).is_some());
            }
        }
        cell.scene.entities[0].id = 17;
        assert!(DecodedCellFile::decode(&serde_json::to_vec(&cell.scene).unwrap()).is_err());
    }

    #[test]
    fn disk_catalog_claims_future_ids_and_rejects_an_overlapping_or_changed_file_atomically() {
        let mut authored = Scene::new();
        let cell = catalog_cell(&mut authored, [0, 0]);
        let (file, bytes) = cell.encode_file("west.scene.json".into()).unwrap();
        let mut other = file.clone();
        other.grid = [1, 0];
        let mut scene = Scene::new();
        let original = scene.to_document().unwrap();
        assert!(
            scene
                .configure_world_cell_files(vec![file.clone(), other], 32., 0, 1)
                .is_err()
        );
        assert!(scene.world_cells().is_none());
        assert_eq!(original, scene.to_document().unwrap());
        scene
            .configure_world_cell_files(vec![file.clone()], 32., 0, 1)
            .unwrap();
        let player = scene.try_spawn(Default::default()).unwrap();
        assert!(scene.persistent_id(player).unwrap() > file.root);
        let unchanged = scene.to_document().unwrap();
        let mut wrong = bytes.clone();
        wrong.push(b' ');
        let wrong = DecodedCellFile::decode(&wrong).unwrap();
        assert!(
            scene
                .publish_world_cell_file([0., 0.], &wrong, &BTreeMap::new(), |_| Ok(()))
                .is_err()
        );
        let decoded = DecodedCellFile::decode(&bytes).unwrap();
        assert!(
            scene
                .publish_world_cell_file([0., 0.], &decoded, &BTreeMap::new(), |_| Err(invalid(
                    "rejected asset"
                )))
                .is_err()
        );
        assert_eq!(unchanged, scene.to_document().unwrap());
        assert!(scene.world_cells().unwrap().pending_file([0, 0]).is_some());
        scene
            .publish_world_cell_file([0., 0.], &decoded, &BTreeMap::new(), |_| Ok(()))
            .unwrap();
        assert!(scene.find_persistent(file.root).is_some());
    }

    #[test]
    fn clean_file_eviction_ignores_global_allocation_and_preserves_prop_removal() {
        let mut authored = Scene::new();
        let anchor = authored.spawn(Default::default());
        let prop = authored.spawn(Default::default());
        authored.set_parent(prop, Some(anchor)).unwrap();
        let root = authored.persistent_id(anchor).unwrap();
        let prop = authored.persistent_id(prop).unwrap();
        let cell = WorldCell {
            grid: [0, 0],
            root,
            scene: authored.unload_cell(root).unwrap(),
        };
        let (file, bytes) = cell.encode_file("east.scene.json".into()).unwrap();
        let decoded = DecodedCellFile::decode(&bytes).unwrap();
        let mut world = Scene::new();
        world
            .configure_world_cell_files(vec![file], 32., 0, 1)
            .unwrap();
        world
            .publish_world_cell_file([0., 0.], &decoded, &BTreeMap::new(), |_| Ok(()))
            .unwrap();
        world.try_spawn(Default::default()).unwrap();
        world
            .advance_world_cells([80., 0.], &BTreeMap::new())
            .unwrap();
        assert!(world.world_cells().unwrap().pending_file([0, 0]).is_some());
        world
            .publish_world_cell_file([0., 0.], &decoded, &BTreeMap::new(), |_| Ok(()))
            .unwrap();
        world.despawn_recursive(world.find_persistent(prop).unwrap());
        world
            .advance_world_cells([80., 0.], &BTreeMap::new())
            .unwrap();
        assert!(
            world
                .world_cells()
                .unwrap()
                .dormant_document([0, 0])
                .is_some()
        );
        world
            .advance_world_cells([0., 0.], &BTreeMap::new())
            .unwrap();
        assert!(world.find_persistent(prop).is_none());
        assert!(world.find_persistent(root).is_some());
    }

    #[test]
    fn negative_boundary_hysteresis_and_id_reservations_survive_reentry() {
        let mut authored = Scene::new();
        let a = catalog_cell(&mut authored, [-1, 0]);
        let b = catalog_cell(&mut authored, [0, 0]);
        let root = b.root;
        let mut world = Scene::new();
        let mut stream = WorldStreamer::new(&mut world, vec![a, b], 64., 0, 1).unwrap();
        let player = world.try_spawn(Transform::default()).unwrap();
        assert!(world.persistent_id(player).unwrap() > root);
        let bp = BTreeMap::new();
        assert_eq!(
            stream.advance(&mut world, [-0.01, 0.], &bp).unwrap(),
            Some(CellTransition::Loaded([-1, 0]))
        );
        assert_eq!(
            stream.advance(&mut world, [0., 0.], &bp).unwrap(),
            Some(CellTransition::Loaded([0, 0]))
        );
        let fixed = world.find_persistent(root).unwrap();
        assert_eq!(stream.advance(&mut world, [-0.01, 0.], &bp).unwrap(), None);
        assert_eq!(
            stream.advance(&mut world, [64., 0.], &bp).unwrap(),
            Some(CellTransition::Unloaded([-1, 0]))
        );
        assert_eq!(world.find_persistent(root), Some(fixed));
        assert!(world.persistent_id(player).is_some());
        assert!(stream.advance(&mut world, [f32::NAN, 0.], &bp).is_err());
    }

    #[test]
    fn saved_cell_metadata_cannot_steal_a_live_root_or_advance_the_saved_allocator() {
        let mut source = Scene::new();
        let a = catalog_cell(&mut source, [0, 0]);
        let b = catalog_cell(&mut source, [1, 0]);
        source.configure_world_cells(vec![a, b], 32., 0, 1).unwrap();
        source
            .advance_world_cells([0., 0.], &BTreeMap::new())
            .unwrap();
        let base = source.to_document().unwrap();
        let mut scene = Scene::from_document(&base).unwrap();
        let mut snapshot = source.saved_world_cells().unwrap().unwrap();
        snapshot.dormant[0]
            .scene
            .identity
            .as_mut()
            .unwrap()
            .next_ordinary += 1;
        assert!(scene.restore_world_cells(snapshot).is_err());
        let mut snapshot = source.saved_world_cells().unwrap().unwrap();
        snapshot.resident.push(snapshot.resident[0]);
        assert!(scene.restore_world_cells(snapshot).is_err());
        assert_eq!(scene.to_document().unwrap(), base);
        assert!(scene.world_cells().is_none());
        scene
            .restore_world_cells(source.saved_world_cells().unwrap().unwrap())
            .unwrap();
        assert_eq!(
            scene
                .world_cells()
                .unwrap()
                .next_transition([32., 0.])
                .unwrap(),
            Some(CellTransition::Loaded([1, 0]))
        );
    }

    #[test]
    fn a_reparented_neighbor_cannot_be_evicted_with_another_cell() {
        let mut scene = Scene::new();
        let west = catalog_cell(&mut scene, [-1, 0]);
        let east = catalog_cell(&mut scene, [0, 0]);
        let roots = [west.root, east.root];
        let mut stream = WorldStreamer::new(&mut scene, vec![west, east], 64., 0, 1).unwrap();
        for point in [[-1., 0.], [0., 0.]] {
            stream.advance(&mut scene, point, &BTreeMap::new()).unwrap();
        }
        let [west, east] = roots.map(|id| scene.find_persistent(id).unwrap());
        scene.set_parent(east, Some(west)).unwrap();
        let intact = scene.to_document().unwrap();
        assert!(
            stream
                .advance(&mut scene, [64., 0.], &BTreeMap::new())
                .is_err()
        );
        assert!(stream.snapshot(&scene).is_err());
        assert_eq!(scene.to_document().unwrap(), intact);
        scene.set_parent(east, None).unwrap();
        assert_eq!(
            stream
                .advance(&mut scene, [64., 0.], &BTreeMap::new())
                .unwrap(),
            Some(CellTransition::Unloaded([-1, 0]))
        );
        assert_eq!(scene.find_persistent(roots[1]), Some(east));
    }

    #[test]
    fn invalid_catalog_and_cross_cell_parent_never_change_resident_state() {
        let mut world = Scene::new();
        let neighbor = world.try_spawn(Transform::default()).unwrap();
        let neighbor_id = world.persistent_id(neighbor).unwrap();
        let mut authored = world.clone();
        let mut cell = catalog_cell(&mut authored, [0, 0]);
        let before = world.to_document().unwrap();
        assert!(
            WorldStreamer::new(&mut world, vec![cell.clone(), cell.clone()], 64., 0, 1).is_err()
        );
        assert_eq!(world.to_document().unwrap(), before);
        cell.scene.entities[0].parent_persistent = Some(neighbor_id);
        assert!(
            world
                .load_cell(cell.root, &cell.scene, &BTreeMap::new())
                .is_err()
        );
        assert_eq!(world.to_document().unwrap(), before);
        assert_eq!(world.find_persistent(neighbor_id), Some(neighbor));
    }
}
