//! Captured assets and file-session preparation before the native event loop.
use crate::{
    AppConfig, AssetRoot, RuntimeError,
    playtest::live::{Identity, Session},
};

pub(crate) fn prepare(
    config: &mut AppConfig,
    asset_root: &mut AssetRoot,
) -> Result<Option<Session>, RuntimeError> {
    prepare_with_checkpoint(config, asset_root, None)
}

pub(crate) fn prepare_with_checkpoint(
    config: &mut AppConfig,
    asset_root: &mut AssetRoot,
    checkpoint_tick: Option<u64>,
) -> Result<Option<Session>, RuntimeError> {
    config
        .prepare_component_registry()
        .map_err(RuntimeError::component)?;
    let Some(session) = config.take_playtest_session() else {
        return Ok(None);
    };
    if config.audio_output_settings().policy != engine_audio::AudioOutputPolicy::Disabled {
        return Err(RuntimeError::asset_settings(
            "live playtests require explicitly disabled physical audio",
        ));
    }
    let captured = asset_root
        .pin_for_replay(session.asset_limits)
        .map_err(RuntimeError::asset_path)?;
    let mut identity =
        Identity::new(config, captured.fingerprint()).map_err(RuntimeError::playtest)?;
    identity.checkpoint_tick = checkpoint_tick;
    *asset_root = captured.root().clone();
    config.set_captured_assets(captured);
    Ok(Some(
        Session::prepare(session, identity).map_err(RuntimeError::playtest)?,
    ))
}

pub(crate) fn initial_scene(
    config: &mut AppConfig,
    root: &AssetRoot,
    registry: &crate::AssetRegistry,
) -> Result<crate::Scene, RuntimeError> {
    config
        .prepare_component_registry()
        .map_err(RuntimeError::component)?;
    let mut scene = if let Some(scene) = config.take_initial_scene() {
        scene
    } else if config.scene_from_root() {
        crate::asset_runtime::load_scene_from_root_view(
            root,
            Some(registry),
            config.scene_path(),
            config.component_registry().clone(),
            true,
        )?
    } else {
        crate::asset_runtime::load_initial_scene_file_from_asset_root(
            root,
            registry,
            config.scene_path(),
            config.component_registry().clone(),
        )
        .map_err(RuntimeError::scene)?
    };
    if let Some(path) = &config.world_catalog_path {
        engine_assets::world_catalog::WorldCatalog::load(root, path)
            .and_then(|catalog| catalog.install(&mut scene))
            .map_err(|e| RuntimeError::asset_settings(&format!("world catalog {path}: {e}")))?;
    }
    crate::asset_runtime::enrich_scene(&mut scene, registry).map_err(RuntimeError::registry)?;
    for (_, asset, reason) in scene.unavailable_prefabs() {
        tracing::error!(%asset,%reason,"prefab source unavailable; showing an instance placeholder");
    }
    Ok(scene)
}
