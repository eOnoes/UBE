use super::*;
fn ultrawide(config: &mut AppConfig) {
    let mut settings = config.settings_preferences().unwrap();
    settings.window.width = 3200;
    settings.window.height = 900;
    config.apply_settings_preferences(&settings).unwrap();
}
struct Probe {
    seen: Rc<RefCell<Vec<Option<crate::camera_obstruction::CameraObstruction>>>>,
}
impl GamePlugin for Probe {
    fn fixed_update_gameplay(&mut self, c: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        self.seen.borrow_mut().push(c.camera_obstruction().cloned());
        Some(GameFeedback::default())
    }
}
#[test]
fn ordinary_gameplay_camera_reports_previous_boundary_and_recovers_after_committed_wall_removal() {
    let mut h = Harness::new(false, SpawnMode::None);
    h.app.input.key(input::InputKey::W, false, false);
    h.app.camera_controller.cycle_camera_mode();
    let seen = Rc::new(RefCell::new(Vec::new()));
    h.app.game_plugin = Some(Box::new(Probe { seen: seen.clone() }));
    let scene = h.app.simulation.as_mut().unwrap().scene_mut();
    let wall = scene.spawn(Transform::default().with_translation([0., 1.5, 2.]));
    scene
        .try_set_collider(
            wall,
            Some(engine_scene::BoxCollider::new([3., 1.5, 0.1]).unwrap()),
        )
        .unwrap();
    h.app.advance_gameplay(SIMULATION_STEP).unwrap();
    assert!(seen.borrow()[0].is_none());
    let blocked = h.app.gameplay_services.camera_obstruction.clone().unwrap();
    assert!(blocked.obstructed && blocked.resolved && blocked.distance < 2.);
    h.app.advance_gameplay(SIMULATION_STEP).unwrap();
    assert!(seen.borrow()[1].as_ref().unwrap().obstructed);
    h.app.simulation.as_mut().unwrap().scene_mut().despawn(wall);
    h.app.advance_gameplay(SIMULATION_STEP).unwrap();
    let recovered = h.app.gameplay_services.camera_obstruction.as_ref().unwrap();
    assert!(
        !recovered.obstructed
            && recovered.recovering
            && recovered.distance > blocked.distance
            && recovered.distance < recovered.clear_distance
    );
    let physics = h.app.physics.as_ref().unwrap();
    let camera = h
        .app
        .camera_controller
        .render_camera_obstructed(physics, 0.5, 3., std::time::Duration::ZERO)
        .unwrap();
    assert!(camera.position().iter().all(|v| v.is_finite()));
}

#[test]
fn ordinary_third_person_obstruction_record_replay_retains_wall_removal_and_exact_safety_outputs() {
    use crate::playtest::live::{Identity, LiveSessionConfig, Session};
    type States = Rc<RefCell<Vec<Option<crate::camera_obstruction::CameraObstruction>>>>;
    struct ReplayProbe {
        states: States,
        wall: EntityRef,
    }
    impl GamePlugin for ReplayProbe {
        fn playtest_state(&self) -> Option<String> {
            Some(self.states.borrow().len().to_string())
        }

        fn fixed_update_gameplay(&mut self, c: &mut GameplayContext<'_>) -> Option<GameFeedback> {
            self.states
                .borrow_mut()
                .push(c.camera_obstruction().cloned());
            if c.clock().tick().number() == 20 {
                c.despawn(self.wall.clone()).unwrap();
            }
            Some(GameFeedback::default())
        }
    }
    fn prepare() -> (Harness, States) {
        let mut h = Harness::new(false, SpawnMode::None);
        h.app.camera_controller.set_camera_config(
            CameraConfig {
                near_plane: 0.25,
                ..Default::default()
            }
            .try_into()
            .unwrap(),
        );
        native_key(&mut h, input::InputKey::W, false);
        h.app.camera_controller.cycle_camera_mode();
        let scene = h.app.simulation.as_mut().unwrap().scene_mut();
        let e = scene.spawn(Transform::default().with_translation([0., 1.5, 2.]));
        scene
            .try_set_collider(
                e,
                Some(engine_scene::BoxCollider::new([3., 1.5, 0.1]).unwrap()),
            )
            .unwrap();
        let wall = scene.entity_ref(e).unwrap();
        let states = Rc::new(RefCell::new(Vec::new()));
        h.app.game_plugin = Some(Box::new(ReplayProbe {
            states: states.clone(),
            wall,
        }));
        (h, states)
    }
    fn identity(h: &Harness) -> Identity {
        let root = h.app.config.resolve_asset_root().unwrap();
        let pinned = root.pin_for_replay(Default::default()).unwrap();
        Identity::new(&h.app.config, pinned.fingerprint()).unwrap()
    }
    fn complete(h: &mut Harness) {
        while !h.app.live.as_ref().unwrap().done() {
            h.app.advance_gameplay(SIMULATION_STEP).unwrap();
        }
        assert!(h.app.live.as_mut().unwrap().finish(None).unwrap());
    }
    let (mut record, expected) = prepare();
    let trace = record._fixture.path.join("camera.jsonl");
    record.app.live = Some(
        Session::prepare(
            LiveSessionConfig::record(&trace, record._fixture.path.join("record.json"), 90),
            identity(&record),
        )
        .unwrap(),
    );
    // Change the configured offscreen surface after recording starts. The replay
    // keeps its original surface but must repeat the wider safety sweep exactly.
    record.app.advance_gameplay(SIMULATION_STEP).unwrap();
    ultrawide(&mut record.app.config);
    complete(&mut record);
    let radius = |index: usize| expected.borrow()[index].as_ref().unwrap().probe_radius;
    assert!(
        radius(2) > radius(1),
        "recorded resize must change the safety sweep"
    );
    assert!(expected.borrow().iter().flatten().any(|s| s.obstructed));
    assert!(
        expected
            .borrow()
            .iter()
            .flatten()
            .any(|s| !s.obstructed && s.recovering)
    );
    let (mut replay, actual) = prepare();
    replay.app.live = Some(
        Session::prepare(
            LiveSessionConfig::replay(&trace, replay._fixture.path.join("replay.json")),
            identity(&replay),
        )
        .unwrap(),
    );
    native_key(&mut replay, input::InputKey::W, true);
    complete(&mut replay);
    assert_eq!(*expected.borrow(), *actual.borrow());
    assert_eq!(actual.borrow().len(), 90);
    assert_eq!(
        record
            .app
            .simulation
            .as_ref()
            .unwrap()
            .scene()
            .to_document()
            .unwrap(),
        replay
            .app
            .simulation
            .as_ref()
            .unwrap()
            .scene()
            .to_document()
            .unwrap()
    );
}

#[test]
fn unavailable_camera_does_not_stop_the_world_and_switching_modes_clears_the_error() {
    let mut h = Harness::new(false, SpawnMode::None);
    h.app.input.key(input::InputKey::W, false, false);
    h.app.camera_controller.cycle_camera_mode();
    h.app.camera_controller.set_camera_config(
        CameraConfig {
            collision: CameraCollisionConfig {
                radius: 10.,
                ..Default::default()
            },
            ..Default::default()
        }
        .try_into()
        .unwrap(),
    );
    let outcome = h.app.advance_gameplay(SIMULATION_STEP).unwrap();
    assert_eq!(outcome.steps, 1);
    assert!(h.app.gameplay_services.camera_obstruction.is_none());
    assert!(h.app.gameplay_services.camera_obstruction_error.is_some());
    h.app.camera_controller.cycle_camera_mode();
    let outcome = h.app.advance_gameplay(SIMULATION_STEP).unwrap();
    assert_eq!(outcome.steps, 1);
    assert!(h.app.gameplay_services.camera_obstruction_error.is_none());
}

#[test]
fn interaction_ray_uses_the_gameplay_surface_in_an_obstructed_third_person_view() {
    struct AimProbe {
        target: EntityRef,
        seen: Rc<RefCell<Vec<(f32, f32)>>>,
    }
    impl GamePlugin for AimProbe {
        fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
            assert_eq!(ctx.viewport_aspect(), 32.0 / 9.0);
            let distance = |aspect| {
                let hit = ctx
                    .camera_raycast(aspect, 32.0, Default::default())
                    .unwrap()
                    .unwrap();
                assert_eq!(hit.entity, self.target);
                hit.distance
            };
            self.seen
                .borrow_mut()
                .push((distance(ctx.viewport_aspect()), distance(1.0)));
            Some(GameFeedback::default())
        }
    }
    let mut h = Harness::new(false, SpawnMode::None);
    ultrawide(&mut h.app.config);
    native_key(&mut h, input::InputKey::W, false);
    h.app.camera_controller.cycle_camera_mode();
    h.app.camera_controller.set_camera_config(
        CameraConfig {
            near_plane: 0.25,
            ..Default::default()
        }
        .try_into()
        .unwrap(),
    );
    let scene = h.app.simulation.as_mut().unwrap().scene_mut();
    let mut panel = |z| {
        let e = scene.spawn(Transform::default().with_translation([0., 2., z]));
        scene
            .try_set_collider(
                e,
                Some(engine_scene::BoxCollider::new([4., 2., 0.1]).unwrap()),
            )
            .unwrap();
        scene.entity_ref(e).unwrap()
    };
    panel(2.);
    let target = panel(-3.);
    let seen = Rc::new(RefCell::new(Vec::new()));
    h.app.game_plugin = Some(Box::new(AimProbe {
        target,
        seen: seen.clone(),
    }));
    h.app.advance_gameplay(SIMULATION_STEP).unwrap();
    let (wide, square) = seen.borrow()[0];
    assert!(square - wide > 0.1, "wide {wide}, square {square}");
}
