//! Deterministic, bounded source snapshots and verified single-object cook publication.
//! A cache key describes the exact bytes given to the producer, never a later filesystem read.
use crate::{AssetMetadata, AssetRegistry, AssetRoot, MaterialDocument};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};
mod policy;
pub use policy::{CacheMaintenanceReport, CookCachePolicy, inspect_cache, prune_cache};

const MAGIC: &[u8; 8] = b"UBECOOK\0";
const VERSION: u32 = 1;
const HEADER: usize = 24;
const MANIFEST_LIMIT: usize = 1024 * 1024;
pub const COOK_VERSION: &str = "ube-cook-1/image-0.25.10/intel_tex_2-0.5.0/mips-1";

#[derive(Clone, Copy, Debug)]
pub struct CookLimits {
    pub input_bytes: usize,
    pub file_bytes: usize,
    pub files: usize,
    pub path_bytes: usize,
    pub output_bytes: usize,
}
impl Default for CookLimits {
    fn default() -> Self {
        Self {
            input_bytes: 512 * 1024 * 1024,
            file_bytes: 256 * 1024 * 1024,
            files: 4096,
            path_bytes: 1024 * 1024,
            output_bytes: 512 * 1024 * 1024,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CookInput {
    pub path: String,
    pub bytes: usize,
    pub sha256: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CookRecipe {
    pub schema: u32,
    pub importer_version: String,
    pub source: String,
    pub options: serde_json::Value,
    pub inputs: Vec<CookInput>,
}
pub struct CookSnapshot {
    recipe: CookRecipe,
    key: String,
    files: BTreeMap<String, Vec<u8>>,
    uri_inputs: BTreeMap<(String, String), String>,
    limits: CookLimits,
}
pub fn content_hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
#[cfg(feature = "texture-cook")]
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct TextureCookOptions {
    pub format: crate::DdsFormat,
    pub color_space: crate::TextureColorSpace,
}
#[cfg(feature = "texture-cook")]
impl TextureCookOptions {
    pub fn from_settings(settings: serde_json::Value) -> Result<Self, String> {
        Self::resolve(settings, None)
    }
    pub fn for_source(
        settings: serde_json::Value,
        source: &[u8],
        limit: usize,
    ) -> Result<Self, String> {
        let dds = source
            .starts_with(b"DDS ")
            .then(|| crate::DdsTexture::parse(source, limit))
            .transpose()?;
        Self::resolve(settings, dds.as_ref())
    }
    fn resolve(
        settings: serde_json::Value,
        dds: Option<&crate::DdsTexture<'_>>,
    ) -> Result<Self, String> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Settings {
            format: Option<crate::DdsFormat>,
            color_space: Option<crate::TextureColorSpace>,
        }
        let s: Settings =
            serde_json::from_value(settings).map_err(|e| format!("invalid settings.cook: {e}"))?;
        let format = s
            .format
            .unwrap_or_else(|| dds.map_or(crate::DdsFormat::Bc7, |d| d.format));
        let color_space = s.color_space.unwrap_or(
            if matches!(format, crate::DdsFormat::Bc4 | crate::DdsFormat::Bc5) {
                crate::TextureColorSpace::Linear
            } else {
                dds.map_or(crate::TextureColorSpace::Srgb, |d| d.color_space)
            },
        );
        if matches!(format, crate::DdsFormat::Bc4 | crate::DdsFormat::Bc5)
            && color_space != crate::TextureColorSpace::Linear
        {
            return Err("BC4/BC5 require linear color space".into());
        }
        Ok(Self {
            format,
            color_space,
        })
    }
}
#[cfg(feature = "texture-cook")]
pub fn cook_texture(
    snapshot: &CookSnapshot,
    options: TextureCookOptions,
) -> Result<Vec<u8>, String> {
    let bytes = snapshot.source_bytes();
    let image = if bytes.starts_with(b"DDS ") {
        let dds = crate::DdsTexture::parse(bytes, snapshot.limits.output_bytes)?;
        if dds.format == options.format
            && dds.color_space == options.color_space
            && dds.levels.len() == (u32::BITS - dds.width.max(dds.height).leading_zeros()) as usize
        {
            return Ok(bytes.to_vec());
        }
        dds.to_rgba8(snapshot.limits.output_bytes)?
    } else {
        if bytes.len() > crate::image_decode::MAX_IMAGE_INPUT {
            return Err("source image input exceeds limit".into());
        }
        crate::image_decode::rgba8(bytes, None, snapshot.limits.output_bytes, false)?
    };
    crate::encode_dds(
        &image,
        options.format,
        options.color_space,
        snapshot.limits.output_bytes,
    )
}
fn canonical(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => serde_json::Value::Object(
            map.into_iter()
                .map(|(k, v)| (k, canonical(v)))
                .collect::<BTreeMap<_, _>>()
                .into_iter()
                .collect(),
        ),
        serde_json::Value::Array(values) => {
            serde_json::Value::Array(values.into_iter().map(canonical).collect())
        }
        value => value,
    }
}
fn push(pending: &mut Vec<String>, path: String, limit: usize) -> Result<(), String> {
    if pending.len() >= limit {
        return Err("cook dependency edge count limit exceeded".into());
    }
    pending.push(path);
    Ok(())
}
fn reference_key(reference: &crate::ResourceReference) -> String {
    format!(
        "asset:{}:{}",
        reference.id.map_or_else(|| "-".into(), |id| id.to_string()),
        reference.path
    )
}
fn read(path: &Path, limit: usize) -> Result<Vec<u8>, String> {
    let file = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if file.metadata().map_err(|e| e.to_string())?.len() > limit as u64 {
        return Err(format!("{} exceeds {limit} bytes", path.display()));
    }
    let mut bytes = Vec::new();
    file.take((limit as u64).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > limit {
        return Err(format!("{} exceeds {limit} bytes", path.display()));
    }
    Ok(bytes)
}
impl CookSnapshot {
    pub fn capture(
        root: &AssetRoot,
        registry: &AssetRegistry,
        source: &str,
        options: serde_json::Value,
        importer_version: &str,
        limits: CookLimits,
    ) -> Result<Self, String> {
        Self::capture_impl(
            root,
            registry,
            source,
            options,
            importer_version,
            limits,
            false,
        )
    }
    pub fn capture_selected_model(
        root: &AssetRoot,
        registry: &AssetRegistry,
        source: &str,
        options: serde_json::Value,
        version: &str,
        limits: CookLimits,
    ) -> Result<Self, String> {
        Self::capture_impl(root, registry, source, options, version, limits, true)
    }
    fn capture_impl(
        root: &AssetRoot,
        registry: &AssetRegistry,
        source: &str,
        options: serde_json::Value,
        importer_version: &str,
        limits: CookLimits,
        selected_only: bool,
    ) -> Result<Self, String> {
        if importer_version.is_empty() || importer_version.len() > 256 {
            return Err("invalid importer version".into());
        }
        if limits.input_bytes == 0
            || limits.file_bytes == 0
            || limits.files == 0
            || limits.output_bytes > 512 * 1024 * 1024
            || limits.input_bytes > 512 * 1024 * 1024
            || limits.file_bytes > 256 * 1024 * 1024
            || limits.files > 4096
            || limits.path_bytes > 1024 * 1024
        {
            return Err("invalid cook limits".into());
        }
        let source = root
            .virtual_path(source)
            .map_err(|e| e.to_string())?
            .as_str()
            .to_owned();
        if registry
            .metadata(&source)
            .map_err(|e| e.to_string())?
            .is_none()
        {
            return Err(format!("missing metadata for {source}"));
        }
        let mut files = BTreeMap::new();
        let mut uri_inputs = BTreeMap::new();
        let mut uri_bytes = 0usize;
        let mut pending = vec![source.clone()];
        let mut total = 0usize;
        let mut names = 0usize;
        while let Some(path) = pending.pop() {
            if files.contains_key(&path) {
                continue;
            }
            if files.len() >= limits.files {
                return Err("cook dependency file count limit exceeded".into());
            }
            names = names
                .checked_add(path.len())
                .ok_or("cook path size overflow")?;
            if names > limits.path_bytes {
                return Err("cook dependency path bytes exceed limit".into());
            }
            let resolved = root.resolve(&path).map_err(|e| e.to_string())?;
            let cap = limits
                .file_bytes
                .min(limits.input_bytes.saturating_sub(total))
                .min(
                    if path.ends_with(".meta")
                        || path.to_ascii_lowercase().ends_with(".material.json")
                    {
                        64 * 1024
                    } else {
                        usize::MAX
                    },
                );
            let bytes = read(&resolved, cap)?;
            total = total
                .checked_add(bytes.len())
                .ok_or("cook input size overflow")?;
            if let Some(asset) = path.strip_suffix(".meta") {
                let actual: AssetMetadata =
                    serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
                if Some(&actual) != registry.metadata(asset).map_err(|e| e.to_string())? {
                    return Err(format!(
                        "metadata changed during snapshot: {asset}; rescan and retry"
                    ));
                }
            } else if registry
                .metadata(&path)
                .map_err(|e| e.to_string())?
                .is_some()
            {
                push(&mut pending, format!("{path}.meta"), limits.files)?;
            }
            let lower = path.to_ascii_lowercase();
            if lower.ends_with(".gltf") || lower.ends_with(".glb") {
                let gltf = gltf::Gltf::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))?;
                let all_uris = gltf
                    .buffers()
                    .filter_map(|b| match b.source() {
                        gltf::buffer::Source::Uri(uri) => Some(uri),
                        _ => None,
                    })
                    .chain(gltf.images().filter_map(|i| match i.source() {
                        gltf::image::Source::Uri { uri, .. } => Some(uri),
                        _ => None,
                    }));
                let uris: Vec<_> = if selected_only {
                    crate::model_decode::selected_uris(&gltf)?
                } else {
                    all_uris.take(limits.files + 1).collect()
                };
                if uris.len() > limits.files {
                    return Err("cook URI edge count exceeds limit".into());
                }
                for uri in uris {
                    if let Some(dep) = root
                        .resolve_dependency(&resolved, uri)
                        .map_err(|e| e.to_string())?
                    {
                        let relative = dep
                            .strip_prefix(root.path())
                            .map_err(|e| e.to_string())?
                            .to_str()
                            .ok_or("dependency path is not UTF-8")?
                            .replace('\\', "/");
                        uri_bytes =
                            uri_bytes.saturating_add(path.len() + uri.len() + relative.len());
                        if uri_inputs.len() >= limits.files || uri_bytes > limits.path_bytes {
                            return Err("cook URI map limit exceeded".into());
                        }
                        uri_inputs.insert((path.clone(), uri.to_owned()), relative.clone());
                        push(&mut pending, relative, limits.files)?;
                    }
                }
            } else if lower.ends_with(".material.json") {
                let doc: MaterialDocument =
                    serde_json::from_slice(&bytes).map_err(|e| format!("{path}: {e}"))?;
                for texture in [
                    doc.base_color_texture,
                    doc.emissive_texture,
                    doc.normal_texture,
                    doc.metallic_roughness_texture,
                    doc.occlusion_texture,
                ]
                .into_iter()
                .flatten()
                {
                    root.virtual_path(&texture.asset.path)
                        .map_err(|e| e.to_string())?;
                    let target = registry
                        .resolve(texture.asset.id, &texture.asset.path)
                        .map_err(|e| e.to_string())?
                        .as_str()
                        .to_owned();
                    let key = reference_key(&texture.asset);
                    uri_bytes = uri_bytes.saturating_add(path.len() + key.len() + target.len());
                    if uri_inputs.len() >= limits.files || uri_bytes > limits.path_bytes {
                        return Err("cook material reference map exceeds limit".into());
                    }
                    uri_inputs.insert((path.clone(), key), target.clone());
                    push(&mut pending, target, limits.files)?;
                }
            }
            // Bound discovered edges before retaining another potentially huge dependency list.
            if pending.len() > limits.files {
                return Err("cook dependency edge count limit exceeded".into());
            }
            files.insert(path, bytes);
        }
        let recipe = CookRecipe {
            schema: VERSION,
            importer_version: importer_version.into(),
            source,
            options: canonical(options),
            inputs: files
                .iter()
                .map(|(path, bytes)| CookInput {
                    path: path.clone(),
                    bytes: bytes.len(),
                    sha256: content_hash(bytes),
                })
                .collect(),
        };
        let encoded = serde_json::to_vec(&recipe).map_err(|e| e.to_string())?;
        if encoded.len() > MANIFEST_LIMIT {
            return Err("cook recipe manifest exceeds limit".into());
        }
        let key = content_hash(&encoded);
        Ok(Self {
            recipe,
            key,
            files,
            uri_inputs,
            limits,
        })
    }
    pub fn key(&self) -> &str {
        &self.key
    }
    pub fn input_uri(&self, base: &str, uri: &str) -> Option<&[u8]> {
        self.uri_inputs
            .get(&(base.to_owned(), uri.to_owned()))
            .and_then(|p| self.input(p))
    }
    pub fn reference_path(&self, base: &str, reference: &crate::ResourceReference) -> Option<&str> {
        self.uri_inputs
            .get(&(base.to_owned(), reference_key(reference)))
            .map(String::as_str)
    }
    pub fn recipe(&self) -> &CookRecipe {
        &self.recipe
    }
    pub fn source_bytes(&self) -> &[u8] {
        self.files
            .get(&self.recipe.source)
            .map_or(&[], Vec::as_slice)
    }
    pub fn input(&self, path: &str) -> Option<&[u8]> {
        self.files.get(path).map(Vec::as_slice)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    recipe: CookRecipe,
    payload_bytes: usize,
    payload_sha256: String,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CacheStatus {
    Built,
    Hit,
    RebuiltCorrupt,
    RaceReused,
}
#[derive(Debug)]
pub struct CookOutput {
    pub bytes: Vec<u8>,
    pub path: PathBuf,
    pub status: CacheStatus,
    pub maintenance: CacheMaintenanceReport,
}

fn regular(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err("cache reparse entries are not supported".into());
                }
            }
            if !meta.is_file() || meta.file_type().is_symlink() {
                return Err("cache entry must be a regular file".into());
            }
            Ok(true)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}
fn decode(bytes: &[u8], snapshot: &CookSnapshot) -> Result<Vec<u8>, String> {
    if bytes.len() < HEADER || &bytes[..8] != MAGIC {
        return Err("bad cook object magic/header".into());
    }
    let word = |i| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    if word(8) != VERSION {
        return Err("unsupported cook object version".into());
    }
    let n = word(12) as usize;
    let size = u64::from_le_bytes(bytes[16..24].try_into().map_err(|_| "bad cook size")?);
    if n > MANIFEST_LIMIT || size > snapshot.limits.output_bytes as u64 {
        return Err("cook object size exceeds limit".into());
    }
    let end = HEADER.checked_add(n).ok_or("cook object overflow")?;
    let expected = end
        .checked_add(size as usize)
        .ok_or("cook object overflow")?;
    if bytes.len() != expected {
        return Err("truncated/trailing cook object bytes".into());
    }
    let manifest: Manifest =
        serde_json::from_slice(&bytes[HEADER..end]).map_err(|e| e.to_string())?;
    if manifest.recipe != snapshot.recipe
        || manifest.payload_bytes != size as usize
        || manifest.payload_sha256 != content_hash(&bytes[end..])
    {
        return Err("cook object recipe/size/hash mismatch".into());
    }
    Ok(bytes[end..].to_vec())
}
fn cached(path: &Path, snapshot: &CookSnapshot) -> Result<Option<Result<Vec<u8>, String>>, String> {
    if !regular(path)? {
        return Ok(None);
    }
    let limit = HEADER + MANIFEST_LIMIT + snapshot.limits.output_bytes;
    // Read/access errors are not corruption; never replace a file simply because access failed.
    let size = fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > limit as u64 {
        return Ok(Some(Err("cook object exceeds size limit".into())));
    }
    let bytes = read(path, limit)?;
    Ok(Some(decode(&bytes, snapshot)))
}
struct Temporary(PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
pub fn get_or_build(
    cache: &Path,
    snapshot: &CookSnapshot,
    build: impl FnOnce(&CookSnapshot) -> Result<Vec<u8>, String>,
) -> Result<CookOutput, String> {
    get_or_build_with_policy(cache, snapshot, &CookCachePolicy::default(), build)
}
/// Returns owned payload bytes. The cache pathname may be evicted after return;
/// consumers must use bytes rather than treating the disposable pathname as a lease.
pub fn get_or_build_with_policy(
    cache: &Path,
    snapshot: &CookSnapshot,
    policy: &CookCachePolicy,
    build: impl FnOnce(&CookSnapshot) -> Result<Vec<u8>, String>,
) -> Result<CookOutput, String> {
    policy.validate()?;
    let corrupt = {
        let lock = policy::CacheLock::acquire(cache)?;
        let path = lock.path.join(format!("{}.ubec", snapshot.key()));
        match cached(&path, snapshot)? {
            Some(Ok(bytes)) => {
                return finish_hit(&lock, policy, snapshot, path, bytes, CacheStatus::Hit);
            }
            Some(Err(_)) => true,
            None => false,
        }
    };
    // Expensive producers run outside the directory/publication lock.
    let bytes = build(snapshot)?;
    if bytes.len() > snapshot.limits.output_bytes {
        return Err("cooked payload exceeds output limit".into());
    }
    let manifest = serde_json::to_vec(&Manifest {
        recipe: snapshot.recipe.clone(),
        payload_bytes: bytes.len(),
        payload_sha256: content_hash(&bytes),
    })
    .map_err(|e| e.to_string())?;
    if manifest.len() > MANIFEST_LIMIT {
        return Err("cook object manifest exceeds limit".into());
    }
    let object_size = (HEADER + manifest.len() + bytes.len()) as u64;
    let lock = policy::CacheLock::acquire(cache)?;
    let path = lock.path.join(format!("{}.ubec", snapshot.key()));
    if let Some(Ok(winner)) = cached(&path, snapshot)? {
        if winner != bytes {
            return Err("non-deterministic cook output for identical recipe".into());
        }
        return finish_hit(
            &lock,
            policy,
            snapshot,
            path,
            winner,
            CacheStatus::RaceReused,
        );
    }
    let maintenance = policy::maintain(&lock, policy, Some((snapshot.key(), object_size)), true)?;
    require_quota(&maintenance)?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_nanos();
    let temp_path = lock
        .path
        .join(format!(".ube-cook-{}-{nonce}.tmp", std::process::id()));
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp_path)
        .map_err(|e| e.to_string())?;
    let temp = Temporary(temp_path);
    file.write_all(MAGIC)
        .and_then(|_| file.write_all(&VERSION.to_le_bytes()))
        .and_then(|_| file.write_all(&(manifest.len() as u32).to_le_bytes()))
        .and_then(|_| file.write_all(&(bytes.len() as u64).to_le_bytes()))
        .and_then(|_| file.write_all(&manifest))
        .and_then(|_| file.write_all(&bytes))
        .and_then(|_| file.sync_all())
        .map_err(|e| e.to_string())?;
    drop(file);
    if regular(&path)? {
        // Short-lived Windows scanner/reader handles can deny replacement well
        // beyond35ms. Keep the old object and atomic rename, but allow a bounded
        // cooperative retry window on the worker; persistent denials still fail.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let mut backoff = std::time::Duration::from_millis(5);
        loop {
            match fs::rename(&temp.0, &path) {
                Ok(()) => break,
                Err(e)
                    if cfg!(windows)
                        && matches!(e.raw_os_error(), Some(5 | 32 | 33))
                        && std::time::Instant::now() < deadline =>
                {
                    let remaining = deadline.saturating_duration_since(std::time::Instant::now());
                    std::thread::sleep(backoff.min(remaining));
                    backoff = (backoff * 2).min(std::time::Duration::from_millis(50));
                }
                Err(e) => return Err(format!("replace corrupt cook object: {e}")),
            }
        }
    } else if let Err(e) = fs::hard_link(&temp.0, &path) {
        if let Some(Ok(winner)) = cached(&path, snapshot)? {
            if winner != bytes {
                return Err("non-deterministic concurrent cook".into());
            }
            remove_publication_temp(&temp)?;
            return finish_hit(
                &lock,
                policy,
                snapshot,
                path,
                winner,
                CacheStatus::RaceReused,
            );
        }
        return Err(format!(
            "publish cook object (requires hard-link-capable cache): {e}"
        ));
    }
    remove_publication_temp(&temp)?;
    Ok(CookOutput {
        bytes,
        path,
        maintenance,
        status: if corrupt {
            CacheStatus::RebuiltCorrupt
        } else {
            CacheStatus::Built
        },
    })
}
fn require_quota(report: &CacheMaintenanceReport) -> Result<(), String> {
    if report.within_limits {
        Ok(())
    } else {
        Err(format!(
            "cook cache quota cannot be satisfied: bytes={}, objects={}, temporary_files={}, busy={}, unrecognized={}, unsafe={}",
            report.bytes_after,
            report.objects_after,
            report.temporary_files,
            report.busy_entries,
            report.unrecognized_objects,
            report.unsafe_entries
        ))
    }
}
fn finish_hit(
    lock: &policy::CacheLock,
    policy: &CookCachePolicy,
    snapshot: &CookSnapshot,
    path: PathBuf,
    bytes: Vec<u8>,
    status: CacheStatus,
) -> Result<CookOutput, String> {
    let size = fs::metadata(&path).map_err(|e| e.to_string())?.len();
    if size > policy.max_bytes {
        return Err("single cook object exceeds cache byte quota".into());
    }
    lock.touch(&path)?;
    let maintenance = policy::maintain(lock, policy, Some((snapshot.key(), size)), true)?;
    require_quota(&maintenance)?;
    Ok(CookOutput {
        bytes,
        path,
        status,
        maintenance,
    })
}
fn remove_publication_temp(temp: &Temporary) -> Result<(), String> {
    match fs::remove_file(&temp.0) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("cleanup publication temporary: {e}")),
    }
}

#[cfg(test)]
#[path = "cook_cache_tests.rs"]
mod tests;
