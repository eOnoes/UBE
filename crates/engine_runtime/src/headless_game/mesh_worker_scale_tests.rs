//! Explicit scale observations through ordinary game commands and production GPU.
//! Timing and sampled process memory are observations, not portable budgets.
use super::*;
use engine_assets::{
    CollisionCookMode, ModelVertex, StaticModel,
    model_codec::{ModelCookOptions, encode_model},
};
use std::{
    fs,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
};

struct Sampler {
    stop: Arc<AtomicBool>,
    peaks: Arc<[AtomicUsize; 3]>,
    worker: Option<JoinHandle<()>>,
}
impl Sampler {
    fn start() -> Self {
        crate::resource_churn::sample_process_memory().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let peaks = Arc::new([
            AtomicUsize::new(0),
            AtomicUsize::new(0),
            AtomicUsize::new(0),
        ]);
        let running = stop.clone();
        let observed = peaks.clone();
        let worker = thread::spawn(move || {
            while !running.load(Ordering::Acquire) {
                let memory = crate::resource_churn::sample_process_memory().unwrap();
                observed[0].fetch_max(memory[0], Ordering::Relaxed);
                observed[1].fetch_max(memory[1], Ordering::Relaxed);
                observed[2].fetch_add(1, Ordering::Relaxed);
                thread::sleep(Duration::from_millis(10));
            }
        });
        Self {
            stop,
            peaks,
            worker: Some(worker),
        }
    }
    fn finish(mut self) -> [usize; 3] {
        self.stop.store(true, Ordering::Release);
        self.worker.take().unwrap().join().unwrap();
        self.peaks
            .each_ref()
            .map(|value| value.load(Ordering::Acquire))
    }
}
impl Drop for Sampler {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take()
            && worker.join().is_err()
        {
            tracing::error!("process memory sampler terminated");
        }
    }
}
pub(super) fn surface(cells: usize) -> StaticModel {
    let mut mesh = StaticModel::placeholder().meshes.remove(0);
    mesh.name = format!("Worker scale surface {cells}");
    mesh.uv_sets = 1;
    mesh.vertices.clear();
    mesh.indices.clear();
    for z in 0..=cells {
        for x in 0..=cells {
            let x = x as f32 * 0.25;
            let z = z as f32 * 0.25;
            mesh.vertices.push(ModelVertex {
                position: [x, (x * 0.17).sin() * (z * 0.13).cos(), z],
                normal: [0., 1., 0.],
                tex_coord: [x / (cells as f32 * 0.25), z / (cells as f32 * 0.25)],
                ..Default::default()
            });
        }
    }
    for z in 0..cells {
        for x in 0..cells {
            let a = (z * (cells + 1) + x) as u32;
            let b = a + (cells + 1) as u32;
            mesh.indices.extend([a, b, a + 1, a + 1, b, b + 1]);
        }
    }
    StaticModel::from_meshes(vec![mesh]).unwrap()
}
#[derive(Default)]
struct Progress {
    armed: bool,
    complete: bool,
    callbacks: usize,
    old_queries: usize,
    new_queries: usize,
    last_distance: f32,
}
struct ReplacingGame {
    target: EntityRef,
    ticket: Option<CommandTicket>,
    progress: Arc<Mutex<Progress>>,
}
impl GamePlugin for ReplacingGame {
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
        let expected = 10. - 0.5 * (0.25f32 * 0.17).sin();
        assert!(
            old || (hit.distance - expected).abs() < 0.001,
            "unexpected live query {}",
            hit.distance
        );
        let mut progress = self.progress.lock().unwrap();
        progress.callbacks += 1;
        progress.last_distance = hit.distance;
        if old {
            progress.old_queries += 1;
        } else {
            progress.new_queries += 1;
        }
        if progress.armed && self.ticket.is_none() {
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
        assert_eq!(Some(*ticket), self.ticket);
        assert_eq!(ctx.clock().tick().number(), completed_tick + 1);
        assert!(
            matches!(result, Ok(CommandOutcome::ColliderChanged {target}) if *target == self.target)
        );
        let mut progress = self.progress.lock().unwrap();
        assert!(!progress.complete, "duplicate replacement receipt");
        progress.complete = true;
    }
}
fn capture(host: &mut GameHost, out: &Path, name: &str) -> Vec<u8> {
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
fn times(mut values: Vec<f64>) -> serde_json::Value {
    assert!(!values.is_empty());
    values.sort_by(f64::total_cmp);
    serde_json::json!({"count":values.len(),"p50_ms":values[(values.len()-1)/2],
        "p95_ms":values[((values.len()-1)*95)/100],"max_ms":values[values.len()-1]})
}
#[test]
#[ignore = "explicit large mesh worker/game-step/GPU/process-memory measurements; no desktop/audio"]
fn large_worker_replacement_preserves_game_queries_and_measures_owner_steps() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let cells = std::env::var("UBE_MESH_WORKER_CELLS").map_or_else(
        |_| vec![128, 384, 704],
        |text| vec![text.parse::<usize>().unwrap()],
    );
    assert!(cells.iter().all(|n| [128, 384, 704].contains(n)));
    for cells in cells {
        let out = base.join("artifacts/phase-5").join(format!(
            "mesh-worker-scale-{}",
            engine_assets::AssetId::random().unwrap()
        ));
        fs::create_dir_all(out.join("source")).unwrap();
        fs::create_dir(out.join("userdata")).unwrap();
        let memory_before = crate::resource_churn::sample_process_memory().unwrap();
        let sampler = Sampler::start();
        let cook_start = Instant::now();
        let bytes = encode_model(
            surface(cells),
            ModelCookOptions {
                optimize: false,
                collision: CollisionCookMode::Trimesh,
                ..Default::default()
            },
            256 * 1024 * 1024,
        )
        .unwrap();
        let cook_ms = cook_start.elapsed().as_secs_f64() * 1000.;
        let cooked_bytes = bytes.len();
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
        let entity = scene.spawn(Transform::default().with_translation([1000., 0., 1000.]));
        scene.set_model(entity, Some(ModelReference::new("visible.glb").unwrap()));
        scene
            .try_set_collider(entity, Some(BoxCollider::new([0.25; 3]).unwrap()))
            .unwrap();
        let target = scene.entity_ref(entity).unwrap();
        let progress = Arc::new(Mutex::new(Progress::default()));
        let config = AppConfig::new("Large mesh worker measurement")
            .with_identity("UBEAcceptance", "MeshWorkerScale")
            .unwrap()
            .with_user_data_base(out.join("userdata"))
            .with_asset_root(root.path())
            .without_audio()
            .with_development_cook_cache(None)
            .with_asset_server_config(engine_assets::AssetServerConfig {
                cache_entries: 0,
                cache_bytes: 0,
                ..Default::default()
            })
            .with_asset_commit_budget(engine_assets::CommitBudget {
                bytes: 2 * 1024 * 1024,
                time: Duration::from_millis(2),
            })
            .with_scene(scene)
            .with_game_plugin(ReplacingGame {
                target: target.clone(),
                ticket: None,
                progress: progress.clone(),
            });
        let mut host = GameHost::new(config, [0., 1., 4.]).unwrap();
        host.wait_ready(Duration::from_secs(60)).unwrap();
        host.tick().unwrap();
        let before = capture(&mut host, &out, "before");
        let document = host.scene().to_document().unwrap();
        let mut baseline = vec![];
        for _ in 0..32 {
            let at = Instant::now();
            host.tick().unwrap();
            baseline.push(at.elapsed().as_secs_f64() * 1000.);
        }
        progress.lock().unwrap().armed = true;
        let mut pending_times = vec![];
        let mut publication_ms = None;
        let mut receipt_step_ms = None;
        let mut sampled_assets = [0usize; 3];
        let started = Instant::now();
        let mut private_ready_ticks = 0;
        let mut preserved_frames = 0;
        loop {
            assert!(
                started.elapsed() < Duration::from_secs(180),
                "large worker replacement timed out"
            );
            let was_mesh = matches!(
                host.scene().collider_shape(entity),
                Some(ColliderShape::CookedMesh { .. })
            );
            let at = Instant::now();
            host.tick().unwrap();
            let elapsed = at.elapsed().as_secs_f64() * 1000.;
            let is_mesh = matches!(
                host.scene().collider_shape(entity),
                Some(ColliderShape::CookedMesh { .. })
            );
            if !was_mesh && is_mesh {
                publication_ms = Some(elapsed);
            } else if !is_mesh {
                pending_times.push(elapsed);
            } else {
                receipt_step_ms = Some(elapsed);
            }
            let stats = host.app.assets.server.stats();
            sampled_assets[0] = sampled_assets[0].max(stats.cpu_bytes);
            sampled_assets[1] = sampled_assets[1].max(stats.gpu_bytes);
            sampled_assets[2] = sampled_assets[2].max(stats.queued_cpu_bytes);
            if !is_mesh {
                assert_eq!(host.scene().to_document().unwrap(), document);
                if stats.ready >= 2 {
                    private_ready_ticks += 1;
                }
                if preserved_frames == 0 {
                    assert_eq!(capture(&mut host, &out, "pending"), before);
                    preserved_frames += 1;
                }
            }
            if progress.lock().unwrap().complete {
                break;
            }
            thread::sleep(Duration::from_millis(1));
        }
        let replacement_ms = started.elapsed().as_secs_f64() * 1000.;
        let mut steady = vec![];
        for _ in 0..32 {
            let at = Instant::now();
            host.tick().unwrap();
            steady.push(at.elapsed().as_secs_f64() * 1000.);
        }
        assert_eq!(capture(&mut host, &out, "after"), before);
        let state = progress.lock().unwrap();
        assert!(
            state.old_queries > 32
                && state.new_queries >= 32
                && private_ready_ticks > 0
                && preserved_frames > 0
        );
        let queries = serde_json::json!({"old":state.old_queries,"new":state.new_queries,"last_distance":state.last_distance,"callbacks":state.callbacks});
        drop(state);
        let memory_before_shutdown = crate::resource_churn::sample_process_memory().unwrap();
        let stats = host.shutdown().unwrap();
        assert_eq!(
            (
                stats.live,
                stats.cpu_bytes,
                stats.gpu_bytes,
                stats.outstanding_jobs
            ),
            (0, 0, 0, 0)
        );
        let memory_after_shutdown = crate::resource_churn::sample_process_memory().unwrap();
        let memory_peaks = sampler.finish();
        let report = serde_json::json!({"passed":true,"cells":cells,"vertices":(cells+1).pow(2),"triangles":cells*cells*2,
            "cook_ms":cook_ms,"cooked_bytes":cooked_bytes,"replacement_wall_ms":replacement_ms,"baseline_steps":times(baseline),
            "waiting_steps":times(pending_times),"publication_step_ms":publication_ms.unwrap(),"receipt_step_ms":receipt_step_ms.unwrap(),"steady_mesh_steps":times(steady),
            "private_ready_ticks":private_ready_ticks,"queries":queries,"unchanged_working_document_and_pixels":true,
            "asset_step_sampled_peak_cpu_bytes":sampled_assets[0],"asset_step_sampled_peak_gpu_bytes":sampled_assets[1],"asset_step_sampled_peak_queued_cpu_bytes":sampled_assets[2],
            "process_before_bytes":memory_before,"process_before_shutdown_bytes":memory_before_shutdown,"process_after_shutdown_bytes":memory_after_shutdown,
            "sampled_process_peak_private_bytes":memory_peaks[0],"sampled_process_peak_working_bytes":memory_peaks[1],"process_sample_count":memory_peaks[2],
            "process_sample_interval_ms":10,"process_peak_includes_fixture_cook":true,"shutdown_counters_zero":true,
            "window_created":false,"physical_audio_opened":false,"full_game_frame_time_certified":false,"native_scratch_exact_certified":false});
        fs::write(
            out.join("measurement.json"),
            serde_json::to_vec_pretty(&report).unwrap(),
        )
        .unwrap();
        println!("LARGE_MESH_WORKER_MEASUREMENT {}", out.display());
        println!("LARGE_MESH_WORKER_RESULT {report}");
    }
}
