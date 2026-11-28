//! Repeated real-GPU replacement/rejection/cancellation in one runtime owner.
use super::*;
use crate::{
    save_control::{SaveHandle, SaveOutcome},
    save_runtime::{GameSaveFactory, GameSaveState},
};
use engine_assets::{
    CollisionCookMode,
    model_codec::{ModelCookOptions, encode_model},
};
use engine_physics::MeshPreparationBudget;
use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Control {
    next: Option<(ColliderShape, bool)>,
    requests: usize,
    receipts: Vec<bool>,
    query_distances: Vec<f32>,
}
struct Probe {
    target: EntityRef,
    control: Arc<Mutex<Control>>,
    ticket: Option<(CommandTicket, bool)>,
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
        let mut control = self.control.lock().unwrap();
        control.query_distances.push(hit.distance);
        if let Some((shape, fail)) = control.next.take() {
            assert!(self.ticket.is_none());
            let ticket = ctx
                .request_collider_shape(self.target.clone(), Some(shape))
                .unwrap();
            self.ticket = Some((ticket, fail));
            control.requests += 1;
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
        let (expected, fail) = self
            .ticket
            .take()
            .expect("canceled or duplicate result reached plugin");
        assert_eq!(*ticket, expected);
        assert_eq!(ctx.clock().tick().number(), completed_tick + 1);
        if fail {
            assert!(
                result
                    .as_ref()
                    .unwrap_err()
                    .to_string()
                    .contains("convex cook unavailable")
            );
        } else {
            assert!(
                matches!(result, Ok(CommandOutcome::ColliderChanged { target }) if *target == self.target)
            );
        }
        self.control.lock().unwrap().receipts.push(fail);
    }
    fn save_state(&self) -> Result<GameSaveState, String> {
        Ok(GameSaveState {
            version: 1,
            bytes: b"large-mesh-churn".to_vec(),
        })
    }
}
struct Factory {
    target: EntityRef,
    control: Arc<Mutex<Control>>,
}
impl GameSaveFactory for Factory {
    fn prepare(
        &self,
        state: &GameSaveState,
        scene: &Scene,
        _: &SessionState,
    ) -> Result<Box<dyn GamePlugin>, String> {
        if state.version != 1
            || state.bytes != b"large-mesh-churn"
            || self.target.resolved(scene).is_none()
        {
            return Err("invalid churn save".into());
        }
        Ok(Box::new(Probe {
            target: self.target.clone(),
            control: self.control.clone(),
            ticket: None,
        }))
    }
}
fn shape(path: &str, kind: CookedMeshKind) -> ColliderShape {
    ColliderShape::CookedMesh {
        source: MeshColliderReference::new(
            path,
            MeshColliderSelection {
                node: ModelNodeSelector::SourceIndex(0),
                primitive: 0,
                kind,
            },
        )
        .unwrap(),
    }
}
fn stats(host: &GameHost) -> [usize; 7] {
    let s = host.app.assets.server.stats();
    [
        s.live,
        s.ready,
        s.cpu_bytes,
        s.gpu_bytes,
        s.pending,
        s.queued_cpu_bytes,
        s.outstanding_jobs,
    ]
}
fn image(host: &mut GameHost, out: &Path, name: &str) -> Vec<u8> {
    let frame = host
        .capture_view([1004., 3., 1006.], [1000., 0., 1000.], 192, 192)
        .unwrap();
    assert!(frame.draw_calls > 0);
    image::save_buffer(
        out.join(format!("{name}.png")),
        &frame.rgba8,
        frame.width,
        frame.height,
        image::ColorType::Rgba8,
    )
    .unwrap();
    fs::write(out.join(format!("{name}.rgba")), &frame.rgba8).unwrap();
    frame.rgba8
}
fn save_event(host: &mut GameHost, saves: &SaveHandle, id: u64) -> SaveOutcome {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        host.poll().unwrap();
        let mut events = saves.poll().unwrap();
        if !events.is_empty() {
            assert_eq!(events.len(), 1);
            let event = events.remove(0);
            assert_eq!(event.request_id, id);
            return event.result.unwrap();
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn arm(control: &Arc<Mutex<Control>>, value: ColliderShape, fail: bool) -> usize {
    let mut control = control.lock().unwrap();
    assert!(control.next.is_none());
    control.next = Some((value, fail));
    control.receipts.len() + 1
}
fn finish(host: &mut GameHost, control: &Arc<Mutex<Control>>, expected: usize) {
    let end = Instant::now() + Duration::from_secs(180);
    while control.lock().unwrap().receipts.len() < expected {
        host.tick().unwrap();
        assert!(Instant::now() < end, "large replacement command timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(control.lock().unwrap().receipts.len(), expected);
}
fn drain(host: &mut GameHost, baseline: [usize; 7], budgets: &[MeshPreparationBudget]) {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        host.tick().unwrap();
        let zero = budgets.iter().all(|b| {
            let s = b.stats().unwrap();
            s.live_shapes == 0 && s.charged_native_bytes == 0
        });
        if stats(host) == baseline && zero {
            return;
        }
        assert!(
            Instant::now() < end,
            "round failed to release assets or native geometry: {:?}",
            stats(host)
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
#[test]
#[ignore = "explicit repeated 295K/524K mesh GPU replacement, rejection and save-cancellation; no desktop/audio"]
fn repeated_large_mesh_cycles_release_assets_native_shapes_and_canceled_uploads() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let out = base.join("artifacts/phase-5").join(format!(
        "mesh-large-churn-{}",
        engine_assets::AssetId::random().unwrap()
    ));
    fs::create_dir_all(out.join("source")).unwrap();
    fs::create_dir(out.join("userdata")).unwrap();
    for (index, cells) in [384usize, 512].into_iter().enumerate() {
        let mut model = super::mesh_worker_scale_tests::surface(cells);
        for mesh in &mut model.meshes {
            for vertex in &mut mesh.vertices {
                vertex.position[1] += index as f32 * 0.75;
            }
        }
        let bytes = encode_model(
            model,
            ModelCookOptions {
                optimize: false,
                collision: CollisionCookMode::Trimesh,
                ..Default::default()
            },
            256 * 1024 * 1024,
        )
        .unwrap();
        fs::write(out.join(format!("source/large-{index}.ubem")), bytes).unwrap();
    }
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
    let original: ColliderShape = BoxCollider::new([0.25; 3]).unwrap().into();
    scene
        .try_set_collider_shape(target, Some(original.clone()))
        .unwrap();
    let reference = scene.entity_ref(target).unwrap();
    let control = Arc::new(Mutex::new(Control::default()));
    let saves = SaveHandle::new();
    let config = AppConfig::new("Large mesh repeated lifecycle")
        .with_identity("UBEAcceptance", "MeshLargeChurn")
        .unwrap()
        .with_user_data_base(out.join("userdata"))
        .with_asset_root(root.path())
        .without_audio()
        .with_development_cook_cache(None)
        .with_asset_server_config(engine_assets::AssetServerConfig {
            cache_bytes: 0,
            cache_entries: 0,
            ..Default::default()
        })
        .with_asset_commit_budget(engine_assets::CommitBudget {
            bytes: 64 * 1024,
            time: Duration::from_millis(3),
        })
        .with_save_control(saves.clone(), "1")
        .with_save_factory(Factory {
            target: reference.clone(),
            control: control.clone(),
        })
        .with_scene(scene)
        .with_game_plugin(Probe {
            target: reference,
            control: control.clone(),
            ticket: None,
        });
    let mut host = GameHost::new(config, [0., 1., 4.]).unwrap();
    host.wait_ready(Duration::from_secs(60)).unwrap();
    let id = saves.save("baseline").unwrap();
    host.tick().unwrap();
    assert!(matches!(
        save_event(&mut host, &saves, id),
        SaveOutcome::Saved { generation: 1, .. }
    ));
    let snapshot = serde_json::to_vec_pretty(&host.snapshot().unwrap()).unwrap();
    fs::write(out.join("saved-snapshot.json"), &snapshot).unwrap();
    let document = host.scene().to_document().unwrap();
    let pixels = image(&mut host, &out, "baseline");
    let baseline = stats(&host);
    assert_eq!((baseline[4], baseline[5], baseline[6]), (0, 0, 0));
    let mut rounds = vec![];
    let mut budgets = vec![];
    for round in 0..4 {
        let folder = out.join(format!("round-{round}"));
        fs::create_dir(&folder).unwrap();
        let path = format!("large-{}.ubem", round % 2);
        let expected_distance = 10. - (round % 2) as f32 * 0.75 - 0.5 * (0.25f32 * 0.17).sin();
        let expected = arm(&control, shape(&path, CookedMeshKind::TriangleMesh), false);
        finish(&mut host, &control, expected);
        host.tick().unwrap();
        let actual = *control.lock().unwrap().query_distances.last().unwrap();
        assert!((actual - expected_distance).abs() < 0.001);
        assert_eq!(image(&mut host, &folder, "installed"), pixels);
        let budget = host.app.assets.live.mesh_budget_for_test();
        let installed = budget.stats().unwrap();
        assert!(installed.charged_native_bytes > 0 && installed.live_shapes > 0);
        assert!(installed.charged_native_bytes <= installed.limit_bytes);
        budgets.push(budget);
        let expected = arm(&control, original.clone(), false);
        finish(&mut host, &control, expected);
        drain(&mut host, baseline, &budgets);
        assert_eq!(host.scene().to_document().unwrap(), document);
        assert!((control.lock().unwrap().query_distances.last().unwrap() - 9.75).abs() < 0.001);
        let expected = arm(&control, shape(&path, CookedMeshKind::ConvexHull), true);
        finish(&mut host, &control, expected);
        drain(&mut host, baseline, &budgets);
        assert_eq!(host.scene().to_document().unwrap(), document);
        assert_eq!(image(&mut host, &folder, "rejected"), pixels);
        let expected = arm(&control, shape(&path, CookedMeshKind::TriangleMesh), false);
        let end = Instant::now() + Duration::from_secs(60);
        let partial = loop {
            host.tick().unwrap();
            assert_eq!(host.scene().to_document().unwrap(), document);
            assert_eq!(control.lock().unwrap().receipts.len(), expected - 1);
            let s = host.app.assets.server.stats();
            if s.pending > 0 && s.gpu_bytes > baseline[3] && s.uploaded_bytes_this_frame > 0 {
                assert!(s.cpu_bytes > baseline[2]);
                assert!(s.uploaded_bytes_this_frame <= 64 * 1024);
                break serde_json::json!({"cpu_bytes":s.cpu_bytes,"gpu_bytes":s.gpu_bytes,"pending":s.pending,"uploaded_bytes":s.uploaded_bytes_this_frame});
            }
            assert!(Instant::now() < end, "real partial upload was not observed");
            std::thread::sleep(Duration::from_millis(1));
        };
        assert_eq!(image(&mut host, &folder, "partial"), pixels);
        let id = saves.load("baseline").unwrap();
        host.tick().unwrap();
        assert!(matches!(
            save_event(&mut host, &saves, id),
            SaveOutcome::Loaded { generation: 1, .. }
        ));
        let restored = serde_json::to_vec_pretty(&host.snapshot().unwrap()).unwrap();
        fs::write(folder.join("restored-snapshot.json"), &restored).unwrap();
        assert_eq!(restored, snapshot);
        drain(&mut host, baseline, &budgets);
        for _ in 0..32 {
            host.tick().unwrap();
            assert_eq!(host.scene().to_document().unwrap(), document);
        }
        assert_eq!(control.lock().unwrap().receipts.len(), expected - 1);
        assert_eq!(image(&mut host, &folder, "restored"), pixels);
        let native_zero = budgets.iter().all(|b| {
            let s = b.stats().unwrap();
            s.live_shapes == 0 && s.charged_native_bytes == 0
        });
        assert!(native_zero);
        let memory = crate::resource_churn::sample_process_memory().unwrap();
        let (requests, receipts) = {
            let c = control.lock().unwrap();
            (c.requests, c.receipts.len())
        };
        let cells = [384, 512][round % 2];
        let triangles = cells * cells * 2;
        rounds.push(serde_json::json!({"round":round,"cells":cells,"triangles":triangles,
            "expected_distance":expected_distance,"actual_distance":actual,"installed_native_bytes":installed.charged_native_bytes,
            "partial_upload":partial,"restored_snapshot_equal":true,"pixels_equal":true,"asset_stats_after":stats(&host),"asset_stats_baseline":baseline,
            "retained_native_budgets":budgets.len(),"all_retained_native_budgets_zero":native_zero,"continued_ticks_without_late_publication_or_receipt":32,
            "requests":requests,"receipts":receipts,"process_private_working_bytes":memory}));
        fs::write(
            folder.join("round.json"),
            serde_json::to_vec_pretty(rounds.last().unwrap()).unwrap(),
        )
        .unwrap();
    }
    let c = control.lock().unwrap();
    assert_eq!(c.requests, 16);
    assert_eq!(c.receipts, [false, false, true].repeat(4));
    fs::write(
        out.join("query-distances.json"),
        serde_json::to_vec(&c.query_distances).unwrap(),
    )
    .unwrap();
    drop(c);
    let final_stats = host.shutdown().unwrap();
    assert_eq!(
        (
            final_stats.live,
            final_stats.cpu_bytes,
            final_stats.gpu_bytes,
            final_stats.outstanding_jobs
        ),
        (0, 0, 0, 0)
    );
    let report = serde_json::json!({"passed":true,"rounds":rounds,"single_runtime_owner":true,"requests":16,"receipts":12,"canceled_uploads":4,
        "shutdown_zero":true,"window_created":false,"physical_audio_opened":false,"exact_process_memory_or_scratch_bound_certified":false});
    fs::write(
        out.join("acceptance.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    println!("LARGE_MESH_CHURN_ACCEPTANCE {}", out.display());
}
