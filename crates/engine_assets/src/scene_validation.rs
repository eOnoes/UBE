//! Shared bounded scene semantics for source checks and release pack validation.
#[cfg(all(test, feature = "asset-check", feature = "pack-build"))]
mod tests;
use crate::{AssetMetadata, AssetRegistry, AssetRoot, pack::PackKind};
use std::sync::Arc;
pub(crate) fn kind(m: &AssetMetadata) -> Result<PackKind, String> {
    match m.importer.as_str() {
        "gltf" | "model" => Ok(PackKind::Model),
        "image" => Ok(PackKind::Texture),
        "material" => Ok(PackKind::Material),
        "audio" => Ok(PackKind::Audio),
        "font" => Ok(PackKind::Font),
        "world" => Ok(PackKind::World),
        "scene" => Ok(PackKind::Scene),
        "prefab" => Ok(PackKind::Prefab),
        _ => Err(format!("unsupported pack importer {}", m.importer)),
    }
}
pub(crate) fn reference(
    root: &AssetRoot,
    registry: &AssetRegistry,
    id: Option<crate::AssetId>,
    hint: &str,
    expected: PackKind,
) -> Result<(), String> {
    root.virtual_path(hint).map_err(|e| e.to_string())?;
    let path = registry.resolve(id, hint).map_err(|e| e.to_string())?;
    let metadata = registry
        .metadata(path.as_str())
        .map_err(|e| e.to_string())?
        .ok_or_else(|| format!("pack reference {} is not registered", path.as_str()))?;
    if kind(metadata)? != expected {
        return Err(format!("wrong type for packed reference {}", path.as_str()));
    }
    Ok(())
}

pub(crate) fn validate_scene_document(
    root: &AssetRoot,
    assets: &AssetRegistry,
    bytes: &[u8],
    components: &Arc<engine_scene::ComponentRegistry>,
) -> Result<engine_scene::SceneDocument, String> {
    if bytes.len() > engine_scene::MAX_SCENE_BYTES {
        return Err("scene exceeds16MiB".into());
    }
    let document: engine_scene::SceneDocument =
        serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    let scene = crate::prefab::resolve_scene_document(root, assets, &document, components.clone())?;
    // A usable persistent type must also be encodable; validation never rewrites
    // the source document, so game payloads/migrations retain their original bytes.
    scene.to_document().map_err(|error| error.to_string())?;
    for entity in scene.entities() {
        if let Some(engine_scene::ColliderShape::CookedMesh { source }) =
            scene.collider_shape(entity)
        {
            reference(root, assets, source.id(), source.as_str(), PackKind::Model)?;
        }
        if let Some(model) = scene.model(entity) {
            reference(root, assets, model.id(), model.as_str(), PackKind::Model)?;
        }
        if let Some(material) = scene.material(entity) {
            reference(
                root,
                assets,
                material.id(),
                material.as_str(),
                PackKind::Material,
            )?;
        }
    }
    Ok(document)
}
