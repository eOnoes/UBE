use engine::{AppConfig, AssetRoot, CameraMode, InputBinding, InputKey, InputMap};
use engine_modular_kit::{KitDoors, SCENE_PATH, TOGGLE_DOORS};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt().with_target(false).init();
    let mut args = std::env::args().skip(1);
    let root = match args.next().as_deref() {
        Some("--root") => AssetRoot::discover(Some(&std::path::PathBuf::from(
            args.next().ok_or("missing root")?,
        )))?,
        None => AssetRoot::discover(None)?,
        _ => return Err("Usage: engine-modular-kit [--root ASSET_DIR_OR_PACK]".into()),
    };
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }
    let mut scene = engine::load_scene_from_asset_root(&root, SCENE_PATH)?;
    let asset_path = root.path().to_owned();
    drop(root);
    let mut plugin = KitDoors::bind(&scene).map_err(std::io::Error::other)?;
    plugin
        .set_open(&mut scene, false)
        .map_err(std::io::Error::other)?;
    let mut map = InputMap::default();
    map.bind(TOGGLE_DOORS, InputBinding::Key(InputKey::E))?;
    engine::run(
        AppConfig::new("UBE modular building kit")
            .with_asset_root(asset_path)
            .with_scene(scene)
            .with_camera_mode(CameraMode::ThirdPerson)
            .with_input_map(map)
            .with_game_plugin(plugin)
            .with_workspace_scene_path("artifacts/runtime/modular-kit.scene.json")
            .without_audio(),
    )?;
    Ok(())
}
