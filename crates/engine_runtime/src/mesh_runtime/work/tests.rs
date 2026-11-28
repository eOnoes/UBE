use super::*;
#[cfg(all(feature = "resource-churn", feature = "playtest-headless"))]
#[path = "revision_tests.rs"]
mod revisions;
use engine_assets::{
    CollisionCookMode,
    model_codec::{ModelCookOptions, decode_model, encode_model},
};
use engine_scene::{CookedMeshKind, ModelNodeSelector};
use std::{
    sync::Condvar,
    time::{Duration, Instant},
};
fn model() -> StaticModel {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/models/BoxTextured.glb");
    let bytes = encode_model(
        engine_assets::load_static_gltf(path).unwrap(),
        ModelCookOptions {
            collision: CollisionCookMode::Both,
            ..Default::default()
        },
        4 * 1024 * 1024,
    )
    .unwrap();
    decode_model(&bytes, 4 * 1024 * 1024).unwrap().model
}
fn source() -> Arc<PreparedMeshCollider> {
    Arc::new(
        PreparedMeshCollider::from_model(
            &model(),
            &MeshColliderSelection {
                node: ModelNodeSelector::SourceIndex(1),
                primitive: 0,
                kind: CookedMeshKind::ConvexHull,
            },
        )
        .unwrap(),
    )
}
fn identity() -> [[f32; 4]; 4] {
    glam::Mat4::IDENTITY.to_cols_array_2d()
}
fn complete(ticket: &Ticket) -> Completed {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(result) = ticket.take() {
            return result.unwrap();
        }
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(1));
    }
}
#[test]
fn cold_native_build_runs_on_worker_and_completed_admission_stays_bounded() {
    let source = source();
    let owner = thread::current().id();
    let mut work = MeshWork::default();
    let mut tickets = vec![];
    for _ in 0..8 {
        tickets.push(
            work.submit(
                Input::Prepared(source.clone()),
                identity(),
                BodyKind::Dynamic,
            )
            .unwrap()
            .unwrap(),
        );
    }
    assert!(
        work.submit(
            Input::Prepared(source.clone()),
            identity(),
            BodyKind::Dynamic
        )
        .unwrap()
        .is_none()
    );
    for ticket in &tickets {
        let result = complete(ticket);
        assert_ne!(result.worker, owner);
        assert!(Arc::ptr_eq(&result.source, &source));
    }
    assert_eq!(source.preparation_stats().unwrap().native_builds, 1);
    assert_eq!(work.admitted.load(Ordering::Acquire), 8);
    assert!(
        work.submit(
            Input::Prepared(source.clone()),
            identity(),
            BodyKind::Dynamic
        )
        .unwrap()
        .is_none()
    );
    tickets.pop();
    let last = work
        .submit(
            Input::Prepared(source.clone()),
            identity(),
            BodyKind::Dynamic,
        )
        .unwrap()
        .unwrap();
    complete(&last);
    drop(last);
    drop(tickets);
    work.shutdown().unwrap();
    assert_eq!(work.admitted.load(Ordering::Acquire), 0);
    // A drained owner remains reusable.
    let again = work
        .submit(Input::Prepared(source), identity(), BodyKind::Dynamic)
        .unwrap()
        .unwrap();
    complete(&again);
    drop(again);
    work.shutdown().unwrap();
}
#[test]
fn canceled_queued_native_work_is_not_built_and_shutdown_joins_the_owned_worker() {
    let first = source();
    let canceled = source();
    let mut work = MeshWork::default();
    let gate = Arc::new((Mutex::new((false, false)), Condvar::new()));
    struct Release(TestGate);
    impl Drop for Release {
        fn drop(&mut self) {
            self.0.0.lock().unwrap().1 = true;
            self.0.1.notify_all();
        }
    }
    let release = Release(gate.clone());
    let running = work
        .submit(
            Input::Blocked(gate.clone(), first),
            identity(),
            BodyKind::Dynamic,
        )
        .unwrap()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(5);
    while !gate.0.lock().unwrap().0 {
        assert!(Instant::now() < end);
        thread::sleep(Duration::from_millis(1));
    }
    let queued = work
        .submit(
            Input::Prepared(canceled.clone()),
            identity(),
            BodyKind::Dynamic,
        )
        .unwrap()
        .unwrap();
    let weak = Arc::downgrade(&queued.0);
    drop(queued);
    assert_eq!(weak.strong_count(), 0);
    drop(release);
    complete(&running);
    drop(running);
    work.shutdown().unwrap();
    assert_eq!(work.admitted.load(Ordering::Acquire), 0);
    assert_eq!(canceled.preparation_stats().unwrap().native_builds, 0);
    assert!(work.worker.is_none() && work.sender.is_none());
}

#[test]
fn model_snapshot_source_selection_and_native_build_both_finish_on_the_mesh_worker() {
    use engine_assets::{
        AssetKey, AssetPayload, AssetRegistry, AssetRoot, AssetServerConfig, AssetState,
        AssetUploader, CommitBudget, Decoded, ResidentAsset, UploadAllowance, UploadStep,
    };
    struct Backend;
    impl AssetUploader for Backend {
        fn step(
            &mut self,
            _: AssetKey,
            _: &AssetPayload,
            _: UploadAllowance,
        ) -> Result<UploadStep, String> {
            Ok(UploadStep {
                bytes: 0,
                reused_bytes: 0,
                pending_gpu_bytes: 0,
                ready: Some(ResidentAsset {
                    token: 1,
                    gpu_bytes: 0,
                }),
            })
        }
        fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {}
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let root = AssetRoot::select(Some(&path), None, &path, &path).unwrap();
    let mut server = AssetServer::new(
        root,
        AssetRegistry::default(),
        AssetServerConfig {
            cache_entries: 0,
            cache_bytes: 0,
            ..Default::default()
        },
    )
    .unwrap();
    let value = Mutex::new(Some(model()));
    server.register_loader::<StaticModel>(move |_| {
        Ok(Decoded::new(value.lock().unwrap().take().unwrap(), 4096, 0))
    });
    let handle = server.load::<StaticModel>("pinned-mesh.ubem");
    let end = Instant::now() + Duration::from_secs(5);
    while server.state(&handle) != Some(AssetState::Ready) {
        assert!(Instant::now() < end);
        server.commit(
            CommitBudget {
                bytes: 4096,
                time: Duration::from_millis(10),
            },
            &mut Backend,
        );
        thread::sleep(Duration::from_millis(1));
    }
    let budget = MeshPreparationBudget::default();
    let mut work = MeshWork::default();
    let ticket = work
        .submit(
            Input::Model(
                server.ready_snapshot(&handle).unwrap().unwrap(),
                MeshColliderSelection {
                    node: ModelNodeSelector::SourceIndex(1),
                    primitive: 0,
                    kind: CookedMeshKind::ConvexHull,
                },
                budget.clone(),
            ),
            identity(),
            BodyKind::Dynamic,
        )
        .unwrap()
        .unwrap();
    let result = complete(&ticket);
    assert_ne!(result.worker, thread::current().id());
    assert_eq!(budget.stats().unwrap().native_builds, 1);
    assert!(
        result
            .source
            .try_prepare_cached(identity(), BodyKind::Dynamic)
            .unwrap()
            .is_some()
    );
    drop(result);
    drop(ticket);
    work.shutdown().unwrap();
    drop(handle);
    server.clear_and_wait(&mut Backend).unwrap();
    assert_eq!(server.stats().cpu_bytes, 0);
    assert_eq!(budget.stats().unwrap().charged_native_bytes, 0);
}

#[test]
fn startup_keeps_more_native_variants_alive_than_the_four_entry_source_cache() {
    startup_variants(false);
}
#[test]
fn completed_native_variants_survive_worker_delivery_between_owner_entity_visits() {
    startup_variants(true);
}
fn startup_variants(finish_before_submit_returns: bool) {
    use engine_assets::{
        AssetKey, AssetPayload, AssetRegistry, AssetRoot, AssetServerConfig, AssetUploader,
        CommitBudget, Decoded, ResidentAsset, UploadAllowance, UploadStep,
    };
    use engine_scene::{ColliderShape, MeshColliderReference, Scene, Transform};
    struct Backend;
    impl AssetUploader for Backend {
        fn step(
            &mut self,
            _: AssetKey,
            _: &AssetPayload,
            _: UploadAllowance,
        ) -> Result<UploadStep, String> {
            Ok(UploadStep {
                bytes: 0,
                reused_bytes: 0,
                pending_gpu_bytes: 0,
                ready: Some(ResidentAsset {
                    token: 1,
                    gpu_bytes: 0,
                }),
            })
        }
        fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {}
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let root = AssetRoot::select(Some(&path), None, &path, &path).unwrap();
    let mut server = AssetServer::new(
        root,
        AssetRegistry::default(),
        AssetServerConfig {
            cache_entries: 0,
            cache_bytes: 0,
            ..Default::default()
        },
    )
    .unwrap();
    let value = Mutex::new(Some(model()));
    server.register_loader::<StaticModel>(move |_| {
        Ok(Decoded::new(value.lock().unwrap().take().unwrap(), 4096, 0))
    });
    let mut scene = Scene::new();
    for scale in 1..=6 {
        let entity = scene.spawn(
            Transform::default()
                .with_scale(scale as f32)
                .with_translation([scale as f32 * 8., 0., 0.]),
        );
        scene
            .try_set_collider_shape(
                entity,
                Some(ColliderShape::CookedMesh {
                    source: MeshColliderReference::new(
                        "multi.ubem",
                        MeshColliderSelection {
                            node: ModelNodeSelector::SourceIndex(1),
                            primitive: 0,
                            kind: CookedMeshKind::ConvexHull,
                        },
                    )
                    .unwrap(),
                }),
            )
            .unwrap();
    }
    let mut leases = super::super::MeshLeases::default();
    let mut work = MeshWork::default();
    if finish_before_submit_returns {
        work.finish_before_submit_returns = true;
    }
    leases
        .sync(&scene, &mut server, false, None, false)
        .unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        server.commit(
            CommitBudget {
                bytes: 4096,
                time: Duration::from_millis(10),
            },
            &mut Backend,
        );
        if leases
            .refresh(&mut scene, &server, true, &mut work)
            .unwrap()
        {
            break;
        }
        assert!(Instant::now() < end, "multi-variant native startup stalled");
        thread::sleep(Duration::from_millis(1));
    }
    scene.require_resolved_mesh_colliders().unwrap();
    assert_eq!(leases.warm.len(), 6);
    assert_eq!(leases.budget.stats().unwrap().native_builds, 6);
    assert_eq!(leases.budget.stats().unwrap().live_shapes, 6);
    assert!(leases.budget.stats().unwrap().cache_evictions >= 2);
    leases.clear();
    drop(scene);
    work.shutdown().unwrap();
    server.clear_and_wait(&mut Backend).unwrap();
    assert_eq!(server.stats().cpu_bytes, 0);
    assert_eq!(leases.budget.stats().unwrap().charged_native_bytes, 0);
}
