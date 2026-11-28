use crate::{
    simulation::{SIMULATION_STEP, Simulation},
    *,
};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
};
mod actors;
mod body_commands;
mod camera_obstruction;
mod gameplay_audio;
mod navigation;
mod physics_events;
mod player_actor;
struct Fixture {
    base: PathBuf,
    path: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../artifacts");
        std::fs::create_dir_all(&base).unwrap();
        let base = base.canonicalize().unwrap();
        let path = base.join(format!(
            "gameplay-step-test-{}",
            engine_assets::AssetId::random().unwrap()
        ));
        std::fs::create_dir(&path).unwrap();
        Self { base, path }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let path = self.path.canonicalize().unwrap();
        assert_eq!(path.parent(), Some(self.base.as_path()));
        assert!(
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("gameplay-step-test-")
        );
        std::fs::remove_dir_all(path).unwrap();
    }
}
#[derive(Clone, Copy)]
enum SpawnMode {
    Valid,
    Invalid,
    None,
}
struct Game {
    snapshots: Rc<RefCell<Vec<PlayerSnapshot>>>,
    tick: u64,
    multiple: bool,
    mode: SpawnMode,
}
impl GamePlugin for Game {
    fn fixed_update_with_context(
        &mut self,
        _: &mut Scene,
        _: std::time::Duration,
        context: &GameContext<'_>,
    ) -> GameFeedback {
        self.tick += 1;
        assert_eq!(self.tick, context.simulation_tick().number());
        self.snapshots.borrow_mut().push(context.player());
        GameFeedback {
            respawn: match (self.tick, self.mode) {
                (1, SpawnMode::Invalid) => Some([f32::NAN, 4., 3.]),
                (1, SpawnMode::Valid) => Some([5., 4., 3.]),
                (2, SpawnMode::Valid) if self.multiple => Some([-2., 5., 1.]),
                _ => None,
            },
            ..Default::default()
        }
    }
}
struct Harness {
    app: EngineApplication,
    snapshots: Rc<RefCell<Vec<PlayerSnapshot>>>,
    floor: Entity,
    _fixture: Fixture,
}
impl Harness {
    fn new(multiple: bool, mode: SpawnMode) -> Self {
        let f = Fixture::new();
        let snapshots = Rc::new(RefCell::new(Vec::new()));
        let mut config = AppConfig::new("gameplay step regression")
            .without_audio()
            .with_asset_root(&f.path)
            .with_workspace_scene_path(f.path.join("workspace.scene.json"))
            .with_game_plugin(Game {
                snapshots: snapshots.clone(),
                tick: 0,
                multiple,
                mode,
            });
        let root = config.resolve_asset_root().unwrap();
        let assets = asset_runtime::RuntimeAssets::new(
            root.clone(),
            AssetRegistry::scan(&root).unwrap(),
            Default::default(),
        )
        .unwrap();
        let character = config.character().try_into().unwrap();
        let camera = config.camera_config().try_into().unwrap();
        let mut input = input::InputSystem::new(config.take_input_map()).unwrap();
        input.key(input::InputKey::W, true, false);
        let mut app =
            EngineApplication::new(config, character, input, camera, root, assets, None).unwrap();
        let mut scene = Scene::new();
        let floor = scene.spawn(Transform::default().with_translation([0., -0.1, 0.]));
        scene.set_collider(
            floor,
            Some(engine_scene::BoxCollider::new([20., 0.1, 20.]).unwrap()),
        );
        app.camera_controller.respawn([0., 1., 0.]);
        app.physics = Some(engine_physics::PhysicsWorld::with_settings(
            &scene,
            app.camera_controller.position(),
            character,
        ));
        scene.take_physics_changes();
        app.simulation = Some(Simulation::from_scene(scene, None));
        Self {
            _fixture: f,
            app,
            snapshots,
            floor,
        }
    }
}
fn native_key(h: &mut Harness, key: input::InputKey, pressed: bool) {
    assert_eq!(
        h.app
            .on_event(PlatformEvent::KeyboardInput(engine_platform::KeyInput {
                key,
                pressed,
                repeat: false,
            })),
        LoopControl::Continue
    );
}

type ContextCall = (String, u64, usize, f32);
struct ContextProbe {
    calls: Rc<RefCell<Vec<ContextCall>>>,
    legacy: Rc<std::cell::Cell<usize>>,
}
impl GamePlugin for ContextProbe {
    fn fixed_update_gameplay(&mut self, context: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        let tick = context.clock().tick().number();
        assert_eq!(
            context.clock().elapsed(),
            simulation::SIMULATION_STEP * tick as u32
        );
        self.calls.borrow_mut().push((
            "update".into(),
            tick,
            context.scene().entities().len(),
            context.player().position[2],
        ));
        if tick == 1 {
            context.spawn(Transform::default()).unwrap();
            assert_eq!(
                context.scene().entities().len(),
                1,
                "queued spawn published inside callback"
            );
        }
        context.set_hud(HudModel {
            prompt: format!("Tick {tick}"),
            ..Default::default()
        });
        Some(GameFeedback::default())
    }
    fn on_game_event(&mut self, context: &mut GameplayContext<'_>, event: &GameEvent) {
        let GameEvent::CommandCompleted {
            completed_tick,
            result,
            ..
        } = event
        else {
            return;
        };
        assert_eq!(context.clock().tick().number(), completed_tick + 1);
        let tag = match result.as_ref().unwrap() {
            CommandOutcome::ColliderChanged { .. } => panic!("unexpected collider command"),
            CommandOutcome::BodyChanged { .. } => panic!("unexpected body command"),
            CommandOutcome::ActorDriven { .. } => panic!("unexpected actor command"),
            CommandOutcome::PlayerSelected { .. } => panic!("unexpected player selection"),
            CommandOutcome::Spawned(target) => {
                assert!(target.resolved(context.scene()).is_some());
                context.despawn(target.clone()).unwrap();
                "spawned"
            }
            CommandOutcome::Despawned { target, removed } => {
                assert_eq!(*removed, 1);
                assert!(target.resolved(context.scene()).is_none());
                "despawned"
            }
        };
        self.calls.borrow_mut().push((
            tag.into(),
            context.clock().tick().number(),
            context.scene().entities().len(),
            context.player().position[2],
        ));
    }
    fn fixed_update(
        &mut self,
        _: &mut Scene,
        _: std::time::Duration,
        _: PlayerSnapshot,
    ) -> GameFeedback {
        self.legacy.set(self.legacy.get() + 1);
        GameFeedback::default()
    }
}

#[test]
fn modern_context_precedes_motor_commands_commit_once_and_event_commands_run_next_tick() {
    let mut h = Harness::new(false, SpawnMode::None);
    let calls = Rc::new(RefCell::new(Vec::new()));
    let legacy = Rc::new(std::cell::Cell::new(0));
    h.app.game_plugin = Some(Box::new(ContextProbe {
        calls: calls.clone(),
        legacy: legacy.clone(),
    }));
    h.app.advance_gameplay(SIMULATION_STEP).unwrap();
    assert_eq!(
        h.app.simulation.as_ref().unwrap().scene().entities().len(),
        2
    );
    let moved = h.app.camera_controller.player_snapshot().position[2];
    assert_ne!(moved, 0.);
    h.app.advance_gameplay(SIMULATION_STEP).unwrap();
    assert_eq!(
        h.app.simulation.as_ref().unwrap().scene().entities().len(),
        1
    );
    h.app.advance_gameplay(SIMULATION_STEP).unwrap();
    h.app.advance_gameplay(SIMULATION_STEP).unwrap();
    let values = calls.borrow();
    assert_eq!(
        values
            .iter()
            .map(|v| (v.0.as_str(), v.1, v.2))
            .collect::<Vec<_>>(),
        vec![
            ("update", 1, 1),
            ("spawned", 2, 2),
            ("update", 2, 2),
            ("despawned", 3, 1),
            ("update", 3, 1),
            ("update", 4, 1)
        ]
    );
    assert_eq!(values[0].3, 0.);
    assert_eq!(values[1].3, moved);
    assert_eq!(legacy.get(), 0);
    assert_eq!(
        h.app.gameplay_services.hud.as_ref().unwrap().prompt,
        "Tick 4"
    );
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct CheckedCount(u32);
impl Component for CheckedCount {
    const TYPE_NAME: &'static str = "context-test.checked-count";
}
#[test]
fn context_component_edit_validates_a_staged_value_before_replacing_live_data() {
    let mut h = Harness::new(false, SpawnMode::None);
    let mut registry = ComponentRegistry::new();
    registry
        .register_serde::<CheckedCount>(Default::default(), |v| {
            if v.0 <= 10 {
                Ok(())
            } else {
                Err("count too large".into())
            }
        })
        .unwrap();
    let mut scene = Scene::with_component_registry(std::sync::Arc::new(registry));
    let entity = scene.try_spawn(Transform::default()).unwrap();
    let target = scene.entity_ref(entity).unwrap();
    scene.insert_component(entity, CheckedCount(3)).unwrap();
    let empty = scene.try_spawn(Transform::default()).unwrap();
    let empty_ref = scene.entity_ref(empty).unwrap();
    let actions = input::InputSystem::new(input::InputMap::default())
        .unwrap()
        .consume();
    let mut services = gameplay_context::GameplayServices::default();
    let read = GameContext {
        player: h.app.camera_controller.player_snapshot(),
        simulation_tick: SimulationTick::new(0, 1),
        actions: &actions,
        assets: AssetView::gameplay(&h.app.assets.live, &mut h.app.assets.server),
    };
    let mut context = GameplayContext {
        audio_requests: &mut Vec::new(),
        viewport_aspect: 1.0,
        camera: &h.app.camera_controller,
        physics: h.app.physics.as_ref().unwrap(),
        layers: h.app.config.collision_layers(),
        scene: &mut scene,
        read,
        step: SIMULATION_STEP,
        services: &mut services,
    };
    assert!(
        matches!(context.edit_component::<CheckedCount>(&empty_ref,|v|v.0=2),
        Err(CommandError::Invalid(message)) if message.contains("component context-test.checked-count is absent"))
    );
    assert!(matches!(
        context.edit_component::<CheckedCount>(&target, |v| v.0 = 11),
        Err(CommandError::Invalid(_))
    ));
    assert_eq!(
        context.scene().component::<CheckedCount>(entity).unwrap().0,
        3
    );
    context
        .edit_component::<CheckedCount>(&target, |v| v.0 = 7)
        .unwrap();
    assert_eq!(
        context.scene().component::<CheckedCount>(entity).unwrap().0,
        7
    );
}
#[test]
fn native_input_after_focus_loss_cannot_save_or_toggle_inspector() {
    let mut h = Harness::new(false, SpawnMode::None);
    let path = h._fixture.path.join("workspace.scene.json");
    let sentinel = b"existing user scene must remain untouched";
    std::fs::write(&path, sentinel).unwrap();
    assert_eq!(
        h.app.on_event(PlatformEvent::Focused(true)),
        LoopControl::Continue
    );
    native_key(&mut h, input::InputKey::F3, true);
    native_key(&mut h, input::InputKey::F3, false);
    assert!(h.app.debug.visible());
    assert_eq!(
        h.app.on_event(PlatformEvent::Focused(false)),
        LoopControl::Continue
    );
    native_key(&mut h, input::InputKey::F5, true);
    native_key(&mut h, input::InputKey::F5, false);
    assert_eq!(
        std::fs::read(&path).unwrap(),
        sentinel,
        "queued native save input after focus loss must not overwrite a file"
    );
    native_key(&mut h, input::InputKey::F3, true);
    native_key(&mut h, input::InputKey::F3, false);
    assert!(
        h.app.debug.visible(),
        "unfocused inspector shortcut must be ignored"
    );
    h.app.on_event(PlatformEvent::Focused(true));
    native_key(&mut h, input::InputKey::F5, true);
    native_key(&mut h, input::InputKey::F5, false);
    assert_ne!(
        std::fs::read(&path).unwrap(),
        sentinel,
        "the same shortcut must still save after focus returns"
    );
    let document: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    assert_eq!(document["version"], crate::SCENE_FORMAT_VERSION);
}
#[test]
fn unfocused_keyboard_and_pointer_events_do_not_latch_or_move_the_player() {
    let mut control = Harness::new(false, SpawnMode::None);
    let mut subject = Harness::new(false, SpawnMode::None);
    for h in [&mut control, &mut subject] {
        h.app.on_event(PlatformEvent::Focused(true));
        h.app.on_event(PlatformEvent::Focused(false));
    }
    native_key(&mut subject, input::InputKey::W, true);
    native_key(&mut subject, input::InputKey::V, true);
    for event in [
        PlatformEvent::MouseButton {
            button: input::InputMouseButton::Right,
            pressed: true,
        },
        PlatformEvent::MouseWheel {
            horizontal: 3.,
            vertical: -2.,
        },
        PlatformEvent::MouseMotion {
            delta_x: 100.,
            delta_y: 50.,
        },
    ] {
        assert_eq!(subject.app.on_event(event), LoopControl::Continue);
    }
    for h in [&mut control, &mut subject] {
        h.app.advance_gameplay(SIMULATION_STEP * 5).unwrap();
    }
    assert_eq!(
        subject.app.camera_controller.player_snapshot(),
        control.app.camera_controller.player_snapshot()
    );
    for h in [&mut control, &mut subject] {
        h.app.on_event(PlatformEvent::Focused(true));
        h.app.advance_gameplay(SIMULATION_STEP * 5).unwrap();
    }
    assert_eq!(
        subject.app.camera_controller.player_snapshot(),
        control.app.camera_controller.player_snapshot(),
        "focus regain must not resurrect discarded native input"
    );
    let before = subject.app.camera_controller.player_snapshot();
    subject.app.on_event(PlatformEvent::MouseButton {
        button: input::InputMouseButton::Right,
        pressed: true,
    });
    subject.app.on_event(PlatformEvent::MouseMotion {
        delta_x: 11.,
        delta_y: -7.,
    });
    native_key(&mut subject, input::InputKey::W, true);
    subject.app.advance_gameplay(SIMULATION_STEP * 5).unwrap();
    let after = subject.app.camera_controller.player_snapshot();
    assert_ne!([after.yaw, after.pitch], [before.yaw, before.pitch]);
    assert!(
        (after.position[0] - before.position[0]).abs()
            + (after.position[2] - before.position[2]).abs()
            > 0.001,
        "fresh focused native movement must remain usable"
    );
    native_key(&mut subject, input::InputKey::W, false);
    subject.app.on_event(PlatformEvent::MouseButton {
        button: input::InputMouseButton::Right,
        pressed: false,
    });
    let look = subject.app.camera_controller.player_snapshot();
    subject.app.on_event(PlatformEvent::MouseMotion {
        delta_x: 12.,
        delta_y: 9.,
    });
    let released = subject.app.camera_controller.player_snapshot();
    assert_eq!([look.yaw, look.pitch], [released.yaw, released.pitch]);
    assert!(subject.app.error.is_none());
}
#[test]
fn programmatic_actions_and_fixed_gameplay_remain_usable_without_native_focus() {
    let mut h = Harness::new(false, SpawnMode::None);
    h.app.on_event(PlatformEvent::Focused(false));
    let before = h.app.camera_controller.position();
    h.app.input.key(input::InputKey::W, true, false);
    assert_eq!(
        h.app.advance_gameplay(SIMULATION_STEP * 5).unwrap().steps,
        5
    );
    let after = h.app.camera_controller.position();
    assert!((after[0] - before[0]).abs() + (after[2] - before[2]).abs() > 0.001);
    assert_eq!(h.snapshots.borrow().len(), 5);
}
#[test]
fn startup_input_is_inactive_but_lifecycle_events_still_work() {
    let mut h = Harness::new(false, SpawnMode::None);
    native_key(&mut h, input::InputKey::F3, true);
    native_key(&mut h, input::InputKey::F5, true);
    assert!(!h.app.debug.visible());
    assert!(!h._fixture.path.join("workspace.scene.json").exists());
    assert_eq!(
        h.app.on_event(PlatformEvent::Resized(
            engine_platform::WindowSize::default()
        )),
        LoopControl::Continue
    );
    assert_eq!(
        h.app.on_event(PlatformEvent::CloseRequested),
        LoopControl::Exit
    );
}
fn collect(batch: u32, multiple: bool, mode: SpawnMode) -> Vec<PlayerSnapshot> {
    let mut h = Harness::new(multiple, mode);
    for _ in 0..60 / batch {
        assert_eq!(
            h.app
                .advance_gameplay(SIMULATION_STEP * batch)
                .unwrap()
                .steps,
            batch
        );
    }
    assert!(h.app.live.is_none());
    h.snapshots.borrow().clone()
}
#[test]
fn ordinary_respawn_feedback_is_identical_across_single_and_batched_frames() {
    for multiple in [false, true] {
        let single = collect(1, multiple, SpawnMode::Valid);
        assert_eq!(single.len(), 60);
        assert_eq!(single[1].position[0], 5.);
        if multiple {
            assert_eq!(single[2].position[0], -2.);
        }
        for batch in [2, 3, 5] {
            assert_eq!(
                single,
                collect(batch, multiple, SpawnMode::Valid),
                "feedback must finish before another tick; batch={batch},multiple={multiple}"
            );
        }
    }
}
#[test]
fn ordinary_invalid_respawn_preserves_finite_actor_and_cadence_behavior() {
    let single = collect(1, false, SpawnMode::Invalid);
    assert!(
        single
            .iter()
            .all(|s| s.position.iter().all(|v| v.is_finite()))
    );
    assert_eq!(
        single,
        collect(1, false, SpawnMode::None),
        "invalid respawn must match actual no-respawn physics"
    );
    assert_eq!(single, collect(3, false, SpawnMode::Invalid));
}
#[test]
fn ordinary_zero_step_frame_syncs_external_collision_without_running_game() {
    let mut h = Harness::new(false, SpawnMode::None);
    let before = h.app.camera_controller.position();
    h.app
        .simulation
        .as_mut()
        .unwrap()
        .scene_mut()
        .try_set_local_transform(
            h.floor,
            Transform::default().with_translation([0., 0.4, 0.]),
        )
        .unwrap();
    assert_eq!(
        h.app
            .advance_gameplay(std::time::Duration::ZERO)
            .unwrap()
            .steps,
        0
    );
    let after = h.app.camera_controller.position();
    assert!(
        after[1] > before[1] + 0.2,
        "external floor overlap must recover on a zero-step frame: {before:?} -> {after:?}"
    );
    assert_eq!(after, h.app.physics.as_ref().unwrap().position());
    assert!(h.snapshots.borrow().is_empty());
}

#[test]
fn settings_click_waits_for_layout_after_resize_or_display_scale_change() {
    fn cancel_position(app: &mut EngineApplication, width: u32, height: u32, dpi: f32) -> [f64; 2] {
        let menu = app.settings_menu.as_mut().unwrap();
        let (_, mut output) = app.ui.frame(width, height, dpi, |ctx| menu.draw(ctx));
        output.textures_delta.clear();
        let label = output.shapes.iter().find(|shape| {
            matches!(&shape.shape, egui::Shape::Text(text) if text.galley.job.text == "Cancel (Esc)")
        }).expect("visible cancel button");
        let point = label.shape.visual_bounding_rect().center() * output.pixels_per_point;
        [f64::from(point.x), f64::from(point.y)]
    }

    for (event, width, height, scale) in [
        (PlatformEvent::ScaleFactorChanged(1.5), 640, 480, 1.5),
        (
            PlatformEvent::Resized(engine_platform::WindowSize {
                width: 960,
                height: 720,
            }),
            960,
            720,
            1.0,
        ),
    ] {
        let mut harness = Harness::new(false, SpawnMode::None);
        let app = &mut harness.app;
        app.on_event(PlatformEvent::Focused(true));
        let draft = app.config.settings_preferences().unwrap();
        app.settings_menu = Some(settings_menu::SettingsMenu::new(
            draft,
            input::InputKey::F2,
            false,
            true,
        ));
        let old = cancel_position(app, 640, 480, 1.0);
        app.on_event(event);
        app.on_mouse_button_at(input::InputMouseButton::Left, true, Some(old));
        assert!(
            app.settings_menu.is_some(),
            "click used a button from the previous layout"
        );

        let new = cancel_position(app, width, height, scale);
        assert_ne!(old, new);
        app.on_mouse_button_at(input::InputMouseButton::Left, true, Some(new));
        assert!(
            app.settings_menu.is_none(),
            "redrawn cancel button did not respond"
        );
    }
}
