//! Versioned streaming pack writer and immutable Windows file-backed mapped reader.
//! The mapped backing is a fresh private snapshot, never the caller's mutable file.
use crate::{AssetId, AssetMetadata, VirtualAssetPath};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use std::path::PathBuf;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    ops::{Deref, Range},
    path::Path,
    sync::{Arc, OnceLock},
};
const MAGIC: &[u8; 8] = b"UBEPAK\0\0";
const HEADER: usize = 88;
pub const PACK_INDEX_LIMIT: usize = 64 * 1024 * 1024;
pub const PACK_BLOB_LIMIT: u64 = 512 * 1024 * 1024;
pub const PACK_PAYLOAD_LIMIT: u64 = 64 * 1024 * 1024 * 1024;
const ENTRY_LIMIT: usize = 100_000;
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PackKind {
    Model,
    Texture,
    Material,
    Audio,
    Font,
    Scene,
    World,
    Prefab,
}
impl PackKind {
    fn accepts(self, importer: &str) -> bool {
        match self {
            Self::Model => matches!(importer, "gltf" | "model"),
            Self::Texture => importer == "image",
            Self::Material => importer == "material",
            Self::Audio => importer == "audio",
            Self::Font => importer == "font",
            Self::World => importer == "world",
            Self::Scene => importer == "scene",
            Self::Prefab => importer == "prefab",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackEntry {
    pub path: String,
    pub kind: PackKind,
    pub metadata: AssetMetadata,
    pub offset: u64,
    pub size: u64,
    pub sha256: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    entries: Vec<PackEntry>,
}
pub struct PackInput {
    pub path: String,
    pub kind: PackKind,
    pub metadata: AssetMetadata,
    pub bytes: Vec<u8>,
}
#[derive(Clone, Debug, Serialize)]
pub struct PackWriteReport {
    pub entries: usize,
    pub unique_blobs: usize,
    pub payload_bytes: u64,
    pub index_bytes: usize,
    pub total_bytes: u64,
}
fn entry(e: &PackEntry) -> Result<(), String> {
    let p = VirtualAssetPath::new(&e.path).map_err(|e| e.to_string())?;
    if p.as_str() != e.path || e.path.len() > 4096 {
        return Err("noncanonical/oversized pack path".into());
    }
    if !e.kind.accepts(&e.metadata.importer) {
        return Err(format!("pack kind/importer mismatch for {}", e.path));
    }
    if serde_json::to_vec(&e.metadata)
        .map_err(|e| e.to_string())?
        .len()
        > 64 * 1024
    {
        return Err("pack entry metadata exceeds 64 KiB".into());
    }
    if e.size == 0 || e.size > PACK_BLOB_LIMIT {
        return Err("pack blob size exceeds bounds".into());
    }
    if e.sha256.len() != 64
        || !e
            .sha256
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("invalid pack blob hash".into());
    }
    Ok(())
}
fn validate(index: &Index, payload: u64) -> Result<(), String> {
    if index.entries.len() > ENTRY_LIMIT || payload > PACK_PAYLOAD_LIMIT {
        return Err("pack count/size exceeds bounds".into());
    }
    let mut previous = None;
    let mut paths = BTreeSet::new();
    let mut spans = BTreeMap::new();
    let mut path_bytes = 0usize;
    let mut meta_bytes = 0usize;
    for e in &index.entries {
        entry(e)?;
        if previous.is_some_and(|p| p >= e.metadata.id) {
            return Err("pack IDs must be unique and sorted".into());
        }
        previous = Some(e.metadata.id);
        if !paths.insert(e.path.as_str()) {
            return Err("duplicate pack path".into());
        }
        path_bytes = path_bytes
            .checked_add(e.path.len())
            .ok_or("pack path bytes overflow")?;
        meta_bytes = meta_bytes
            .checked_add(
                serde_json::to_vec(&e.metadata)
                    .map_err(|e| e.to_string())?
                    .len(),
            )
            .ok_or("pack metadata overflow")?;
        if path_bytes > 32 * 1024 * 1024 || meta_bytes > 64 * 1024 * 1024 {
            return Err("pack index strings/metadata exceed limits".into());
        }
        if e.offset.checked_add(e.size).is_none_or(|n| n > payload) {
            return Err("pack blob range outside payload".into());
        }
        if let Some((size, hash)) = spans.insert(e.offset, (e.size, e.sha256.as_str()))
            && (size != e.size || hash != e.sha256)
        {
            return Err("overlapping/conflicting pack blobs".into());
        }
    }
    let mut end = 0;
    for (offset, (size, _)) in spans {
        if offset != end {
            return Err("pack blobs overlap or leave gaps".into());
        }
        end = offset.checked_add(size).ok_or("pack range overflow")?;
    }
    if end != payload {
        return Err("unindexed pack payload bytes".into());
    }
    Ok(())
}
/// Write to a fresh/truncated seekable stream, with inputs in increasing source-ID order.
/// At most one input blob is retained by the writer; caller/codec working buffers are separate.
pub fn write_pack(
    stream: &mut (impl Write + Seek),
    inputs: impl IntoIterator<Item = Result<PackInput, String>>,
) -> Result<PackWriteReport, String> {
    stream.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    stream.write_all(&[0; HEADER]).map_err(|e| e.to_string())?;
    let mut entries = Vec::new();
    let mut blobs = BTreeMap::new();
    let mut payload = 0u64;
    let mut previous = None;
    let mut path_bytes = 0;
    let mut meta_bytes = 0;
    for item in inputs {
        let input = item?;
        if entries.len() == ENTRY_LIMIT {
            return Err("pack entry limit exceeded".into());
        }
        let sha256 = crate::cook_cache::content_hash(&input.bytes);
        let size = input.bytes.len() as u64;
        let mut e = PackEntry {
            path: input.path,
            kind: input.kind,
            metadata: input.metadata,
            offset: payload,
            size,
            sha256,
        };
        entry(&e)?;
        if previous.is_some_and(|p| p >= e.metadata.id) {
            return Err("pack inputs must have increasing unique source IDs".into());
        }
        previous = Some(e.metadata.id);
        path_bytes += e.path.len();
        meta_bytes += serde_json::to_vec(&e.metadata)
            .map_err(|e| e.to_string())?
            .len();
        if path_bytes > 32 * 1024 * 1024 || meta_bytes > 64 * 1024 * 1024 {
            return Err("pack index strings/metadata exceed limits".into());
        }
        let key = (e.sha256.clone(), size);
        if let Some(offset) = blobs.get(&key) {
            e.offset = *offset;
        } else {
            let next = payload
                .checked_add(size)
                .filter(|n| *n <= PACK_PAYLOAD_LIMIT)
                .ok_or("pack payload limit exceeded")?;
            stream.write_all(&input.bytes).map_err(|e| e.to_string())?;
            blobs.insert(key, payload);
            payload = next;
        }
        entries.push(e);
    }
    let index = Index { entries };
    validate(&index, payload)?;
    let bytes = serde_json::to_vec(&index).map_err(|e| e.to_string())?;
    if bytes.len() > PACK_INDEX_LIMIT {
        return Err("pack index exceeds 64 MiB".into());
    }
    stream.write_all(&bytes).map_err(|e| e.to_string())?;
    stream.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    stream
        .write_all(MAGIC)
        .and_then(|_| stream.write_all(&1u32.to_le_bytes()))
        .and_then(|_| stream.write_all(&(bytes.len() as u32).to_le_bytes()))
        .and_then(|_| stream.write_all(&payload.to_le_bytes()))
        .and_then(|_| stream.write_all(crate::cook_cache::content_hash(&bytes).as_bytes()))
        .map_err(|e| e.to_string())?;
    Ok(PackWriteReport {
        entries: index.entries.len(),
        unique_blobs: blobs.len(),
        payload_bytes: payload,
        index_bytes: bytes.len(),
        total_bytes: HEADER as u64 + payload + bytes.len() as u64,
    })
}
#[derive(Debug)]
struct Backing {
    map: memmap2::Mmap,
    _file: File,
    #[cfg(test)]
    path: PathBuf,
}
#[cfg(windows)]
fn snapshot(path: &Path) -> Result<Backing, String> {
    use std::os::windows::fs::OpenOptionsExt;
    let mut source = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let meta = source.metadata().map_err(|e| e.to_string())?;
    let len = meta.len();
    if !meta.is_file()
        || len < HEADER as u64
        || len > HEADER as u64 + PACK_PAYLOAD_LIMIT + PACK_INDEX_LIMIT as u64
    {
        return Err("pack file length/type exceeds bounds".into());
    }
    // Reject invalid/sparse gigantic inputs before creating/copying backing storage.
    let mut head = [0u8; HEADER];
    source.read_exact(&mut head).map_err(|e| e.to_string())?;
    if &head[..8] != MAGIC || u32::from_le_bytes(head[8..12].try_into().unwrap()) != 1 {
        return Err("invalid pack magic/version".into());
    }
    let index = u32::from_le_bytes(head[12..16].try_into().unwrap()) as u64;
    let payload = u64::from_le_bytes(head[16..24].try_into().unwrap());
    if index > PACK_INDEX_LIMIT as u64
        || payload > PACK_PAYLOAD_LIMIT
        || (HEADER as u64)
            .checked_add(payload)
            .and_then(|n| n.checked_add(index))
            != Some(len)
    {
        return Err("pack length/sections mismatch".into());
    }
    source.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let name = std::env::temp_dir().join(format!(
        "ube-pack-map-{}.tmp",
        AssetId::random().map_err(|e| e.to_string())?
    ));
    // CREATE_NEW guarantees no earlier writable mapping. Share READ only denies every
    // other writer/deleter for the lifetime of our private handle; never expose it.
    let mut file = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .share_mode(1)
        .access_mode(0x80000000 | 0x40000000 | 0x00010000)
        .custom_flags(0x04000000)
        .open(&name)
        .map_err(|e| format!("private pack snapshot: {e}"))?;
    let count = std::io::copy(
        &mut std::io::Read::by_ref(&mut source).take(len + 1),
        &mut file,
    )
    .map_err(|e| e.to_string())?;
    if count != len {
        return Err("pack changed length during snapshot".into());
    }
    file.flush().map_err(|e| e.to_string())?;
    // SAFETY: only this freshly created private file's handle can write it. All writes
    // have finished; the handle remains private and is never used to mutate the file.
    // No pre-existing writable mapping exists; sharing denies new writer handles.
    // Backing fields drop map before file, whose DELETE_ON_CLOSE cleans the snapshot.
    let map = unsafe { memmap2::MmapOptions::new().map(&file) }.map_err(|e| e.to_string())?;
    Ok(Backing {
        map,
        _file: file,
        #[cfg(test)]
        path: name,
    })
}
#[cfg(not(windows))]
fn snapshot(_path: &Path) -> Result<Backing, String> {
    Err("immutable pack mapping is currently supported on Windows only".into())
}
#[derive(Debug)]
struct Blob {
    range: Range<usize>,
    hash: String,
    verified: OnceLock<Result<(), String>>,
}
#[derive(Debug)]
pub struct MappedPack {
    backing: Arc<Backing>,
    entries: Vec<PackEntry>,
    ids: BTreeMap<AssetId, usize>,
    paths: BTreeMap<String, usize>,
    blobs: Vec<Arc<Blob>>,
}
#[derive(Clone, Debug)]
pub struct PackBytes {
    backing: Arc<Backing>,
    range: Range<usize>,
}
impl PackBytes {
    /// Entire immutable mapping retained by this view, plus backing/Arc metadata.
    pub fn retained_bytes(&self) -> usize {
        self.backing.map.len() + size_of::<Backing>() + 2 * size_of::<usize>()
    }
}
impl Deref for PackBytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.backing.map[self.range.clone()]
    }
}
impl AsRef<[u8]> for PackBytes {
    fn as_ref(&self) -> &[u8] {
        self
    }
}
impl MappedPack {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        let backing = Arc::new(snapshot(path.as_ref())?);
        let bytes = &backing.map;
        if &bytes[..8] != MAGIC || u32::from_le_bytes(bytes[8..12].try_into().unwrap()) != 1 {
            return Err("invalid pack magic/version".into());
        }
        let n = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let payload = u64::from_le_bytes(bytes[16..24].try_into().unwrap());
        if n > PACK_INDEX_LIMIT || payload > PACK_PAYLOAD_LIMIT {
            return Err("pack sections exceed limits".into());
        }
        let index_start = (HEADER as u64)
            .checked_add(payload)
            .and_then(|n| usize::try_from(n).ok())
            .ok_or("pack index offset overflow")?;
        if index_start.checked_add(n) != Some(bytes.len()) {
            return Err("pack length/sections mismatch".into());
        }
        let raw = bytes.get(index_start..).ok_or("truncated pack index")?;
        if crate::cook_cache::content_hash(raw).as_bytes() != &bytes[24..HEADER] {
            return Err("pack index hash mismatch".into());
        }
        let index: Index = serde_json::from_slice(raw).map_err(|e| format!("pack index: {e}"))?;
        validate(&index, payload)?;
        let mut ids = BTreeMap::new();
        let mut paths = BTreeMap::new();
        let mut shared = BTreeMap::<u64, Arc<Blob>>::new();
        let mut blobs = Vec::new();
        for (i, e) in index.entries.iter().enumerate() {
            ids.insert(e.metadata.id, i);
            paths.insert(e.path.clone(), i);
            let blob = shared.entry(e.offset).or_insert_with(|| {
                Arc::new(Blob {
                    range: HEADER + e.offset as usize..HEADER + (e.offset + e.size) as usize,
                    hash: e.sha256.clone(),
                    verified: OnceLock::new(),
                })
            });
            blobs.push(blob.clone());
        }
        Ok(Self {
            backing,
            entries: index.entries,
            ids,
            paths,
            blobs,
        })
    }
    pub(crate) fn snapshot_fingerprint(&self) -> String {
        crate::cook_cache::content_hash(&self.backing.map)
    }
    pub fn mapped_bytes(&self) -> u64 {
        self.backing.map.len() as u64
    }
    pub fn entries(&self) -> impl Iterator<Item = &PackEntry> {
        self.entries.iter()
    }
    pub fn entry(&self, id: AssetId) -> Option<&PackEntry> {
        self.ids.get(&id).map(|&i| &self.entries[i])
    }
    pub fn entry_path(&self, path: &str) -> Option<&PackEntry> {
        self.paths.get(path).map(|&i| &self.entries[i])
    }
    pub fn read(&self, path: &str, limit: u64) -> Result<PackBytes, String> {
        if path.len() > 4096
            || VirtualAssetPath::new(path)
                .map_err(|e| e.to_string())?
                .as_str()
                != path
        {
            return Err("noncanonical packed asset path".into());
        }
        let &i = self
            .paths
            .get(path)
            .ok_or_else(|| format!("asset {path:?} is missing from pack"))?;
        let e = &self.entries[i];
        if e.size > limit {
            return Err(format!("packed asset {path} exceeds {limit} bytes"));
        }
        let blob = &self.blobs[i];
        blob.verified
            .get_or_init(|| {
                if crate::cook_cache::content_hash(&self.backing.map[blob.range.clone()])
                    != blob.hash
                {
                    Err(format!("pack blob hash mismatch for {path}"))
                } else {
                    Ok(())
                }
            })
            .clone()?;
        Ok(PackBytes {
            backing: self.backing.clone(),
            range: blob.range.clone(),
        })
    }
    pub fn verify_all(&self) -> Result<(), String> {
        for e in &self.entries {
            self.read(&e.path, PACK_BLOB_LIMIT)?;
        }
        Ok(())
    }
}
#[cfg(test)]
#[path = "pack_tests.rs"]
mod tests;
