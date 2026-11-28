//! Filesystem asset-root selection and checked portable virtual paths.
use std::{
    ffi::OsStr,
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
use thiserror::Error;
mod snapshot;
pub use snapshot::{AssetSnapshotLimits, AssetSnapshotStats, PinnedAssetRoot};

#[derive(Debug, Error)]
pub enum AssetPathError {
    #[error("invalid virtual asset path {path:?}: {reason}")]
    Invalid { path: String, reason: &'static str },
    #[error("asset root {path} is unavailable: {source}")]
    Root {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to access asset {path}: {source}")]
    Access {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("asset {path} escapes asset root {root}")]
    Escape { path: PathBuf, root: PathBuf },
    #[error("asset {path} exceeds read limit {limit} bytes")]
    TooLarge { path: PathBuf, limit: u64 },
}
impl AssetPathError {
    pub fn is_not_found(&self) -> bool {
        match self {
            Self::Root { source, .. } | Self::Access { source, .. } => {
                source.kind() == io::ErrorKind::NotFound
            }
            _ => false,
        }
    }
}
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
pub struct VirtualAssetPath(String);
impl VirtualAssetPath {
    pub fn new(path: impl AsRef<Path>) -> Result<Self, AssetPathError> {
        normalize(path.as_ref()).map(|(path, _)| path)
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
fn invalid(path: &str, reason: &'static str) -> AssetPathError {
    AssetPathError::Invalid {
        path: path.into(),
        reason,
    }
}
fn portable(path: &Path) -> Result<String, AssetPathError> {
    let s = path
        .to_str()
        .ok_or_else(|| invalid(&path.display().to_string(), "virtual paths must be UTF-8"))?
        .replace('\\', "/");
    if s.is_empty() || s.starts_with('/') || s.contains(':') || s.chars().any(char::is_control) {
        return Err(invalid(
            &s,
            "expected a nonempty relative path, without drive/UNC/scheme/control characters",
        ));
    }
    Ok(s)
}
fn normalize(path: &Path) -> Result<(VirtualAssetPath, bool), AssetPathError> {
    let value = portable(path)?;
    let mut parts = Vec::new();
    for part in value.split('/') {
        if part == ".." {
            return Err(invalid(&value, "parent traversal is not allowed"));
        }
        if !part.is_empty() && part != "." {
            parts.push(part);
        }
    }
    let legacy = parts
        .first()
        .is_some_and(|p| p.eq_ignore_ascii_case("assets"));
    if legacy {
        parts.remove(0);
    }
    if parts.is_empty() {
        return Err(invalid(&value, "path must name an asset"));
    }
    Ok((VirtualAssetPath(parts.join("/")), legacy))
}
fn pack_candidate(path: &Path) -> Result<bool, AssetPathError> {
    // Distinguish a genuinely absent bundle from an existing dangling/reparse entry.
    match fs::symlink_metadata(path) {
        Err(source) if source.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(source) => {
            return Err(AssetPathError::Root {
                path: path.into(),
                source,
            });
        }
        Ok(_) => {}
    }
    let meta = fs::metadata(path).map_err(|source| AssetPathError::Root {
        path: path.into(),
        source,
    })?;
    if !meta.is_file() {
        return Err(AssetPathError::Root {
            path: path.into(),
            source: io::Error::new(
                io::ErrorKind::InvalidInput,
                "pack location is not a regular file",
            ),
        });
    }
    Ok(true)
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AssetRootSource {
    Explicit,
    Environment,
    Executable,
    Development,
}
#[derive(Clone, Debug)]
pub struct AssetRoot {
    path: PathBuf,
    source: AssetRootSource,
    legacy_warned: Arc<AtomicBool>,
    pack: Option<Arc<crate::pack::MappedPack>>,
    snapshot: Option<Arc<snapshot::Captured>>,
}
impl AssetRoot {
    pub fn discover(explicit: Option<&Path>) -> Result<Self, AssetPathError> {
        let cwd = std::env::current_dir().map_err(|source| AssetPathError::Root {
            path: PathBuf::from("<current directory>"),
            source,
        })?;
        let exe = std::env::current_exe().map_err(|source| AssetPathError::Root {
            path: PathBuf::from("<executable>"),
            source,
        })?;
        Self::select(
            explicit,
            std::env::var_os("UBE_ASSET_ROOT").as_deref(),
            exe.parent().unwrap_or(&cwd),
            &cwd,
        )
    }
    /// Injectable selection inputs keep precedence tests independent of process-global state.
    pub fn select(
        explicit: Option<&Path>,
        environment: Option<&OsStr>,
        exe_dir: &Path,
        cwd: &Path,
    ) -> Result<Self, AssetPathError> {
        let (path, source, allow_missing) = if let Some(path) = explicit {
            (path.to_path_buf(), AssetRootSource::Explicit, false)
        } else if let Some(path) = environment {
            (PathBuf::from(path), AssetRootSource::Environment, false)
        } else if pack_candidate(&exe_dir.join("assets.pak"))? {
            (
                exe_dir.join("assets.pak"),
                AssetRootSource::Executable,
                false,
            )
        } else if exe_dir.join("assets").is_dir() {
            (exe_dir.join("assets"), AssetRootSource::Executable, false)
        } else if pack_candidate(&cwd.join("assets.pak"))? {
            (cwd.join("assets.pak"), AssetRootSource::Development, false)
        } else {
            (cwd.join("assets"), AssetRootSource::Development, true)
        };
        if path.as_os_str().is_empty() {
            return Err(invalid("", "asset root must not be empty"));
        }
        let path = if path.is_absolute() {
            path
        } else {
            cwd.join(path)
        };
        if path.is_file() {
            let canonical = fs::canonicalize(&path).map_err(|source| AssetPathError::Root {
                path: path.clone(),
                source,
            })?;
            let pack = crate::pack::MappedPack::open(&canonical).map_err(|details| {
                AssetPathError::Root {
                    path: canonical.clone(),
                    source: io::Error::new(io::ErrorKind::InvalidData, details),
                }
            })?;
            return Ok(Self {
                path: canonical,
                source,
                legacy_warned: Arc::new(AtomicBool::new(false)),
                pack: Some(Arc::new(pack)),
                snapshot: None,
            });
        }
        let path = match canonical_dir(&path) {
            Ok(p) => p,
            Err(e) if allow_missing && e.is_not_found() => path,
            Err(e) => return Err(e),
        };
        Ok(Self {
            path,
            source,
            legacy_warned: Arc::new(AtomicBool::new(false)),
            pack: None,
            snapshot: None,
        })
    }
    pub fn is_captured(&self) -> bool {
        self.snapshot.is_some()
    }
    pub fn is_packed(&self) -> bool {
        self.pack.is_some()
    }
    pub fn mapped_bytes(&self) -> u64 {
        self.pack.as_ref().map_or(0, |p| p.mapped_bytes())
    }
    pub(crate) fn packed(&self) -> Option<&crate::pack::MappedPack> {
        self.pack.as_deref()
    }
    pub fn resource_kind(
        &self,
        path: impl AsRef<Path>,
    ) -> Result<Option<crate::pack::PackKind>, AssetPathError> {
        let path = self.virtual_path(path)?;
        Ok(self
            .pack
            .as_ref()
            .and_then(|p| p.entry_path(path.as_str()))
            .map(|e| e.kind))
    }
    pub fn read_view(
        &self,
        path: impl AsRef<Path>,
        limit: u64,
    ) -> Result<AssetBytes, AssetPathError> {
        let virtual_path = self.virtual_path(path)?;
        if let Some(pack) = &self.pack {
            if pack.entry_path(virtual_path.as_str()).is_none() {
                return Err(AssetPathError::Access {
                    path: self.path.join(virtual_path.as_str()),
                    source: io::Error::new(io::ErrorKind::NotFound, "asset missing from pack"),
                });
            }
            if pack
                .entry_path(virtual_path.as_str())
                .is_some_and(|e| e.size > limit)
            {
                return Err(AssetPathError::TooLarge {
                    path: self.path.join(virtual_path.as_str()),
                    limit,
                });
            }
            return pack
                .read(virtual_path.as_str(), limit)
                .map(AssetBytes::Packed)
                .map_err(|details| AssetPathError::Access {
                    path: self.path.join(virtual_path.as_str()),
                    source: io::Error::new(io::ErrorKind::InvalidData, details),
                });
        }
        self.read_loose(virtual_path.as_str(), limit)
            .map(AssetBytes::Loose)
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn source(&self) -> AssetRootSource {
        self.source
    }
    pub fn virtual_path(&self, path: impl AsRef<Path>) -> Result<VirtualAssetPath, AssetPathError> {
        let (virtual_path, legacy) = normalize(path.as_ref())?;
        if legacy && !self.legacy_warned.swap(true, Ordering::Relaxed) {
            tracing::warn!(root=%self.path.display(),"legacy assets/ prefix is deprecated; use root-relative virtual paths");
        }
        Ok(virtual_path)
    }
    pub fn resolve(&self, path: impl AsRef<Path>) -> Result<PathBuf, AssetPathError> {
        let virtual_path = self.virtual_path(path)?;
        if self.is_packed() {
            return Err(invalid(
                virtual_path.as_str(),
                "packed assets have no loose filesystem path; read through the asset root",
            ));
        }
        if self
            .snapshot
            .as_ref()
            .is_some_and(|s| !s.paths.contains(virtual_path.as_str()))
        {
            return Err(AssetPathError::Access {
                path: self.path.join(virtual_path.as_str()),
                source: io::Error::new(
                    io::ErrorKind::NotFound,
                    "asset absent from captured snapshot",
                ),
            });
        }
        let root = canonical_dir(&self.path)?;
        let candidate = root.join(virtual_path.as_str());
        let resolved = fs::canonicalize(&candidate).map_err(|source| AssetPathError::Access {
            path: candidate,
            source,
        })?;
        if !resolved.starts_with(&root) {
            return Err(AssetPathError::Escape {
                path: resolved,
                root,
            });
        }
        if !resolved.is_file() {
            return Err(AssetPathError::Access {
                path: resolved,
                source: io::Error::new(io::ErrorKind::InvalidInput, "asset is not a file"),
            });
        }
        Ok(resolved)
    }
    pub fn read_limited(
        &self,
        path: impl AsRef<Path>,
        limit: u64,
    ) -> Result<Vec<u8>, AssetPathError> {
        self.read_view(path, limit).map(AssetBytes::into_vec)
    }
    fn read_loose(&self, path: impl AsRef<Path>, limit: u64) -> Result<Vec<u8>, AssetPathError> {
        let path = self.resolve(path)?;
        let file = fs::File::open(&path).map_err(|source| AssetPathError::Access {
            path: path.clone(),
            source,
        })?;
        let mut data = Vec::new();
        file.take(limit.saturating_add(1))
            .read_to_end(&mut data)
            .map_err(|source| AssetPathError::Access {
                path: path.clone(),
                source,
            })?;
        if data.len() as u64 > limit {
            return Err(AssetPathError::TooLarge { path, limit });
        }
        Ok(data)
    }
    /// glTF dependencies may move to a sibling directory, but must remain inside root.
    pub fn resolve_dependency(
        &self,
        model: &Path,
        uri: &str,
    ) -> Result<Option<PathBuf>, AssetPathError> {
        if uri.starts_with("data:") {
            return Ok(None);
        }
        if self.is_packed() {
            return Err(invalid(
                uri,
                "packed resources have embedded dependencies; loose dependency resolution is unavailable",
            ));
        }
        let decoded =
            urlencoding::decode(uri).map_err(|_| invalid(uri, "invalid UTF-8 percent encoding"))?;
        let relative = portable(Path::new(decoded.as_ref()))?;
        let root = canonical_dir(&self.path)?;
        let model = fs::canonicalize(model).map_err(|source| AssetPathError::Access {
            path: model.into(),
            source,
        })?;
        let parent = model
            .parent()
            .unwrap_or(&model)
            .strip_prefix(&root)
            .map_err(|_| AssetPathError::Escape {
                path: model.clone(),
                root: root.clone(),
            })?;
        let mut joined = parent.to_path_buf();
        for part in relative.split('/') {
            match part {
                "" | "." => {}
                ".." => {
                    if !joined.pop() {
                        return Err(invalid(uri, "dependency escapes asset root"));
                    }
                }
                _ => joined.push(part),
            }
        }
        if let Some(snapshot) = &self.snapshot {
            let dependency = joined
                .to_str()
                .ok_or_else(|| invalid(uri, "snapshot dependency must be UTF8"))?
                .replace('\\', "/");
            let model_name = model
                .strip_prefix(&root)
                .map_err(|_| invalid(uri, "snapshot model escaped root"))?
                .to_str()
                .ok_or_else(|| invalid(uri, "snapshot model must be UTF8"))?
                .replace('\\', "/");
            if !snapshot.paths.contains(&dependency) || !snapshot.paths.contains(&model_name) {
                return Err(AssetPathError::Access {
                    path: root.join(&joined),
                    source: io::Error::new(
                        io::ErrorKind::NotFound,
                        "dependency absent from captured snapshot",
                    ),
                });
            }
        }
        // Already normalized and relative: do not reinterpret a real child directory named assets.
        let candidate = root.join(&joined);
        let resolved = fs::canonicalize(&candidate).map_err(|source| AssetPathError::Access {
            path: candidate,
            source,
        })?;
        if !resolved.starts_with(&root) {
            return Err(AssetPathError::Escape {
                path: resolved,
                root,
            });
        }
        Ok(Some(resolved))
    }
}
fn canonical_dir(path: &Path) -> Result<PathBuf, AssetPathError> {
    let canonical = fs::canonicalize(path).map_err(|source| AssetPathError::Root {
        path: path.into(),
        source,
    })?;
    if !canonical.is_dir() {
        return Err(AssetPathError::Root {
            path: path.into(),
            source: io::Error::new(io::ErrorKind::InvalidInput, "root is not a directory"),
        });
    }
    Ok(canonical)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!(
                "ube-root-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir(&p).unwrap();
            Self(fs::canonicalize(p).unwrap())
        }
        fn dir(&self, name: &str) -> PathBuf {
            let p = self.0.join(name);
            fs::create_dir_all(&p).unwrap();
            p
        }
        fn root(&self) -> AssetRoot {
            let p = self.dir("assets");
            AssetRoot::select(Some(&p), None, &self.0, &self.0).unwrap()
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let temp = fs::canonicalize(std::env::temp_dir()).unwrap();
            if self.0.parent() == Some(temp.as_path())
                && self
                    .0
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("ube-root-")
            {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
    }
    #[test]
    fn precedence_and_invalid_explicit_selections_are_deterministic() {
        let f = Fixture::new();
        let explicit = f.dir("chosen");
        let env = f.dir("env");
        let exe = f.dir("bin");
        f.dir("bin/assets");
        let cwd = f.dir("work");
        f.dir("work/assets");
        let select = |a, b| AssetRoot::select(a, b, &exe, &cwd).unwrap();
        assert_eq!(
            select(Some(explicit.as_path()), Some(env.as_os_str())).source(),
            AssetRootSource::Explicit
        );
        assert_eq!(
            select(None, Some(env.as_os_str())).path(),
            fs::canonicalize(&env).unwrap()
        );
        assert_eq!(select(None, None).source(), AssetRootSource::Executable);
        assert_eq!(
            AssetRoot::select(None, None, &f.dir("empty-bin"), &cwd)
                .unwrap()
                .source(),
            AssetRootSource::Development
        );
        assert!(
            AssetRoot::select(
                Some(&f.0.join("missing")),
                Some(OsStr::new("env")),
                &exe,
                &cwd
            )
            .is_err()
        );
        assert!(AssetRoot::select(None, Some(OsStr::new("")), &exe, &cwd).is_err());
        fs::write(f.0.join("file"), b"x").unwrap();
        assert!(AssetRoot::select(Some(&f.0.join("file")), None, &exe, &cwd).is_err());
    }
    #[test]
    fn portable_aliases_unicode_and_invalid_virtual_paths() {
        assert_eq!(
            VirtualAssetPath::new("assets\\models\\café.glb")
                .unwrap()
                .as_str(),
            "models/café.glb"
        );
        assert_eq!(
            VirtualAssetPath::new("./models//box.glb").unwrap().as_str(),
            "models/box.glb"
        );
        for path in [
            "",
            "assets",
            "../outside",
            "models/../outside",
            "/absolute",
            "C:/file",
            "C:file",
            "\\\\server/share",
            "file:///x",
            "a\0b",
        ] {
            assert!(VirtualAssetPath::new(path).is_err(), "{path:?}");
        }
    }
    #[test]
    fn canonical_resolution_legacy_warning_state_and_bounded_reads() {
        let f = Fixture::new();
        let root = f.root();
        fs::create_dir(root.path().join("models")).unwrap();
        fs::write(root.path().join("models/a.bin"), b"hello").unwrap();
        let normal = root.resolve("models/a.bin").unwrap();
        assert!(!root.legacy_warned.load(Ordering::Relaxed));
        assert_eq!(normal, root.resolve("assets/models/a.bin").unwrap());
        assert!(root.clone().legacy_warned.load(Ordering::Relaxed));
        assert_eq!(root.read_limited("models/a.bin", 5).unwrap(), b"hello");
        assert!(matches!(
            root.read_limited("models/a.bin", 4),
            Err(AssetPathError::TooLarge { .. })
        ));
        assert!(root.resolve("models/missing").unwrap_err().is_not_found());
        assert!(root.resolve("../outside").is_err());
    }
    #[test]
    fn missing_automatic_root_is_deferred_until_an_asset_is_used() {
        let f = Fixture::new();
        let cwd = f.dir("no-assets");
        let root = AssetRoot::select(None, None, &f.dir("bin"), &cwd).unwrap();
        assert!(!root.path().exists());
        assert!(root.resolve("model.glb").unwrap_err().is_not_found());
    }
    #[test]
    fn dependency_uris_allow_safe_siblings_and_block_encoded_escape_and_schemes() {
        let f = Fixture::new();
        let root = f.root();
        fs::create_dir(root.path().join("models")).unwrap();
        fs::create_dir(root.path().join("textures")).unwrap();
        let model = root.path().join("models/a.gltf");
        fs::write(&model, b"x").unwrap();
        let image = root.path().join("textures/café image.bin");
        fs::write(&image, b"abcd").unwrap();
        assert_eq!(
            root.resolve_dependency(&model, "../textures/caf%C3%A9%20image.bin")
                .unwrap(),
            Some(fs::canonicalize(image).unwrap())
        );
        assert!(
            root.resolve_dependency(&model, "data:application/octet-stream;base64,AA==")
                .unwrap()
                .is_none()
        );
        for uri in [
            "../../outside",
            "%2e%2e/%2e%2e/outside",
            "%2Foutside",
            "C%3A/outside",
            "file:///C:/outside",
            "https://example.com/a",
            "%FF",
        ] {
            assert!(root.resolve_dependency(&model, uri).is_err(), "{uri}");
        }
    }
    #[cfg(windows)]
    #[test]
    fn windows_junction_escape_is_rejected_for_primary_and_dependency_paths() {
        let f = Fixture::new();
        let root = f.root();
        let outside = f.dir("outside");
        fs::write(outside.join("secret.bin"), b"outside").unwrap();
        let link = root.path().join("alias");
        let result = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert!(matches!(
            root.resolve("alias/secret.bin"),
            Err(AssetPathError::Escape { .. })
        ));
        let model = root.path().join("a.gltf");
        fs::write(&model, b"x").unwrap();
        assert!(matches!(
            root.resolve_dependency(&model, "alias/secret.bin"),
            Err(AssetPathError::Escape { .. })
        ));
    }
    #[test]
    fn import_preflights_external_uris_and_invalid_utf8_without_panicking() {
        let f = Fixture::new();
        let root = f.root();
        fs::create_dir(root.path().join("models")).unwrap();
        for (kind, uri) in [
            ("buffers", "../../outside.bin"),
            ("images", "../../outside.png"),
            ("buffers", "%FF"),
        ] {
            // Keep the selected geometry real: unused URIs are deliberately not read.
            let sample = fs::read(
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models/BoxTextured.glb"),
            )
            .unwrap();
            let json_len = u32::from_le_bytes(sample[12..16].try_into().unwrap()) as usize;
            let mut document: serde_json::Value =
                serde_json::from_slice(&sample[20..20 + json_len]).unwrap();
            let bin = 20 + json_len;
            let bin_len = u32::from_le_bytes(sample[bin..bin + 4].try_into().unwrap()) as usize;
            fs::write(
                root.path().join("models/data.bin"),
                &sample[bin + 8..bin + 8 + bin_len],
            )
            .unwrap();
            document["buffers"][0]["uri"] =
                serde_json::json!(if kind == "buffers" { uri } else { "data.bin" });
            if kind == "images" {
                document["images"][0] = serde_json::json!({"uri": uri});
            }
            let model = root.path().join("models/bad.gltf");
            fs::write(&model, serde_json::to_vec(&document).unwrap()).unwrap();
            let error = crate::load_static_gltf_from_root(&root, "models/bad.gltf").unwrap_err();
            assert!(
                !matches!(error, crate::AssetError::Import { .. }),
                "{error}"
            );
            if uri == "%FF" {
                assert!(
                    crate::load_static_gltf(&model)
                        .unwrap_err()
                        .to_string()
                        .contains("UTF-8")
                );
            }
        }
    }
}

/// An owned loose buffer or a shared, verified immutable mapped blob view.
#[derive(Debug)]
pub enum AssetBytes {
    Loose(Vec<u8>),
    Packed(crate::pack::PackBytes),
}
impl AssetBytes {
    /// Full retained allocation/map, including capacity outside the visible blob.
    pub fn retained_bytes(&self) -> usize {
        match self {
            Self::Loose(b) => b.capacity() + size_of::<Self>(),
            Self::Packed(b) => b.retained_bytes() + size_of::<Self>(),
        }
    }
    pub fn into_vec(self) -> Vec<u8> {
        match self {
            Self::Loose(b) => b,
            Self::Packed(b) => b.to_vec(),
        }
    }
}
impl std::ops::Deref for AssetBytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Self::Loose(b) => b,
            Self::Packed(b) => b,
        }
    }
}
impl AsRef<[u8]> for AssetBytes {
    fn as_ref(&self) -> &[u8] {
        self
    }
}
