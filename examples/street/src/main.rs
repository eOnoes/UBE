use engine::{
    AssetRoot, AssetRootSource, diagnostics, save_control::SaveHandle, save_format::GameIdentity,
    user_data::UserDataPaths,
};
use std::{path::PathBuf, process::ExitCode};
fn run() -> Result<(), String> {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let handle = SaveHandle::new();
    let discovered = AssetRoot::discover(None);
    let dev_assets = root.join("assets");
    // Preserve the development save profile when launched from its original checkout.
    let in_checkout = discovered.as_ref().is_ok_and(|assets| {
        assets.source() == AssetRootSource::Development
            && dev_assets
                .canonicalize()
                .is_ok_and(|path| path == assets.path() || !assets.path().exists())
    });
    let dev_data = root.join("artifacts/runtime/integrated-street");
    let identity = GameIdentity::new(engine_street::STUDIO_ID, engine_street::GAME_ID)?;
    let paths = if in_checkout {
        std::fs::create_dir_all(&dev_data).map_err(|e| e.to_string())?;
        UserDataPaths::from_base(&dev_data, &identity)
    } else {
        UserDataPaths::from_roaming(&identity)
    }
    .map_err(|e| e.to_string())?;
    let logs = diagnostics::init_game_logging(&paths, env!("CARGO_PKG_VERSION"))
        .map_err(|e| e.to_string())?;
    let assets = if in_checkout {
        AssetRoot::discover(Some(&dev_assets))
    } else {
        discovered
    }
    .map_err(|error| error.to_string())?;
    let (scene, game) = engine_street::create_from_assets(
        &assets,
        handle.clone(),
        engine_street::MODEL,
        engine_street::GeometryMode::Primitives,
    )?;
    let config = if in_checkout {
        engine_street::config(scene, game, &dev_assets, &dev_data, handle)?
    } else {
        engine_street::game_config(scene, game, handle)?
            .with_asset_root(assets.path())
            .with_workspace_scene_path(paths.root().join("workspace.scene.json"))
    };
    let config = config
        .with_game_settings_menu(engine::InputKey::F2)
        .with_audio_output(Default::default());
    engine::run(config).map_err(|error| {
        diagnostics::report_graphics_startup_failure("Integrated Street", &error, logs.as_ref());
        error.to_string()
    })
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "street startup or runtime failed");
            eprintln!("UBE street: {error}");
            ExitCode::FAILURE
        }
    }
}
