//! Schema-aware CPU payloads using the ordinary bounded asset worker lifecycle.
use super::*;
use crate::{AssetServer, Decoded, LoadContext, SharedCpuAllocation};
use sha2::{Digest, Sha256};
use std::io::{self, Write};
#[cfg(test)]
mod tests;

#[derive(Clone, Debug)]
pub struct PrefabAsset {
    blueprint: Arc<PrefabBlueprint>,
    version: [u8; 32],
}
impl PrefabAsset {
    pub fn blueprint(&self) -> &PrefabBlueprint {
        &self.blueprint
    }
    pub fn shared_blueprint(&self) -> Arc<PrefabBlueprint> {
        self.blueprint.clone()
    }
    /// Content identity of the exact definition inputs and selected metadata;
    /// not a runtime handle, wall-clock timestamp or renderer allocation token.
    pub fn version(&self) -> [u8; 32] {
        self.version
    }
}
impl AssetServer {
    /// Register before the first prefab request, using the application's game
    /// schema. Definitions are prepared on the existing worker pool; referenced
    /// meshes/materials receive separate leases/readiness checks in the runtime.
    pub fn register_prefab_loader(&mut self, components: Arc<ComponentRegistry>) {
        let limit = self.decoded_byte_limit();
        self.register_loader::<PrefabAsset>(move |context| {
            decode(context, components.clone(), limit)
        });
    }
}
fn field(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}
fn metadata(context: &LoadContext, path: &str, hash: &mut Sha256) -> Result<(), String> {
    context.track_dependency(&format!("{path}.meta"))?;
    let metadata = context
        .registry
        .metadata(path)
        .map_err(|e| e.to_string())?
        .ok_or("prefab reference has no registered metadata")?;
    field(hash, path.as_bytes());
    field(
        hash,
        &serde_json::to_vec(metadata).map_err(|e| e.to_string())?,
    );
    Ok(())
}
fn decode(
    context: LoadContext,
    components: Arc<ComponentRegistry>,
    limit: usize,
) -> Result<Decoded<PrefabAsset>, String> {
    let first = context
        .metadata
        .as_ref()
        .ok_or("prefab has no registered metadata")?;
    if crate::scene_validation::kind(first)? != PackKind::Prefab {
        return Err("prefab payload requires a prefab resource".into());
    }
    let mut hash = Sha256::new();
    hash.update(b"UBE/prefab-payload/v1\0");
    let library = load_library_with_reader(
        &context.root,
        &context.registry,
        BTreeSet::from([first.id]),
        None,
        components,
        &mut |path, size| {
            let bytes = context.read_dependency(path, size)?;
            metadata(&context, path, &mut hash)?;
            field(&mut hash, &bytes);
            Ok(bytes)
        },
    )?;
    let blueprint = library.prepare(first.id).map_err(|e| e.to_string())?;
    validate_blueprint_references(&context.root, &context.registry, &blueprint)?;
    // Surface bytes are owned by their own asset leases. The prefab depends on
    // their selected identity/kind metadata, not on an untracked second mesh IO.
    let mut surfaces = BTreeSet::new();
    for node in blueprint.nodes() {
        if context.is_cancelled() {
            return Err("prefab load cancelled".into());
        }
        for (id, hint) in [
            (node.data().model_id, &node.data().model),
            (node.data().material_id, &node.data().material),
        ] {
            if let Some(hint) = hint {
                let path = context
                    .registry
                    .resolve(id, hint)
                    .map_err(|e| e.to_string())?;
                surfaces.insert(path.as_str().to_owned());
            }
        }
    }
    for path in surfaces {
        metadata(&context, &path, &mut hash)?;
    }
    hash.update(b"UBE/prefab-canonical/v1\0");
    let bytes = blueprint_bytes(&blueprint, limit, &context, &mut hash)?;
    let blueprint = Arc::new(blueprint);
    let allocation = SharedCpuAllocation::of_arc(&blueprint, bytes);
    Ok(Decoded::new(
        PrefabAsset {
            blueprint,
            version: hash.finalize().into(),
        },
        bytes + size_of::<PrefabAsset>(),
        0,
    )
    .with_shared_cpu(vec![allocation]))
}

struct Count<'a> {
    bytes: usize,
    limit: usize,
    hash: &'a mut Sha256,
}
impl Write for Count<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.bytes = self
            .bytes
            .checked_add(bytes.len())
            .filter(|bytes| *bytes <= self.limit)
            .ok_or_else(|| io::Error::other("prefab decoded byte estimate exceeds limit"))?;
        self.hash.update(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
fn blueprint_bytes(
    blueprint: &PrefabBlueprint,
    limit: usize,
    context: &LoadContext,
    hash: &mut Sha256,
) -> Result<usize, String> {
    // Conservative normalized JSON expansion covers Value/BTreeMap/Vec/String
    // storage, duplicate paths, allocator slack and Arc bookkeeping. This is an
    // admission estimate, not a measured process-memory or district budget.
    let base = size_of::<PrefabAsset>() + size_of::<PrefabBlueprint>() + 2 * size_of::<usize>();
    let mut counter = Count {
        bytes: 0,
        limit: limit.saturating_sub(base) / 64,
        hash,
    };
    for node in blueprint.nodes() {
        if context.is_cancelled() {
            return Err("prefab load cancelled".into());
        }
        serde_json::to_writer(
            &mut counter,
            &(
                node.path(),
                node.parent(),
                node.source_asset(),
                node.name(),
                node.data(),
            ),
        )
        .map_err(|e| e.to_string())?;
    }
    let bytes = counter
        .bytes
        .checked_mul(64)
        .and_then(|bytes| bytes.checked_add(base))
        .filter(|bytes| *bytes <= limit)
        .ok_or("prefab decoded byte estimate exceeds limit")?;
    Ok(bytes - size_of::<PrefabAsset>())
}
