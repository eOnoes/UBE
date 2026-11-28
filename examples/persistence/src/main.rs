#[cfg(feature = "playtest-headless")]
mod install_check;
use engine::{AppConfig, AssetRoot, CameraMode, ResourceReference, save_control::SaveHandle};
use engine_persistence::{Demo, Factory, PREFAB_PATH};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(windows)]
    if engine::diagnostics::is_native_exit_observer() {
        let identity = engine::save_format::GameIdentity::new("ube-examples", "persistence")?;
        engine::diagnostics::observe_native_exit(
            "Depot Row",
            &identity,
            env!("CARGO_PKG_VERSION"),
        )?;
        return Ok(());
    }
    let mut args = std::env::args().skip(1);
    #[cfg(feature = "playtest-headless")]
    let mut install_check = None;
    let mut explicit = None;
    let mut commands = false;
    let mut mesh_commands = false;
    let mut mesh_source = "models/BoxTextured.glb".to_string();
    let mut mesh_node = 1;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            #[cfg(feature = "playtest-headless")]
            "--check-install" if install_check.is_none() => {
                let phase = args.next().ok_or("missing install check phase")?;
                let directory =
                    std::path::PathBuf::from(args.next().ok_or("missing install check output")?);
                install_check = Some((phase, directory));
            }
            "--root" if explicit.is_none() => {
                explicit = Some(std::path::PathBuf::from(
                    args.next().ok_or("missing asset root")?,
                ))
            }
            "--commands" if !commands => commands = true,
            "--mesh-commands" if !mesh_commands => mesh_commands = true,
            "--mesh-source" => mesh_source = args.next().ok_or("missing mesh source")?,
            "--mesh-node" => mesh_node = args.next().ok_or("missing mesh node")?.parse()?,
            _ => {
                return Err(
                    "Usage: engine-persistence [--root ASSET_DIR_OR_PACK] [--commands | --mesh-commands [--mesh-source PATH] [--mesh-node INDEX]]]".into(),
                );
            }
        }
    }
    let game_id = if commands {
        "commands"
    } else if mesh_commands {
        "mesh-commands"
    } else {
        "persistence"
    };
    #[cfg(feature = "playtest-headless")]
    if let Some((phase, dir)) = &install_check {
        if commands
            || mesh_commands
            || explicit.is_some()
            || !matches!(phase.as_str(), "save" | "restore")
        {
            return Err(
                "use --check-install save|restore NEW_TEST_DIRECTORY with the packaged game".into(),
            );
        }
        install_check::prepare_profile(phase, dir)?;
    }
    let identity = engine::save_format::GameIdentity::new("ube-examples", game_id)?;
    let paths = engine::user_data::UserDataPaths::from_roaming(&identity)?;
    let logs = engine::diagnostics::init_game_logging(&paths, env!("CARGO_PKG_VERSION"))?;
    let root = AssetRoot::discover(explicit.as_deref())?;
    if commands && mesh_commands {
        return Err("Choose one command example".into());
    }
    if mesh_commands {
        let (scene, game) =
            engine_persistence::mesh_commands::MeshCommandExample::create(&mesh_source, mesh_node)?;
        engine::run(
            AppConfig::new("UBE Collision Update Check")
                .with_asset_root(root.path())
                .with_scene(scene)
                .with_identity("ube-examples", "mesh-commands")?
                .with_workspace_scene_path("artifacts/runtime/mesh-commands.scene.json")
                .with_input_map(engine_persistence::mesh_commands::input_map()?)
                .with_game_plugin(game)
                .with_camera_mode(CameraMode::FirstPerson)
                .with_asset_commit_budget(engine::CommitBudget {
                    bytes: 64 * 1024,
                    time: std::time::Duration::from_millis(3),
                })
                .without_audio(),
        )?;
        return Ok(());
    }
    if commands {
        let (scene, game) = engine_persistence::commands::CommandExample::create(&root)?;
        engine::run(
            AppConfig::new("UBE Deferred Commands")
                .with_asset_root(root.path())
                .with_scene(scene)
                .with_workspace_scene_path("artifacts/runtime/commands.scene.json")
                .with_input_map(engine_persistence::commands::input_map()?)
                .with_game_plugin(game)
                .with_camera_mode(CameraMode::ThirdPerson)
                .without_audio(),
        )?;
        return Ok(());
    }
    let components = engine_persistence::registry()?;
    let tree = engine::load_prefab_blueprint(
        &root,
        &ResourceReference {
            path: PREFAB_PATH.into(),
            id: None,
        },
        components.clone(),
    )?;
    let handle = SaveHandle::new();
    let (scene, game) = Demo::create(&tree, components, handle.clone())?;
    let input = engine_persistence::input_map()?;
    let config = AppConfig::new("UBE persistence example")
        .with_asset_root(root.path())
        .with_scene(scene)
        .with_identity("ube-examples", "persistence")?
        .with_game_settings_menu(engine::input::InputKey::F2)
        .with_save_control(handle.clone(), "0.1")
        .with_save_factory(Factory(handle.clone()))
        .with_input_map(input)
        .with_game_plugin(game)
        .with_camera_mode(CameraMode::ThirdPerson)
        .with_footstep_sound_path("audio/footstep.wav");
    #[cfg(feature = "playtest-headless")]
    if let Some((phase, dir)) = install_check {
        return install_check::run(config.without_audio(), &handle, &root, &phase, &dir);
    }
    #[cfg(windows)]
    if let Some(logs) = &logs
        && let Err(error) = logs.start_native_exit_observer()
    {
        eprintln!("Native exit reporting unavailable: {error}");
    }
    if let Err(error) = engine::run(config) {
        engine::diagnostics::report_graphics_startup_failure("Depot Row", &error, logs.as_ref());
        return Err(error.into());
    }
    Ok(())
}
