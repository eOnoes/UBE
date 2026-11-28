//! Bounded, flat, cooperative cache maintenance; never recursively removes data.
use super::*;
use std::{
    fs::File,
    time::{Duration, Instant, SystemTime},
};

#[derive(Clone, Debug, Serialize)]
pub struct CookCachePolicy {
    pub max_bytes: u64,
    pub max_entries: usize,
    pub max_idle_age: Option<Duration>,
}
impl Default for CookCachePolicy {
    fn default() -> Self {
        Self {
            max_bytes: 4 * 1024 * 1024 * 1024,
            max_entries: 4096,
            max_idle_age: Some(Duration::from_secs(30 * 24 * 60 * 60)),
        }
    }
}
impl CookCachePolicy {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(1..=64 * 1024 * 1024 * 1024).contains(&self.max_bytes)
            || !(1..=65536).contains(&self.max_entries)
            || self
                .max_idle_age
                .is_some_and(|age| age > Duration::from_secs(3650 * 24 * 60 * 60))
        {
            return Err(
                "cache quota requires 1..=64 GiB, 1..=65536 entries and idle age <=3650 days",
            );
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Default, Serialize)]
pub struct CacheMaintenanceReport {
    pub exists: bool,
    pub objects_before: usize,
    pub objects_after: usize,
    pub bytes_before: u64,
    /// Steady published objects plus recognized remaining orphan temporaries.
    pub bytes_after: u64,
    pub temporary_files: usize,
    pub temporary_bytes: u64,
    pub evicted_objects: usize,
    pub evicted_bytes: u64,
    pub reclaimed_temporaries: usize,
    pub reclaimed_temporary_bytes: u64,
    pub foreign_entries: usize,
    pub unsafe_entries: usize,
    pub unrecognized_objects: usize,
    pub busy_entries: usize,
    pub within_limits: bool,
}
pub(super) struct CacheLock {
    pub path: PathBuf,
    _lock: File,
    // Deny root rename and replacement while absolute child operations are in flight.
    #[cfg(windows)]
    _directory: File,
}
impl CacheLock {
    pub fn acquire(cache: &Path) -> Result<Self, String> {
        fs::create_dir_all(cache).map_err(|e| format!("create cook cache: {e}"))?;
        let original = fs::symlink_metadata(cache).map_err(|e| e.to_string())?;
        if !original.is_dir() || unsafe_metadata(&original) {
            return Err("cache root must be a non-reparse directory".into());
        }
        let path = fs::canonicalize(cache).map_err(|e| e.to_string())?;
        #[cfg(windows)]
        let directory = {
            use std::os::windows::fs::OpenOptionsExt;
            let file = fs::OpenOptions::new()
                .read(true)
                .share_mode(1 | 2)
                .custom_flags(0x0200_0000 | 0x0020_0000)
                .open(&path)
                .map_err(|e| format!("open cache directory lease: {e}"))?;
            if unsafe_metadata(&file.metadata().map_err(|e| e.to_string())?) {
                return Err("cache root reparse entry rejected".into());
            }
            file
        };
        let lock_path = path.join(".ube-cook.lock");
        regular(&lock_path)?;
        let mut options = fs::OpenOptions::new();
        options.read(true).write(true).create(true).truncate(false);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(1 | 2);
        }
        let file = options
            .open(&lock_path)
            .map_err(|e| format!("open cache publication lock: {e}"))?;
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match file.try_lock() {
                Ok(()) => break,
                Err(std::fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(5))
                }
                Err(e) => return Err(format!("cache publication lock: {e}")),
            }
        }
        Ok(Self {
            path,
            _lock: file,
            #[cfg(windows)]
            _directory: directory,
        })
    }
    pub fn touch(&self, path: &Path) -> Result<(), String> {
        self.child(path)?;
        regular(path)?;
        let mut options = fs::OpenOptions::new();
        options.write(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.access_mode(0x100).custom_flags(0x0020_0000);
        }
        options
            .open(path)
            .and_then(|file| file.set_modified(SystemTime::now()))
            .map_err(|e| format!("update cache recency: {e}"))
    }
    fn child(&self, path: &Path) -> Result<(), String> {
        if path.parent() != Some(self.path.as_path()) || !path.is_absolute() {
            return Err("cache operation escaped the anchored flat cache directory".into());
        }
        Ok(())
    }
    fn remove(&self, path: &Path) -> Result<(), String> {
        self.child(path)?;
        regular(path)?;
        fs::remove_file(path).map_err(|e| format!("remove cache entry {}: {e}", path.display()))
    }
}
fn unsafe_metadata(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}
fn key(name: &str) -> Option<&str> {
    let key = name.strip_suffix(".ubec")?;
    (key.len() == 64
        && key
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)))
    .then_some(key)
}
fn temporary(name: &str) -> bool {
    let Some(text) = name
        .strip_prefix(".ube-cook-")
        .and_then(|s| s.strip_suffix(".tmp"))
    else {
        return false;
    };
    let Some((pid, nonce)) = text.split_once('-') else {
        return false;
    };
    name.len() <= 128
        && !pid.is_empty()
        && !nonce.is_empty()
        && pid.bytes().all(|b| b.is_ascii_digit())
        && nonce.bytes().all(|b| b.is_ascii_digit())
}
struct Object {
    path: PathBuf,
    key: String,
    bytes: u64,
    modified: SystemTime,
}
struct Inventory {
    objects: Vec<Object>,
    temps: Vec<(PathBuf, u64)>,
    report: CacheMaintenanceReport,
}
fn inventory(lock: &CacheLock) -> Result<Inventory, String> {
    let mut result = Inventory {
        objects: Vec::new(),
        temps: Vec::new(),
        report: CacheMaintenanceReport {
            exists: true,
            ..Default::default()
        },
    };
    for (n, entry) in fs::read_dir(&lock.path)
        .map_err(|e| e.to_string())?
        .enumerate()
    {
        if n >= 131072 {
            return Err(
                "cache inventory exceeds 131072 directory entries; no maintenance deletion started"
                    .into(),
            );
        }
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            result.report.foreign_entries += 1;
            continue;
        };
        if name == ".ube-cook.lock" {
            continue;
        }
        let object = key(name);
        let temp = temporary(name);
        if object.is_none() && !temp {
            result.report.foreign_entries += 1;
            continue;
        }
        let meta = fs::symlink_metadata(entry.path()).map_err(|e| e.to_string())?;
        if !meta.is_file() || unsafe_metadata(&meta) {
            result.report.unsafe_entries += 1;
            continue;
        }
        result.report.bytes_before = result
            .report
            .bytes_before
            .checked_add(meta.len())
            .ok_or("cache byte total overflow")?;
        if let Some(key) = object {
            result.objects.push(Object {
                path: entry.path(),
                key: key.into(),
                bytes: meta.len(),
                modified: meta.modified().map_err(|e| e.to_string())?,
            });
        } else {
            result.temps.push((entry.path(), meta.len()));
        }
    }
    result.report.objects_before = result.objects.len();
    result.report.objects_after = result.objects.len();
    result.report.bytes_after = result.report.bytes_before;
    result.report.temporary_files = result.temps.len();
    result.report.temporary_bytes = result.temps.iter().map(|(_, b)| *b).sum();
    Ok(result)
}
// Require the current UBE header and a manifest whose recipe hashes to this exact
// filename. A malformed payload can still be discarded; arbitrary files cannot.
fn owned(object: &Object) -> Result<bool, String> {
    regular(&object.path)?;
    let mut file = File::open(&object.path).map_err(|e| e.to_string())?;
    let mut header = [0; HEADER];
    if file.read_exact(&mut header).is_err()
        || &header[..8] != MAGIC
        || u32::from_le_bytes(header[8..12].try_into().unwrap()) != VERSION
    {
        return Ok(false);
    }
    let length = u32::from_le_bytes(header[12..16].try_into().unwrap()) as usize;
    if length > MANIFEST_LIMIT {
        return Ok(false);
    }
    let mut bytes = vec![0; length];
    if file.read_exact(&mut bytes).is_err() {
        return Ok(false);
    }
    let Ok(manifest) = serde_json::from_slice::<Manifest>(&bytes) else {
        return Ok(false);
    };
    Ok(manifest.recipe.schema == 1
        && content_hash(&serde_json::to_vec(&manifest.recipe).map_err(|e| e.to_string())?)
            == object.key)
}
pub(super) fn maintain(
    lock: &CacheLock,
    policy: &CookCachePolicy,
    reservation: Option<(&str, u64)>,
    remove: bool,
) -> Result<CacheMaintenanceReport, String> {
    policy.validate()?;
    if reservation.is_some_and(|(_, size)| size > policy.max_bytes) {
        return Err("single cook object exceeds cache byte quota".into());
    }
    let Inventory {
        mut objects,
        temps,
        mut report,
    } = inventory(lock)?;
    if remove {
        // All producers create temporaries only while holding this same lock.
        // These can only be remnants of interrupted publications, never a live writer.
        for (path, bytes) in temps {
            match lock.remove(&path) {
                Ok(()) => {
                    report.reclaimed_temporaries += 1;
                    report.reclaimed_temporary_bytes += bytes;
                    report.bytes_after -= bytes;
                    report.temporary_files -= 1;
                    report.temporary_bytes -= bytes;
                }
                Err(_) => report.busy_entries += 1,
            }
        }
    }
    if let Some((key, size)) = reservation {
        if let Some(old) = objects.iter().find(|o| o.key == key) {
            report.bytes_after -= old.bytes;
            report.objects_after -= 1;
        }
        report.bytes_after = report
            .bytes_after
            .checked_add(size)
            .ok_or("cache reservation overflow")?;
        report.objects_after += 1;
    }
    objects.sort_by(|a, b| a.modified.cmp(&b.modified).then_with(|| a.key.cmp(&b.key)));
    let now = SystemTime::now();
    for object in objects {
        if reservation.is_some_and(|(key, _)| key == object.key) {
            continue;
        }
        let over = report.bytes_after > policy.max_bytes
            || report.objects_after.saturating_add(report.temporary_files) > policy.max_entries;
        let expired = policy
            .max_idle_age
            .is_some_and(|age| now.duration_since(object.modified).unwrap_or_default() >= age);
        if !remove || (!over && !expired) {
            continue;
        }
        match owned(&object) {
            Ok(true) => match lock.remove(&object.path) {
                Ok(()) => {
                    report.evicted_objects += 1;
                    report.evicted_bytes += object.bytes;
                    report.objects_after -= 1;
                    report.bytes_after -= object.bytes;
                }
                Err(_) => report.busy_entries += 1,
            },
            Ok(false) => report.unrecognized_objects += 1,
            Err(_) => report.busy_entries += 1,
        }
    }
    report.within_limits = report.bytes_after <= policy.max_bytes
        && report.objects_after.saturating_add(report.temporary_files) <= policy.max_entries
        && report.unsafe_entries == 0;
    Ok(report)
}
pub fn inspect_cache(
    cache: &Path,
    policy: &CookCachePolicy,
) -> Result<CacheMaintenanceReport, String> {
    policy.validate()?;
    if matches!(fs::symlink_metadata(cache), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    {
        return Ok(CacheMaintenanceReport {
            within_limits: true,
            ..Default::default()
        });
    }
    maintain(&CacheLock::acquire(cache)?, policy, None, false)
}
pub fn prune_cache(
    cache: &Path,
    policy: &CookCachePolicy,
) -> Result<CacheMaintenanceReport, String> {
    policy.validate()?;
    maintain(&CacheLock::acquire(cache)?, policy, None, true)
}

#[cfg(test)]
mod tests;
