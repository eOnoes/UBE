//! Captured immutable input views for replay; original loose files are not locked.
use super::*;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    io::Write,
};
#[derive(Clone, Copy, Debug)]
pub struct AssetSnapshotLimits {
    pub max_entries: usize,
    pub max_bytes: u64,
}
impl Default for AssetSnapshotLimits {
    fn default() -> Self {
        Self {
            max_entries: 4096,
            max_bytes: 2 * 1024 * 1024 * 1024,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AssetSnapshotStats {
    pub files: usize,
    pub directories: usize,
    pub bytes: u64,
}
#[derive(Clone, Debug)]
pub struct PinnedAssetRoot {
    root: AssetRoot,
}
impl PinnedAssetRoot {
    pub fn root(&self) -> &AssetRoot {
        &self.root
    }
    pub fn fingerprint(&self) -> &str {
        self.root
            .snapshot
            .as_ref()
            .map_or("", |s| s.fingerprint.as_str())
    }
    pub fn stats(&self) -> AssetSnapshotStats {
        self.root
            .snapshot
            .as_ref()
            .map_or(AssetSnapshotStats::default(), |s| s.stats)
    }
    pub fn origin(&self) -> &Path {
        self.root
            .snapshot
            .as_ref()
            .map_or(self.root.path.as_path(), |s| s.origin.as_path())
    }
}
#[derive(Debug)]
pub(super) struct Captured {
    pub paths: BTreeSet<String>,
    fingerprint: String,
    stats: AssetSnapshotStats,
    origin: PathBuf,
    // Field order closes all file guards before deleting the owned private directory.
    _files: Vec<File>,
    _directory: Option<PrivateDirectory>,
}
#[derive(Debug)]
struct PrivateDirectory {
    path: PathBuf,
    base: PathBuf,
}
impl PrivateDirectory {
    fn new() -> Result<Self, AssetPathError> {
        let base = fs::canonicalize(std::env::temp_dir())
            .map_err(|source| access(PathBuf::from("<temporary directory>"), source))?;
        let id = crate::AssetId::random()
            .map_err(|e| access(base.clone(), io::Error::other(e.to_string())))?;
        let path = base.join(format!("ube-replay-root-{id}"));
        fs::create_dir(&path).map_err(|e| access(path.clone(), e))?;
        Ok(Self { path, base })
    }
}
impl Drop for PrivateDirectory {
    fn drop(&mut self) {
        let Ok(path) = fs::canonicalize(&self.path) else {
            return;
        };
        if path.parent() != Some(self.base.as_path())
            || !path
                .file_name()
                .is_some_and(|s| s.to_string_lossy().starts_with("ube-replay-root-"))
        {
            tracing::error!(path=%self.path.display(),"captured asset cleanup path guard rejected");
            return;
        }
        if let Err(error) = fs::remove_dir_all(&path) {
            tracing::warn!(path=%path.display(),%error,"captured asset cleanup failed");
        }
    }
}
fn access(path: PathBuf, source: io::Error) -> AssetPathError {
    AssetPathError::Access { path, source }
}
fn fail(path: &Path, reason: &'static str) -> AssetPathError {
    AssetPathError::Invalid {
        path: path.display().to_string(),
        reason,
    }
}
fn reparse(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        meta.file_type().is_symlink()
    }
}
impl AssetRoot {
    /// Capture before simulation starts or on a worker. This performs blocking I/O.
    /// The returned root and all its clones retain the captured view until dropped.
    pub fn pin_for_replay(
        &self,
        limits: AssetSnapshotLimits,
    ) -> Result<PinnedAssetRoot, AssetPathError> {
        if !(1..=65536).contains(&limits.max_entries)
            || !(1..=64 * 1024 * 1024 * 1024).contains(&limits.max_bytes)
        {
            return Err(fail(
                &self.path,
                "snapshot limits require1..65536entries/1byte..64GiB",
            ));
        }
        if let Some(snapshot) = &self.snapshot {
            if snapshot.stats.files + snapshot.stats.directories > limits.max_entries
                || snapshot.stats.bytes > limits.max_bytes
            {
                return Err(fail(
                    &self.path,
                    "existing snapshot exceeds requested limits",
                ));
            }
            return Ok(PinnedAssetRoot { root: self.clone() });
        }
        if let Some(pack) = &self.pack {
            let stats = AssetSnapshotStats {
                files: pack.entries().count(),
                directories: 0,
                bytes: pack.mapped_bytes(),
            };
            if stats.files > limits.max_entries || stats.bytes > limits.max_bytes {
                return Err(fail(&self.path, "packed snapshot exceeds limits"));
            }
            let mut root = self.clone();
            root.snapshot = Some(Arc::new(Captured {
                paths: pack.entries().map(|e| e.path.clone()).collect(),
                fingerprint: pack.snapshot_fingerprint(),
                stats,
                origin: self.path.clone(),
                _files: Vec::new(),
                _directory: None,
            }));
            return Ok(PinnedAssetRoot { root });
        }
        #[cfg(not(windows))]
        {
            return Err(fail(
                &self.path,
                "loose replay snapshots currently require Windows file sharing",
            ));
        }
        #[cfg(windows)]
        {
            let source = canonical_dir(&self.path)?;
            let directory = PrivateDirectory::new()?;
            let mut stats = AssetSnapshotStats {
                directories: 1,
                ..Default::default()
            };
            let mut pending = vec![(source.clone(), 0usize)];
            let mut files = Vec::<(String, File)>::new();
            while let Some((folder, depth)) = pending.pop() {
                if depth > 64 {
                    return Err(fail(&folder, "snapshot directory depth exceeds64"));
                }
                let mut entries = Vec::new();
                let remaining_entries = limits
                    .max_entries
                    .saturating_sub(stats.files + stats.directories);
                for entry in fs::read_dir(&folder).map_err(|e| access(folder.clone(), e))? {
                    if entries.len() >= remaining_entries {
                        return Err(fail(
                            &folder,
                            "snapshot entry limit reached during enumeration",
                        ));
                    }
                    entries.push(entry.map_err(|e| access(folder.clone(), e))?);
                }
                entries.sort_by_key(|e| e.file_name());
                for entry in entries {
                    let path = entry.path();
                    let meta = fs::symlink_metadata(&path).map_err(|e| access(path.clone(), e))?;
                    if reparse(&meta) {
                        return Err(fail(
                            &path,
                            "snapshot source reparse entries are unsupported",
                        ));
                    }
                    if stats.files + stats.directories >= limits.max_entries {
                        return Err(fail(&path, "snapshot entry limit reached"));
                    }
                    let relative = path
                        .strip_prefix(&source)
                        .map_err(|_| fail(&path, "snapshot source escaped root"))?;
                    let virtual_path = self.virtual_path(relative)?;
                    let name = relative
                        .to_str()
                        .ok_or_else(|| fail(&path, "snapshot paths must be UTF8"))?
                        .replace('\\', "/");
                    if virtual_path.as_str() != name {
                        return Err(fail(
                            &path,
                            "snapshot paths must be canonical portable names",
                        ));
                    }
                    let target = directory.path.join(relative);
                    if meta.is_dir() {
                        fs::create_dir(&target).map_err(|e| access(target.clone(), e))?;
                        stats.directories += 1;
                        pending.push((path, depth + 1));
                        continue;
                    }
                    if !meta.is_file() {
                        return Err(fail(
                            &path,
                            "snapshot sources must be regular files/directories",
                        ));
                    }
                    let remaining = limits.max_bytes.saturating_sub(stats.bytes);
                    if meta.len() > remaining {
                        return Err(fail(&path, "snapshot byte limit reached"));
                    }
                    let resolved = self.resolve(relative)?;
                    let mut input = File::open(&resolved)
                        .map_err(|e| access(resolved.clone(), e))?
                        .take(remaining + 1);
                    let mut output = OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&target)
                        .map_err(|e| access(target.clone(), e))?;
                    let copied =
                        io::copy(&mut input, &mut output).map_err(|e| access(target.clone(), e))?;
                    if copied > remaining {
                        return Err(fail(&path, "snapshot byte limit reached during copy"));
                    }
                    output.flush().map_err(|e| access(target.clone(), e))?;
                    drop(output);
                    use std::os::windows::fs::OpenOptionsExt;
                    let guard = OpenOptions::new()
                        .read(true)
                        .share_mode(1)
                        .open(&target)
                        .map_err(|e| access(target.clone(), e))?;
                    stats.bytes += copied;
                    stats.files += 1;
                    files.push((name, guard));
                }
            }
            files.sort_by(|a, b| a.0.cmp(&b.0));
            let mut hash = Sha256::new();
            hash.update(b"UBE loose captured root v1\0");
            let mut paths = BTreeSet::new();
            let mut guards = Vec::with_capacity(files.len());
            let mut bytes = [0; 64 * 1024];
            for (name, mut file) in files {
                hash.update((name.len() as u64).to_le_bytes());
                hash.update(name.as_bytes());
                hash.update(
                    file.metadata()
                        .map_err(|e| access(directory.path.join(&name), e))?
                        .len()
                        .to_le_bytes(),
                );
                loop {
                    let n = file
                        .read(&mut bytes)
                        .map_err(|e| access(directory.path.join(&name), e))?;
                    if n == 0 {
                        break;
                    }
                    hash.update(&bytes[..n]);
                }
                paths.insert(name);
                guards.push(file);
            }
            let captured = Captured {
                paths,
                fingerprint: format!("{:x}", hash.finalize()),
                stats,
                origin: self.path.clone(),
                _files: guards,
                _directory: Some(directory),
            };
            let root = AssetRoot {
                path: captured
                    ._directory
                    .as_ref()
                    .map_or_else(|| source.clone(), |d| d.path.clone()),
                source: self.source,
                legacy_warned: Arc::new(AtomicBool::new(false)),
                pack: None,
                snapshot: Some(Arc::new(captured)),
            };
            Ok(PinnedAssetRoot { root })
        }
    }
}
#[cfg(all(test, target_os = "windows"))]
mod tests;
