mod asset_root_check;
mod frame_limits_check;
mod model_pose_check;
mod runtime_asset_check;
mod scene_material_check;
mod settings;
mod sound_check;
use engine::{
    ActionState, AppConfig, BoxCollider, Entity, GameFeedback, GamePlugin, HudColorRole, HudMeter,
    HudModel, HudPanel, HudSlot, HudToast, InputBinding, InputCommand, InputContext, InputKey,
    InputMap, InputMouseButton, ModelReference, PlayerSnapshot, Scene, Transform,
};
use std::{error::Error, io, path::PathBuf, process::ExitCode, time::Duration};
const MODEL: &str = "assets/models/BoxTextured.glb";
struct PhysicsSyncCheck {
    tick: u32,
    far: Option<Entity>,
    enabled: bool,
    pedestal: Option<Entity>,
}
impl PhysicsSyncCheck {
    #[allow(deprecated)] // Verify the old rebuild flag cannot reset actor state.
    fn action(&mut self, action: &str, scene: &mut Scene, player: PlayerSnapshot) -> GameFeedback {
        if action == "primary_use" {
            if let Some(entity) = self.pedestal.take() {
                scene.despawn(entity);
            } else if let Ok(collider) = BoxCollider::new([0.5, 0.1, 0.5]) {
                let feet = player.position[1]
                    - engine::CharacterConfig::default().capsule_center_height(player.stance);
                let entity = scene.spawn(Transform::default().with_translation([
                    player.position[0],
                    feet + 0.1,
                    player.position[2],
                ]));
                scene.set_collider(entity, Some(collider));
                self.pedestal = Some(entity);
            }
            eprintln!("SYNC_PEDESTAL enabled={}", self.pedestal.is_some());
            return GameFeedback::default();
        }
        if action == "interact" {
            self.enabled = !self.enabled;
            if let Some(far) = self.far {
                let collider = if self.enabled {
                    BoxCollider::new([0.2; 3]).ok()
                } else {
                    None
                };
                if !scene.set_collider(far, collider) {
                    eprintln!("SYNC_FAILED stale collider");
                }
            } else {
                eprintln!("SYNC_FAILED missing collider");
            }
            eprintln!(
                "SYNC_ACTION y={:.5} stance={} enabled={}",
                player.position[1],
                player.stance.label(),
                self.enabled
            );
            return GameFeedback {
                physics_changed: true,
                ..GameFeedback::default()
            };
        }
        GameFeedback::default()
    }
}
impl GamePlugin for PhysicsSyncCheck {
    fn fixed_update_with_actions(
        &mut self,
        scene: &mut Scene,
        step: Duration,
        player: PlayerSnapshot,
        actions: &ActionState,
    ) -> GameFeedback {
        let mut feedback = GameFeedback::default();
        for action in ["primary_use", "interact"] {
            if actions.in_context("gameplay").just_pressed(action) {
                feedback = self.action(action, scene, player);
            }
        }
        self.fixed_update(scene, step, player);
        feedback
    }
    fn fixed_update(
        &mut self,
        _scene: &mut Scene,
        _step: Duration,
        player: PlayerSnapshot,
    ) -> GameFeedback {
        self.tick += 1;
        if self.tick.is_multiple_of(2) && tracing::enabled!(tracing::Level::DEBUG) {
            eprintln!(
                "SYNC_SAMPLE y={:.5} x={:.5} stance={} grounded={}",
                player.position[1],
                player.position[0],
                player.stance.label(),
                player.grounded
            );
        }
        GameFeedback::default()
    }
    fn on_scene_replaced(&mut self, scene: &mut Scene) {
        self.pedestal = scene.entities().into_iter().find(|entity| {
            scene
                .collider(*entity)
                .is_some_and(|shape| shape.half_extents() == [0.5, 0.1, 0.5])
        });
        self.far = scene.entities().into_iter().find(|entity| {
            scene
                .local_transform(*entity)
                .is_some_and(|t| (t.translation[0] - 6.0).abs() < 0.001)
        });
        eprintln!("SYNC_RELOADED");
    }
    fn hud(&self) -> HudModel {
        HudModel {
            panels: vec![HudPanel {
                title: "Collision synchronization check".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }
}

struct MutationCheck {
    mode: String,
    tick: u32,
    entity: Entity,
    instances: Vec<Entity>,
    model: ModelReference,
    alternate: ModelReference,
    missing: ModelReference,
    start_signal: Option<PathBuf>,
    failed: bool,
    replaced: bool,
    assets_pending: usize,
    rendered_tick: Option<u32>,
    finished: bool,
}
impl MutationCheck {
    fn marker(&self, step: &str) {
        eprintln!("MUTATION_CHECK mode={} step={step} ok", self.mode);
    }
    fn populate(&mut self, scene: &mut Scene, count: usize) {
        for i in 0..count {
            let transform = Transform::default()
                .with_translation([(i % 8) as f32 * 1.15 - 4.0, 0.8, -((i / 8) as f32) * 1.2])
                .with_scale(0.4);
            let e = scene.spawn(transform);
            if !scene.set_model(e, Some(self.model.clone())) {
                self.failed = true;
            }
            self.instances.push(e);
        }
    }
    fn invalid_inputs(&mut self, scene: &mut Scene) {
        for t in [
            Transform {
                rotation: [0.0; 4],
                ..Default::default()
            },
            Transform {
                translation: [f32::NAN, 0.0, 0.0],
                ..Default::default()
            },
            Transform {
                scale: [-1.0; 3],
                ..Default::default()
            },
        ] {
            match scene.try_spawn(t) {
                Ok(entity) => {
                    scene.despawn(entity);
                    self.failed = true;
                    eprintln!("MUTATION_CHECK invalid input accepted-bad");
                }
                Err(error) => eprintln!("MUTATION_CHECK invalid input rejected: {error}"),
            }
        }
    }
}
impl GamePlugin for MutationCheck {
    fn on_asset_stats(&mut self, stats: engine::AssetStats, _: engine::CommitReport) {
        self.assets_pending = stats.pending;
    }

    fn fixed_update_with_actions(
        &mut self,
        scene: &mut Scene,
        step: Duration,
        player: PlayerSnapshot,
        actions: &ActionState,
    ) -> GameFeedback {
        let mut commands = Vec::new();
        if self.mode == "input-routing" {
            let game = actions.in_context("gameplay");
            if game.just_pressed("interact") {
                eprintln!("MUTATION_ACTION Interact");
            }
            if game.just_pressed("zoom") {
                eprintln!("MUTATION_ACTION Zoom");
            }
            if game.just_pressed("primary_use") {
                eprintln!("MUTATION_ACTION PrimaryUse");
            }
            if game.just_pressed("open_menu") {
                if let Ok(command) = InputCommand::push_context("menu") {
                    commands.push(command);
                }
                eprintln!("MUTATION_MENU open-requested");
            }
            if game.just_pressed("rebind_interact") {
                if let Ok(command) =
                    InputCommand::rebind("interact", InputBinding::Key(InputKey::F))
                {
                    commands.push(command);
                }
                eprintln!("MUTATION_REBIND requested");
            }
            let menu = actions.in_context("menu");
            if menu.just_pressed("confirm") {
                eprintln!("MUTATION_ACTION MenuConfirm");
            }
            if menu.just_pressed("close_menu") {
                commands.push(InputCommand::PopContext);
                eprintln!("MUTATION_MENU close-requested");
            }
        }
        self.fixed_update(scene, step, player);
        GameFeedback {
            input_commands: commands,
            ..GameFeedback::default()
        }
    }
    fn on_scene_replaced(&mut self, scene: &mut Scene) {
        self.instances.clear();
        if let Some(entity) = scene
            .entities()
            .into_iter()
            .find(|e| scene.model(*e).is_some())
        {
            self.entity = entity;
        }
        self.replaced = true;
        self.marker("scene-replaced");
    }

    fn hud(&self) -> HudModel {
        let mut hud = HudModel {
            panels: vec![HudPanel {
                title: "Mutation check".into(),
                lines: vec!["Public API regression fixture".into()],
                meters: vec![HudMeter {
                    label: "Fixture readiness".into(),
                    value: 100.0,
                    maximum: 100.0,
                    role: HudColorRole::Positive,
                }],
            }],
            ..Default::default()
        };
        if self.mode == "hud" {
            hud.panels[0].title = "SYSTEMS CHECK".into();
            hud.panels[0].meters[0].label = "Calibration".into();
            hud.panels[0].meters[0].value = 62.0;
            hud.panels[0].meters[0].role = HudColorRole::Accent;
            hud.panels.push(HudPanel {
                title: "LOCAL SESSION".into(),
                lines: vec![
                    "Game-owned labels".into(),
                    "No survival rules in engine UI".into(),
                ],
                ..Default::default()
            });
            hud.slots = (1..=4)
                .map(|i| HudSlot {
                    label: format!("Slot {i}"),
                    detail: "Fixture".into(),
                    selected: i == 2,
                })
                .collect();
            hud.prompt = "Prompt supplied by the application".into();
            hud.crosshair = true;
            hud.toasts = vec![HudToast {
                id: 1,
                text: "TIMED NOTICE".into(),
                duration: Duration::from_secs(4),
                role: HudColorRole::Warning,
            }];
        }
        hud
    }
    fn fixed_update(&mut self, scene: &mut Scene, _: Duration, _: PlayerSnapshot) -> GameFeedback {
        if self.start_signal.as_ref().is_some_and(|p| !p.exists()) {
            return GameFeedback::default();
        }
        self.tick += 1;
        if self.mode == "reload"
            && self.replaced
            && scene
                .local_transform(self.entity)
                .is_some_and(|t| t.rotation != Transform::default().rotation)
        {
            self.failed = true;
            eprintln!("MUTATION_CHECK reload introduced unsolicited rotation accepted-bad");
        }
        if self.tick == 8 {
            self.marker("triggered");
            match self.mode.as_str() {
                "spawn" => self.populate(scene, 64),
                "swap-model" | "oversized-texture" => {
                    self.failed |= !scene.set_model(self.entity, Some(self.alternate.clone()));
                }
                "missing-model" => {
                    self.failed |= !scene.set_model(self.entity, Some(self.missing.clone()));
                }
                "invalid-input" => self.invalid_inputs(scene),
                _ => {}
            }
        }
        if self.mode == "missing-model" && self.tick == 20 {
            self.failed |= !scene.set_model(self.entity, Some(self.model.clone()));
        }
        if self.mode == "churn" && (8..=600).contains(&self.tick) {
            for e in self.instances.drain(..) {
                scene.despawn(e);
            }
            self.populate(scene, 50);
        }
        if self.tick >= 38 && self.assets_pending == 0 && self.rendered_tick.is_none() {
            self.marker("rendered");
            self.rendered_tick = Some(self.tick);
        }
        let finish_tick = if self.mode == "churn" { 600 } else { 68 };
        if self.tick >= finish_tick
            && self.rendered_tick.is_some_and(|tick| self.tick >= tick + 2)
            && !self.finished
        {
            self.finished = true;
            if self.failed {
                eprintln!("MUTATION_CHECK mode={} step=finished failed", self.mode);
            } else {
                self.marker("finished");
            }
        }
        GameFeedback::default()
    }
}
fn run() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .with_ansi(false)
        .init();
    let mut args = std::env::args().skip(1);
    let mode = args
        .next()
        .ok_or_else(|| io::Error::other("expected mutation mode"))?;
    if mode == "scene-materials" {
        return scene_material_check::run();
    }
    if mode == "model-poses" {
        return model_pose_check::run();
    }
    if mode == "frame-limits" {
        return frame_limits_check::run();
    }
    if mode == "sound-assets" {
        return sound_check::run();
    }
    if mode == "runtime-assets" {
        return runtime_asset_check::run();
    }
    if mode == "asset-root" {
        return asset_root_check::run();
    }
    if mode == "settings" {
        return settings::run();
    }
    if ![
        "spawn",
        "swap-model",
        "missing-model",
        "churn",
        "invalid-input",
        "reload",
        "oversized-texture",
        "input-routing",
        "interpolation",
        "physics-sync",
        "hud",
    ]
    .contains(&mode.as_str())
    {
        return Err(io::Error::other("unknown mutation mode").into());
    }
    let start_signal = if args.next().as_deref() == Some("--start-signal") {
        args.next().map(PathBuf::from)
    } else {
        None
    };
    let mut input_map = InputMap::default();
    input_map.bind("interact", InputBinding::Key(InputKey::E))?;
    input_map.bind(
        "primary_use",
        InputBinding::MouseButton(InputMouseButton::Left),
    )?;
    input_map.bind("zoom", InputBinding::Wheel(engine::WheelDirection::Up))?;
    input_map.bind("open_menu", InputBinding::Key(InputKey::Tab))?;
    input_map.bind("rebind_interact", InputBinding::Key(InputKey::R))?;
    input_map.add_context(InputContext::new("menu")?)?;
    input_map.bind_in("menu", "confirm", InputBinding::Key(InputKey::Enter))?;
    input_map.bind_in("menu", "close_menu", InputBinding::Key(InputKey::Escape))?;
    let mut scene = Scene::new();
    let model = ModelReference::new(MODEL)?;
    let entity = scene.spawn(Transform::default().with_translation([0.0, 1.0, 0.0]));
    if !scene.set_model(entity, Some(model.clone())) {
        return Err(io::Error::other("could not attach model").into());
    }
    // Keep real, independently textured geometry visible when the mutated asset is rejected.
    if mode == "oversized-texture" {
        let reference = scene.try_spawn(
            Transform::default()
                .with_translation([-1.5, 1.0, 0.0])
                .with_scale(1.5),
        )?;
        if !scene.set_model(reference, Some(model.clone())) {
            return Err(io::Error::other("could not attach retained reference model").into());
        }
    }
    let floor = scene.spawn(Transform::default().with_translation([0.0, -0.1, 0.0]));
    if !scene.set_collider(floor, Some(BoxCollider::new([20.0, 0.1, 20.0])?)) {
        return Err(io::Error::other("could not attach floor collider").into());
    }
    if mode == "physics-sync" {
        let far = scene.spawn(Transform::default().with_translation([6.0, 0.5, 0.0]));
        scene.set_collider(far, Some(BoxCollider::new([0.2; 3])?));
        engine::run(
            AppConfig::new("UBE Mutation Check - physics-sync")
                .with_scene(scene)
                .with_input_map(input_map)
                .with_game_plugin(PhysicsSyncCheck {
                    tick: 0,
                    far: Some(far),
                    enabled: true,
                    pedestal: None,
                })
                .with_workspace_scene_path("artifacts/runtime/physics-sync.scene.json")
                .without_audio(),
        )?;
        return Ok(());
    }
    let plugin = MutationCheck {
        mode: mode.clone(),
        tick: 0,
        entity,
        instances: Vec::new(),
        model,
        alternate: ModelReference::new(if mode == "oversized-texture" {
            "assets/test/generated/oversized.glb"
        } else {
            "assets/models/BoxTexturedTinted.glb"
        })?,
        missing: ModelReference::new("assets/models/does-not-exist.glb")?,
        start_signal,
        failed: false,
        replaced: false,
        assets_pending: 0,
        rendered_tick: None,
        finished: false,
    };
    let config = AppConfig::new(format!("UBE Mutation Check - {mode}"))
        .with_input_map(input_map)
        .with_ui_scale(
            std::env::var("UBE_FIXTURE_UI_SCALE")
                .ok()
                .map(|v| v.parse())
                .transpose()?
                .unwrap_or(1.0),
        )
        .with_scene(scene)
        .with_workspace_scene_path("artifacts/runtime/mutation.scene.json")
        .without_audio();
    let config = if mode == "interpolation" {
        config
    } else {
        config.with_game_plugin(plugin)
    };
    engine::run(config)?;
    Ok(())
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            let mut source = e.source();
            while let Some(e) = source {
                eprintln!("caused by: {e}");
                source = e.source();
            }
            ExitCode::FAILURE
        }
    }
}
