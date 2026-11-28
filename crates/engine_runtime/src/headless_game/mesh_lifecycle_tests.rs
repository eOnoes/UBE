//! Real partial GPU ownership and whole-session replacement around mesh commands.
use super::*;
use crate::{
    save_control::{SaveEvent, SaveHandle, SaveOutcome},
    save_runtime::{GameSaveFactory, GameSaveState, SessionState},
};
use engine_assets::{
    CollisionCookMode,
    model_codec::{ModelCookOptions, encode_model},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
#[derive(Default)]
struct Observation {
    arm: bool,
    requests: usize,
    receipts: usize,
    old_queries: usize,
    new_queries: usize,
}
struct Probe {
    target: EntityRef,
    ticket: Option<CommandTicket>,
    allow_request: bool,
    observed: Arc<Mutex<Observation>>,
}
impl GamePlugin for Probe {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        let hit = ctx
            .physics()
            .raycast(
                [1000.125, 10., 1000.125],
                [0., -1., 0.],
                20.,
                Default::default(),
            )
            .unwrap()
            .unwrap();
        assert_eq!(hit.entity, self.target);
        let old = (hit.distance - 9.75).abs() < 0.001;
        let new = (hit.distance - (10. - 0.5 * (0.25f32 * 0.17).sin())).abs() < 0.001;
        assert!(old || new);
        let mut seen = self.observed.lock().unwrap();
        if old {
            seen.old_queries += 1;
        } else {
            seen.new_queries += 1;
        }
        if self.allow_request && seen.arm && self.ticket.is_none() {
            self.ticket = Some(
                ctx.request_collider_shape(
                    self.target.clone(),
                    Some(ColliderShape::CookedMesh {
                        source: MeshColliderReference::new(
                            "large.ubem",
                            MeshColliderSelection {
                                node: ModelNodeSelector::SourceIndex(0),
                                primitive: 0,
                                kind: CookedMeshKind::TriangleMesh,
                            },
                        )
                        .unwrap(),
                    }),
                )
                .unwrap(),
            );
            seen.requests += 1;
        }
        Some(GameFeedback::default())
    }
    fn on_game_event(&mut self, ctx: &mut GameplayContext<'_>, event: &GameEvent) {
        let GameEvent::CommandCompleted {
            ticket,
            completed_tick,
            result,
        } = event
        else {
            return;
        };
        assert_eq!(
            self.ticket,
            Some(*ticket),
            "an obsolete request reached the restored plugin"
        );
        assert_eq!(ctx.clock().tick().number(), completed_tick + 1);
        assert!(
            matches!(result,Ok(CommandOutcome::ColliderChanged {target}) if *target==self.target)
        );
        let mut seen = self.observed.lock().unwrap();
        seen.receipts += 1;
        assert_eq!(seen.receipts, 1);
    }
    fn save_state(&self) -> Result<GameSaveState, String> {
        Ok(GameSaveState {
            version: 1,
            bytes: b"mesh-lifecycle-v1".to_vec(),
        })
    }
}
struct Factory {
    target: EntityRef,
    observed: Arc<Mutex<Observation>>,
    reject: Arc<AtomicBool>,
}
impl GameSaveFactory for Factory {
    fn prepare(
        &self,
        state: &GameSaveState,
        scene: &Scene,
        _session: &SessionState,
    ) -> Result<Box<dyn GamePlugin>, String> {
        if self.reject.load(Ordering::Acquire) {
            return Err("injected mesh lifecycle factory rejection".into());
        }
        if state.version != 1
            || state.bytes != b"mesh-lifecycle-v1"
            || self.target.resolved(scene).is_none()
        {
            return Err("invalid mesh lifecycle game payload".into());
        }
        Ok(Box::new(Probe {
            target: self.target.clone(),
            ticket: None,
            allow_request: false,
            observed: self.observed.clone(),
        }))
    }
}
struct Fixture {
    out: PathBuf,
    host: GameHost,
    saves: SaveHandle,
    observed: Arc<Mutex<Observation>>,
    reject: Arc<AtomicBool>,
    target: Entity,
}
fn fixture() -> Fixture {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let out = base.join("artifacts/phase-5").join(format!(
        "mesh-lifecycle-{}",
        engine_assets::AssetId::random().unwrap()
    ));
    fs::create_dir_all(out.join("source")).unwrap();
    fs::create_dir(out.join("userdata")).unwrap();
    let model = super::mesh_worker_scale_tests::surface(128);
    let bytes = encode_model(
        model,
        ModelCookOptions {
            optimize: false,
            collision: CollisionCookMode::Trimesh,
            ..Default::default()
        },
        32 * 1024 * 1024,
    )
    .unwrap();
    fs::write(out.join("source/large.ubem"), bytes).unwrap();
    fs::copy(
        base.join("assets/models/BoxTextured.glb"),
        out.join("source/visible.glb"),
    )
    .unwrap();
    let root = AssetRoot::discover(Some(&out.join("source"))).unwrap();
    engine_assets::create_metadata(&root, &[]).unwrap();
    let mut scene = Scene::new();
    let floor = scene.spawn(Transform::default().with_translation([0., -0.5, 0.]));
    scene
        .try_set_collider(floor, Some(BoxCollider::new([20., 0.5, 20.]).unwrap()))
        .unwrap();
    let target = scene.spawn(Transform::default().with_translation([1000., 0., 1000.]));
    scene.set_model(target, Some(ModelReference::new("visible.glb").unwrap()));
    scene
        .try_set_collider(target, Some(BoxCollider::new([0.25; 3]).unwrap()))
        .unwrap();
    let reference = scene.entity_ref(target).unwrap();
    let observed = Arc::new(Mutex::new(Observation::default()));
    let reject = Arc::new(AtomicBool::new(false));
    let saves = SaveHandle::new();
    let config = AppConfig::new("Mesh lifecycle fault proof")
        .with_identity("UBEAcceptance", "MeshLifecycle")
        .unwrap()
        .with_user_data_base(out.join("userdata"))
        .with_asset_root(root.path())
        .without_audio()
        .with_asset_server_config(engine_assets::AssetServerConfig {
            cache_bytes: 0,
            cache_entries: 0,
            ..Default::default()
        })
        .with_asset_commit_budget(engine_assets::CommitBudget {
            bytes: 4096,
            time: Duration::from_millis(5),
        })
        .with_save_control(saves.clone(), "1")
        .with_save_factory(Factory {
            target: reference.clone(),
            observed: observed.clone(),
            reject: reject.clone(),
        })
        .with_scene(scene)
        .with_game_plugin(Probe {
            target: reference,
            ticket: None,
            allow_request: true,
            observed: observed.clone(),
        });
    let mut host = GameHost::new(config, [0., 1., 4.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    host.tick().unwrap();
    Fixture {
        out,
        host,
        saves,
        observed,
        reject,
        target,
    }
}
fn event(host: &mut GameHost, handle: &SaveHandle, id: u64) -> SaveEvent {
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        host.poll().unwrap();
        let mut events = handle.poll().unwrap();
        if !events.is_empty() {
            assert_eq!(events.len(), 1);
            let event = events.remove(0);
            assert_eq!(event.request_id, id);
            return event;
        }
        assert!(Instant::now() < end, "save request {id} did not complete");
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn image(host: &mut GameHost, out: &Path, name: &str) -> Vec<u8> {
    let frame = host
        .capture_view([1004., 3., 1006.], [1000., 0., 1000.], 192, 192)
        .unwrap();
    assert!(frame.draw_calls > 0);
    fs::write(out.join(format!("{name}.rgba")), &frame.rgba8).unwrap();
    image::save_buffer(
        out.join(format!("{name}.png")),
        &frame.rgba8,
        frame.width,
        frame.height,
        image::ColorType::Rgba8,
    )
    .unwrap();
    frame.rgba8
}
fn partial(f: &mut Fixture) -> engine_assets::AssetStats {
    let baseline = f.host.app.assets.server.stats();
    let document = f.host.scene().to_document().unwrap();
    fs::write(
        f.out.join("working-before.scene.json"),
        serde_json::to_vec_pretty(&document).unwrap(),
    )
    .unwrap();
    f.observed.lock().unwrap().arm = true;
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        f.host.tick().unwrap();
        let stats = f.host.app.assets.server.stats();
        assert!(!matches!(
            f.host.scene().collider_shape(f.target),
            Some(ColliderShape::CookedMesh { .. })
        ));
        assert_eq!(f.host.scene().to_document().unwrap(), document);
        assert_eq!(f.observed.lock().unwrap().receipts, 0);
        if stats.pending > 0
            && stats.gpu_bytes > baseline.gpu_bytes
            && stats.uploaded_bytes_this_frame > 0
        {
            assert_eq!(stats.ready, baseline.ready);
            assert!(stats.cpu_bytes > baseline.cpu_bytes);
            assert!(stats.uploaded_bytes_this_frame <= 4096);
            assert_eq!(f.observed.lock().unwrap().requests, 1);
            fs::write(
                f.out.join("partial-upload.scene.json"),
                serde_json::to_vec_pretty(&f.host.scene().to_document().unwrap()).unwrap(),
            )
            .unwrap();
            fs::write(f.out.join("partial-upload-stats.json"),serde_json::to_vec_pretty(&serde_json::json!({"baseline_ready":baseline.ready,"baseline_cpu_bytes":baseline.cpu_bytes,"baseline_gpu_bytes":baseline.gpu_bytes,"ready":stats.ready,"pending":stats.pending,"cpu_bytes":stats.cpu_bytes,"gpu_bytes":stats.gpu_bytes,"uploaded_bytes":stats.uploaded_bytes_this_frame,"commit_limit":4096})).unwrap()).unwrap();
            return stats;
        }
        assert!(
            Instant::now() < end,
            "did not observe a real partial GPU upload"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn zero(stats: engine_assets::AssetStats) {
    assert_eq!(
        (
            stats.live,
            stats.cpu_bytes,
            stats.gpu_bytes,
            stats.outstanding_jobs
        ),
        (0, 0, 0, 0)
    );
}
fn report(out: &Path, name: &str, values: serde_json::Value) {
    fs::write(
        out.join(format!("{name}.json")),
        serde_json::to_vec_pretty(&values).unwrap(),
    )
    .unwrap();
    println!("MESH_LIFECYCLE_ACCEPTANCE {} {name}", out.display());
}
#[test]
#[ignore = "explicit production GPU partial mesh upload cancellation; no desktop/audio"]
fn shutdown_during_partial_mesh_gpu_upload_preserves_working_game_and_drains() {
    let mut f = fixture();
    let before = image(&mut f.host, &f.out, "before");
    let stats = partial(&mut f);
    assert_eq!(image(&mut f.host, &f.out, "partial"), before);
    assert!(f.observed.lock().unwrap().old_queries > 1);
    zero(f.host.shutdown().unwrap());
    report(
        &f.out,
        "partial-shutdown",
        serde_json::json!({"passed":true,"pending":stats.pending,"partial_gpu_bytes":stats.gpu_bytes,
        "uploaded_bytes_in_observed_step":stats.uploaded_bytes_this_frame,"working_document_and_pixels_preserved":true,"real_old_queries":true,"no_receipt":true,"shutdown_zero":true,"window_created":false,"physical_audio_opened":false}),
    );
}
#[test]
#[ignore = "explicit whole saved-session replacement while mesh GPU upload is partial"]
fn successful_save_load_cancels_partial_mesh_command_without_stale_publication() {
    let mut f = fixture();
    let id = f.saves.save("baseline").unwrap();
    f.host.tick().unwrap();
    assert!(matches!(
        event(&mut f.host, &f.saves, id).result,
        Ok(SaveOutcome::Saved { generation: 1, .. })
    ));
    let expected = serde_json::to_value(f.host.snapshot().unwrap()).unwrap();
    fs::write(
        f.out.join("saved-snapshot.json"),
        serde_json::to_vec_pretty(&expected).unwrap(),
    )
    .unwrap();
    let before = image(&mut f.host, &f.out, "saved");
    let stats = partial(&mut f);
    assert!(stats.pending > 0);
    let id = f.saves.load("baseline").unwrap();
    f.host.tick().unwrap();
    assert!(matches!(
        event(&mut f.host, &f.saves, id).result,
        Ok(SaveOutcome::Loaded { generation: 1, .. })
    ));
    let restored = serde_json::to_value(f.host.snapshot().unwrap()).unwrap();
    fs::write(
        f.out.join("restored-snapshot.json"),
        serde_json::to_vec_pretty(&restored).unwrap(),
    )
    .unwrap();
    assert_eq!(restored, expected);
    assert_eq!(image(&mut f.host, &f.out, "restored"), before);
    let document = f.host.scene().to_document().unwrap();
    for _ in 0..64 {
        f.host.tick().unwrap();
        assert_eq!(f.host.scene().to_document().unwrap(), document);
    }
    assert_eq!(f.host.app.assets.server.stats().pending, 0);
    {
        let seen = f.observed.lock().unwrap();
        assert_eq!(seen.requests, 1);
        assert_eq!(seen.receipts, 0);
        assert_eq!(seen.new_queries, 0);
    }
    zero(f.host.shutdown().unwrap());
    report(
        &f.out,
        "save-replacement",
        serde_json::json!({"passed":true,"partial_upload_observed":true,"complete_snapshot_restored":true,
        "restored_pixels_equal":true,"old_command_not_reissued":true,"late_publication_and_receipt_absent":true,"continued_ticks":64,"shutdown_zero":true,"window_created":false,"physical_audio_opened":false}),
    );
}
#[test]
#[ignore = "explicit rejected saved-session load preserves pending mesh upload and its eventual once-only result"]
fn rejected_save_load_preserves_partial_mesh_command_until_its_once_only_completion() {
    let mut f = fixture();
    let id = f.saves.save("baseline").unwrap();
    f.host.tick().unwrap();
    assert!(matches!(
        event(&mut f.host, &f.saves, id).result,
        Ok(SaveOutcome::Saved { generation: 1, .. })
    ));
    partial(&mut f);
    let pixels = image(&mut f.host, &f.out, "before-rejection");
    f.reject.store(true, Ordering::Release);
    let id = f.saves.load("baseline").unwrap();
    f.host.tick().unwrap();
    let before = serde_json::to_value(f.host.snapshot().unwrap()).unwrap();
    fs::write(
        f.out.join("rejection-before-snapshot.json"),
        serde_json::to_vec_pretty(&before).unwrap(),
    )
    .unwrap();
    let rejected = event(&mut f.host, &f.saves, id);
    assert!(
        rejected
            .result
            .err()
            .unwrap()
            .contains("injected mesh lifecycle factory rejection")
    );
    let after = serde_json::to_value(f.host.snapshot().unwrap()).unwrap();
    fs::write(
        f.out.join("rejection-after-snapshot.json"),
        serde_json::to_vec_pretty(&after).unwrap(),
    )
    .unwrap();
    assert_eq!(after, before);
    assert_eq!(image(&mut f.host, &f.out, "after-rejection"), pixels);
    f.reject.store(false, Ordering::Release);
    let end = Instant::now() + Duration::from_secs(30);
    while f.observed.lock().unwrap().receipts == 0 {
        f.host.tick().unwrap();
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(1));
    }
    for _ in 0..16 {
        f.host.tick().unwrap();
    }
    {
        let seen = f.observed.lock().unwrap();
        assert_eq!(seen.requests, 1);
        assert_eq!(seen.receipts, 1);
        assert!(seen.new_queries > 0);
    }
    zero(f.host.shutdown().unwrap());
    report(
        &f.out,
        "rejected-load",
        serde_json::json!({"passed":true,"partial_upload_observed":true,"rejected_load_keeps_complete_snapshot":true,
        "rejected_load_keeps_pixels":true,"original_pending_request_completes_once":true,"real_new_mesh_queries":true,"shutdown_zero":true,"window_created":false,"physical_audio_opened":false}),
    );
}

fn completed_native_load(reject_load: bool) {
    let mut f = fixture();
    let id = f.saves.save("baseline").unwrap();
    f.host.tick().unwrap();
    assert!(matches!(
        event(&mut f.host, &f.saves, id).result,
        Ok(SaveOutcome::Saved { generation: 1, .. })
    ));
    let saved = serde_json::to_value(f.host.snapshot().unwrap()).unwrap();
    let pixels = image(&mut f.host, &f.out, "saved");
    // Declare controller after the host: unwinding releases the worker before
    // host teardown joins it. This hook only delays real result delivery.
    let gate = f.host.app.assets.pause_mesh_completion_for_test();
    f.observed.lock().unwrap().arm = true;
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        f.host.tick().unwrap();
        if let Some(success) = gate.ready() {
            assert!(success, "real native construction failed");
            break;
        }
        assert!(Instant::now() < end, "did not reach native result boundary");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!matches!(
        f.host.scene().collider_shape(f.target),
        Some(ColliderShape::CookedMesh { .. })
    ));
    assert_eq!(image(&mut f.host, &f.out, "native-ready-pending"), pixels);
    f.reject.store(reject_load, Ordering::Release);
    let id = f.saves.load("baseline").unwrap();
    f.host.tick().unwrap();
    let current = serde_json::to_value(f.host.snapshot().unwrap()).unwrap();
    let result = event(&mut f.host, &f.saves, id).result;
    let actual = serde_json::to_value(f.host.snapshot().unwrap()).unwrap();
    let expected = if reject_load {
        assert!(
            result
                .err()
                .unwrap()
                .contains("injected mesh lifecycle factory rejection")
        );
        current
    } else {
        assert!(matches!(
            result,
            Ok(SaveOutcome::Loaded { generation: 1, .. })
        ));
        saved
    };
    fs::write(
        f.out.join("expected-snapshot.json"),
        serde_json::to_vec_pretty(&expected).unwrap(),
    )
    .unwrap();
    fs::write(
        f.out.join("actual-snapshot.json"),
        serde_json::to_vec_pretty(&actual).unwrap(),
    )
    .unwrap();
    assert_eq!(actual, expected);
    assert_eq!(image(&mut f.host, &f.out, "load-boundary"), pixels);
    gate.release();
    let end = Instant::now() + Duration::from_secs(30);
    if reject_load {
        while f.observed.lock().unwrap().receipts == 0 {
            f.host.tick().unwrap();
            assert!(Instant::now() < end);
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    let document = f.host.scene().to_document().unwrap();
    for _ in 0..64 {
        f.host.tick().unwrap();
        assert_eq!(f.host.scene().to_document().unwrap(), document);
    }
    let observed = {
        let seen = f.observed.lock().unwrap();
        assert_eq!(seen.requests, 1);
        assert_eq!(seen.receipts, usize::from(reject_load));
        if reject_load {
            assert!(seen.new_queries > 0);
        } else {
            assert_eq!(seen.new_queries, 0);
            assert_eq!(f.host.app.assets.server.stats().pending, 0);
        }
        serde_json::json!({"requests":seen.requests,"receipts":seen.receipts,"old_queries":seen.old_queries,"new_queries":seen.new_queries})
    };
    zero(f.host.shutdown().unwrap());
    report(
        &f.out,
        if reject_load {
            "native-rejected-load"
        } else {
            "native-successful-load"
        },
        serde_json::json!({"passed":true,
        "real_native_result_completed_before_load":true,"gate_only_delays_result_delivery":true,"rejected_load":reject_load,
        "complete_snapshot_preserved_or_restored":true,"working_pixels_equal":true,"continued_ticks":64,"observation":observed,
        "shutdown_zero":true,"window_created":false,"physical_audio_opened":false}),
    );
}
#[test]
#[ignore = "explicit completed native mesh result discarded after successful saved-session replacement"]
fn successful_save_load_discards_native_result_completed_before_publication() {
    completed_native_load(false);
}
#[test]
#[ignore = "explicit completed native mesh result retained after rejected saved-session load"]
fn rejected_save_load_keeps_native_result_completed_before_publication() {
    completed_native_load(true);
}
