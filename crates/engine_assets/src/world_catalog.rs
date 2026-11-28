//! Streamable district catalogs shared by loose authoring, packed games and replay.
use crate::{AssetId, AssetMetadata, AssetRegistry, AssetRoot};
use engine_scene::{DecodedCellFile, Entity, Scene, SceneDataError, WorldCellFile};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::Path,
};

const LIMIT: u64 = 16 * 1024 * 1024;
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldCatalog {
    pub version: u32,
    pub cell_size: f32,
    pub load_radius: u32,
    pub retain_radius: u32,
    pub files: Vec<WorldCellFile>,
}
fn message(e: impl std::fmt::Display) -> String {
    e.to_string()
}
impl WorldCatalog {
    fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() as u64 > LIMIT {
            return Err("world catalog exceeds byte limit".into());
        }
        let doc: Self = serde_json::from_slice(bytes).map_err(message)?;
        doc.validate()?;
        Ok(doc)
    }
    fn validate(&self) -> Result<(), String> {
        self.install(&mut Scene::new())
    }
    pub fn install(&self, scene: &mut Scene) -> Result<(), String> {
        if self.version != 1 {
            return Err("unsupported world catalog version".into());
        }
        let mut paths = HashSet::new();
        for file in &self.files {
            if !paths.insert(file.path.to_lowercase())
                || crate::VirtualAssetPath::new(&file.path)
                    .map_err(message)?
                    .as_str()
                    != file.path
            {
                return Err("duplicate or noncanonical district path".into());
            }
        }
        scene
            .configure_world_cell_files(
                self.files.clone(),
                self.cell_size,
                self.load_radius,
                self.retain_radius,
            )
            .map_err(message)
    }
    pub fn load(root: &AssetRoot, path: &str) -> Result<Self, String> {
        if !path.ends_with(".world.json")
            || root.virtual_path(path).map_err(message)?.as_str() != path
        {
            return Err("expected a root-relative .world.json catalog".into());
        }
        Self::parse(&root.read_view(path, LIMIT).map_err(message)?)
    }
}
#[cfg(any(feature = "asset-check", feature = "pack-build"))]
pub(crate) fn validate_catalog_assets(
    root: &AssetRoot,
    registry: &AssetRegistry,
    bytes: &[u8],
    components: &std::sync::Arc<engine_scene::ComponentRegistry>,
) -> Result<(), String> {
    let catalog = WorldCatalog::parse(bytes)?;
    for file in &catalog.files {
        if registry
            .metadata(&file.path)
            .map_err(message)?
            .is_none_or(|m| m.importer != "scene")
        {
            return Err(format!("unregistered district scene {}", file.path));
        }
        let doc = verify_cell(root, file)?;
        let scene =
            crate::prefab::resolve_scene_document(root, registry, &doc, components.clone())?;
        let roots = scene
            .entities()
            .into_iter()
            .filter(|&e| scene.parent(e).is_none())
            .collect::<Vec<_>>();
        if roots.len() != 1 || scene.persistent_id(roots[0]) != Some(file.root) {
            return Err(format!(
                "district {} must form one subtree under its catalog anchor",
                file.path
            ));
        }
    }
    Ok(())
}
fn verify_cell(
    root: &AssetRoot,
    file: &WorldCellFile,
) -> Result<std::sync::Arc<engine_scene::SceneDocument>, String> {
    let bytes = root
        .read_view(&file.path, engine_scene::MAX_SCENE_BYTES as u64)
        .map_err(message)?;
    DecodedCellFile::decode(&bytes)
        .and_then(|d| d.checked_document(file))
        .map_err(|e| format!("{}: {e}", file.path))
}
fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut f = File::create_new(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}
fn write_revision(
    root: &AssetRoot,
    directory: &Path,
    file: &WorldCellFile,
    bytes: &[u8],
) -> Result<(), String> {
    let revision = Path::new(&file.path)
        .parent()
        .and_then(Path::file_name)
        .ok_or("invalid revision path")?;
    let destination = directory.join(revision);
    if destination.try_exists().map_err(message)? {
        verify_cell(root, file)?;
        let meta: AssetMetadata = serde_json::from_slice(
            &root
                .read_limited(format!("{}.meta", file.path), 65536)
                .map_err(message)?,
        )
        .map_err(message)?;
        if meta.importer != "scene" {
            return Err("invalid existing revision metadata".into());
        }
        return Ok(());
    }
    let staging = directory.join(format!(".ube-cell-{}", AssetId::random().map_err(message)?));
    fs::create_dir(&staging).map_err(message)?;
    let result = (|| {
        write_new(&staging.join("district.scene.json"), bytes).map_err(message)?;
        let meta = AssetMetadata {
            id: AssetId::random().map_err(message)?,
            importer: "scene".into(),
            settings: Default::default(),
        };
        write_new(
            &staging.join("district.scene.json.meta"),
            &serde_json::to_vec(&meta).map_err(message)?,
        )
        .map_err(message)?;
        fs::rename(&staging, &destination).map_err(message)
    })();
    if result.is_err() {
        // Only the two known files in our newly created exclusive stage belong to us.
        for n in ["district.scene.json", "district.scene.json.meta"] {
            let _ = fs::remove_file(staging.join(n));
        }
        let _ = fs::remove_dir(&staging);
    }
    result
}

/// All participating editors lock the catalog directory, retain the prior
/// immutable cell revisions and commit through a single catalog-file rename.
pub fn publish_selected_district(
    scene: &mut Scene,
    selected: Entity,
    root: &AssetRoot,
    path: &str,
) -> Result<WorldCellFile, String> {
    publish_district(scene, DistrictEdit::Update(selected), root, path)
}

/// Create a new empty district in the configured grid and publish its first revision.
pub fn create_district(
    scene: &mut Scene,
    grid: [i32; 2],
    root: &AssetRoot,
    path: &str,
) -> Result<WorldCellFile, String> {
    publish_district(scene, DistrictEdit::Create(grid), root, path)
}

enum DistrictEdit {
    Update(Entity),
    Create([i32; 2]),
}

fn publish_district(
    scene: &mut Scene,
    edit: DistrictEdit,
    root: &AssetRoot,
    path: &str,
) -> Result<WorldCellFile, String> {
    if root.is_packed() || root.is_captured() {
        return Err("district authoring requires a loose asset root".into());
    }
    if !path.ends_with(".world.json") || root.virtual_path(path).map_err(message)?.as_str() != path
    {
        return Err("expected a canonical .world.json path".into());
    }
    let catalog_path = root.resolve(path).map_err(message)?;
    let directory = catalog_path.parent().ok_or("missing catalog parent")?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(directory.join(".ube-world-publish.lock"))
        .map_err(message)?;
    lock.try_lock()
        .map_err(|e| format!("world catalog is busy: {e}"))?;
    let initial = root.read_limited(path, LIMIT).map_err(message)?;
    let mut catalog = WorldCatalog::parse(&initial)?;
    if scene.world_grid_settings()
        != Some((
            catalog.cell_size,
            catalog.load_radius,
            catalog.retain_radius,
        ))
    {
        return Err("district grid settings changed since load".into());
    }
    let components = scene.component_registry().clone();
    let prefix = path.rsplit_once('/').map_or("", |(d, _)| d);
    let next_id = catalog
        .files
        .iter()
        .map(|f| f.identity.next_ordinary)
        .max()
        .unwrap_or(1);
    let mut persist = |old: Option<&WorldCellFile>, new: &WorldCellFile, bytes: Option<&[u8]>| {
        let result = (|| {
            let index = catalog
                .files
                .iter()
                .position(|entry| entry.grid == new.grid);
            match (old, index) {
                (Some(old), Some(i)) if old == &catalog.files[i] => {
                    verify_cell(root, old)?;
                }
                (Some(_), _) => return Err("district catalog entry changed since load".into()),
                (None, Some(_)) => return Err("district grid is already occupied on disk".into()),
                (None, None) => {}
            }
            let Some(bytes) = bytes else {
                return Ok(());
            };
            let registry = AssetRegistry::scan_legacy(root).map_err(message)?;
            if registry
                .metadata(path)
                .map_err(message)?
                .is_none_or(|m| m.importer != "world")
            {
                return Err("register the world catalog before publishing a district".into());
            }
            crate::scene_validation::validate_scene_document(root, &registry, bytes, &components)?;
            if let Some(i) = index {
                catalog.files[i] = new.clone();
            } else {
                catalog.files.push(new.clone());
            }
            catalog.validate()?;
            let encoded = serde_json::to_vec_pretty(&catalog).map_err(message)?;
            if encoded.len() as u64 > LIMIT {
                return Err("world catalog exceeds byte limit".into());
            }
            write_revision(root, directory, new, bytes)?;
            if root.read_limited(path, LIMIT).map_err(message)? != initial {
                return Err("world catalog changed during publication".into());
            }
            engine_scene::publish_workspace_file(&catalog_path, |file| file.write_all(&encoded))
                .map_err(message)
        })();
        result.map_err(SceneDataError::Invalid)
    };
    match edit {
        DistrictEdit::Update(selected) => {
            scene.publish_edited_district(selected, prefix, |old, new, bytes| {
                persist(Some(old), new, bytes)
            })
        }
        DistrictEdit::Create(grid) => {
            scene.create_authored_district(grid, prefix, next_id, |new, bytes| {
                persist(None, new, Some(bytes))
            })
        }
    }
    .map_err(message)
}
