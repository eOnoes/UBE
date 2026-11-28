//! Real EngineApplication callbacks and the production gameplay boundary, no GPU.
use super::*;
use std::time::{Duration, Instant};
#[derive(Default)]
struct Seen {
    path: bool,
    grid: bool,
    arrived: bool,
    events: usize,
    updates: usize,
    max_z: f32,
    closed: bool,
    rejected_drives: usize,
}
struct Probe {
    target: EntityRef,
    blocker: EntityRef,
    seen: Rc<RefCell<Seen>>,
}
impl GamePlugin for Probe {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        let mut seen = self.seen.borrow_mut();
        seen.updates += 1;
        seen.grid |= ctx.navigation_cells(0).next().is_some();
        seen.path |= ctx.navigation_path(&self.target).is_some();
        let feet = ctx.actor_snapshot(&self.target).unwrap().feet();
        seen.max_z = seen.max_z.max(feet[2].abs());
        if seen.updates == 1 {
            // Admission occurred while idle; commit must reject after navigation
            // takes ownership in this same callback.
            ctx.request_actor_drive(self.target.clone(), ActorDrive::default())
                .unwrap();
            let world = ctx
                .scene()
                .nav_worlds()
                .next()
                .map(|(e, v)| (ctx.scene().entity_ref(e).unwrap(), v.clone()))
                .unwrap();
            ctx.set_nav_world(&world.0, Some(world.1)).unwrap();
            ctx.set_nav_agent(
                &self.target,
                Some(NavAgent {
                    goal: Some([3., 0., 0.]),
                    ..Default::default()
                }),
            )
            .unwrap();
            assert!(
                ctx.request_actor_drive(self.target.clone(), ActorDrive::default())
                    .is_err()
            );
        }
        if seen.updates == 10 {
            ctx.set_nav_obstacle(
                &self.blocker,
                Some(NavObstacle {
                    half_extents: [0.12, 1., 1.5],
                    ..Default::default()
                }),
            )
            .unwrap();
            seen.closed = true;
        }
        seen.arrived |=
            ctx.navigation_agent_status(&self.target) == Some(NavigationAgentStatus::Arrived);
        let stats = ctx.navigation_stats();
        assert!(stats.search_operations <= NAV_SEARCH_OPERATIONS);
        assert!(stats.endpoint_admissions <= NAV_ENDPOINT_ADMISSIONS);
        Some(GameFeedback::default())
    }
    fn on_game_event(&mut self, ctx: &mut GameplayContext<'_>, event: &GameEvent) {
        if let GameEvent::CommandCompleted { result, .. } = event {
            assert!(matches!(result, Err(CommandError::Invalid(_))));
            self.seen.borrow_mut().rejected_drives += 1;
        }
        if let GameEvent::Navigation {
            completed_tick,
            event,
        } = event
        {
            assert_eq!(ctx.clock().tick().number(), completed_tick + 1);
            if let NavigationEvent::Agent { target, .. } = event {
                assert_eq!(target, &self.target);
            }
            self.seen.borrow_mut().events += 1;
        }
    }
    fn playtest_state(&self) -> Option<String> {
        let seen = self.seen.borrow();
        Some(format!(
            "nav1:{}:{}:{}:{}:{}",
            seen.updates,
            seen.arrived,
            seen.max_z.to_bits(),
            seen.events,
            seen.rejected_drives
        ))
    }
}
fn add(h: &mut Harness) -> (EntityRef, EntityRef) {
    let scene = h.app.simulation.as_mut().unwrap().scene_mut();
    let e = scene.spawn(Transform::default());
    let mut world = NavWorldDefinition::default();
    world.settings.bounds = [[-4., -1., -3.], [4., 3., 3.]];
    scene.try_set_nav_world(e, Some(world.clone())).unwrap();
    let definition = ActorDefinition::default();
    let actor = scene.spawn(
        Transform::default().with_translation([
            -3.,
            definition
                .character
                .capsule_center_height(PlayerStance::Standing)
                + 0.02,
            0.,
        ]),
    );
    scene
        .try_set_collider_shape(actor, Some(definition.collider(PlayerStance::Standing)))
        .unwrap();
    scene
        .try_set_rigid_body(
            actor,
            Some(RigidBody {
                kind: BodyKind::KinematicPosition,
                gravity_scale: 0.,
                ..Default::default()
            }),
        )
        .unwrap();
    scene
        .set_collision_profile(
            actor,
            CollisionProfile {
                layers: world.layers,
                sensor: false,
            },
        )
        .unwrap();
    scene.try_set_actor(actor, Some(definition)).unwrap();
    scene
        .try_set_nav_agent(actor, Some(Default::default()))
        .unwrap();
    let blocker = scene.spawn(Transform::default());
    (
        scene.entity_ref(actor).unwrap(),
        scene.entity_ref(blocker).unwrap(),
    )
}
#[test]
fn ordinary_context_navigation_goal_closing_volume_native_motion_events_and_debug_extracts_work_together()
 {
    let mut h = Harness::new(false, SpawnMode::None);
    native_key(&mut h, input::InputKey::W, false);
    let (target, blocker) = add(&mut h);
    let seen = Rc::new(RefCell::new(Seen::default()));
    h.app.game_plugin = Some(Box::new(Probe {
        target: target.clone(),
        blocker,
        seen: seen.clone(),
    }));
    let deadline = Instant::now() + Duration::from_secs(60);
    for _ in 0..20000 {
        h.app.advance_gameplay(SIMULATION_STEP).unwrap();
        assert!(Instant::now() < deadline);
        if seen.borrow().arrived {
            break;
        }
        if h.app.gameplay_services.navigation.stats().building_profiles > 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let seen = seen.borrow();
    assert!(
        seen.closed && seen.grid && seen.path && seen.arrived && seen.events > 1,
        "updates={} max_z={} arrived={}",
        seen.updates,
        seen.max_z,
        seen.arrived
    );
    assert!(seen.max_z > 1.5);
    assert_eq!(seen.rejected_drives, 1);
    let scene = h.app.simulation.as_ref().unwrap().scene();
    assert!(
        scene
            .nav_agent(target.resolved(scene).unwrap())
            .unwrap()
            .goal
            .is_some()
    );
    h.app.gameplay_services.reset();
    assert_eq!(h.app.gameplay_services.navigation.stats().ready_profiles, 0);
    assert!(
        h.app
            .gameplay_services
            .navigation
            .profile_status(0)
            .is_none()
    );
}

#[test]
fn ordinary_navigation_record_replay_waits_before_input_and_reproduces_closed_volume_and_native_motion()
 {
    use crate::playtest::live::{Identity, LiveSessionConfig, Session};
    fn prepare() -> (Harness, Rc<RefCell<Seen>>) {
        let mut h = Harness::new(false, SpawnMode::None);
        native_key(&mut h, input::InputKey::W, false);
        let (target, blocker) = add(&mut h);
        let seen = Rc::new(RefCell::new(Seen::default()));
        h.app.game_plugin = Some(Box::new(Probe {
            target,
            blocker,
            seen: seen.clone(),
        }));
        (h, seen)
    }
    fn identity(h: &Harness) -> Identity {
        let root = h.app.config.resolve_asset_root().unwrap();
        let pinned = root.pin_for_replay(Default::default()).unwrap();
        Identity::new(&h.app.config, pinned.fingerprint()).unwrap()
    }
    fn complete(h: &mut Harness) {
        let deadline = Instant::now() + Duration::from_secs(90);
        while !h.app.live.as_ref().unwrap().done() {
            h.app.advance_gameplay(SIMULATION_STEP).unwrap();
            assert!(Instant::now() < deadline, "navigation replay timed out");
            if h.app.gameplay_services.navigation.stats().building_profiles > 0 {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        assert!(h.app.live.as_mut().unwrap().finish(None).unwrap());
    }
    let (mut record, seen) = prepare();
    let trace = record._fixture.path.join("nav-trace.jsonl");
    let report = record._fixture.path.join("record.json");
    record.app.live = Some(
        Session::prepare(
            LiveSessionConfig::record(&trace, &report, 350),
            identity(&record),
        )
        .unwrap(),
    );
    let initial = record.app.advance_gameplay(SIMULATION_STEP).unwrap();
    assert_eq!(initial.steps, 0);
    assert_eq!(seen.borrow().updates, 0);
    assert_eq!(record.app.simulation.as_ref().unwrap().completed_tick(), 0);
    complete(&mut record);
    assert!(seen.borrow().arrived && seen.borrow().max_z > 1.5);
    let expected = record
        .app
        .simulation
        .as_ref()
        .unwrap()
        .scene()
        .to_document()
        .unwrap();
    let (mut replay, replayed) = prepare();
    let report = replay._fixture.path.join("replay.json");
    replay.app.live = Some(
        Session::prepare(
            LiveSessionConfig::replay(&trace, &report),
            identity(&replay),
        )
        .unwrap(),
    );
    native_key(&mut replay, input::InputKey::W, true);
    complete(&mut replay);
    assert_eq!(replayed.borrow().updates, 350);
    assert!(replayed.borrow().arrived);
    assert_eq!(
        replay
            .app
            .simulation
            .as_ref()
            .unwrap()
            .scene()
            .to_document()
            .unwrap(),
        expected
    );
    let report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(report).unwrap()).unwrap();
    assert_eq!(report["passed"], true);
}
