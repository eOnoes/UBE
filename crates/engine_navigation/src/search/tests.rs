use super::*;
use engine_physics::PhysicsWorld;
use engine_scene::{BoxCollider, Scene, Transform};
fn setup() -> LayeredNavMesh {
    let mut scene = Scene::new();
    let floor = scene.spawn(Transform::default().with_translation([0., -0.1, 0.]));
    scene
        .try_set_collider(floor, Some(BoxCollider::new([4., 0.1, 4.]).unwrap()))
        .unwrap();
    let wall = scene.spawn(Transform::default().with_translation([0., 1., 0.]));
    scene
        .try_set_collider(wall, Some(BoxCollider::new([0.12, 1., 1.5]).unwrap()))
        .unwrap();
    let source = PhysicsWorld::from_scene(&scene, [20.; 3])
        .navigation_geometry(Default::default(), Default::default())
        .unwrap();
    LayeredNavMesh::build(
        source,
        NavSettings {
            bounds: [[-3., -1., -3.], [3., 4., 3.]],
            ..Default::default()
        },
        &mut NavWorkBudget::new(10000000).unwrap(),
    )
    .unwrap()
}
fn job(nav: &LayeredNavMesh) -> NavSearch {
    nav.begin_search(
        [-2., 0., 0.],
        [2., 0., 0.],
        &mut NavWorkBudget::new(100000).unwrap(),
    )
    .unwrap()
}
#[test]
fn sliced_search_preserves_heap_cursor_scores_and_reconstruction_exactly() {
    let nav = setup();
    let mut once = job(&nav);
    let mut large = NavSearchBudget::new(100000).unwrap();
    assert_eq!(
        once.advance(&mut large, 100000).unwrap(),
        NavSearchStatus::Complete
    );
    let reference = once.take_path().unwrap();
    let mut sliced = job(&nav);
    let mut total = 0;
    for _ in 0..10000 {
        let mut budget = NavSearchBudget::new(7).unwrap();
        while budget.remaining() > 0 && sliced.status() == NavSearchStatus::Pending {
            sliced.advance(&mut budget, 3).unwrap();
        }
        assert!(budget.stats().used <= 7);
        total += budget.stats().used;
        if sliced.status() != NavSearchStatus::Pending {
            break;
        }
    }
    assert_eq!(sliced.status(), NavSearchStatus::Complete);
    let path = sliced.take_path().unwrap();
    assert_eq!(path.points(), reference.points());
    assert_eq!(path.stats, reference.stats);
    assert_eq!(path.stats.used, total);
    let memory = sliced.memory();
    assert_eq!(memory.initialized_headers, nav.stats().nodes.div_ceil(64));
    assert!(memory.allocated_pages > 0 && memory.allocated_pages <= memory.initialized_headers);
    assert!(memory.stored_nodes <= nav.stats().nodes);
    let mut spare = NavSearchBudget::new(10).unwrap();
    assert_eq!(
        sliced.advance(&mut spare, 1).unwrap(),
        NavSearchStatus::Complete
    );
    assert_eq!(spare.stats().used, 0);
    assert!(sliced.take_path().is_none());
}
#[test]
fn fifty_persistent_jobs_share_fair_bounded_frames_without_restarting_work() {
    let nav = setup();
    let mut geometry = NavWorkBudget::new(1000000).unwrap();
    let mut jobs = (0..50)
        .map(|i| {
            let z = -2. + i as f32 * 0.05;
            nav.begin_search([-2., 0., z], [2., 0., -z], &mut geometry)
                .unwrap()
        })
        .collect::<Vec<_>>();
    let mut total = 0;
    let mut frames = 0;
    for frame in 0..10000 {
        let mut budget = NavSearchBudget::new(128).unwrap();
        for offset in 0..jobs.len() {
            let i = (frame + offset) % jobs.len();
            if jobs[i].status() == NavSearchStatus::Pending {
                jobs[i].advance(&mut budget, 8).unwrap();
            }
            if budget.remaining() == 0 {
                break;
            }
        }
        assert!(budget.stats().used <= 128);
        total += budget.stats().used;
        frames += 1;
        if jobs.iter().all(|x| x.status() != NavSearchStatus::Pending) {
            break;
        }
    }
    assert!(frames > 1 && frames < 10000);
    assert_eq!(jobs.iter().map(|x| x.stats().used).sum::<usize>(), total);
    for job in &mut jobs {
        assert_eq!(job.status(), NavSearchStatus::Complete);
        let path = job.take_path().unwrap();
        assert!(nav.path_is_current(&path));
        assert!(path.points().len() > 2);
    }
}
#[test]
fn exhausted_frame_and_invalid_quantum_do_not_destroy_pending_search() {
    let nav = setup();
    let mut search = job(&nav);
    let before = search.stats();
    assert!(
        search
            .advance(&mut NavSearchBudget::new(10).unwrap(), 0)
            .is_err()
    );
    assert_eq!(search.stats(), before);
    assert_eq!(search.status(), NavSearchStatus::Pending);
    let mut one = NavSearchBudget::new(1).unwrap();
    assert_eq!(
        search.advance(&mut one, 1).unwrap(),
        NavSearchStatus::Pending
    );
    let saved = search.stats();
    assert_eq!(
        search.advance(&mut one, 10).unwrap(),
        NavSearchStatus::Pending
    );
    assert_eq!(search.stats(), saved);
    assert!(search.take_path().is_none());
    assert_eq!(
        search
            .advance(&mut NavSearchBudget::new(100000).unwrap(), 100000)
            .unwrap(),
        NavSearchStatus::Complete
    );
}
