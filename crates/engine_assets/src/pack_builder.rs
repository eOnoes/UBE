//! Streaming release producer preserving registered source IDs and virtual paths.
use crate::scene_validation::{kind, validate_scene_document};
use crate::{
    AssetMetadata, AssetRegistry, AssetRoot,
    cook_cache::{self, CookLimits, CookSnapshot},
    pack::{PACK_BLOB_LIMIT, PackInput, PackKind, PackWriteReport},
};
use std::{
    io::{Seek, Write},
    path::Path,
};
fn copy_runtime(root: &AssetRoot, path: &str, expected: &AssetMetadata) -> Result<Vec<u8>, String> {
    let metadata: AssetMetadata = serde_json::from_slice(
        &root
            .read_limited(format!("{path}.meta"), 64 * 1024)
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    if &metadata != expected {
        return Err("metadata changed since registry scan; refresh and retry".into());
    }
    root.read_limited(path, PACK_BLOB_LIMIT)
        .map_err(|e| e.to_string())
}
fn produce(
    components: &std::sync::Arc<engine_scene::ComponentRegistry>,
    root: &AssetRoot,
    registry: &AssetRegistry,
    cache: &Path,
    policy: &crate::CookCachePolicy,
    path: &str,
    meta: &AssetMetadata,
) -> Result<PackInput, String> {
    let format = kind(meta)?;
    let options = meta
        .settings
        .get("cook")
        .cloned()
        .unwrap_or_else(|| serde_json::json!({}));
    let lower = path.to_ascii_lowercase();
    let limit = PACK_BLOB_LIMIT as usize;
    let limits = CookLimits::default();
    let capture =
        |version| CookSnapshot::capture(root, registry, path, options.clone(), version, limits);
    let bytes = match format {
        PackKind::Model => {
            if lower.ends_with(".ubem") {
                let bytes = copy_runtime(root, path, meta)?;
                crate::model_codec::decode_model(&bytes, limit)?;
                bytes
            } else {
                let (config, _) = crate::model_codec::parse_cook_settings(&options)?;
                let s = CookSnapshot::capture_selected_model(
                    root,
                    registry,
                    path,
                    options.clone(),
                    crate::model_codec::MODEL_COOK_VERSION,
                    limits,
                )?;
                let b = cook_cache::get_or_build_with_policy(cache, &s, policy, |s| {
                    crate::model_codec::cook_model(s, config, limit)
                })?
                .bytes;
                crate::model_codec::decode_model(&b, limit)?;
                b
            }
        }
        PackKind::Material => {
            if lower.ends_with(".ubemat") {
                let bytes = copy_runtime(root, path, meta)?;
                crate::material_codec::decode_material(&bytes, limit)?;
                bytes
            } else {
                if !options.as_object().is_some_and(|o| o.is_empty()) {
                    return Err("unsupported material settings.cook".into());
                }
                let s = capture(crate::material_codec::MATERIAL_COOK_VERSION)?;
                let b = cook_cache::get_or_build_with_policy(cache, &s, policy, |s| {
                    crate::material_codec::cook_material(s, limit)
                })?
                .bytes;
                crate::material_codec::decode_material(&b, limit)?;
                b
            }
        }
        PackKind::Texture => {
            let s = capture(cook_cache::COOK_VERSION)?;
            let config = cook_cache::TextureCookOptions::for_source(
                options.clone(),
                s.source_bytes(),
                limit,
            )?;
            let b = cook_cache::get_or_build_with_policy(cache, &s, policy, |s| {
                cook_cache::cook_texture(s, config)
            })?
            .bytes;
            let d = crate::DdsTexture::parse(&b, limit)?;
            if d.format != config.format || d.color_space != config.color_space {
                return Err("cached texture format/space conflicts with recipe".into());
            }
            b
        }
        PackKind::Audio => {
            let config: engine_audio::cook::AudioCookOptions =
                serde_json::from_value(options.clone())
                    .map_err(|e| format!("audio settings.cook: {e}"))?;
            config.validate()?;
            let s = CookSnapshot::capture(
                root,
                registry,
                path,
                options.clone(),
                engine_audio::cook::AUDIO_COOK_VERSION,
                CookLimits {
                    file_bytes: engine_audio::MAX_AUDIO_INPUT,
                    input_bytes: engine_audio::MAX_AUDIO_INPUT + 64 * 1024,
                    output_bytes: engine_audio::MAX_AUDIO_INPUT,
                    ..limits
                },
            )?;
            let b = cook_cache::get_or_build_with_policy(cache, &s, policy, |s| {
                engine_audio::cook::cook_audio(
                    s.source_bytes(),
                    config,
                    256 * 1024 * 1024,
                    engine_audio::MAX_AUDIO_INPUT,
                )
            })?
            .bytes;
            if !b.starts_with(b"OggS") {
                return Err("packed audio is not Ogg".into());
            }
            engine_audio::AudioClip::decode_bytes_limited(&b, path, 256 * 1024 * 1024)
                .map_err(|e| e.to_string())?;
            b
        }
        PackKind::Font | PackKind::Scene | PackKind::Prefab | PackKind::World => {
            if !options.as_object().is_some_and(|o| o.is_empty()) {
                return Err(
                    "unsupported document/font settings.cook; expected empty object".into(),
                );
            }
            let s = CookSnapshot::capture(
                root,
                registry,
                path,
                options.clone(),
                if format == PackKind::Prefab {
                    "ube-pack-prefab-1"
                } else {
                    "ube-pack-document-1"
                },
                CookLimits {
                    file_bytes: if format == PackKind::Prefab {
                        engine_scene::MAX_PREFAB_BYTES
                    } else {
                        16 * 1024 * 1024
                    },
                    ..limits
                },
            )?;
            let bytes = s.source_bytes();
            if format == PackKind::Font {
                ab_glyph::FontRef::try_from_slice(bytes)
                    .map_err(|e| format!("invalid packed font {path}: {e}"))?;
            } else if format == PackKind::World {
                crate::world_catalog::validate_catalog_assets(root, registry, bytes, components)?;
            } else if format == PackKind::Prefab {
                crate::prefab::prepare_prefab_bytes(
                    root,
                    registry,
                    path,
                    bytes,
                    components.clone(),
                )?;
            } else {
                validate_scene_document(root, registry, bytes, components)?;
            }
            bytes.to_vec()
        }
    };
    Ok(PackInput {
        path: path.into(),
        kind: format,
        metadata: meta.clone(),
        bytes,
    })
}
/// All registered resources are packed; model/material leaf data is embedded by their cookers.
/// Source bytes/sidecars are read-only; derived cache writes occur only at the explicit cache.
pub fn build_pack(
    root: &AssetRoot,
    registry: &AssetRegistry,
    cache: &Path,
    output: &mut (impl Write + Seek),
) -> Result<PackWriteReport, String> {
    build_pack_with_policy(
        root,
        registry,
        cache,
        &crate::CookCachePolicy::default(),
        output,
    )
}
pub fn build_pack_with_policy(
    root: &AssetRoot,
    registry: &AssetRegistry,
    cache: &Path,
    policy: &crate::CookCachePolicy,
    output: &mut (impl Write + Seek),
) -> Result<PackWriteReport, String> {
    build_pack_with_registry(root, registry, cache, policy, Default::default(), output)
}
/// Supply the game's actual codecs. Source bytes are preserved; writer errors
/// can leave a partial stream, so callers publish only a successful result.
pub fn build_pack_with_registry(
    root: &AssetRoot,
    registry: &AssetRegistry,
    cache: &Path,
    policy: &crate::CookCachePolicy,
    components: std::sync::Arc<engine_scene::ComponentRegistry>,
    output: &mut (impl Write + Seek),
) -> Result<PackWriteReport, String> {
    policy.validate()?;
    if root.is_packed() {
        return Err("pack build requires a loose source root".into());
    }
    let mut assets: Vec<_> = registry.registered_assets().collect();
    assets.sort_by_key(|(_, m)| m.id);
    if assets.is_empty() {
        return Err("no registered assets to pack".into());
    }
    crate::pack::write_pack(
        output,
        assets.into_iter().map(|(p, m)| {
            produce(&components, root, registry, cache, policy, p, m)
                .map_err(|e| format!("pack {p}: {e}"))
        }),
    )
}

/// Validate every mapped blob and its actual runtime content before accepting a release pack.
pub fn check_pack(root: &AssetRoot) -> Result<usize, String> {
    check_pack_with_registry(root, Default::default())
}
pub fn check_pack_with_registry(
    root: &AssetRoot,
    components: std::sync::Arc<engine_scene::ComponentRegistry>,
) -> Result<usize, String> {
    let pack = root.packed().ok_or("check-pack requires an asset bundle")?;
    let registry = AssetRegistry::scan(root).map_err(|e| e.to_string())?;
    for e in pack.entries() {
        let result = (|| -> Result<(), String> {
            let limit = match e.kind {
                PackKind::Font | PackKind::Scene | PackKind::World => 16 * 1024 * 1024,
                PackKind::Prefab => engine_scene::MAX_PREFAB_BYTES as u64,
                PackKind::Audio => engine_audio::MAX_AUDIO_INPUT as u64,
                _ => PACK_BLOB_LIMIT,
            };
            let bytes = root.read_view(&e.path, limit).map_err(|e| e.to_string())?;
            match e.kind {
                PackKind::Model => {
                    crate::model_codec::decode_model(&bytes, PACK_BLOB_LIMIT as usize)?;
                }
                PackKind::Material => {
                    crate::material_codec::decode_material(&bytes, PACK_BLOB_LIMIT as usize)?;
                }
                PackKind::Texture => {
                    crate::DdsTexture::parse(&bytes, PACK_BLOB_LIMIT as usize)?
                        .to_rgba8(PACK_BLOB_LIMIT as usize)?;
                }
                PackKind::Audio => {
                    engine_audio::AudioClip::decode_bytes_limited(
                        &bytes,
                        &e.path,
                        256 * 1024 * 1024,
                    )
                    .map_err(|e| e.to_string())?;
                }
                PackKind::Font => {
                    if bytes.len() > 16 * 1024 * 1024 {
                        return Err("font exceeds 16 MiB".into());
                    }
                    ab_glyph::FontRef::try_from_slice(&bytes).map_err(|e| e.to_string())?;
                }
                PackKind::World => crate::world_catalog::validate_catalog_assets(
                    root,
                    &registry,
                    &bytes,
                    &components,
                )?,
                PackKind::Scene => {
                    if bytes.len() > 16 * 1024 * 1024 {
                        return Err("scene/prefab exceeds 16 MiB".into());
                    }
                    validate_scene_document(root, &registry, &bytes, &components)?;
                }
                PackKind::Prefab => {
                    crate::prefab::prepare_prefab_bytes(
                        root,
                        &registry,
                        &e.path,
                        &bytes,
                        components.clone(),
                    )?;
                }
            }
            Ok(())
        })();
        result.map_err(|error| format!("packed {}: {error}", e.path))?;
    }
    Ok(pack.entries().count())
}
