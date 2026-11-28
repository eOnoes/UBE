//! Object-safe worker storage seam. Native games keep the same AtomicStore;
//! custom factories can wrap SaveFs for deterministic failure/interruption tests.
use crate::{
    save_format::GameSaveCodec,
    save_fs::{NativeSaveFs, SaveFs},
    save_store::{AtomicStore, RecordCodec, RecoverySet, SaveReceipt, SlotName, StoreError},
};
use std::path::Path;
/// Backends must preserve the atomic store contract: one assigned generation,
/// one immutable build call, verified bytes, ownership guards and independent
/// recovery candidates. This interface receives no active scene/game handles.
pub trait SaveBackend: Send + Sync {
    fn recover(&self, slot: &SlotName) -> Result<RecoverySet, StoreError>;
    fn commit(
        &self,
        slot: &SlotName,
        build: &mut dyn FnMut(u64) -> Result<Vec<u8>, String>,
    ) -> Result<SaveReceipt, StoreError>;
}
impl<F: SaveFs, C: RecordCodec> SaveBackend for AtomicStore<F, C> {
    fn recover(&self, slot: &SlotName) -> Result<RecoverySet, StoreError> {
        AtomicStore::recover(self, slot)
    }
    fn commit(
        &self,
        slot: &SlotName,
        build: &mut dyn FnMut(u64) -> Result<Vec<u8>, String>,
    ) -> Result<SaveReceipt, StoreError> {
        AtomicStore::commit(self, slot, build)
    }
}
/// Invoked inside the IO worker after the ordinary per-game root validation.
/// Implementations must use the supplied codec/namespace. Native filesystem
/// guarantees apply to NativeSaveBackendFactory, not arbitrary custom backends.
pub trait SaveBackendFactory: Send + Sync {
    fn open(&self, root: &Path, codec: GameSaveCodec) -> Result<Box<dyn SaveBackend>, String>;
}
impl<T> SaveBackendFactory for T
where
    T: Fn(&Path, GameSaveCodec) -> Result<Box<dyn SaveBackend>, String> + Send + Sync,
{
    fn open(&self, root: &Path, codec: GameSaveCodec) -> Result<Box<dyn SaveBackend>, String> {
        self(root, codec)
    }
}
#[derive(Default)]
pub struct NativeSaveBackendFactory;
impl SaveBackendFactory for NativeSaveBackendFactory {
    fn open(&self, root: &Path, codec: GameSaveCodec) -> Result<Box<dyn SaveBackend>, String> {
        Ok(Box::new(AtomicStore::new(
            NativeSaveFs::new(root).map_err(|e| e.to_string())?,
            codec,
        )))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_backend_uses_the_existing_atomic_protocol_and_calls_builder_once() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../artifacts/phase-4")
            .canonicalize()
            .unwrap()
            .join(format!(
                "save-backend-{}",
                engine_assets::AssetId::random().unwrap()
            ));
        std::fs::create_dir(&dir).unwrap();
        let codec =
            GameSaveCodec::new(crate::save_format::GameIdentity::new("tests", "backend").unwrap());
        let backend = NativeSaveBackendFactory.open(&dir, codec.clone()).unwrap();
        let slot = SlotName::new("slot").unwrap();
        let mut calls = 0;
        backend
            .commit(&slot, &mut |generation| {
                calls += 1;
                codec.encode(generation, "0.1", 0, 0, b"immutable")
            })
            .unwrap();
        assert_eq!(calls, 1);
        let recovered = backend.recover(&slot).unwrap();
        assert_eq!(recovered.candidates.len(), 3);
        assert_eq!(recovered.candidates[0].info.generation, 1);
        for record in recovered.candidates {
            assert_eq!(codec.decode(&record.bytes).unwrap().1, b"immutable");
        }
        assert!(
            crate::AppConfig::new("unused backend")
                .with_save_backend_factory(NativeSaveBackendFactory)
                .validate_settings()
                .is_err()
        );
    }
}
