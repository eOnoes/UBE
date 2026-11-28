use super::*;

#[test]
fn ready_native_variant_remains_readable_while_another_variant_is_building() {
    let model = fixture(
        CollisionCookMode::Both,
        Mat4::from_translation(-glam::Vec3::X),
    );
    let source =
        PreparedMeshCollider::from_model(&model, &selection(CookedMeshKind::ConvexHull)).unwrap();
    source
        .prepare(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Dynamic)
        .unwrap();
    let worker_source = source.clone();
    let guard = source.data.building.lock().unwrap();
    let (send, receive) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        worker_source
            .prepare(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Dynamic)
            .unwrap();
        send.send(()).unwrap();
    });
    let while_building = receive.recv_timeout(std::time::Duration::from_secs(2));
    drop(guard);
    worker.join().unwrap();
    assert!(while_building.is_ok());
    assert_eq!(source.preparation_stats().unwrap().native_builds, 1);
}

#[test]
fn cached_only_probe_returns_pending_while_a_worker_owns_the_native_cache() {
    let model = fixture(
        CollisionCookMode::Both,
        Mat4::from_translation(-glam::Vec3::X),
    );
    let source =
        PreparedMeshCollider::from_model(&model, &selection(CookedMeshKind::ConvexHull)).unwrap();
    let worker_source = source.clone();
    let guard = source.data.preparations.lock().unwrap();
    let (send, receive) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let pending = worker_source
            .try_prepare_cached(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Dynamic)
            .unwrap()
            .is_none();
        send.send(pending).unwrap();
    });
    let while_locked = receive.recv_timeout(std::time::Duration::from_secs(2));
    drop(guard);
    worker.join().unwrap();
    assert_eq!(
        while_locked,
        Ok(true),
        "cached-only read waited for native construction"
    );
    assert_eq!(source.preparation_stats().unwrap().native_builds, 0);
}

#[test]
fn cached_only_probe_never_constructs_a_missing_native_variant() {
    let model = fixture(
        CollisionCookMode::Both,
        Mat4::from_translation(-glam::Vec3::X),
    );
    let source =
        PreparedMeshCollider::from_model(&model, &selection(CookedMeshKind::ConvexHull)).unwrap();
    assert!(
        source
            .try_prepare_cached(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Dynamic)
            .unwrap()
            .is_none()
    );
    assert_eq!(source.preparation_stats().unwrap().native_builds, 0);
    source
        .prepare(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Dynamic)
        .unwrap();
    assert!(
        source
            .try_prepare_cached(
                Mat4::from_translation(glam::Vec3::X).to_cols_array_2d(),
                BodyKind::Dynamic
            )
            .unwrap()
            .is_some()
    );
    assert!(
        source
            .try_prepare_cached(
                Mat4::from_scale(glam::Vec3::splat(2.)).to_cols_array_2d(),
                BodyKind::Dynamic
            )
            .unwrap()
            .is_none()
    );
    assert_eq!(source.preparation_stats().unwrap().native_builds, 1);
    assert!(
        source
            .try_prepare_cached(
                Mat4::from_translation(glam::Vec3::splat(MAX_COORDINATE)).to_cols_array_2d(),
                BodyKind::Dynamic
            )
            .is_err()
    );
}

#[test]
fn rejected_native_budget_edit_preserves_the_live_scene_and_query_shape() {
    use engine_scene::{MeshColliderReference, Transform};
    let model = fixture(
        CollisionCookMode::Both,
        Mat4::from_translation(-glam::Vec3::X),
    );
    let selection = selection(CookedMeshKind::ConvexHull);
    let reference = MeshColliderReference::new("models/cube.glb", selection.clone()).unwrap();
    let working = Arc::new(PreparedMeshCollider::from_model(&model, &selection).unwrap());
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default());
    scene
        .try_set_resolved_mesh_collider(entity, reference.clone(), working)
        .unwrap();
    scene.require_resolved_mesh_colliders().unwrap();
    scene.take_physics_changes();
    let before = scene.to_document().unwrap();
    let old = match scene.collider_shape(entity).unwrap() {
        ColliderShape::CookedMesh { source } => source.resolved_identity(),
        _ => unreachable!(),
    };
    let budget = MeshPreparationBudget::new(1, 1).unwrap();
    let candidate = Arc::new(
        PreparedMeshCollider::from_model_with_budget(&model, &selection, budget.clone()).unwrap(),
    );
    assert!(
        scene
            .try_set_resolved_mesh_collider(entity, reference, candidate)
            .is_err()
    );
    assert_eq!(scene.to_document().unwrap(), before);
    assert!(scene.take_physics_changes().is_empty());
    let ColliderShape::CookedMesh { source } = scene.collider_shape(entity).unwrap() else {
        unreachable!()
    };
    assert_eq!(source.resolved_identity(), old);
    assert_eq!(budget.stats().unwrap().live_shapes, 0);
    let physics = PhysicsWorld::from_scene(&scene, [100_000., 2., 0.]);
    let hit = physics
        .queries()
        .raycast([0., 0., 4.], [0., 0., -1.], 10., Default::default())
        .unwrap()
        .unwrap();
    assert!((hit.distance - 3.5).abs() < 0.0001);
}

#[test]
fn cached_shapes_still_check_body_mode_extents_and_every_world_pose() {
    let model = fixture(
        CollisionCookMode::Both,
        Mat4::from_translation(-glam::Vec3::X),
    );
    let triangle =
        PreparedMeshCollider::from_model(&model, &selection(CookedMeshKind::TriangleMesh)).unwrap();
    let _static_shape = triangle
        .prepare(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Static)
        .unwrap();
    assert!(
        triangle
            .prepare(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Dynamic)
            .err()
            .unwrap()
            .0
            .contains("dynamic triangle")
    );
    let large = fixture(
        CollisionCookMode::Both,
        Mat4::from_scale(glam::Vec3::splat(25_000.)) * Mat4::from_translation(-glam::Vec3::X),
    );
    let convex =
        PreparedMeshCollider::from_model(&large, &selection(CookedMeshKind::ConvexHull)).unwrap();
    let _static_shape = convex
        .prepare(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Static)
        .unwrap();
    assert!(
        convex
            .prepare(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Dynamic)
            .err()
            .unwrap()
            .0
            .contains("half-extents")
    );
    let convex =
        PreparedMeshCollider::from_model(&model, &selection(CookedMeshKind::ConvexHull)).unwrap();
    let _initial = convex
        .prepare(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Dynamic)
        .unwrap();
    let edge = Mat4::from_translation(glam::Vec3::new(MAX_COORDINATE - 0.5, 0., 0.));
    assert!(
        convex
            .prepare(edge.to_cols_array_2d(), BodyKind::Dynamic)
            .is_ok()
    );
    assert!(
        convex
            .prepare(
                Mat4::from_translation(glam::Vec3::new(MAX_COORDINATE, 0., 0.)).to_cols_array_2d(),
                BodyKind::Dynamic
            )
            .err()
            .unwrap()
            .0
            .contains("world coordinate")
    );
    assert_eq!(convex.preparation_stats().unwrap().native_builds, 1);
}
#[test]
fn native_cache_eviction_counts_physics_owners_and_reuses_their_live_shape() {
    let model = fixture(
        CollisionCookMode::Both,
        Mat4::from_translation(-glam::Vec3::X),
    );
    let budget = MeshPreparationBudget::new(1024 * 1024, 6).unwrap();
    let source = PreparedMeshCollider::from_model_with_budget(
        &model,
        &selection(CookedMeshKind::ConvexHull),
        budget.clone(),
    )
    .unwrap();
    let weak = Arc::downgrade(&source.data);
    let first = source
        .prepare(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Dynamic)
        .unwrap();
    for scale in 2..8 {
        source
            .prepare(
                Mat4::from_scale(glam::Vec3::splat(scale as f32)).to_cols_array_2d(),
                BodyKind::Dynamic,
            )
            .unwrap();
    }
    let stats = budget.stats().unwrap();
    assert_eq!(stats.live_shapes, 5);
    assert_eq!(stats.native_builds, 7);
    assert_eq!(stats.cache_evictions, 3);
    assert!(stats.charged_native_bytes <= stats.limit_bytes);
    let again = source
        .prepare(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Dynamic)
        .unwrap();
    assert!(Arc::ptr_eq(&first.shape.0, &again.shape.0));
    assert_eq!(budget.stats().unwrap().native_builds, 7);
    drop(again);
    drop(source);
    assert!(weak.upgrade().is_none());
    assert_eq!(budget.stats().unwrap().live_shapes, 1);
    assert!(
        first
            .shape
            .cast_local_ray(&Ray::new(Vector::new(0., 0., 4.), -Vector::Z), 10., true)
            .is_some()
    );
    drop(first);
    let stats = budget.stats().unwrap();
    assert_eq!((stats.live_shapes, stats.charged_native_bytes), (0, 0));
}
#[test]
fn retained_native_budget_rejects_contextually_and_recovers_after_last_owner_drops() {
    assert!(MeshPreparationBudget::new(0, 1).is_err());
    assert!(MeshPreparationBudget::new(1024, 0).is_err());
    let model = fixture(
        CollisionCookMode::Both,
        Mat4::from_translation(-glam::Vec3::X),
    );
    let tiny = MeshPreparationBudget::new(1, 1).unwrap();
    let source = PreparedMeshCollider::from_model_with_budget(
        &model,
        &selection(CookedMeshKind::TriangleMesh),
        tiny.clone(),
    )
    .unwrap();
    assert!(
        source
            .prepare(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Static)
            .err()
            .unwrap()
            .0
            .contains("retained-data budget")
    );
    assert_eq!(
        (
            tiny.stats().unwrap().live_shapes,
            tiny.stats().unwrap().charged_native_bytes
        ),
        (0, 0)
    );
    let budget = MeshPreparationBudget::new(1024 * 1024, 1).unwrap();
    let a = PreparedMeshCollider::from_model_with_budget(
        &model,
        &selection(CookedMeshKind::ConvexHull),
        budget.clone(),
    )
    .unwrap();
    let b = PreparedMeshCollider::from_model_with_budget(
        &model,
        &selection(CookedMeshKind::TriangleMesh),
        budget.clone(),
    )
    .unwrap();
    let held = a
        .prepare(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Dynamic)
        .unwrap();
    assert!(
        b.prepare(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Static)
            .is_err()
    );
    drop(a);
    assert_eq!(budget.stats().unwrap().live_shapes, 1);
    drop(held);
    assert_eq!(budget.stats().unwrap().live_shapes, 0);
    b.prepare(Mat4::IDENTITY.to_cols_array_2d(), BodyKind::Static)
        .unwrap();
    assert_eq!(budget.stats().unwrap().live_shapes, 1);
}
#[test]
fn concurrent_translations_share_one_native_preparation() {
    let model = fixture(
        CollisionCookMode::Both,
        Mat4::from_translation(-glam::Vec3::X),
    );
    let source =
        PreparedMeshCollider::from_model(&model, &selection(CookedMeshKind::ConvexHull)).unwrap();
    let shapes = std::thread::scope(|scope| {
        let workers = (0..8)
            .map(|x| {
                let source = &source;
                scope.spawn(move || {
                    source
                        .prepare(
                            Mat4::from_translation(glam::Vec3::new(x as f32, 0., 0.))
                                .to_cols_array_2d(),
                            BodyKind::Dynamic,
                        )
                        .unwrap()
                })
            })
            .collect::<Vec<_>>();
        workers
            .into_iter()
            .map(|worker| worker.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert!(
        shapes
            .iter()
            .all(|shape| Arc::ptr_eq(&shapes[0].shape.0, &shape.shape.0))
    );
    let stats = source.preparation_stats().unwrap();
    assert_eq!(stats.native_builds, 1);
    assert_eq!(stats.cache_hits, 7);
}
