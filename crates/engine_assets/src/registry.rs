use crate::{AssetId, AssetPathError, AssetRoot, VirtualAssetPath};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};
use thiserror::Error;

const META_LIMIT: u64 = 64 * 1024;
// Development inventory limits. Cooked release indexes are a separate P3 deliverable.
#[derive(Clone, Copy)]
struct ScanLimits {
    depth: usize,
    entries: usize,
    path_bytes: usize,
    metadata_bytes: usize,
}
impl Default for ScanLimits {
    fn default() -> Self {
        Self {
            depth: 64,
            entries: 100_000,
            path_bytes: 32 * 1024 * 1024,
            metadata_bytes: 64 * 1024 * 1024,
        }
    }
}
struct ScanBudget {
    limits: ScanLimits,
    entries: usize,
    path_bytes: usize,
    metadata_bytes: usize,
}
impl ScanBudget {
    fn new(limits: ScanLimits) -> Self {
        Self {
            limits,
            entries: 0,
            path_bytes: 0,
            metadata_bytes: 0,
        }
    }
    fn charge(
        counter: &mut usize,
        amount: usize,
        limit: usize,
        resource: &'static str,
        path: &Path,
    ) -> Result<(), RegistryError> {
        let next = counter
            .checked_add(amount)
            .filter(|next| *next <= limit)
            .ok_or_else(|| RegistryError::ScanLimit {
                path: path.into(),
                resource,
                limit,
            })?;
        *counter = next;
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetMetadata {
    pub id: AssetId,
    pub importer: String,
    pub settings: BTreeMap<String, serde_json::Value>,
}
#[derive(Debug, Error)]
pub enum RegistryError {
    #[error(
        "asset scan limit at {path}: {resource} exceeds {limit}; split the development asset root or remove unused content"
    )]
    ScanLimit {
        path: PathBuf,
        resource: &'static str,
        limit: usize,
    },
    #[error("{0}")]
    Path(#[from] AssetPathError),
    #[error("asset metadata I/O at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("missing metadata for {path}; run ube-asset new-meta --root <asset-root> {path}")]
    MissingMetadata { path: String },
    #[error("invalid metadata {path}: {details}")]
    Invalid { path: String, details: String },
    #[error(
        "duplicate asset ID {id} in {first} and {second}; preserve the original ID and assign a new ID to the copied asset's metadata and, for a prefab, its document"
    )]
    Duplicate {
        id: AssetId,
        first: String,
        second: String,
    },
    #[error(
        "asset ID {id} is unknown and hint {hint} has no registered metadata; run ube-asset new-meta --root <asset-root> {hint}"
    )]
    Unknown { id: AssetId, hint: String },
}
fn io_error(path: &Path, source: io::Error) -> RegistryError {
    RegistryError::Io {
        path: path.into(),
        source,
    }
}
fn invalid(path: &str, details: impl Into<String>) -> RegistryError {
    RegistryError::Invalid {
        path: path.into(),
        details: details.into(),
    }
}
fn importer(path: &str) -> Option<&'static str> {
    let p = path.to_ascii_lowercase();
    if p.ends_with(".material.json") {
        return Some("material");
    }
    if p.ends_with(".world.json") {
        return Some("world");
    }
    if p.ends_with(".scene.json") {
        return Some("scene");
    }
    if p.ends_with(".prefab.json") {
        return Some("prefab");
    }
    match Path::new(&p).extension()?.to_str()? {
        "glb" | "gltf" => Some("gltf"),
        "ubem" => Some("model"),
        "ubemat" => Some("material"),
        "png" | "jpg" | "jpeg" | "dds" | "ktx2" => Some("image"),
        "wav" | "ogg" => Some("audio"),
        "ttf" | "otf" => Some("font"),
        _ => None,
    }
}
fn sidecar(path: &str) -> String {
    format!("{path}.meta")
}
fn read_metadata(root: &AssetRoot, path: &str) -> Result<AssetMetadata, RegistryError> {
    read_metadata_budgeted(root, path, None)
}
fn read_metadata_budgeted(
    root: &AssetRoot,
    path: &str,
    budget: Option<&mut ScanBudget>,
) -> Result<AssetMetadata, RegistryError> {
    let meta = sidecar(path);
    let bytes = root.read_limited(&meta, META_LIMIT).map_err(|e| {
        if e.is_not_found() {
            RegistryError::MissingMetadata { path: path.into() }
        } else {
            e.into()
        }
    })?;
    if let Some(budget) = budget {
        ScanBudget::charge(
            &mut budget.metadata_bytes,
            bytes.len(),
            budget.limits.metadata_bytes,
            "metadata input bytes",
            Path::new(&meta),
        )?;
    }
    let data: AssetMetadata =
        serde_json::from_slice(&bytes).map_err(|e| invalid(&meta, e.to_string()))?;
    if Some(data.importer.as_str()) != importer(path) {
        return Err(invalid(
            &meta,
            format!(
                "expected importer {:?}, got {:?}",
                importer(path),
                data.importer
            ),
        ));
    }
    Ok(data)
}
fn reparse(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        metadata.file_type().is_symlink()
    }
}
fn walk(
    root: &AssetRoot,
    paths: &mut Vec<String>,
    budget: &mut ScanBudget,
) -> Result<(), RegistryError> {
    let mut pending = vec![(root.path().to_path_buf(), 0)];
    while let Some((dir, depth)) = pending.pop() {
        if depth > budget.limits.depth {
            return Err(RegistryError::ScanLimit {
                path: dir.clone(),
                resource: "directory depth",
                limit: budget.limits.depth,
            });
        }
        let mut entries = Vec::new();
        for entry in fs::read_dir(&dir).map_err(|e| io_error(&dir, e))? {
            let entry = entry.map_err(|e| io_error(&dir, e))?;
            // Charge before retaining DirEntry, including hidden/unsupported entries.
            ScanBudget::charge(
                &mut budget.entries,
                1,
                budget.limits.entries,
                "directory entries",
                &dir,
            )?;
            entries.push(entry);
        }
        entries.sort_by_key(|e| e.file_name());
        for entry in entries {
            let full = entry.path();
            let relative = full
                .strip_prefix(root.path())
                .map_err(|e| invalid(&full.display().to_string(), e.to_string()))?;
            let path = relative
                .to_str()
                .ok_or_else(|| invalid(&full.display().to_string(), "asset paths must be UTF-8"))?
                .replace('\\', "/");
            ScanBudget::charge(
                &mut budget.path_bytes,
                path.len(),
                budget.limits.path_bytes,
                "relative path UTF-8 bytes",
                &full,
            )?;
            // Generated negative fixtures are not game content; docs/notices/budgets are not imports.
            if path == "test/generated" || entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let metadata = fs::symlink_metadata(&full).map_err(|e| io_error(&full, e))?;
            if reparse(&metadata) {
                return Err(invalid(
                    &path,
                    "reparse/symlink entries are not supported by the asset scanner",
                ));
            }
            if metadata.is_dir() {
                pending.push((full, depth + 1));
            } else if metadata.is_file() {
                if path.ends_with(".meta") {
                    let asset = path.strip_suffix(".meta").unwrap();
                    if importer(asset).is_some()
                        && !full
                            .with_file_name(
                                full.file_name()
                                    .unwrap()
                                    .to_string_lossy()
                                    .trim_end_matches(".meta"),
                            )
                            .is_file()
                    {
                        return Err(invalid(
                            &path,
                            "orphan metadata has no asset; move the file and sidecar together",
                        ));
                    }
                } else if importer(&path).is_some() {
                    if VirtualAssetPath::new(&path)?.as_str() != path {
                        return Err(invalid(
                            &path,
                            "asset directory named assets is reserved for the legacy prefix; choose another root-relative directory",
                        ));
                    }
                    root.resolve(&path)?;
                    paths.push(path);
                }
            }
        }
    }
    Ok(())
}
/// Read-only development inventory. Release indexes are provided by the later pack slice.
#[derive(Clone, Debug, Default)]
pub struct AssetRegistry {
    by_id: HashMap<AssetId, VirtualAssetPath>,
    by_path: BTreeMap<String, AssetMetadata>,
    missing: Vec<String>,
}
impl AssetRegistry {
    pub fn scan(root: &AssetRoot) -> Result<Self, RegistryError> {
        if root.is_packed() {
            return Self::from_pack(root);
        }
        Self::scan_impl(root, false)
    }
    /// Migration mode permits path-only assets, but never malformed or duplicate sidecars.
    pub fn scan_legacy(root: &AssetRoot) -> Result<Self, RegistryError> {
        if root.is_packed() {
            return Self::from_pack(root);
        }
        Self::scan_impl(root, true)
    }
    fn scan_impl(root: &AssetRoot, allow_missing: bool) -> Result<Self, RegistryError> {
        Self::scan_bounded(root, allow_missing, ScanLimits::default())
    }
    fn scan_bounded(
        root: &AssetRoot,
        allow_missing: bool,
        limits: ScanLimits,
    ) -> Result<Self, RegistryError> {
        let mut budget = ScanBudget::new(limits);
        let mut paths = Vec::new();
        walk(root, &mut paths, &mut budget)?;
        paths.sort();
        let mut result = Self::default();
        for path in paths {
            let data = match read_metadata_budgeted(root, &path, Some(&mut budget)) {
                Ok(data) => data,
                Err(RegistryError::MissingMetadata { .. }) if allow_missing => {
                    result.missing.push(path);
                    continue;
                }
                Err(e) => return Err(e),
            };
            if let Some(first) = result.by_id.insert(data.id, VirtualAssetPath::new(&path)?) {
                return Err(RegistryError::Duplicate {
                    id: data.id,
                    first: first.as_str().into(),
                    second: path,
                });
            }
            result.by_path.insert(path, data);
        }
        Ok(result)
    }
    fn from_pack(root: &AssetRoot) -> Result<Self, RegistryError> {
        let mut result = Self::default();
        for e in root.packed().expect("mapped root").entries() {
            result
                .by_id
                .insert(e.metadata.id, VirtualAssetPath::new(&e.path)?);
            result.by_path.insert(e.path.clone(), e.metadata.clone());
        }
        Ok(result)
    }
    pub fn len(&self) -> usize {
        self.by_id.len()
    }
    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }
    pub fn missing_metadata(&self) -> &[String] {
        &self.missing
    }
    /// Deterministic root-relative inventory; does not include legacy missing sidecars.
    pub fn registered_assets(&self) -> impl Iterator<Item = (&str, &AssetMetadata)> {
        self.by_path.iter().map(|(p, m)| (p.as_str(), m))
    }
    pub fn path(&self, id: AssetId) -> Option<&VirtualAssetPath> {
        self.by_id.get(&id)
    }
    pub fn metadata(
        &self,
        path: impl AsRef<Path>,
    ) -> Result<Option<&AssetMetadata>, RegistryError> {
        let path = VirtualAssetPath::new(path)?;
        Ok(self.by_path.get(path.as_str()))
    }
    /// Known IDs win over hints. An unknown ID can fall back to a registered hint.
    /// Legacy path-only references remain supported until explicitly migrated.
    pub fn resolve(
        &self,
        id: Option<AssetId>,
        hint: &str,
    ) -> Result<VirtualAssetPath, RegistryError> {
        if let Some(path) = id.and_then(|id| self.path(id)) {
            return Ok(path.clone());
        }
        let path = VirtualAssetPath::new(hint)?;
        if let Some(id) = id
            && !self.by_path.contains_key(path.as_str())
        {
            return Err(RegistryError::Unknown {
                id,
                hint: hint.into(),
            });
        }
        Ok(path)
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct MetadataOutcome {
    pub path: String,
    pub id: AssetId,
    pub created: bool,
}
/// Creates only missing sidecars. Existing bytes/IDs/settings are never rewritten.
pub fn create_metadata(
    root: &AssetRoot,
    requested: &[String],
) -> Result<Vec<MetadataOutcome>, RegistryError> {
    if root.is_captured() {
        return Err(invalid(
            "<captured asset root>",
            "create metadata before capturing immutable assets",
        ));
    }
    let registry = AssetRegistry::scan_legacy(root)?;
    let paths = if requested.is_empty() {
        let mut paths: Vec<_> = registry
            .by_path
            .keys()
            .cloned()
            .chain(registry.missing.iter().cloned())
            .collect();
        paths.sort();
        paths
    } else {
        let mut paths = Vec::new();
        for path in requested {
            let path = VirtualAssetPath::new(path)?;
            if path.as_str().starts_with("test/generated/")
                || path.as_str().split('/').any(|part| part.starts_with('.'))
            {
                return Err(invalid(
                    path.as_str(),
                    "excluded generated/hidden assets cannot receive registry metadata",
                ));
            }
            root.resolve(path.as_str())?;
            if importer(path.as_str()).is_none() {
                return Err(invalid(path.as_str(), "unsupported asset extension"));
            }
            paths.push(path.as_str().to_owned());
        }
        paths.sort();
        paths.dedup();
        paths
    };
    // Two importers may restore different sidecars for the same authored identity.
    // Serialize those claims and check the on-disk registry again inside the lock.
    let missing_prefab =
        |path: &String| importer(path) == Some("prefab") && !registry.by_path.contains_key(path);
    let prefab_lock = if paths.iter().any(missing_prefab) {
        let path = root.path().join(".ube-prefab-metadata.lock");
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&path)
            .map_err(|e| io_error(&path, e))?;
        file.try_lock().map_err(|e| {
            invalid(
                &path.to_string_lossy(),
                format!("could not lock prefab metadata for writing: {e}"),
            )
        })?;
        Some(file)
    } else {
        None
    };
    let registry = if prefab_lock.is_some() {
        AssetRegistry::scan_legacy(root)?
    } else {
        registry
    };
    let prefab_ids = authored_prefab_ids(root, &registry, &paths)?;
    let mut outcomes = Vec::new();
    for path in paths {
        if let Some(data) = registry.by_path.get(&path) {
            outcomes.push(MetadataOutcome {
                path,
                id: data.id,
                created: false,
            });
            continue;
        }
        let id = match prefab_ids.get(&path) {
            Some(id) => *id,
            None => AssetId::random()
                .map_err(|e| invalid(&path, format!("OS entropy unavailable: {e}")))?,
        };
        let data = AssetMetadata {
            id,
            importer: importer(&path).unwrap().into(),
            settings: BTreeMap::new(),
        };
        let mut bytes =
            serde_json::to_vec_pretty(&data).map_err(|e| invalid(&path, e.to_string()))?;
        bytes.push(b'\n');
        // Resolve the existing source to avoid writing a sidecar through a root escape.
        let source = root.resolve(&path)?;
        let target = source.with_file_name(format!(
            "{}.meta",
            source.file_name().unwrap().to_string_lossy()
        ));
        let mut file = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
        {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                let data = read_metadata(root, &path)?;
                outcomes.push(MetadataOutcome {
                    path,
                    id: data.id,
                    created: false,
                });
                continue;
            }
            Err(e) => return Err(io_error(&target, e)),
        };
        file.write_all(&bytes)
            .and_then(|_| file.sync_all())
            .map_err(|e| io_error(&target, e))?;
        outcomes.push(MetadataOutcome {
            path,
            id,
            created: true,
        });
    }
    // Also catches a concurrent writer accidentally copying an existing ID.
    AssetRegistry::scan_legacy(root)?;
    Ok(outcomes)
}

// New projects can register a placeholder before writing a prefab definition. A
// completed document already owns its identity, including references in other prefabs.
fn authored_prefab_ids(
    root: &AssetRoot,
    registry: &AssetRegistry,
    paths: &[String],
) -> Result<HashMap<String, AssetId>, RegistryError> {
    #[derive(Deserialize)]
    struct Header {
        id: Option<AssetId>,
    }
    let mut claimed = HashMap::new();
    let mut result = HashMap::new();
    for path in paths {
        if importer(path) != Some("prefab") || registry.by_path.contains_key(path) {
            continue;
        }
        let source = root.read_view(path, engine_scene::MAX_PREFAB_BYTES as u64)?;
        if source.iter().find(|byte| !byte.is_ascii_whitespace()) != Some(&b'{') {
            continue;
        }
        // Never mint a replacement ID while an authored JSON document is incomplete.
        let header: Header = serde_json::from_slice(&source)
            .map_err(|e| invalid(path, format!("cannot read authored prefab ID: {e}")))?;
        let Some(id) = header.id else { continue };
        if let Some(first) = registry
            .path(id)
            .map(|p| p.as_str())
            .or_else(|| claimed.insert(id, path.as_str()))
        {
            return Err(RegistryError::Duplicate {
                id,
                first: first.to_owned(),
                second: path.clone(),
            });
        }
        result.insert(path.clone(), id);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture {
        dir: PathBuf,
        root: AssetRoot,
    }
    impl Fixture {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!(
                "ube-meta-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir(&dir).unwrap();
            let dir = fs::canonicalize(dir).unwrap();
            let root = AssetRoot::select(Some(&dir), None, &dir, &dir).unwrap();
            Self { dir, root }
        }
        fn asset(&self, path: &str) {
            let path = self.dir.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, b"test content").unwrap();
        }
        fn meta_path(&self, path: &str) -> PathBuf {
            self.dir.join(sidecar(path))
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let temp = fs::canonicalize(std::env::temp_dir()).unwrap();
            if self.dir.parent() == Some(temp.as_path())
                && self
                    .dir
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("ube-meta-")
            {
                let _ = fs::remove_dir_all(&self.dir);
            }
        }
    }
    #[test]
    fn metadata_creation_preserves_existing_bytes_ids_and_settings() {
        let f = Fixture::new();
        f.asset("models/café.glb");
        f.asset("sounds/a.wav");
        f.asset("README.md");
        assert!(
            AssetRegistry::scan(&f.root)
                .unwrap_err()
                .to_string()
                .contains("new-meta")
        );
        let first = create_metadata(&f.root, &[]).unwrap();
        assert_eq!(first.len(), 2);
        assert!(first.iter().all(|x| x.created));
        let path = f.meta_path("models/café.glb");
        let mut meta = read_metadata(&f.root, "models/café.glb").unwrap();
        meta.settings.insert("scale".into(), serde_json::json!(0.5));
        let bytes = serde_json::to_vec_pretty(&meta).unwrap();
        fs::write(&path, &bytes).unwrap();
        let again = create_metadata(&f.root, &[]).unwrap();
        assert!(again.iter().all(|x| !x.created));
        assert_eq!(fs::read(path).unwrap(), bytes);
        let registry = AssetRegistry::scan(&f.root).unwrap();
        assert_eq!(registry.len(), 2);
        assert_eq!(
            registry
                .metadata("assets/models/café.glb")
                .unwrap()
                .unwrap()
                .id,
            meta.id
        );
    }
    #[test]
    fn metadata_recovers_authored_prefab_identity_and_preserves_placeholder_workflow() {
        let f = Fixture::new();
        let id = AssetId::random().unwrap();
        let payload =
            serde_json::to_vec(&serde_json::json!({"version":1,"id":id,"nodes":[]})).unwrap();
        fs::write(f.dir.join("ready.prefab.json"), &payload).unwrap();
        fs::write(f.dir.join("draft.prefab.json"), b"{}").unwrap();
        let outcomes = create_metadata(&f.root, &[]).unwrap();
        assert_eq!(outcomes.len(), 2);
        assert_eq!(read_metadata(&f.root, "ready.prefab.json").unwrap().id, id);
        assert_ne!(read_metadata(&f.root, "draft.prefab.json").unwrap().id, id);
        assert_eq!(fs::read(f.dir.join("ready.prefab.json")).unwrap(), payload);
        assert!(
            create_metadata(&f.root, &[])
                .unwrap()
                .iter()
                .all(|item| !item.created)
        );
    }

    #[test]
    fn invalid_authored_prefab_id_does_not_create_a_mismatched_sidecar() {
        let f = Fixture::new();
        fs::write(f.dir.join("invalid.prefab.json"), br#"{"id":"wrong"}"#).unwrap();
        assert!(
            create_metadata(&f.root, &[])
                .unwrap_err()
                .to_string()
                .contains("cannot read authored prefab ID")
        );
        assert!(!f.meta_path("invalid.prefab.json").exists());
    }

    #[test]
    fn interrupted_prefab_authoring_can_be_retried_with_the_original_identity() {
        let f = Fixture::new();
        let id = AssetId::random().unwrap();
        let source = f.dir.join("interrupted.prefab.json");
        fs::write(&source, format!(r#"{{"id":"{id}","nodes":["#)).unwrap();
        assert!(create_metadata(&f.root, &[]).is_err());
        assert!(!f.meta_path("interrupted.prefab.json").exists());
        fs::write(
            &source,
            serde_json::to_vec(&serde_json::json!({"id":id,"nodes":[]})).unwrap(),
        )
        .unwrap();
        assert_eq!(create_metadata(&f.root, &[]).unwrap()[0].id, id);
    }

    #[test]
    fn busy_prefab_identity_lock_preserves_files_and_allows_retry() {
        let f = Fixture::new();
        let id = AssetId::random().unwrap();
        let prefab = f.dir.join("ready.prefab.json");
        let source = serde_json::to_vec(&serde_json::json!({"id":id})).unwrap();
        fs::write(&prefab, &source).unwrap();
        let lock = fs::File::create(f.dir.join(".ube-prefab-metadata.lock")).unwrap();
        lock.try_lock().unwrap();
        let error = create_metadata(&f.root, &[]).unwrap_err();
        assert!(error.to_string().contains("could not lock prefab metadata"));
        assert!(!f.meta_path("ready.prefab.json").exists());
        assert_eq!(fs::read(&prefab).unwrap(), source);
        drop(lock);
        let ready = create_metadata(&f.root, &[]).unwrap();
        assert_eq!(ready.len(), 1);
        assert_eq!(ready[0].id, id);
    }

    #[test]
    fn duplicate_authored_prefabs_are_rejected_before_creating_sidecars() {
        let f = Fixture::new();
        let id = AssetId::random().unwrap();
        let payload = serde_json::to_vec(&serde_json::json!({"id":id})).unwrap();
        for path in ["first.prefab.json", "second.prefab.json"] {
            fs::write(f.dir.join(path), &payload).unwrap();
        }
        assert!(matches!(
            create_metadata(&f.root, &[]),
            Err(RegistryError::Duplicate { .. })
        ));
        assert!(!f.meta_path("first.prefab.json").exists());
        assert!(!f.meta_path("second.prefab.json").exists());
        create_metadata(&f.root, &["first.prefab.json".into()]).unwrap();
        assert!(matches!(
            create_metadata(&f.root, &["second.prefab.json".into()]),
            Err(RegistryError::Duplicate { .. })
        ));
        assert!(!f.meta_path("second.prefab.json").exists());
    }

    #[test]
    fn rename_with_sidecar_preserves_id_and_id_wins_over_stale_or_wrong_hint() {
        let f = Fixture::new();
        f.asset("models/a.glb");
        let id = create_metadata(&f.root, &[]).unwrap()[0].id;
        fs::rename(f.dir.join("models/a.glb"), f.dir.join("models/renamed.glb")).unwrap();
        fs::rename(
            f.meta_path("models/a.glb"),
            f.meta_path("models/renamed.glb"),
        )
        .unwrap();
        let registry = AssetRegistry::scan(&f.root).unwrap();
        assert_eq!(
            registry
                .resolve(Some(id), "models/no-longer-exists.glb")
                .unwrap()
                .as_str(),
            "models/renamed.glb"
        );
        assert_eq!(
            registry
                .resolve(Some(AssetId::random().unwrap()), "models/renamed.glb")
                .unwrap()
                .as_str(),
            "models/renamed.glb"
        );
        assert!(
            registry
                .resolve(Some(AssetId::random().unwrap()), "models/no-meta.glb")
                .unwrap_err()
                .to_string()
                .contains("new-meta")
        );
    }
    #[test]
    fn duplicate_ids_and_orphan_sidecars_are_actionable_errors() {
        let f = Fixture::new();
        f.asset("a.glb");
        f.asset("b.glb");
        create_metadata(&f.root, &[]).unwrap();
        fs::copy(f.meta_path("a.glb"), f.meta_path("b.glb")).unwrap();
        let error = AssetRegistry::scan(&f.root).unwrap_err().to_string();
        assert!(
            error.contains("duplicate asset ID")
                && error.contains("a.glb")
                && error.contains("b.glb")
        );
        assert!(create_metadata(&f.root, &[]).is_err());
        fs::remove_file(f.dir.join("b.glb")).unwrap();
        assert!(
            AssetRegistry::scan_legacy(&f.root)
                .unwrap_err()
                .to_string()
                .contains("orphan metadata")
        );
    }
    #[test]
    fn malformed_oversized_wrong_importer_and_zero_id_metadata_are_rejected() {
        let f = Fixture::new();
        f.asset("a.glb");
        create_metadata(&f.root, &[]).unwrap();
        let path = f.meta_path("a.glb");
        let good = fs::read(&path).unwrap();
        for change in ["importer", "id", "settings", "extra"] {
            let mut data: serde_json::Value = serde_json::from_slice(&good).unwrap();
            data[change] = match change {
                "importer" => serde_json::json!("audio"),
                "id" => serde_json::json!("00000000000000000000000000000000"),
                _ => serde_json::json!(false),
            };
            fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
            assert!(AssetRegistry::scan_legacy(&f.root).is_err());
        }
        fs::write(&path, b"{").unwrap();
        assert!(
            AssetRegistry::scan(&f.root)
                .unwrap_err()
                .to_string()
                .contains("invalid metadata")
        );
        fs::write(&path, vec![b' '; META_LIMIT as usize + 1]).unwrap();
        assert!(
            AssetRegistry::scan(&f.root)
                .unwrap_err()
                .to_string()
                .contains("read limit")
        );
    }
    #[test]
    fn explicit_paths_are_checked_and_generated_fixtures_are_excluded() {
        let f = Fixture::new();
        f.asset("a.glb");
        f.asset("test/generated/invalid.wav");
        f.asset("LICENSE.txt");
        assert!(create_metadata(&f.root, &["../a.glb".into()]).is_err());
        assert!(create_metadata(&f.root, &["LICENSE.txt".into()]).is_err());
        let rows = create_metadata(&f.root, &["assets/a.glb".into(), "a.glb".into()]).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(AssetRegistry::scan(&f.root).unwrap().len(), 1);
        f.asset("assets/ambiguous.glb");
        assert!(
            AssetRegistry::scan(&f.root)
                .unwrap_err()
                .to_string()
                .contains("reserved")
        );
    }
    #[test]
    fn scan_limits_cover_empty_depth_and_all_entries_before_retaining_inventory() {
        let f = Fixture::new();
        fs::create_dir_all(f.dir.join("a/b/c")).unwrap();
        let limits = ScanLimits {
            depth: 2,
            ..Default::default()
        };
        assert!(matches!(
            AssetRegistry::scan_bounded(&f.root, true, limits),
            Err(RegistryError::ScanLimit {
                resource: "directory depth",
                limit: 2,
                ..
            })
        ));
        let f = Fixture::new();
        f.asset(".hidden");
        f.asset("README.md");
        f.asset("unused.bin");
        for allow_missing in [false, true] {
            let limits = ScanLimits {
                entries: 2,
                ..Default::default()
            };
            assert!(matches!(
                AssetRegistry::scan_bounded(&f.root, allow_missing, limits),
                Err(RegistryError::ScanLimit {
                    resource: "directory entries",
                    limit: 2,
                    ..
                })
            ));
        }
        let limits = ScanLimits {
            entries: 3,
            ..Default::default()
        };
        assert!(
            AssetRegistry::scan_bounded(&f.root, false, limits)
                .unwrap()
                .is_empty()
        );
    }
    #[test]
    fn scan_path_and_metadata_budgets_have_exact_inclusive_boundaries() {
        let f = Fixture::new();
        f.asset("café.glb");
        create_metadata(&f.root, &[]).unwrap();
        let path_bytes = "café.glb".len() + "café.glb.meta".len();
        let metadata_bytes = fs::read(f.meta_path("café.glb")).unwrap().len();
        let limits = ScanLimits {
            path_bytes,
            metadata_bytes,
            ..Default::default()
        };
        assert_eq!(
            AssetRegistry::scan_bounded(&f.root, false, limits)
                .unwrap()
                .len(),
            1
        );
        assert!(matches!(
            AssetRegistry::scan_bounded(
                &f.root,
                true,
                ScanLimits {
                    path_bytes: path_bytes - 1,
                    ..limits
                }
            ),
            Err(RegistryError::ScanLimit {
                resource: "relative path UTF-8 bytes",
                ..
            })
        ));
        assert!(matches!(
            AssetRegistry::scan_bounded(
                &f.root,
                true,
                ScanLimits {
                    metadata_bytes: metadata_bytes - 1,
                    ..limits
                }
            ),
            Err(RegistryError::ScanLimit {
                resource: "metadata input bytes",
                ..
            })
        ));
        // Aggregate metadata, not just the largest sidecar, consumes the budget.
        f.asset("b.glb");
        create_metadata(&f.root, &[]).unwrap();
        assert!(matches!(
            AssetRegistry::scan_bounded(
                &f.root,
                false,
                ScanLimits {
                    metadata_bytes,
                    ..Default::default()
                }
            ),
            Err(RegistryError::ScanLimit {
                resource: "metadata input bytes",
                ..
            })
        ));
    }
    #[test]
    fn excluded_subtrees_are_not_walked_and_scan_failure_does_not_write_sidecars() {
        let f = Fixture::new();
        f.asset("test/generated/a/b/c/bad.wav");
        f.asset(".hidden/a/b/c/bad.wav");
        f.asset("real.glb");
        let limits = ScanLimits {
            depth: 1,
            ..Default::default()
        };
        assert_eq!(
            AssetRegistry::scan_bounded(&f.root, true, limits)
                .unwrap()
                .missing_metadata(),
            &["real.glb"]
        );
        assert!(!f.meta_path("real.glb").exists());
        assert!(matches!(
            AssetRegistry::scan_bounded(
                &f.root,
                true,
                ScanLimits {
                    entries: 0,
                    ..Default::default()
                }
            ),
            Err(RegistryError::ScanLimit {
                resource: "directory entries",
                ..
            })
        ));
        assert!(!f.meta_path("real.glb").exists());
    }
    #[cfg(windows)]
    #[test]
    fn scanning_rejects_junctions_instead_of_following_cycles_or_outside_content() {
        let f = Fixture::new();
        let outside = Fixture::new();
        outside.asset("secret.glb");
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(f.dir.join("alias"))
            .arg(&outside.dir)
            .status()
            .unwrap();
        assert!(status.success());
        assert!(
            AssetRegistry::scan_legacy(&f.root)
                .unwrap_err()
                .to_string()
                .contains("reparse")
        );
    }
}
