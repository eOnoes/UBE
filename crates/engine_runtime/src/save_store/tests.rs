use super::*;
use crate::{
    save_format::{GameIdentity, GameSaveCodec},
    save_fs::NativeSaveFs,
};
use std::{fs, path::PathBuf};
fn fixture() -> (PathBuf, AtomicStore<NativeSaveFs, GameSaveCodec>) {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/phase-4")
        .canonicalize()
        .unwrap();
    let dir = base.join(format!(
        "save-store-{}",
        engine_assets::AssetId::random().unwrap()
    ));
    fs::create_dir(&dir).unwrap();
    let codec = GameSaveCodec::new(GameIdentity::new("tests", "survival").unwrap());
    let store = AtomicStore::new(NativeSaveFs::new(&dir).unwrap(), codec);
    (dir, store)
}
#[test]
fn native_roundtrip_backup_fallback_and_foreign_files_are_preserved() {
    let (dir, store) = fixture();
    let slot = SlotName::new("slot").unwrap();
    let codec = GameSaveCodec::new(GameIdentity::new("tests", "survival").unwrap());
    for value in 1..=4u8 {
        let receipt = store
            .commit(&slot, |n| codec.encode(n, "0.1", 0, 0, &[value; 8]))
            .unwrap();
        assert_eq!(receipt.generation, u64::from(value));
    }
    let set = store.recover(&slot).unwrap();
    assert_eq!(
        set.candidates
            .iter()
            .map(|r| r.info.generation)
            .collect::<Vec<_>>(),
        vec![4, 3, 2]
    );
    let bytes = set.candidates[0].bytes.clone();
    assert_eq!(codec.decode(&bytes).unwrap().1, &[4; 8]);
    let mut damaged = bytes.clone();
    *damaged.last_mut().unwrap() ^= 1;
    fs::write(dir.join("slot.save"), &damaged).unwrap();
    let set = store.recover(&slot).unwrap();
    assert_eq!(set.candidates[0].source, RecoverySource::Backup1);
    assert_eq!(set.candidates[0].info.generation, 3);
    store
        .commit(&slot, |n| codec.encode(n, "0.1", 0, 0, b"repaired"))
        .unwrap();
    assert_eq!(
        store.recover(&slot).unwrap().candidates[0].info.generation,
        5
    );
    fs::write(dir.join("slot.bak2"), b"unrelated data").unwrap();
    assert!(matches!(
        store.commit(&slot, |n| codec.encode(n, "0.1", 0, 0, b"new")),
        Err(StoreError::Unowned(_))
    ));
    assert_eq!(fs::read(dir.join("slot.bak2")).unwrap(), b"unrelated data");
    println!("SAVE_STORE_ACCEPTANCE {}", dir.display());
}
#[test]
fn identity_slot_framing_and_os_writer_lock_guards_reject_bad_inputs() {
    for name in [
        "",
        "../other",
        "con",
        "COM1",
        "lpt0",
        "bad.name",
        "a/b",
        " trailing",
    ] {
        assert!(SlotName::new(name).is_err(), "{name}");
    }
    assert_eq!(SlotName::new("Slot_A").unwrap().as_str(), "slot_a");
    let (dir, store) = fixture();
    let slot = SlotName::new("slot").unwrap();
    let codec = GameSaveCodec::new(GameIdentity::new("tests", "survival").unwrap());
    let record = codec.encode(1, "0.1", 1, 1, b"payload").unwrap();
    assert!(codec.decode(&record).is_ok());
    let other = GameSaveCodec::new(GameIdentity::new("other", "game").unwrap());
    assert!(matches!(
        other.decode(&record),
        Err(RecordFault::Foreign(_))
    ));
    for len in 0..record.len() {
        assert!(codec.decode(&record[..len]).is_err());
    }
    let mut future = record.clone();
    future[8..12].copy_from_slice(&99u32.to_le_bytes());
    assert!(matches!(
        codec.decode(&future),
        Err(RecordFault::Unsupported(99))
    ));
    fs::write(dir.join("slot.save"), &future).unwrap();
    assert!(
        store
            .commit(&slot, |n| codec.encode(n, "0.1", 0, 0, b"new"))
            .is_err()
    );
    assert_eq!(fs::read(dir.join("slot.save")).unwrap(), future);
    let guard = store.fs.lock(&slot.lock(), false).unwrap();
    assert!(store.fs.lock(&slot.lock(), false).is_err());
    drop(guard);
    assert!(store.fs.lock(&slot.lock(), false).is_ok());
}

#[derive(Default)]
struct Trace {
    at: usize,
    fail: Option<usize>,
    events: Vec<&'static str>,
    short_writes: bool,
    zero_write: bool,
    corrupt_readback: bool,
}
impl Trace {
    fn hit(&mut self, event: &'static str) -> io::Result<()> {
        self.at += 1;
        self.events.push(event);
        if self.fail == Some(self.at) {
            return Err(io::Error::new(
                if event == "write" {
                    io::ErrorKind::StorageFull
                } else {
                    io::ErrorKind::PermissionDenied
                },
                format!("injected {event}"),
            ));
        }
        Ok(())
    }
}
#[derive(Clone)]
struct FaultFs {
    inner: NativeSaveFs,
    trace: std::sync::Arc<std::sync::Mutex<Trace>>,
}
struct FaultFile {
    inner: std::fs::File,
    trace: std::sync::Arc<std::sync::Mutex<Trace>>,
    staged: bool,
}
impl Read for FaultFile {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.trace.lock().unwrap().hit("read")?;
        let n = self.inner.read(bytes)?;
        if n > 0 && self.staged && self.trace.lock().unwrap().corrupt_readback {
            // Corrupt the opaque payload, retaining the ownership header.
            bytes[n - 1] ^= 1;
        }
        Ok(n)
    }
}
impl Write for FaultFile {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.trace.lock().unwrap().hit("write")?;
        let trace = self.trace.lock().unwrap();
        if trace.zero_write {
            return Ok(0);
        }
        let len = if trace.short_writes {
            bytes.len().min(257)
        } else {
            bytes.len()
        };
        self.inner.write(&bytes[..len])
    }
    fn flush(&mut self) -> io::Result<()> {
        self.trace.lock().unwrap().hit("flush")?;
        self.inner.flush()
    }
}
impl SaveFs for FaultFs {
    type File = FaultFile;
    type Lock = std::fs::File;
    fn lock(&self, file: &SaveFile, shared: bool) -> io::Result<Self::Lock> {
        self.trace.lock().unwrap().hit("lock")?;
        self.inner.lock(file, shared)
    }
    fn open_read(&self, file: &SaveFile, limit: usize) -> io::Result<Option<FaultFile>> {
        self.trace.lock().unwrap().hit("open")?;
        self.inner.open_read(file, limit).map(|f| {
            f.map(|inner| FaultFile {
                inner,
                trace: self.trace.clone(),
                staged: file.as_str().starts_with('.'),
            })
        })
    }
    fn create_new(&self, file: &SaveFile) -> io::Result<FaultFile> {
        self.trace.lock().unwrap().hit("create")?;
        self.inner.create_new(file).map(|inner| FaultFile {
            inner,
            trace: self.trace.clone(),
            staged: true,
        })
    }
    fn sync(&self, file: &FaultFile) -> io::Result<()> {
        self.trace.lock().unwrap().hit("sync")?;
        self.inner.sync(&file.inner)
    }
    fn close(&self, file: FaultFile) -> io::Result<()> {
        let result = self.trace.lock().unwrap().hit("close");
        drop(file);
        result
    }
    fn replace(&self, from: &SaveFile, to: &SaveFile) -> io::Result<()> {
        self.trace.lock().unwrap().hit("replace")?;
        self.inner.replace(from, to)
    }
    fn remove(&self, file: &SaveFile) -> io::Result<()> {
        self.trace.lock().unwrap().hit("remove")?;
        self.inner.remove(file)
    }
}

#[test]
fn duplicate_generation_conflicts_exhaustion_and_bad_builds_never_publish() {
    let (dir, store) = fixture();
    let slot = SlotName::new("slot").unwrap();
    let codec = GameSaveCodec::new(GameIdentity::new("tests", "survival").unwrap());
    store
        .commit(&slot, |n| codec.encode(n, "0.1", 0, 0, b"one"))
        .unwrap();
    let set = store.recover(&slot).unwrap();
    assert_eq!(set.candidates.len(), 3);
    assert_eq!(set.candidates[0].source, RecoverySource::Primary);
    assert_eq!(set.candidates[1].source, RecoverySource::Backup1);
    assert_eq!(set.candidates[2].source, RecoverySource::Backup2);
    let conflicting = codec.encode(1, "0.1", 0, 0, b"conflict").unwrap();
    fs::write(dir.join("slot.bak1"), conflicting).unwrap();
    let before =
        ["slot.save", "slot.bak1", "slot.bak2"].map(|name| fs::read(dir.join(name)).unwrap());
    assert!(matches!(
        store.recover(&slot),
        Err(StoreError::AmbiguousGeneration)
    ));
    assert!(matches!(
        store.commit(&slot, |_| panic!("ambiguous store must not invoke builder")),
        Err(StoreError::AmbiguousGeneration)
    ));
    assert_eq!(
        before,
        ["slot.save", "slot.bak1", "slot.bak2"].map(|name| fs::read(dir.join(name)).unwrap())
    );
    fs::write(dir.join("slot.bak1"), &before[0]).unwrap();
    for bad in [
        Err("game snapshot rejected".into()),
        codec.encode(9, "0.1", 0, 0, b"wrong generation"),
    ] {
        assert!(matches!(
            store.commit(&slot, |_| bad),
            Err(StoreError::Invalid(_))
        ));
    }
    assert_eq!(fs::read(dir.join("slot.save")).unwrap(), before[0]);
    let max = codec.encode(u64::MAX, "0.1", 0, 0, b"last").unwrap();
    fs::write(dir.join("slot.save"), &max).unwrap();
    assert!(matches!(
        store.commit(&slot, |_| panic!("exhausted store must not invoke builder")),
        Err(StoreError::GenerationExhausted)
    ));
    assert_eq!(fs::read(dir.join("slot.save")).unwrap(), max);
}

#[test]
fn short_writes_complete_and_zero_writes_or_bad_readback_preserve_primary() {
    let (dir, seed) = fixture();
    let slot = SlotName::new("slot").unwrap();
    let codec = GameSaveCodec::new(GameIdentity::new("tests", "survival").unwrap());
    seed.commit(&slot, |n| codec.encode(n, "0.1", 0, 0, &[1; 70000]))
        .unwrap();
    let trace = std::sync::Arc::new(std::sync::Mutex::new(Trace {
        short_writes: true,
        ..Default::default()
    }));
    let fault = AtomicStore::new(
        FaultFs {
            inner: NativeSaveFs::new(&dir).unwrap(),
            trace: trace.clone(),
        },
        codec.clone(),
    );
    fault
        .commit(&slot, |n| codec.encode(n, "0.1", 0, 0, &[2; 70000]))
        .unwrap();
    assert_eq!(
        seed.recover(&slot).unwrap().candidates[0].info.generation,
        2
    );
    let before = fs::read(dir.join("slot.save")).unwrap();
    for corrupt in [false, true] {
        *trace.lock().unwrap() = Trace {
            zero_write: !corrupt,
            corrupt_readback: corrupt,
            ..Default::default()
        };
        assert!(
            fault
                .commit(&slot, |n| codec.encode(n, "0.1", 0, 0, &[3; 70000]))
                .is_err()
        );
        assert_eq!(fs::read(dir.join("slot.save")).unwrap(), before);
        assert_eq!(
            seed.recover(&slot).unwrap().candidates[0].info.generation,
            2
        );
    }
    assert!(fs::read_dir(&dir).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with('.')
    }));
}
#[test]
fn every_protocol_io_failure_keeps_a_complete_recoverable_generation() {
    let (dir, seed) = fixture();
    let slot = SlotName::new("slot").unwrap();
    let codec = GameSaveCodec::new(GameIdentity::new("tests", "survival").unwrap());
    for value in 1..=3u8 {
        seed.commit(&slot, |n| codec.encode(n, "0.1", 0, 0, &[value; 70000]))
            .unwrap();
    }
    let originals = ["slot.save", "slot.bak1", "slot.bak2"]
        .map(|name| (name, fs::read(dir.join(name)).unwrap()));
    let trace = std::sync::Arc::new(std::sync::Mutex::new(Trace::default()));
    let fault = AtomicStore::new(
        FaultFs {
            inner: NativeSaveFs::new(&dir).unwrap(),
            trace: trace.clone(),
        },
        codec.clone(),
    );
    fault
        .commit(&slot, |n| codec.encode(n, "0.1", 0, 0, &[4; 70000]))
        .unwrap();
    let events = trace.lock().unwrap().events.clone();
    for required in [
        "lock", "open", "read", "create", "write", "flush", "sync", "close", "replace", "remove",
    ] {
        assert!(events.contains(&required));
    }
    for point in 1..=events.len() {
        for (name, bytes) in &originals {
            fs::write(dir.join(name), bytes).unwrap();
        }
        *trace.lock().unwrap() = Trace {
            fail: Some(point),
            ..Default::default()
        };
        let result = fault.commit(&slot, |n| codec.encode(n, "0.1", 0, 0, &[4; 70000]));
        let recovered = seed.recover(&slot).unwrap();
        let (header, payload) = codec.decode(&recovered.candidates[0].bytes).unwrap();
        assert!(header.generation == 3 || header.generation == 4, "{point}");
        assert!(payload == [3; 70000] || payload == [4; 70000], "{point}");
        if result.is_err() {
            assert_eq!(header.generation, 3, "{point}");
        }
        assert!(recovered.candidates.len() >= 2, "{point}");
    }
    let count = events.len();
    println!("SAVE_FAULT_ACCEPTANCE {count} {}", dir.display());
}
#[test]
fn settings_every_io_failure_recovers_a_complete_settings_generation() {
    use crate::settings::SettingsCodec;
    let (dir, _) = fixture();
    let codec = SettingsCodec::new(GameIdentity::new("tests", "survival").unwrap());
    let slot = SlotName::settings_document();
    let seed = AtomicStore::new(NativeSaveFs::new(&dir).unwrap(), codec.clone());
    let mut preferences = crate::AppConfig::new("settings failure fixture")
        .settings_preferences()
        .unwrap();
    for scale in [1., 1.25, 1.5] {
        preferences.ui_scale = scale;
        seed.commit(&slot, |n| codec.encode(n, &preferences))
            .unwrap();
    }
    let originals = ["settings.toml", "settings.bak1.toml", "settings.bak2.toml"]
        .map(|name| (name, fs::read(dir.join(name)).unwrap()));
    fs::write(dir.join("unrelated.data"), b"keep").unwrap();
    let trace = std::sync::Arc::new(std::sync::Mutex::new(Trace::default()));
    let fault = AtomicStore::new(
        FaultFs {
            inner: NativeSaveFs::new(&dir).unwrap(),
            trace: trace.clone(),
        },
        codec.clone(),
    );
    preferences.ui_scale = 2.;
    fault
        .commit(&slot, |n| codec.encode(n, &preferences))
        .unwrap();
    let events = trace.lock().unwrap().events.clone();
    for required in [
        "lock", "open", "read", "create", "write", "flush", "sync", "close", "replace", "remove",
    ] {
        assert!(events.contains(&required));
    }
    for point in 1..=events.len() {
        for (name, bytes) in &originals {
            fs::write(dir.join(name), bytes).unwrap();
        }
        *trace.lock().unwrap() = Trace {
            fail: Some(point),
            ..Default::default()
        };
        let result = fault.commit(&slot, |n| codec.encode(n, &preferences));
        let recovered = seed.recover(&slot).unwrap();
        for record in &recovered.candidates {
            let (info, p) = codec.decode(&record.bytes).unwrap();
            assert_eq!(
                p.ui_scale,
                match info.generation {
                    1 => 1.,
                    2 => 1.25,
                    3 => 1.5,
                    4 => 2.,
                    _ => panic!("unexpected generation"),
                }
            );
        }
        let highest = recovered.candidates[0].info.generation;
        assert!(highest == 3 || highest == 4, "{point}");
        if result.is_err() {
            assert_eq!(highest, 3, "{point}");
        }
        assert!(recovered.candidates.len() >= 2, "{point}");
        assert_eq!(fs::read(dir.join("unrelated.data")).unwrap(), b"keep");
    }
    println!(
        "SETTINGS_FAULT_ACCEPTANCE {} {}",
        events.len(),
        dir.display()
    );
}
