//! Root-aware prefab document preparation shared by source and package tooling.
use crate::{AssetRegistry, AssetRoot, ResourceReference, pack::PackKind};
use engine_scene::{
    ComponentRegistry, MAX_PREFAB_BYTES, PrefabBlueprint, PrefabDocument, PrefabLibrary,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};
mod service;
pub use service::PrefabAsset;

#[cfg(all(test, feature = "asset-check", feature = "pack-build"))]
mod tests;

/// Resolve registered IDs and bounded dependencies from a loose, captured or
/// packed root. This prepares a tree; it does not publish a live scene instance.
pub fn load_prefab_blueprint(
    root: &AssetRoot,
    reference: &ResourceReference,
    components: Arc<ComponentRegistry>,
) -> Result<PrefabBlueprint, String> {
    root.virtual_path(&reference.path)
        .map_err(|e| e.to_string())?;
    let assets = AssetRegistry::scan_legacy(root).map_err(|e| e.to_string())?;
    let path = assets
        .resolve(reference.id, &reference.path)
        .map_err(|e| e.to_string())?;
    let bytes = root
        .read_view(path.as_str(), MAX_PREFAB_BYTES as u64)
        .map_err(|e| e.to_string())?;
    prepare_prefab_bytes(root, &assets, path.as_str(), &bytes, components)
}

pub(crate) fn prepare_prefab_bytes(
    root: &AssetRoot,
    assets: &AssetRegistry,
    path: &str,
    bytes: &[u8],
    components: Arc<ComponentRegistry>,
) -> Result<PrefabBlueprint, String> {
    let first = assets
        .metadata(path)
        .map_err(|e| e.to_string())?
        .ok_or("prefab has no registered metadata")?
        .id;
    let library = load_library(
        root,
        assets,
        BTreeSet::from([first]),
        Some((first, bytes)),
        components,
    )?;
    let blueprint = library.prepare(first).map_err(|e| e.to_string())?;
    validate_blueprint_references(root, assets, &blueprint)?;
    Ok(blueprint)
}

fn load_library(
    root: &AssetRoot,
    assets: &AssetRegistry,
    seen: BTreeSet<crate::AssetId>,
    supplied: Option<(crate::AssetId, &[u8])>,
    components: Arc<ComponentRegistry>,
) -> Result<PrefabLibrary, String> {
    load_library_with_reader(
        root,
        assets,
        seen,
        supplied,
        components,
        &mut |path, limit| root.read_view(path, limit).map_err(|e| e.to_string()),
    )
}

fn load_library_with_reader(
    root: &AssetRoot,
    assets: &AssetRegistry,
    seen: BTreeSet<crate::AssetId>,
    supplied: Option<(crate::AssetId, &[u8])>,
    components: Arc<ComponentRegistry>,
    read: &mut impl FnMut(&str, u64) -> Result<crate::AssetBytes, String>,
) -> Result<PrefabLibrary, String> {
    load_library_selective(root, assets, seen, supplied, components, read, false)
        .map(|(library, _)| library)
}
fn schema_failure(error: &engine_scene::PrefabError) -> bool {
    matches!(
        error,
        engine_scene::PrefabError::Component(_)
            | engine_scene::PrefabError::Data(engine_scene::SceneDataError::Component(_))
    )
}
fn load_library_selective(
    _root: &AssetRoot,
    assets: &AssetRegistry,
    mut seen: BTreeSet<crate::AssetId>,
    supplied: Option<(crate::AssetId, &[u8])>,
    components: Arc<ComponentRegistry>,
    read: &mut impl FnMut(&str, u64) -> Result<crate::AssetBytes, String>,
    recovering: bool,
) -> Result<(PrefabLibrary, BTreeMap<crate::AssetId, String>), String> {
    if seen.len() > 1024 {
        return Err("prefab dependency asset limit exceeded".into());
    }
    let mut library = PrefabLibrary::new(components);
    let mut pending = seen.iter().copied().collect::<Vec<_>>();
    let mut total = 0usize;
    let mut unavailable = BTreeMap::new();
    while let Some(id) = pending.pop() {
        if total >= 64 * 1024 * 1024 {
            return Err("prefab dependency input exceeds64MiB".into());
        }
        let mut fatal_schema = false;
        let document = (|| -> Result<PrefabDocument, String> {
            let path = assets
                .path(id)
                .ok_or_else(|| format!("missing prefab dependency {id}"))?
                .as_str();
            let metadata = assets
                .metadata(path)
                .map_err(|e| e.to_string())?
                .ok_or("prefab has no registered metadata")?;
            if crate::scene_validation::kind(metadata)? != PackKind::Prefab {
                return Err(format!("wrong type for prefab dependency {path}"));
            }
            let loaded;
            let bytes = if let Some((_, bytes)) = supplied.filter(|(supplied, _)| *supplied == id) {
                bytes
            } else {
                loaded = read(
                    path,
                    MAX_PREFAB_BYTES.min((64 * 1024 * 1024usize).saturating_sub(total)) as u64,
                )?;
                &loaded
            };
            if bytes.len() > MAX_PREFAB_BYTES {
                return Err("prefab source exceeds4MiB".into());
            }
            total = total
                .checked_add(bytes.len())
                .filter(|size| *size <= 64 * 1024 * 1024)
                .ok_or("prefab dependency input exceeds64MiB")?;
            let document: PrefabDocument =
                serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
            if document.id != metadata.id {
                return Err(format!(
                    "prefab document ID differs from metadata for {path}"
                ));
            }
            library.insert(&document).map_err(|e| {
                fatal_schema = schema_failure(&e);
                format!("prefab {path}: {e}")
            })?;
            Ok(document)
        })();
        let document = match document {
            Ok(document) => document,
            Err(reason) => {
                if !recovering || fatal_schema {
                    return Err(reason);
                }
                unavailable.insert(id, reason.chars().take(512).collect());
                continue;
            }
        };
        for mount in document.mounts {
            if seen.insert(mount.asset) {
                if seen.len() > 1024 {
                    return Err("prefab dependency asset limit exceeded".into());
                }
                pending.push(mount.asset);
            }
        }
    }
    Ok((library, unavailable))
}

fn validate_blueprint_references(
    root: &AssetRoot,
    assets: &AssetRegistry,
    blueprint: &PrefabBlueprint,
) -> Result<(), String> {
    for node in blueprint.nodes() {
        let data = node.data();
        for record in &data.components {
            if record.type_name
                == <engine_scene::ColliderShape as engine_scene::Component>::TYPE_NAME
                && let engine_scene::ColliderShape::CookedMesh { source } =
                    serde_json::from_value::<engine_scene::ColliderShape>(record.value.clone())
                        .map_err(|e| e.to_string())?
            {
                crate::scene_validation::reference(
                    root,
                    assets,
                    source.id(),
                    source.as_str(),
                    PackKind::Model,
                )?;
            }
        }
        if let Some(model) = &data.model {
            crate::scene_validation::reference(
                root,
                assets,
                data.model_id,
                model,
                PackKind::Model,
            )?;
        }
        if let Some(material) = &data.material {
            crate::scene_validation::reference(
                root,
                assets,
                data.material_id,
                material,
                PackKind::Material,
            )?;
        }
    }
    Ok(())
}

/// Prepare every instance against one bounded dependency inventory. The caller
/// supplies its root/registry view so loose, captured and packed reads agree.
pub fn resolve_scene_document(
    root: &AssetRoot,
    assets: &AssetRegistry,
    document: &engine_scene::SceneDocument,
    components: Arc<ComponentRegistry>,
) -> Result<engine_scene::Scene, String> {
    resolve_scene_document_mode(root, assets, document, components, false)
}
/// Startup recovery preserves unavailable instance intent and healthy siblings.
/// Validators, packages and replacement publication retain strict preparation.
pub fn resolve_scene_document_recovering(
    root: &AssetRoot,
    assets: &AssetRegistry,
    document: &engine_scene::SceneDocument,
    components: Arc<ComponentRegistry>,
) -> Result<engine_scene::Scene, String> {
    resolve_scene_document_mode(root, assets, document, components, true)
}
fn resolve_scene_document_mode(
    root: &AssetRoot,
    assets: &AssetRegistry,
    document: &engine_scene::SceneDocument,
    components: Arc<ComponentRegistry>,
    recovering: bool,
) -> Result<engine_scene::Scene, String> {
    if document.prefabs.is_empty() {
        return engine_scene::Scene::from_document_with_registry(document, components)
            .map_err(|e| e.to_string());
    }
    if document.prefabs.len() > 1024 {
        return Err("prefab instance limit exceeded".into());
    }
    if !(1..=engine_scene::SCENE_FORMAT_VERSION).contains(&document.version) {
        return Err(engine_scene::SceneDataError::UnsupportedVersion(document.version).to_string());
    }
    let roots: BTreeSet<_> = document.prefabs.iter().map(|record| record.asset).collect();
    let (library, mut unavailable) = load_library_selective(
        root,
        assets,
        roots.clone(),
        None,
        components.clone(),
        &mut |path, size| root.read_view(path, size).map_err(|e| e.to_string()),
        recovering,
    )?;
    for asset in roots {
        let prepared = library.prepare(asset);
        if let Err(error) = &prepared
            && schema_failure(error)
        {
            return Err(error.to_string());
        }
        let result = prepared
            .map_err(|e| e.to_string())
            .and_then(|blueprint| validate_blueprint_references(root, assets, &blueprint));
        if let Err(reason) = result {
            if !recovering {
                return Err(reason);
            }
            unavailable
                .entry(asset)
                .or_insert_with(|| reason.chars().take(512).collect());
        }
    }
    let scene = engine_scene::Scene::from_document_with_prefab_fallbacks(
        document,
        components,
        &library,
        &unavailable,
    )
    .map_err(|e| e.to_string())?;
    // Check the resulting references too: saved overrides may choose different
    // resources from the definition. This does not decode unselected meshes.
    let ordinary: BTreeSet<_> = document
        .entities
        .iter()
        .filter_map(|entity| entity.persistent_id)
        .collect();
    for entity in scene.entities() {
        if scene
            .persistent_id(entity)
            .is_some_and(|id| ordinary.contains(&id))
        {
            continue;
        }
        if let Some(model) = scene.model(entity) {
            crate::scene_validation::reference(
                root,
                assets,
                model.id(),
                model.as_str(),
                PackKind::Model,
            )?;
        }
        if let Some(material) = scene.material(entity) {
            crate::scene_validation::reference(
                root,
                assets,
                material.id(),
                material.as_str(),
                PackKind::Material,
            )?;
        }
    }
    scene.to_document().map_err(|e| e.to_string())?;
    Ok(scene)
}

/// Parse bounded scene bytes, resolving prefab assets from the selected root.
/// The scene path is error context; callers retain control of file/root IO.
pub fn load_scene_bytes_from_root(
    root: &AssetRoot,
    bytes: &[u8],
    path: impl AsRef<std::path::Path>,
    components: Arc<ComponentRegistry>,
) -> Result<engine_scene::Scene, engine_scene::SceneFileError> {
    load_scene_bytes(root, None, bytes, path.as_ref(), components, false)
}

/// Use an already selected metadata view during staged startup/reload.
pub fn load_scene_bytes_from_root_with_registry(
    root: &AssetRoot,
    assets: &AssetRegistry,
    bytes: &[u8],
    path: impl AsRef<std::path::Path>,
    components: Arc<ComponentRegistry>,
) -> Result<engine_scene::Scene, engine_scene::SceneFileError> {
    load_scene_bytes(root, Some(assets), bytes, path.as_ref(), components, false)
}

/// Recover only unavailable prefab sources at initial startup. Structural scene
/// errors and unsafe/invalid saved values remain errors; no state is discarded.
pub fn load_scene_bytes_from_root_recovering(
    root: &AssetRoot,
    assets: Option<&AssetRegistry>,
    bytes: &[u8],
    path: impl AsRef<std::path::Path>,
    components: Arc<ComponentRegistry>,
) -> Result<engine_scene::Scene, engine_scene::SceneFileError> {
    load_scene_bytes(root, assets, bytes, path.as_ref(), components, true)
}

fn load_scene_bytes(
    root: &AssetRoot,
    assets: Option<&AssetRegistry>,
    bytes: &[u8],
    path: &std::path::Path,
    components: Arc<ComponentRegistry>,
    recovering: bool,
) -> Result<engine_scene::Scene, engine_scene::SceneFileError> {
    use engine_scene::{SceneDataError, SceneFileError};
    let invalid = |message: String| SceneFileError::Data {
        path: path.to_owned(),
        source: SceneDataError::Invalid(message),
    };
    if bytes.len() > engine_scene::MAX_SCENE_BYTES {
        return Err(invalid("scene exceeds16MiB".into()));
    }
    let document: engine_scene::SceneDocument =
        serde_json::from_slice(bytes).map_err(|source| SceneFileError::Parse {
            path: path.to_owned(),
            source,
        })?;
    if !(1..=engine_scene::SCENE_FORMAT_VERSION).contains(&document.version) {
        return Err(SceneFileError::Data {
            path: path.to_owned(),
            source: SceneDataError::UnsupportedVersion(document.version),
        });
    }
    if document.prefabs.is_empty() {
        return engine_scene::Scene::from_document_with_registry(&document, components).map_err(
            |source| SceneFileError::Data {
                path: path.to_owned(),
                source,
            },
        );
    }
    let scanned;
    let assets = if let Some(assets) = assets {
        assets
    } else {
        scanned = AssetRegistry::scan_legacy(root).map_err(|e| invalid(e.to_string()))?;
        &scanned
    };
    resolve_scene_document_mode(root, assets, &document, components, recovering).map_err(invalid)
}
