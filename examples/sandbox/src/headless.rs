//! Public-facade headless runner and an explicitly selected diagnostic game fixture.
use engine::input::{InputKey, InputMap, InputSystem};
use engine::playtest::headless::{self, HeadlessScript};
use engine::playtest::{
    ReplayInput, live::LiveSessionConfig, screenshots::load_screenshot_plan, write_failure_new,
    write_json_new,
};
use engine::{
    AppConfig, AssetMetadata, AssetRoot, BoxCollider, CameraMode, GameContext, GameFeedback,
    GamePlugin, MaterialDocument, MaterialReference, ModelReference, Scene, Transform,
};
use std::{
    error::Error,
    ffi::OsString,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};
struct FixtureGame {
    tick: u64,
    sum: u64,
    inventory: u32,
    diverge: bool,
    log: Option<FixtureLog>,
}
enum FixtureLog {
    Error,
    Worker,
    Flood,
    Warning,
    Late,
}
impl GamePlugin for FixtureGame {
    fn playtest_state(&self) -> Option<String> {
        Some(format!(
            "fixture-v1:{}:{}:{}",
            self.tick, self.sum, self.inventory
        ))
    }
    fn fixed_update_with_context(
        &mut self,
        scene: &mut Scene,
        _: Duration,
        context: &GameContext<'_>,
    ) -> GameFeedback {
        self.tick += 1;
        self.sum = self.sum.wrapping_add(context.simulation_tick().sample(19));
        if self.tick == 15 {
            let entity = scene.spawn(Transform::default().with_translation([-1.2, 0., 0.]));
            if let Ok(reference) = ModelReference::new("spawn.glb") {
                scene.set_model(entity, Some(reference));
            }
        }
        if self.diverge && self.tick == 37 {
            self.inventory += 1;
        }
        if self.tick == 37 {
            match self.log {
                Some(FixtureLog::Error) => {
                    tracing::error!(target: "ube_fixture", "fixture game error")
                }
                Some(FixtureLog::Warning) => {
                    tracing::warn!(target: "ube_fixture", "fixture warning")
                }
                Some(FixtureLog::Worker) => {
                    if std::thread::spawn(
                        || tracing::error!(target: "ube_fixture_worker", "fixture worker error"),
                    )
                    .join()
                    .is_err()
                    {
                        tracing::error!("fixture worker panicked");
                    }
                }
                Some(FixtureLog::Flood) => {
                    let text = "💥".repeat(4096);
                    for index in 0..40 {
                        tracing::error!(target: "ube_fixture", index, detail = %text, "fixture flood");
                    }
                }
                _ => {}
            }
        }
        if self.tick == 90 && matches!(self.log, Some(FixtureLog::Late)) {
            tracing::error!(target: "ube_fixture", "fixture final tick error");
        }
        GameFeedback {
            respawn: (self.tick == 30).then_some([1., 2., 1.]),
            ..Default::default()
        }
    }
}
fn fixture(path: &Path) -> Result<(), Box<dyn Error>> {
    let source = AssetRoot::discover(None)?;
    let model = source.read_view("models/BoxTextured.glb", 32 * 1024 * 1024)?;
    fs::create_dir(path)?;
    let assets = path.join("assets");
    fs::create_dir(&assets)?;
    for (name, id) in [("model.glb", 1u128), ("spawn.glb", 2u128)] {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(assets.join(name))?;
        file.write_all(&model)?;
        let metadata = AssetMetadata {
            id: format!("{id:032x}").parse()?,
            importer: "gltf".into(),
            settings: Default::default(),
        };
        write_json_new(assets.join(format!("{name}.meta")), &metadata)?;
    }
    write_json_new(
        assets.join("red.material.json"),
        &MaterialDocument {
            base_color_factor: [0.8, 0.2, 0.1, 1.],
            metallic_factor: 0.,
            ..Default::default()
        },
    )?;
    write_json_new(
        assets.join("red.material.json.meta"),
        &AssetMetadata {
            id: "00000000000000000000000000000003".parse()?,
            importer: "material".into(),
            settings: Default::default(),
        },
    )?;
    let mut scene = Scene::new();
    let root = scene.try_spawn(Transform::default())?;
    scene.set_model(root, Some(ModelReference::new("model.glb")?));
    scene.try_set_material(root, Some(MaterialReference::new("red.material.json")?))?;
    let landmark = scene.try_spawn(Transform::default().with_translation([1.5, 1.2, -3.]))?;
    scene.set_model(landmark, Some(ModelReference::new("model.glb")?));
    let floor = scene.try_spawn(Transform::default().with_translation([0., -0.1, 0.]))?;
    scene.set_collider(floor, Some(BoxCollider::new([20., 0.1, 20.])?));
    engine::save_scene(path.join("scene.json"), &scene)?;
    let mut input = InputSystem::new(InputMap::default())?;
    let mut frames = Vec::new();
    for tick in 0..90 {
        for (at, key, pressed) in [
            (0, InputKey::W, true),
            (11, InputKey::Space, true),
            (12, InputKey::Space, false),
            (19, InputKey::V, true),
            (20, InputKey::V, false),
            (39, InputKey::V, true),
            (40, InputKey::V, false),
            (45, InputKey::W, false),
            (59, InputKey::ControlLeft, true),
            (60, InputKey::ControlLeft, false),
            (69, InputKey::ControlLeft, true),
            (70, InputKey::ControlLeft, false),
            (69, InputKey::V, true),
            (70, InputKey::V, false),
        ] {
            if tick == at {
                input.key(key, pressed, false);
            }
        }
        frames.push(ReplayInput::capture(&input.consume(), [0.25, 0.1])?);
    }
    let mut script = HeadlessScript::new([0., 1., 3.], frames);
    script.initial_look = [0.25, 0.1];
    script.seed = Some(42);
    script.camera_mode = Some(CameraMode::ThirdPerson);
    script.save_new(path.join("record-script.json"))?;
    script.inputs.clear();
    script.save_new(path.join("replay-script.json"))?;
    Ok(())
}
fn execute(
    config: AppConfig,
    args: &[OsString],
    mut capture: Option<engine::playtest::logs::LogCapture>,
) -> Result<bool, Box<dyn Error>> {
    if args.first().is_some_and(|a| a == "fixture") {
        if args.len() != 2 {
            return Err("usage: --headless fixture NEW_DIR".into());
        }
        fixture(Path::new(&args[1]))?;
        return Ok(true);
    }
    if args.len() < 4 || !args.first().is_some_and(|a| a == "record" || a == "replay") {
        return Err("usage: --headless record|replay SCRIPT TRACE NEW_REPORT [SCENE] [--screenshots PLAN] [--fixture-game MODE] [--assert-no-errors]".into());
    }
    let script = HeadlessScript::load(&args[1])?;
    let mut session = if args[0] == "record" {
        LiveSessionConfig::record(&args[2], &args[3], script.inputs.len())
    } else {
        LiveSessionConfig::replay(&args[2], &args[3])
    };
    let mut config = config.without_audio();
    let mut scene = false;
    let mut index = 4;
    while index < args.len() {
        if args[index] == "--screenshots" {
            let plan = args
                .get(index + 1)
                .ok_or("--screenshots requires PLAN_JSON")?;
            session = session.with_screenshots(load_screenshot_plan(plan)?);
            index += 2;
        } else if args[index] == "--fixture-game" {
            let kind = args.get(index + 1).ok_or("--fixture-game requires MODE")?;
            let log = match kind.to_str() {
                Some("normal" | "diverge") => None,
                Some("log-error") => Some(FixtureLog::Error),
                Some("worker-error") => Some(FixtureLog::Worker),
                Some("log-flood") => Some(FixtureLog::Flood),
                Some("log-warning") => Some(FixtureLog::Warning),
                Some("late-error") => Some(FixtureLog::Late),
                _ => return Err("invalid fixture game mode".into()),
            };
            config = config.with_game_plugin(FixtureGame {
                tick: 0,
                sum: 0,
                inventory: 4,
                diverge: kind == "diverge",
                log,
            });
            index += 2;
        } else if args[index] == "--assert-no-errors" {
            session = session.with_log_assertions(
                capture
                    .take()
                    .ok_or("missing collector or duplicate --assert-no-errors")?,
            );
            index += 1;
        } else {
            if scene || args[index].to_string_lossy().starts_with("--") {
                return Err("unexpected headless argument".into());
            }
            config = config.with_scene_path(&args[index]);
            scene = true;
            index += 1;
        }
    }
    let report = headless::run(config.with_playtest_session(session), script)?;
    Ok(report.passed)
}
pub fn run(config: AppConfig, capture: Option<engine::playtest::logs::LogCapture>) -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(2).collect();
    match execute(config, &args, capture) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => {
            eprintln!("headless session failed; inspect its JSON report");
            ExitCode::FAILURE
        }
        Err(error) => {
            if args.first().is_some_and(|a| a == "record" || a == "replay")
                && let Some(path) = args.get(3)
            {
                let _ = write_failure_new(
                    PathBuf::from(path),
                    &engine::playtest::PlaytestError::Invalid(error.to_string()),
                );
            }
            eprintln!("headless: {error}");
            let mut source = error.source();
            while let Some(error) = source {
                eprintln!("caused by: {error}");
                source = error.source();
            }
            ExitCode::FAILURE
        }
    }
}
