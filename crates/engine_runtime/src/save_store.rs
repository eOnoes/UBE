//! Verified, same-directory primary/backup publication. No active game mutation.
use crate::save_fs::{SaveFile, SaveFs};
use std::io::{self, Read, Write};
pub const MAX_SAVE_RECORD_BYTES: usize = 32 * 1024 * 1024 + 4096 + 56;
#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub struct SlotName {
    name: String,
    settings: bool,
}
impl SlotName {
    pub fn new(value: &str) -> Result<Self, String> {
        Ok(Self {
            name: safe_segment(value)?,
            settings: false,
        })
    }
    pub fn as_str(&self) -> &str {
        &self.name
    }
    /// Fixed settings layout in the game user-data root; no caller-selected path.
    pub fn settings_document() -> Self {
        Self {
            name: "settings".into(),
            settings: true,
        }
    }
    fn file(&self, source: RecoverySource) -> SaveFile {
        if self.settings {
            SaveFile(
                match source {
                    RecoverySource::Primary => "settings.toml",
                    RecoverySource::Backup1 => "settings.bak1.toml",
                    RecoverySource::Backup2 => "settings.bak2.toml",
                }
                .into(),
            )
        } else {
            SaveFile(format!("{}.{}", self.name, source.extension()))
        }
    }
    fn lock(&self) -> SaveFile {
        SaveFile(format!("{}.lock", self.name))
    }
}
pub(crate) fn safe_segment(value: &str) -> Result<String, String> {
    if value.is_empty()
        || value.len() > 64
        || !value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
    {
        return Err(
            "storage ID must contain1..64 ASCII letters, digits, underscores or hyphens".into(),
        );
    }
    let value = value.to_ascii_lowercase();
    if matches!(value.as_str(), "con" | "prn" | "aux" | "nul" | "clock$")
        || value
            .strip_prefix("com")
            .or_else(|| value.strip_prefix("lpt"))
            .is_some_and(|suffix| suffix.len() == 1 && suffix.as_bytes()[0].is_ascii_digit())
    {
        return Err("reserved Windows storage ID".into());
    }
    Ok(value)
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecoverySource {
    Primary,
    Backup1,
    Backup2,
}
impl RecoverySource {
    fn extension(self) -> &'static str {
        match self {
            Self::Primary => "save",
            Self::Backup1 => "bak1",
            Self::Backup2 => "bak2",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RecordInfo {
    pub generation: u64,
    pub fingerprint: [u8; 32],
}
/// A codec must identify its own damaged data separately from foreign/future
/// files. Only verified records are eligible as recovery generations.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum RecordFault {
    #[error("foreign save data: {0}")]
    Foreign(String),
    #[error("unsupported save version {0}")]
    Unsupported(u32),
    #[error("damaged owned save: {reason}")]
    Damaged {
        reason: String,
        generation: Option<u64>,
    },
}
pub trait RecordCodec: Send + Sync {
    /// Codec-specific allocation bound, clamped to the protocol-wide maximum.
    fn max_record_bytes(&self) -> usize {
        MAX_SAVE_RECORD_BYTES
    }
    fn inspect(&self, bytes: &[u8]) -> Result<RecordInfo, RecordFault>;
}
#[derive(Clone, Debug)]
pub struct RecoveryIssue {
    pub source: RecoverySource,
    pub reason: String,
}
#[derive(Debug)]
pub struct StoredRecord {
    pub source: RecoverySource,
    pub info: RecordInfo,
    pub bytes: Vec<u8>,
}
#[derive(Debug)]
pub struct RecoverySet {
    pub candidates: Vec<StoredRecord>,
    pub issues: Vec<RecoveryIssue>,
}
#[derive(Debug)]
pub struct SaveReceipt {
    pub generation: u64,
    pub cleanup_warnings: Vec<String>,
}
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("save IO {operation}: {source}")]
    Io {
        operation: &'static str,
        #[source]
        source: io::Error,
    },
    #[error("no valid save generation; inspect recovery issues")]
    NoValidSave { issues: Vec<RecoveryIssue> },
    #[error("refusing to overwrite foreign or unsupported save data: {0}")]
    Unowned(String),
    #[error("different valid records claim the same generation")]
    AmbiguousGeneration,
    #[error("save generation exhausted")]
    GenerationExhausted,
    #[error("invalid prepared save record: {0}")]
    Invalid(String),
}
fn io_error(operation: &'static str, source: io::Error) -> StoreError {
    StoreError::Io { operation, source }
}
pub struct AtomicStore<F: SaveFs, C: RecordCodec> {
    fs: F,
    codec: C,
}
impl<F: SaveFs, C: RecordCodec> AtomicStore<F, C> {
    pub fn new(fs: F, codec: C) -> Self {
        Self { fs, codec }
    }
    fn byte_limit(&self) -> usize {
        self.codec.max_record_bytes().min(MAX_SAVE_RECORD_BYTES)
    }
    pub fn filesystem(&self) -> &F {
        &self.fs
    }
    /// Copies immutable candidates under a shared lock. Application/schema/GPU
    /// validation happens before the caller publishes any candidate world.
    pub fn recover(&self, slot: &SlotName) -> Result<RecoverySet, StoreError> {
        let _guard = self
            .fs
            .lock(&slot.lock(), true)
            .map_err(|e| io_error("reader lock", e))?;
        let (mut candidates, issues, _) = self.scan(slot, false)?;
        order(&mut candidates)?;
        if candidates.is_empty() {
            return Err(StoreError::NoValidSave { issues });
        }
        Ok(RecoverySet { candidates, issues })
    }
    /// Build immutable bytes for the assigned generation before creating temps.
    /// A completed write has two verified backup files and a verified primary.
    /// Failed publication preserves a valid old or new complete generation.
    pub fn commit(
        &self,
        slot: &SlotName,
        build: impl FnOnce(u64) -> Result<Vec<u8>, String>,
    ) -> Result<SaveReceipt, StoreError> {
        let _guard = self
            .fs
            .lock(&slot.lock(), false)
            .map_err(|e| io_error("writer lock", e))?;
        let (mut existing, _, highest) = self.scan(slot, true)?;
        order(&mut existing)?;
        let generation = highest
            .checked_add(1)
            .ok_or(StoreError::GenerationExhausted)?;
        let bytes = build(generation).map_err(StoreError::Invalid)?;
        if bytes.len() > self.byte_limit() {
            return Err(StoreError::Invalid("record exceeds byte limit".into()));
        }
        let info = self
            .codec
            .inspect(&bytes)
            .map_err(|e| StoreError::Invalid(e.to_string()))?;
        if info.generation != generation {
            return Err(StoreError::Invalid(
                "prepared generation differs from assigned generation".into(),
            ));
        }
        let good = existing
            .first()
            .map_or(bytes.as_slice(), |r| r.bytes.as_slice());
        let older = existing
            .iter()
            .find(|r| r.info.generation < existing[0].info.generation)
            .map_or(good, |r| r.bytes.as_slice());
        let token =
            engine_assets::AssetId::random().map_err(|e| StoreError::Invalid(e.to_string()))?;
        let temporary = |role: &str| SaveFile(format!(".{}.txn-{token}.{role}", slot.as_str()));
        let primary = temporary("primary");
        let b1 = temporary("backup1");
        let b2 = temporary("backup2");
        let mut owned = Vec::new();
        let result = (|| {
            self.stage(&primary, &bytes, &mut owned)?;
            self.stage(&b1, good, &mut owned)?;
            self.stage(&b2, older, &mut owned)?;
            self.fs
                .replace(&b2, &slot.file(RecoverySource::Backup2))
                .map_err(|e| io_error("publish backup2", e))?;
            self.fs
                .replace(&b1, &slot.file(RecoverySource::Backup1))
                .map_err(|e| io_error("publish backup1", e))?;
            self.fs
                .replace(&primary, &slot.file(RecoverySource::Primary))
                .map_err(|e| io_error("publish primary", e))?;
            Ok(())
        })();
        let mut warnings = Vec::new();
        for file in owned {
            if let Err(error) = self.fs.remove(&file)
                && error.kind() != io::ErrorKind::NotFound
            {
                warnings.push(error.to_string());
            }
        }
        result?;
        Ok(SaveReceipt {
            generation,
            cleanup_warnings: warnings,
        })
    }
    fn stage(
        &self,
        name: &SaveFile,
        bytes: &[u8],
        owned: &mut Vec<SaveFile>,
    ) -> Result<(), StoreError> {
        let mut file = self
            .fs
            .create_new(name)
            .map_err(|e| io_error("create temp", e))?;
        owned.push(name.clone());
        for chunk in bytes.chunks(32 * 1024) {
            file.write_all(chunk)
                .map_err(|e| io_error("write temp", e))?;
        }
        file.flush().map_err(|e| io_error("flush temp", e))?;
        self.fs.sync(&file).map_err(|e| io_error("sync temp", e))?;
        self.fs.close(file).map_err(|e| io_error("close temp", e))?;
        let reread = self
            .read(name)
            .map_err(|e| io_error("verify temp", e))?
            .ok_or_else(|| StoreError::Invalid("staged temp disappeared".into()))?;
        self.codec
            .inspect(&reread)
            .map_err(|e| StoreError::Invalid(e.to_string()))?;
        if reread != bytes {
            return Err(StoreError::Invalid(
                "staged bytes differ from immutable snapshot".into(),
            ));
        }
        Ok(())
    }
    fn read(&self, name: &SaveFile) -> io::Result<Option<Vec<u8>>> {
        let Some(mut file) = self.fs.open_read(name, self.byte_limit())? else {
            return Ok(None);
        };
        let mut bytes = Vec::new();
        Read::by_ref(&mut file)
            .take(self.byte_limit() as u64 + 1)
            .read_to_end(&mut bytes)?;
        self.fs.close(file)?;
        if bytes.len() > self.byte_limit() {
            return Err(io::Error::other("save exceeds byte limit"));
        }
        Ok(Some(bytes))
    }
    fn scan(
        &self,
        slot: &SlotName,
        writing: bool,
    ) -> Result<(Vec<StoredRecord>, Vec<RecoveryIssue>, u64), StoreError> {
        let mut records = Vec::new();
        let mut issues = Vec::new();
        let mut highest = 0;
        for source in [
            RecoverySource::Primary,
            RecoverySource::Backup1,
            RecoverySource::Backup2,
        ] {
            match self.read(&slot.file(source)) {
                Ok(Some(bytes)) => match self.codec.inspect(&bytes) {
                    Ok(info) => {
                        if info.generation == 0 {
                            return Err(StoreError::Invalid("zero save generation".into()));
                        }
                        highest = highest.max(info.generation);
                        records.push(StoredRecord {
                            source,
                            info,
                            bytes,
                        });
                    }
                    Err(error) => {
                        if writing {
                            match &error {
                                RecordFault::Damaged { generation, .. } => {
                                    highest = highest.max(generation.unwrap_or(0))
                                }
                                _ => return Err(StoreError::Unowned(error.to_string())),
                            }
                        }
                        issues.push(RecoveryIssue {
                            source,
                            reason: error.to_string(),
                        });
                    }
                },
                Ok(None) => {}
                Err(error) => {
                    if writing {
                        return Err(io_error("read existing save", error));
                    }
                    issues.push(RecoveryIssue {
                        source,
                        reason: error.to_string(),
                    });
                }
            }
        }
        Ok((records, issues, highest))
    }
}
fn order(records: &mut [StoredRecord]) -> Result<(), StoreError> {
    records.sort_by_key(|r| std::cmp::Reverse(r.info.generation));
    for pair in records.windows(2) {
        if pair[0].info.generation == pair[1].info.generation
            && pair[0].info.fingerprint != pair[1].info.fingerprint
        {
            return Err(StoreError::AmbiguousGeneration);
        }
    }
    Ok(())
}
#[cfg(test)]
mod process_tests;
#[cfg(test)]
mod tests;
