use super::*;
use engine_scene::{
    ActorDefinition, BodyKind, BoxCollider, CollisionProfile, NavObstacle, PlayerStance, RigidBody,
    Transform,
};
use std::time::{Duration, Instant};
const STEP: Duration = Duration::from_nanos(16666667);
#[test]
fn navigation_debug_limits_and_stale_sources_never_change_saved_world_or_draw_old_cells() {
    let (mut scene, mut world, mut nav) = setup();
    let anchor = scene.spawn(Transform::default());
    sync(&mut scene, &mut world);
    ready(&mut nav, &scene, &world);
    let before = scene.to_document().unwrap();
    let options = NavigationDebugOptions {
        cells: true,
        max_cells: 2,
        max_lines: 8,
        ..Default::default()
    };
    let draw = nav.debug_geometry(&scene, &world, options).unwrap();
    assert_eq!(draw.stats.ready_profiles, 1);
    assert_eq!((draw.stats.drawn_cells, draw.stats.lines), (2, 8));
    assert!(draw.stats.dropped_cells > 0);
    assert_eq!(scene.to_document().unwrap(), before);
    for line in draw.lines {
        for p in [line.start, line.end] {
            assert!(p.iter().all(|v| v.is_finite()));
            assert!(p[0] >= -4. && p[0] <= 4. && p[2] >= -3. && p[2] <= 3.);
        }
    }
    assert!(
        nav.debug_geometry(
            &scene,
            &world,
            NavigationDebugOptions {
                max_lines: engine_render::MAX_DEBUG_LINES + 1,
                ..options
            }
        )
        .is_err()
    );
    assert!(
        nav.debug_geometry(
            &scene,
            &world,
            NavigationDebugOptions {
                profile: Some(4),
                ..options
            }
        )
        .is_err()
    );
    let none = nav
        .debug_geometry(&scene, &world, Default::default())
        .unwrap();
    assert!(none.lines.is_empty());
    scene
        .try_set_nav_obstacle(anchor, Some(Default::default()))
        .unwrap();
    assert!(!scene.physics_changes_pending());
    let stale = nav.debug_geometry(&scene, &world, options).unwrap();
    assert_eq!(stale.stats.stale_profiles, 1);
    assert!(stale.lines.is_empty());
    scene.try_set_nav_obstacle(anchor, None).unwrap();
    let floor = scene
        .entities()
        .into_iter()
        .find(|&e| scene.collider(e).is_some())
        .unwrap();
    scene
        .try_set_local_transform(floor, Transform::default().with_translation([0., -0.2, 0.]))
        .unwrap();
    let stale = nav.debug_geometry(&scene, &world, options).unwrap();
    assert_eq!(stale.stats.stale_profiles, 1);
    assert!(stale.lines.is_empty());
    sync(&mut scene, &mut world);
    let stale = nav.debug_geometry(&scene, &world, options).unwrap();
    assert_eq!(stale.stats.stale_profiles, 1);
    assert!(stale.lines.is_empty());
}
#[test]
fn navigation_debug_routes_have_budget_priority_and_remain_presentation_only() {
    let (mut scene, mut world, mut nav) = setup();
    let target = actor(&mut scene, -3., 0., [3., 0., 0.]);
    sync(&mut scene, &mut world);
    ready(&mut nav, &scene, &world);
    for frame in 1..20 {
        tick(&mut nav, &mut scene, &mut world, frame);
    }
    sync(&mut scene, &mut world);
    assert!(nav.path(&scene, &target).unwrap().len() > 3);
    let before = scene.to_document().unwrap();
    let draw = nav
        .debug_geometry(
            &scene,
            &world,
            NavigationDebugOptions {
                cells: true,
                paths: true,
                max_lines: 2,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        (
            draw.stats.lines,
            draw.stats.drawn_path_segments,
            draw.stats.drawn_cells
        ),
        (2, 2, 0)
    );
    assert!(draw.stats.dropped_cells > 0 && draw.stats.dropped_path_segments > 0);
    assert!(draw.lines.iter().all(|l| l.color == [1., 0.75, 0.05, 1.]));
    assert_eq!(scene.to_document().unwrap(), before);
}
fn setup() -> (Scene, PhysicsWorld, NavigationRuntime) {
    let mut scene = Scene::new();
    let floor = scene.spawn(Transform::default().with_translation([0., -0.1, 0.]));
    scene
        .try_set_collider(floor, Some(BoxCollider::new([10., 0.1, 10.]).unwrap()))
        .unwrap();
    let config = scene.spawn(Transform::default());
    let mut definition = NavWorldDefinition::default();
    definition.settings.bounds = [[-4., -1., -3.], [4., 3., 3.]];
    scene.try_set_nav_world(config, Some(definition)).unwrap();
    let world = PhysicsWorld::from_scene(&scene, [100.; 3]);
    scene.take_physics_changes();
    (scene, world, Default::default())
}
fn actor(scene: &mut Scene, x: f32, z: f32, goal: [f32; 3]) -> EntityRef {
    let definition = ActorDefinition::default();
    let y = definition
        .character
        .capsule_center_height(PlayerStance::Standing)
        + 0.02;
    let e = scene.spawn(Transform::default().with_translation([x, y, z]));
    scene
        .try_set_collider_shape(e, Some(definition.collider(PlayerStance::Standing)))
        .unwrap();
    scene
        .try_set_rigid_body(
            e,
            Some(RigidBody {
                kind: BodyKind::KinematicPosition,
                gravity_scale: 0.,
                ..Default::default()
            }),
        )
        .unwrap();
    scene
        .set_collision_profile(
            e,
            CollisionProfile {
                layers: NavWorldDefinition::default().layers,
                sensor: false,
            },
        )
        .unwrap();
    scene.try_set_actor(e, Some(definition)).unwrap();
    scene
        .try_set_nav_agent(
            e,
            Some(NavAgent {
                goal: Some(goal),
                ..Default::default()
            }),
        )
        .unwrap();
    scene.entity_ref(e).unwrap()
}
fn sync(scene: &mut Scene, world: &mut PhysicsWorld) {
    let changes = scene.take_physics_changes();
    world.sync(scene, changes);
}
fn ready(nav: &mut NavigationRuntime, scene: &Scene, world: &PhysicsWorld) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while !nav.refresh(scene, world).unwrap() {
        assert!(
            Instant::now() < deadline,
            "navigation worker did not become ready"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn tick(nav: &mut NavigationRuntime, scene: &mut Scene, world: &mut PhysicsWorld, tick: u64) {
    sync(scene, world);
    nav.refresh(scene, world).unwrap();
    nav.step(scene, world, tick, STEP);
    world.step_dynamics(scene, STEP).unwrap();
    let s = nav.stats();
    assert!(s.search_operations <= NAV_SEARCH_OPERATIONS);
    assert!(s.endpoint_operations <= NAV_ENDPOINT_OPERATIONS);
    assert!(s.endpoint_admissions <= NAV_ENDPOINT_ADMISSIONS);
    assert!(s.separation_checks <= NAV_SEPARATION_CHECKS);
}
#[test]
fn runtime_navigation_drives_native_actor_around_wall_to_arrival_and_reports_debug_path() {
    let (mut scene, mut world, mut nav) = setup();
    let target = actor(&mut scene, -3., 0., [3., 0., 0.]);
    let wall = scene.spawn(Transform::default().with_translation([0., 1., 0.]));
    scene
        .try_set_collider(wall, Some(BoxCollider::new([0.12, 1., 1.5]).unwrap()))
        .unwrap();
    sync(&mut scene, &mut world);
    ready(&mut nav, &scene, &world);
    assert!(nav.cells(0).count() > 0);
    let mut detour = 0_f32;
    let mut saw_path = false;
    for frame in 1..700 {
        tick(&mut nav, &mut scene, &mut world, frame);
        let feet = world.actor_snapshot(&scene, &target).unwrap().feet();
        detour = detour.max(feet[2].abs());
        saw_path |= nav.path(&scene, &target).is_some();
        if nav.agent_status(&scene, &target) == Some(NavigationAgentStatus::Arrived) {
            break;
        }
    }
    assert!(
        saw_path && detour > 1.5,
        "actual motor did not detour: {detour}"
    );
    assert_eq!(
        nav.agent_status(&scene, &target),
        Some(NavigationAgentStatus::Arrived)
    );
    assert!(nav.take_events().iter().any(|e| matches!(
        e,
        NavigationEvent::Agent {
            status: NavigationAgentStatus::Arrived,
            ..
        }
    )));
}
#[test]
fn runtime_closing_obstacle_hides_old_path_and_rebuilds_before_steering_then_reopens() {
    let (mut scene, mut world, mut nav) = setup();
    let target = actor(&mut scene, -3., 0., [3., 0., 0.]);
    sync(&mut scene, &mut world);
    ready(&mut nav, &scene, &world);
    for frame in 1..30 {
        tick(&mut nav, &mut scene, &mut world, frame);
    }
    assert!(nav.path(&scene, &target).is_some());
    let blocker = scene.spawn(Transform::default());
    let obstacle = NavObstacle {
        half_extents: [0.12, 1., 1.5],
        ..Default::default()
    };
    scene.try_set_nav_obstacle(blocker, Some(obstacle)).unwrap();
    assert!(!nav.refresh(&scene, &world).unwrap());
    assert!(nav.path(&scene, &target).is_none());
    assert_eq!(nav.stats().ready_profiles, 0);
    ready(&mut nav, &scene, &world);
    let mut detour = 0_f32;
    for frame in 30..700 {
        tick(&mut nav, &mut scene, &mut world, frame);
        detour = detour.max(world.actor_snapshot(&scene, &target).unwrap().feet()[2].abs());
        if nav.agent_status(&scene, &target) == Some(NavigationAgentStatus::Arrived) {
            break;
        }
    }
    assert!(detour > 1.5);
    assert_eq!(
        nav.agent_status(&scene, &target),
        Some(NavigationAgentStatus::Arrived)
    );
    scene
        .try_set_nav_obstacle(
            blocker,
            Some(NavObstacle {
                enabled: false,
                ..obstacle
            }),
        )
        .unwrap();
    assert!(nav.refresh(&scene, &world).unwrap());
    assert_eq!(nav.stats().ready_profiles, 1);
    assert!(!nav.profiles[&0].worker.is_busy());
    nav.unavailable();
    assert_eq!(nav.cells(0).count(), 0);
    assert!(nav.agents.is_empty());
    assert!(nav.profiles[&0].published.is_none());
    ready(&mut nav, &scene, &world);
}
#[test]
fn fifty_live_native_agents_move_under_shared_search_admission_and_separation_limits() {
    let (mut scene, mut world, mut nav) = setup();
    let owner = scene.nav_worlds().next().unwrap().0;
    let mut definition = scene.nav_world(owner).unwrap().clone();
    definition.settings.bounds = [[-8., -1., -7.], [8., 3., 7.]];
    scene.try_set_nav_world(owner, Some(definition)).unwrap();
    let mut targets = Vec::new();
    for row in 0..10 {
        for column in 0..5 {
            let x = -6. + column as f32 * 1.2;
            let z = -5.4 + row as f32 * 1.2;
            targets.push((actor(&mut scene, x, z, [x + 2., 0., z]), x));
        }
    }
    sync(&mut scene, &mut world);
    ready(&mut nav, &scene, &world);
    let mut peak = 0;
    for frame in 1..420 {
        tick(&mut nav, &mut scene, &mut world, frame);
        peak = peak.max(nav.stats().steered_agents);
    }
    assert_eq!(world.actor_stats().active, 50);
    assert!(peak > 10);
    for (target, x) in &targets {
        assert!(
            world.actor_snapshot(&scene, target).unwrap().feet()[0] > *x + 0.2,
            "agent did not make progress: {target:?} {:?}",
            nav.agent_status(&scene, target)
        );
    }
    for a in 0..targets.len() {
        for b in a + 1..targets.len() {
            let p = world
                .actor_snapshot(&scene, &targets[a].0)
                .unwrap()
                .state
                .position;
            let q = world
                .actor_snapshot(&scene, &targets[b].0)
                .unwrap()
                .state
                .position;
            let d = ((p[0] - q[0]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
            assert!(
                d >= ActorDefinition::default().character.capsule_radius * 2. - 0.03,
                "native actors overlap: {d}"
            );
        }
    }
}
#[test]
fn runtime_selected_player_missing_profile_and_unreachable_goal_never_get_guessed_drives() {
    let (mut scene, mut world, mut nav) = setup();
    let target = actor(&mut scene, -3., 0., [3., 0., 0.]);
    let selected = actor(&mut scene, -3., 3., [3., 0., 3.]);
    let wall = scene.spawn(Transform::default().with_translation([0., 1., 0.]));
    scene
        .try_set_collider(wall, Some(BoxCollider::new([0.12, 1., 10.]).unwrap()))
        .unwrap();
    sync(&mut scene, &mut world);
    world
        .select_player_actor(&scene, Some(selected.clone()))
        .unwrap();
    ready(&mut nav, &scene, &world);
    for frame in 1..700 {
        tick(&mut nav, &mut scene, &mut world, frame);
        if nav.agent_status(&scene, &target) == Some(NavigationAgentStatus::NoPath) {
            break;
        }
    }
    assert_eq!(
        nav.agent_status(&scene, &target),
        Some(NavigationAgentStatus::NoPath)
    );
    assert!(matches!(
        nav.agent_status(&scene, &selected),
        Some(NavigationAgentStatus::Suspended { .. })
    ));
    assert!(world.actor_snapshot(&scene, &selected).unwrap().feet()[0] < -2.9);
    let e = target.resolved(&scene).unwrap();
    scene
        .try_set_nav_agent(
            e,
            Some(NavAgent {
                profile: 1,
                goal: Some([3., 0., 0.]),
                ..Default::default()
            }),
        )
        .unwrap();
    nav.refresh(&scene, &world).unwrap();
    nav.step(&scene, &mut world, 121, STEP);
    assert!(matches!(
        nav.agent_status(&scene, &target),
        Some(NavigationAgentStatus::Suspended { .. })
    ));
}

#[test]
fn cold_scene_owner_rebuilds_navigation_and_resumes_persisted_goal_without_old_jobs() {
    let (mut scene, mut world, mut nav) = setup();
    let target = actor(&mut scene, -3., 0., [3., 0., 0.]);
    sync(&mut scene, &mut world);
    ready(&mut nav, &scene, &world);
    for frame in 1..65 {
        tick(&mut nav, &mut scene, &mut world, frame);
    }
    let start = world.actor_snapshot(&scene, &target).unwrap().feet();
    assert!(start[0] > -2.8 && start[0] < 2.8);
    assert!(nav.path(&scene, &target).is_some());
    let bytes = serde_json::to_vec(&scene.to_document().unwrap()).unwrap();
    drop(nav);
    drop(world);
    drop(scene);
    let mut scene = Scene::from_document(&serde_json::from_slice(&bytes).unwrap()).unwrap();
    let mut world = PhysicsWorld::from_scene(&scene, [100.; 3]);
    scene.take_physics_changes();
    let mut nav = NavigationRuntime::default();
    assert!(nav.agents.is_empty() && nav.profiles.is_empty());
    assert_eq!(world.actor_snapshot(&scene, &target).unwrap().feet(), start);
    assert_eq!(
        scene
            .nav_agent(target.resolved(&scene).unwrap())
            .unwrap()
            .goal,
        Some([3., 0., 0.])
    );
    ready(&mut nav, &scene, &world);
    for frame in 65..400 {
        tick(&mut nav, &mut scene, &mut world, frame);
        if nav.agent_status(&scene, &target) == Some(NavigationAgentStatus::Arrived) {
            break;
        }
    }
    assert_eq!(
        nav.agent_status(&scene, &target),
        Some(NavigationAgentStatus::Arrived)
    );
}

#[test]
fn a_live_agent_recovers_from_the_recorded_clear_corner_without_requiring_a_teleport() {
    let (mut scene, mut world, mut nav) = setup();
    let target = actor(&mut scene, 0.46127874, -1.6354281, [3., 0., 0.]);
    let e = target.resolved(&scene).unwrap();
    scene
        .try_set_local_transform(
            e,
            Transform::default().with_translation([0.46127874, 0.917958, -1.6354281]),
        )
        .unwrap();
    let door = scene.spawn(Transform::default().with_translation([0., 1., 0.]));
    scene
        .try_set_collider(door, Some(BoxCollider::new([0.12, 1., 1.5]).unwrap()))
        .unwrap();
    scene
        .try_set_rigid_body(
            door,
            Some(RigidBody {
                kind: BodyKind::KinematicPosition,
                gravity_scale: 0.,
                ..Default::default()
            }),
        )
        .unwrap();
    let blocker = scene.spawn(Transform::default());
    scene
        .try_set_nav_obstacle(
            blocker,
            Some(NavObstacle {
                center: [0., 1., 0.],
                half_extents: [0.12, 1., 1.5],
                ..Default::default()
            }),
        )
        .unwrap();
    sync(&mut scene, &mut world);
    ready(&mut nav, &scene, &world);
    let initial = world.actor_snapshot(&scene, &target).unwrap().feet();
    for frame in 1..400 {
        tick(&mut nav, &mut scene, &mut world, frame);
        if nav.agent_status(&scene, &target) == Some(NavigationAgentStatus::Arrived) {
            break;
        }
    }
    let feet = world.actor_snapshot(&scene, &target).unwrap().feet();
    assert_eq!(
        nav.agent_status(&scene, &target),
        Some(NavigationAgentStatus::Arrived),
        "initial={initial:?}, final={feet:?}"
    );
    assert!(feet[0] > 2.8);
}

#[test]
fn a_discarded_build_can_retry_when_the_requested_geometry_returns() {
    let (scene, world, mut nav) = setup();
    assert!(!nav.refresh(&scene, &world).unwrap());
    // Deterministically reproduce the cancellation left by a brief change of
    // geometry, even if the original build already finished before polling.
    nav.profiles[&0].worker.cancel();
    ready(&mut nav, &scene, &world);
    assert_eq!(nav.stats().ready_profiles, 1);
}
