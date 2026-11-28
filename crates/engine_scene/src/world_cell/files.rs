//! File catalog metadata and content checks shared by authoring, IO and publication.
use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// A compact reservation for a regular scene asset. It can be read from a game
/// manifest before any district bodies are opened. The hash pins the authored
/// file so loading a changed file cannot silently alter an older saved world.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldCellFile {
    pub grid: [i32; 2],
    pub root: PersistentId,
    pub path: String,
    pub sha256: [u8; 32],
    pub ordinary_ids: Vec<PersistentId>,
    pub identity: crate::SceneIdentity,
}

#[derive(Debug)]
pub struct DecodedCellFile {
    pub(super) document: Arc<SceneDocument>,
    sha256: [u8; 32],
    ids: Vec<PersistentId>,
    prepared: crate::identity::PreparedIdentity,
}
impl DecodedCellFile {
    pub fn decode(bytes: &[u8]) -> Result<Self, SceneDataError> {
        if bytes.len() > crate::MAX_SCENE_BYTES {
            return Err(invalid("district file exceeds scene byte limit"));
        }
        let doc: SceneDocument =
            serde_json::from_slice(bytes).map_err(|e| SceneDataError::Invalid(e.to_string()))?;
        if doc.version != SCENE_FORMAT_VERSION || doc.identity.is_none() {
            return Err(invalid(
                "district file requires current scene identity metadata",
            ));
        }
        let prepared = crate::identity::prepare_document(&doc)?;
        let mut ordinary = prepared.ids.clone();
        ordinary.sort_unstable();
        Ok(Self {
            document: Arc::new(doc),
            ids: ordinary,
            prepared,
            sha256: Sha256::digest(bytes).into(),
        })
    }
    pub(super) fn contains_id(&self, id: PersistentId) -> bool {
        self.ids.binary_search(&id).is_ok()
    }
    pub(crate) fn import_data(&self) -> (&SceneDocument, &crate::identity::PreparedIdentity) {
        (&self.document, &self.prepared)
    }
    pub fn checked_document(
        &self,
        source: &WorldCellFile,
    ) -> Result<Arc<SceneDocument>, SceneDataError> {
        if source.sha256 != self.sha256
            || source.ordinary_ids != self.ids
            || source.identity.next_ordinary != self.prepared.next_ordinary
        {
            return Err(invalid(
                "district file differs from authored digest or identity reservations",
            ));
        }
        Ok(self.document.clone())
    }
}
impl WorldCell {
    /// Produce the exact file bytes to write and the matching manifest entry.
    pub fn encode_file(&self, path: String) -> Result<(WorldCellFile, Vec<u8>), SceneDataError> {
        let bytes =
            serde_json::to_vec(&self.scene).map_err(|e| SceneDataError::Invalid(e.to_string()))?;
        let decoded = DecodedCellFile::decode(&bytes)?;
        let file = WorldCellFile {
            grid: self.grid,
            root: self.root,
            path,
            sha256: decoded.sha256,
            ordinary_ids: decoded.ids,
            identity: crate::SceneIdentity::new(decoded.prepared.next_ordinary)?,
        };
        file.validate()?;
        Ok((file, bytes))
    }
}
impl WorldCellFile {
    pub(super) fn validate(&self) -> Result<(), SceneDataError> {
        if self.path.is_empty()
            || self.path.len() > 1024
            || self.path.contains(['\\', ':'])
            || self
                .path
                .split('/')
                .any(|c| c.is_empty() || c == "." || c == "..")
            || !self.path.ends_with(".scene.json")
        {
            return Err(invalid(
                "expected a relative .scene.json district asset path",
            ));
        }
        crate::SceneIdentity::new(self.identity.next_ordinary)?;
        if self.root.is_prefab()
            || self.ordinary_ids.binary_search(&self.root).is_err()
            || !self.ordinary_ids.windows(2).all(|w| w[0] < w[1])
            || self
                .ordinary_ids
                .iter()
                .any(|id| id.is_prefab() || id.get() >= self.identity.next_ordinary)
        {
            return Err(invalid("invalid district identity reservation"));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CellOrigin {
    pub(super) file: WorldCellFile,
    pub(super) baseline: [u8; 32],
}

/// Compare the actual published content, including resolved asset IDs and prefab
/// edits. Local document numbering and the global allocator vary with neighbors.
pub(super) fn signature(doc: &mut SceneDocument) -> Result<[u8; 32], SceneDataError> {
    doc.entities.sort_by_key(|e| e.persistent_id);
    let indices: std::collections::HashMap<_, _> = doc
        .entities
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id, i as u32))
        .collect();
    for row in &mut doc.entities {
        row.id = indices[&row.id];
        row.parent = row
            .parent
            .map(|id| {
                indices
                    .get(&id)
                    .copied()
                    .ok_or_else(|| invalid("cell parent outside serialized subtree"))
            })
            .transpose()?;
    }
    doc.prefabs.sort_by_key(|p| p.root);
    let mut hash = Sha256::new();
    {
        use std::io::{BufWriter, Write};
        let mut writer = BufWriter::new(&mut hash);
        serde_json::to_writer(&mut writer, &(&doc.entities, &doc.prefabs))
            .map_err(|e| SceneDataError::Invalid(e.to_string()))?;
        writer
            .flush()
            .map_err(|e| SceneDataError::Invalid(e.to_string()))?;
    }
    Ok(hash.finalize().into())
}

/// Publish one explicitly selected resident district. The writer receives the
/// old source pin and the new cell bytes. Only a successful catalog commit
/// advances the live baseline. An unchanged cell still checks its source pin.
impl Scene {
    pub fn publish_edited_district(
        &mut self,
        selected: Entity,
        catalog_directory: &str,
        publish: impl FnOnce(
            &WorldCellFile,
            &WorldCellFile,
            Option<&[u8]>,
        ) -> Result<(), SceneDataError>,
    ) -> Result<WorldCellFile, SceneDataError> {
        let catalog = self
            .world_cells
            .as_ref()
            .ok_or_else(|| invalid("scene has no streaming catalog"))?;
        catalog.validate_resident_anchors(self)?;
        let mut anchor = selected;
        while let Some(parent) = self.parent(anchor) {
            anchor = parent;
        }
        let id = self
            .persistent_id(anchor)
            .ok_or_else(|| invalid("selected entity is unavailable"))?;
        let slot = catalog
            .cells
            .values()
            .find(|s| s.root == id)
            .ok_or_else(|| invalid("selection is outside an authored district"))?;
        let CellContents::Resident(Some(origin)) = &slot.contents else {
            return Err(invalid("district has no resident file origin"));
        };
        let old = &origin.file;
        let (_, _, mut document) = self.capture_cell(id)?;
        let baseline = signature(&mut document)?;
        if baseline == origin.baseline {
            publish(old, old, None)?;
            return Ok(old.clone());
        }
        let cell = WorldCell {
            grid: old.grid,
            root: id,
            scene: document,
        };
        let (next, bytes) = cell.encode_revision(catalog_directory)?;
        let mut updated = catalog.clone();
        Arc::make_mut(&mut updated)
            .cells
            .get_mut(&old.grid)
            .expect("resident cell")
            .contents = CellContents::Resident(Some(Arc::new(CellOrigin {
            file: next.clone(),
            baseline,
        })));
        publish(old, &next, Some(&bytes))?;
        self.world_cells = Some(updated);
        Ok(next)
    }
}

impl WorldCell {
    fn encode_revision(
        &self,
        catalog_directory: &str,
    ) -> Result<(WorldCellFile, Vec<u8>), SceneDataError> {
        let (mut next, bytes) = self.encode_file("district.scene.json".into())?;
        let digest = next
            .sha256
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let directory = if catalog_directory.is_empty() {
            String::new()
        } else {
            format!("{catalog_directory}/")
        };
        next.path = format!("{directory}cell-{digest}/district.scene.json");
        next.validate()?;
        Ok((next, bytes))
    }
}
impl WorldStreamer {
    pub fn contains_grid(&self, grid: [i32; 2]) -> bool {
        self.cells.contains_key(&grid)
    }
    pub fn grid_center(&self, grid: [i32; 2]) -> Result<[f32; 2], SceneDataError> {
        let center = grid.map(|n| ((f64::from(n) + 0.5) * f64::from(self.size)) as f32);
        if self.grid_at(center)? != grid {
            return Err(invalid("grid center exceeds coordinate precision"));
        }
        Ok(center)
    }
}
impl Scene {
    /// Stage an ordinary anchor at the cell center. Identity allocation, cell
    /// registration and selection become visible only after the writer commits.
    pub fn create_authored_district(
        &mut self,
        grid: [i32; 2],
        catalog_directory: &str,
        minimum_next: u64,
        publish: impl FnOnce(&WorldCellFile, &[u8]) -> Result<(), SceneDataError>,
    ) -> Result<WorldCellFile, SceneDataError> {
        let catalog = self
            .world_cells()
            .ok_or_else(|| invalid("scene has no streaming catalog"))?;
        if catalog.contains_grid(grid) {
            return Err(invalid("district grid is already occupied"));
        }
        let [x, z] = catalog.grid_center(grid)?;
        let mut staged = self.clone();
        crate::SceneIdentity::new(minimum_next)?;
        staged.identities.next_ordinary = staged.identities.next_ordinary.max(minimum_next);
        let anchor = staged.try_spawn(crate::Transform::default().with_translation([x, 0., z]))?;
        let root = staged.persistent_id(anchor).expect("new district anchor");
        let (_, _, mut document) = staged.capture_cell(root)?;
        let baseline = signature(&mut document)?;
        let (file, bytes) = WorldCell {
            grid,
            root,
            scene: document,
        }
        .encode_revision(catalog_directory)?;
        let catalog = Arc::make_mut(staged.world_cells.as_mut().expect("configured catalog"));
        catalog.cells.insert(
            grid,
            CellSlot {
                root,
                contents: CellContents::Resident(Some(Arc::new(CellOrigin {
                    file: file.clone(),
                    baseline,
                }))),
            },
        );
        publish(&file, &bytes)?;
        *self = staged;
        Ok(file)
    }
}
