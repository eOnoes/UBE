use super::*;
use engine_physics::PhysicsWorld;
use engine_scene::{BoxCollider, Scene, Transform};
use std::time::{Duration, Instant};
fn setup() -> (Scene, PhysicsWorld, NavSettings) {
    let mut scene = Scene::new();
    let e = scene.spawn(Transform::default().with_translation([0., -0.1, 0.]));
    scene
        .try_set_collider(e, Some(BoxCollider::new([4., 0.1, 4.]).unwrap()))
        .unwrap();
    let world = PhysicsWorld::from_scene(&scene, [20.; 3]);
    scene.take_physics_changes();
    (
        scene,
        world,
        NavSettings {
            bounds: [[-2., -1., -2.], [2., 4., 2.]],
            ..Default::default()
        },
    )
}
fn snapshot(world: &PhysicsWorld) -> NavGeometrySnapshot {
    world
        .navigation_geometry(Default::default(), Default::default())
        .unwrap()
}
fn ready(worker: &NavBuildWorker) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !worker.active.as_ref().unwrap().thread.is_finished() {
        assert!(Instant::now() < deadline, "actual build did not finish");
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn publish(
    worker: &mut NavBuildWorker,
    owner: NavOwner,
    source: NavGeometrySnapshot,
    settings: &NavSettings,
) {
    let key = source.key();
    let ticket = worker
        .request_full(source, settings.clone(), 10000000)
        .unwrap();
    ready(worker);
    assert!(
        matches!(worker.poll(owner,settings,&key),NavBuildPoll::Published{ticket:done,..} if done==ticket)
    );
    assert!(worker.graph().is_some());
}
#[test]
fn real_worker_publishes_only_after_poll_and_limits_admission_until_joined() {
    let (_, world, settings) = setup();
    let source = snapshot(&world);
    let key = source.key();
    let owner = NavOwner::new().unwrap();
    let mut worker = NavBuildWorker::new(owner);
    let ticket = worker
        .request_full(source.clone(), settings.clone(), 10000000)
        .unwrap();
    assert!(matches!(
        worker.request_full(source.clone(), settings.clone(), 10000000),
        Err(NavError::Busy)
    ));
    ready(&worker);
    assert!(worker.graph().is_none());
    assert!(worker.is_busy());
    assert!(
        matches!(worker.poll(owner,&settings,&key),NavBuildPoll::Published{ticket:done,..} if done==ticket)
    );
    assert!(!worker.is_busy());
    let path = worker
        .graph()
        .unwrap()
        .find_path(
            [-1., 0., -1.],
            [1., 0., 1.],
            &mut NavSearchBudget::new(100000).unwrap(),
            &mut NavWorkBudget::new(100000).unwrap(),
        )
        .unwrap();
    assert!(path.points().len() > 1);
    worker.request_full(source, settings, 10000000).unwrap();
    let stats = worker.shutdown();
    assert_eq!(stats.joined_builds, 1);
    assert!(stats.cleared_mesh);
    assert!(!stats.worker_panicked);
    assert!(!worker.is_busy());
    assert!(worker.graph().is_none());
}
#[test]
fn completed_results_from_old_owner_or_settings_never_publish() {
    for change_owner in [true, false] {
        let (_, world, settings) = setup();
        let source = snapshot(&world);
        let key = source.key();
        let owner = NavOwner::new().unwrap();
        let mut worker = NavBuildWorker::new(owner);
        worker
            .request_full(source, settings.clone(), 10000000)
            .unwrap();
        ready(&worker);
        let current = if change_owner {
            NavOwner::new().unwrap()
        } else {
            owner
        };
        let mut changed = settings.clone();
        if !change_owner {
            changed.cell_size = 0.25;
        }
        let result = worker.poll(current, &changed, &key);
        assert!(
            matches!(result,NavBuildPoll::Discarded{reason,..} if reason==if change_owner {NavDiscardReason::OwnerChanged}else{NavDiscardReason::SettingsChanged})
        );
        assert!(worker.graph().is_none());
        assert!(!worker.is_busy());
    }
}
#[test]
fn completed_old_geometry_result_is_discarded_and_source_change_hides_old_graph() {
    let (mut scene, mut world, settings) = setup();
    let owner = NavOwner::new().unwrap();
    let mut worker = NavBuildWorker::new(owner);
    let old = snapshot(&world);
    publish(&mut worker, owner, old.clone(), &settings);
    worker
        .request_full(old, settings.clone(), 10000000)
        .unwrap();
    ready(&worker);
    let e = scene.spawn(Transform::default().with_translation([0., 1., 0.]));
    scene
        .try_set_collider(e, Some(BoxCollider::new([0.12, 1., 1.]).unwrap()))
        .unwrap();
    let changes = scene.take_physics_changes();
    world.sync(&scene, changes);
    let current = snapshot(&world);
    assert!(matches!(
        worker.poll(owner, &settings, &current.key()),
        NavBuildPoll::Discarded {
            reason: NavDiscardReason::GeometryChanged,
            ..
        }
    ));
    assert!(worker.graph().is_none());
}
#[test]
fn regional_worker_reuses_private_stale_base_but_publishes_only_current_geometry() {
    let (mut scene, mut world, settings) = setup();
    let owner = NavOwner::new().unwrap();
    let mut worker = NavBuildWorker::new(owner);
    publish(&mut worker, owner, snapshot(&world), &settings);
    let e = scene.spawn(Transform::default().with_translation([0., 1., 0.]));
    scene
        .try_set_collider(e, Some(BoxCollider::new([0.12, 1., 1.]).unwrap()))
        .unwrap();
    let changes = scene.take_physics_changes();
    world.sync(&scene, changes);
    let current = snapshot(&world);
    let key = current.key();
    assert!(matches!(
        worker.poll(owner, &settings, &key),
        NavBuildPoll::Idle
    ));
    assert!(worker.graph().is_none());
    let ticket = worker
        .request_region(
            current,
            settings.clone(),
            NavRegion {
                bounds: [[-0.12, 0., -1.], [0.12, 2., 1.]],
            },
            10000000,
        )
        .unwrap();
    ready(&worker);
    assert!(
        matches!(worker.poll(owner,&settings,&key),NavBuildPoll::Published{ticket:done,stats} if done==ticket && stats.sampled_columns<stats.columns)
    );
    assert_eq!(worker.graph().unwrap().geometry_key(), key);
    let route = worker
        .graph()
        .unwrap()
        .find_path(
            [-1.5, 0., 0.],
            [1.5, 0., 0.],
            &mut NavSearchBudget::new(100000).unwrap(),
            &mut NavWorkBudget::new(1000000).unwrap(),
        )
        .unwrap();
    assert!(route.points().iter().any(|p| p[2].abs() > 1.2));
}
#[test]
fn failed_same_source_build_keeps_working_mesh_and_explicit_cancel_discards_ready_output() {
    let (_, world, settings) = setup();
    let source = snapshot(&world);
    let key = source.key();
    let owner = NavOwner::new().unwrap();
    let mut worker = NavBuildWorker::new(owner);
    publish(&mut worker, owner, source.clone(), &settings);
    let route = worker
        .graph()
        .unwrap()
        .find_path(
            [-1., 0., 0.],
            [1., 0., 0.],
            &mut NavSearchBudget::new(10000).unwrap(),
            &mut NavWorkBudget::new(100000).unwrap(),
        )
        .unwrap();
    worker
        .request_full(source.clone(), settings.clone(), 1)
        .unwrap();
    ready(&worker);
    assert!(matches!(
        worker.poll(owner, &settings, &key),
        NavBuildPoll::Failed { .. }
    ));
    assert!(worker.graph().unwrap().path_is_current(&route));
    worker
        .request_full(source, settings.clone(), 10000000)
        .unwrap();
    ready(&worker);
    worker.cancel();
    assert!(matches!(
        worker.poll(owner, &settings, &key),
        NavBuildPoll::Discarded {
            reason: NavDiscardReason::Cancelled,
            ..
        }
    ));
    assert!(worker.graph().unwrap().path_is_current(&route));
    worker.reset_owner(NavOwner::new().unwrap());
    assert!(worker.graph().is_none());
}

#[test]
fn unavailable_source_releases_cache_and_ready_results_without_a_fake_geometry_key() {
    let (_, world, settings) = setup();
    let source = snapshot(&world);
    let owner = NavOwner::new().unwrap();
    let mut worker = NavBuildWorker::new(owner);
    publish(&mut worker, owner, source.clone(), &settings);
    worker.request_full(source, settings, 10000000).unwrap();
    ready(&worker);
    assert!(matches!(
        worker.poll_unavailable(owner),
        NavBuildPoll::Discarded {
            reason: NavDiscardReason::GeometryUnavailable,
            ..
        }
    ));
    assert!(worker.graph().is_none());
    assert!(worker.latest.is_none());
    assert!(!worker.is_busy());
}

#[test]
fn returning_geometry_reuses_only_the_previous_graph_with_a_fresh_publication() {
    let (mut scene, mut world, settings) = setup();
    let owner = NavOwner::new().unwrap();
    let mut worker = NavBuildWorker::new(owner);
    let open = snapshot(&world);
    publish(&mut worker, owner, open.clone(), &settings);
    let graph = worker.graph().unwrap();
    let old_search = graph
        .begin_search(
            [-1., 0., -1.],
            [1., 0., 1.],
            &mut NavWorkBudget::new(100000).unwrap(),
        )
        .unwrap();
    let old_path = graph
        .find_path(
            [-1., 0., -1.],
            [1., 0., 1.],
            &mut NavSearchBudget::new(100000).unwrap(),
            &mut NavWorkBudget::new(100000).unwrap(),
        )
        .unwrap();
    let wall = scene.spawn(Transform::default());
    scene
        .try_set_collider(wall, Some(BoxCollider::new([0.2, 1., 1.]).unwrap()))
        .unwrap();
    let changes = scene.take_physics_changes();
    world.sync(&scene, changes);
    let blocked = snapshot(&world);
    publish(&mut worker, owner, blocked.clone(), &settings);
    worker.poll(owner, &settings, &open.key());
    let restored = worker.graph().unwrap();
    assert_eq!(restored.geometry_key(), open.key());
    assert!(!restored.path_is_current(&old_path) && !old_search.belongs_to(restored));
    assert!(
        restored
            .smooth_path(&old_path, &mut NavWorkBudget::new(10000).unwrap())
            .is_err()
    );
    assert!(!worker.is_busy());
    // A third distinct world evicts the older blocked layout. A settings
    // mismatch, a lost collision source or another owner must hide cached data.
    scene
        .try_set_local_transform(wall, Transform::default().with_translation([1., 0., 0.]))
        .unwrap();
    let changes = scene.take_physics_changes();
    world.sync(&scene, changes);
    let moved = snapshot(&world);
    publish(&mut worker, owner, moved.clone(), &settings);
    worker.poll(owner, &settings, &blocked.key());
    assert!(worker.graph().is_none());
    let mut other = settings.clone();
    other.cell_size = if settings.cell_size == 0.5 { 0.25 } else { 0.5 };
    worker.poll(owner, &other, &open.key());
    assert!(worker.graph().is_none());
    worker.poll_unavailable(owner);
    worker.poll(owner, &settings, &open.key());
    assert!(worker.graph().is_none());
    publish(&mut worker, owner, open.clone(), &settings);
    publish(&mut worker, owner, moved, &settings);
    worker.poll(NavOwner::new().unwrap(), &settings, &open.key());
    assert!(worker.graph().is_none());
}
