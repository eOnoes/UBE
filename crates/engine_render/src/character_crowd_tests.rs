//! Offscreen crowd benchmark. Run in release with the headless and stress features.
use super::HeadlessAssetHost;
use crate::{Camera, RenderItem, capture::Target, frame_draws::FrameDraws};
use engine_assets::{
    AssetRegistry, AssetRoot, AssetServer, AssetServerConfig, AssetState, CommitBudget,
    rig::{
        AnimatedModel,
        playback::{Animator, BlendPoint, Motion, Playback, PlaybackMode},
    },
};
use glam::{Mat4, Vec3};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

fn gait(i: usize, count: usize) -> Animator {
    let mut track = Playback::clip("Walk", PlaybackMode::Loop);
    track.motion = Motion::SpeedBlend {
        points: [(0., "Idle"), (3., "Walk"), (5.1, "Run")]
            .map(|(speed, name)| BlendPoint {
                speed,
                clip: name.into(),
            })
            .into(),
        speed: 1.5 + 3.5 * (i % 7) as f32 / 6.,
    };
    track.phase = i as f64 / count as f64;
    Animator::new(track)
}

fn percentiles(mut ms: Vec<f64>) -> Value {
    ms.sort_unstable_by(f64::total_cmp);
    let rank = |percent: usize| ms[(percent * ms.len()).div_ceil(100) - 1];
    json!({"p50":rank(50),"p95":rank(95),"max":ms[ms.len()-1]})
}

#[test]
#[ignore = "times the production DX12 character draw path on the local adapter"]
fn measure_visible_street_worker_crowds() {
    let assets = std::env::var_os("UBE_CROWD_ASSETS")
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"));
    let root = AssetRoot::discover(Some(&assets)).unwrap();
    let packed = root.is_packed();
    let registry = AssetRegistry::scan(&root).unwrap();
    let mut server = AssetServer::new(root, registry, AssetServerConfig::default()).unwrap();
    let handle = server.load::<Arc<AnimatedModel>>("models/StreetWorker.glb");
    let mut host = HeadlessAssetHost::new_for_screenshots().unwrap();
    let base_count = host.state.models.len();
    let end = Instant::now() + Duration::from_secs(60);
    let mut initial_bytes = 0;
    while server.state(&handle) == Some(AssetState::Pending) {
        assert!(Instant::now() < end, "worker load timeout");
        let transfer = server.commit(
            CommitBudget {
                bytes: 4 << 20,
                time: Duration::from_millis(16),
            },
            &mut host,
        );
        initial_bytes += transfer.uploaded_bytes;
        std::thread::yield_now();
    }
    let template = server.resident(&handle).unwrap();
    let model = server.with_ready(&handle, Arc::clone).unwrap();
    let geometry = model.geometry();
    let triangles_per_actor = geometry
        .graph
        .instances()
        .iter()
        .map(|instance| (geometry.meshes[instance.primitive].indices.len() / 3) as u64)
        .sum::<u64>();
    let (width, height) = (1280, 720);
    let target =
        Target::with_format(&host.device, width, height, host.format, &host.tone_mapper).unwrap();
    let output = std::env::var_os("UBE_CROWD_REPORT").map(PathBuf::from);
    let (warmup, measured) = if cfg!(debug_assertions) {
        (8, 24)
    } else {
        (30, 120)
    };
    let limit = crate::FrameDrawLimits::default()
        .per_view(host.geometry.shadow.settings.shadow_map_count())
        .unwrap()
        .record_limit(
            host.geometry.object_stride(),
            host.device.limits().max_buffer_size,
        );
    let mut rows = Vec::new();
    for count in [1usize, 8, 32, 64] {
        let columns = count.isqrt() + usize::from(count.isqrt().pow(2) < count);
        let grid_rows = count.div_ceil(columns);
        let mut states = (0..count).map(|i| gait(i, count)).collect::<Vec<_>>();
        let mut items = Vec::with_capacity(count);
        for (i, state) in states.iter().enumerate() {
            let pose = model.animator_pose(state).unwrap();
            let actor = host
                .instantiate_character(template.token as usize, &pose)
                .unwrap();
            let x = ((i % columns) as f32 - (columns - 1) as f32 * 0.5) * 1.4;
            let z = ((i / columns) as f32 - (grid_rows - 1) as f32 * 0.5) * 1.6;
            items.push(RenderItem {
                model_index: actor,
                transform: Mat4::from_translation(Vec3::new(x, 0., z)).to_cols_array_2d(),
                pose: None,
                material_override: None,
            });
        }
        let camera = Camera::new(
            [0., grid_rows as f32 * 1.4 + 1.5, columns as f32 * 1.8 + 1.5],
            [0., 0.9, 0.],
        );
        let mut frame = FrameDraws::default();
        let mut sampling = Vec::new();
        let mut posting = Vec::new();
        let mut geometry_ms = Vec::new();
        let mut total = Vec::new();
        let mut poses = Vec::with_capacity(count);
        let mut palette_bytes = None;
        let mut draw_calls = 0;
        for i in 0..warmup + measured {
            let start = Instant::now();
            poses.clear();
            for state in &mut states {
                let samples = model.step_animator(state, 1. / 60.).unwrap();
                poses.push(samples.pose(&model, 0.5).unwrap());
            }
            let sampled = Instant::now();
            let mut writes = 0;
            for (item, pose) in items.iter().zip(&poses) {
                host.pose_character(item.model_index, pose).unwrap();
                writes += host.state.models[&item.model_index]
                    .character
                    .as_ref()
                    .unwrap()
                    .last_palette_bytes;
            }
            let posed = Instant::now();
            let (calls, triangles) = crate::stress::render(
                &host.device,
                &host.queue,
                &target,
                &mut host.geometry,
                &mut frame,
                &items,
                &host.state.models,
                &host.state.resources,
                &host.fallback,
                &camera,
                true,
                true,
                limit,
                None,
            )
            .unwrap();
            let complete = Instant::now();
            assert_eq!(
                triangles,
                triangles_per_actor * count as u64,
                "all workers must contribute every frame"
            );
            assert!(writes > 0 && calls > 0);
            if let Some(previous) = palette_bytes.replace(writes) {
                assert_eq!(previous, writes);
            }
            draw_calls = calls;
            if i >= warmup {
                let ms = |d: Duration| d.as_secs_f64() * 1000.;
                sampling.push(ms(sampled - start));
                posting.push(ms(posed - sampled));
                geometry_ms.push(ms(complete - posed));
                total.push(ms(complete - start));
            }
        }
        let instance_bytes = host
            .state
            .managed_resource_stats(handle.key().server_id())
            .logical_gpu_bytes
            - template.gpu_bytes;
        rows.push(json!({"actors":count,"sampling_and_interpolation_ms":percentiles(sampling),"pose_update_and_upload_submission_ms":percentiles(posting),"draw_submit_and_wait_ms":percentiles(geometry_ms),"synchronized_frame_ms":percentiles(total),"palette_bytes_per_frame":palette_bytes,"instance_gpu_bytes":instance_bytes,"triangles":triangles_per_actor*count as u64,"draw_calls":draw_calls}));
        if let Some(path) = &output {
            let capture = host
                .capture_scene(&camera, &items, width, height, [0.02, 0.03, 0.05, 1.])
                .unwrap();
            assert_eq!(capture.triangles, triangles_per_actor * count as u64);
            std::fs::write(
                path.with_file_name(format!("crowd-{count}.rgba")),
                &capture.rgba8,
            )
            .unwrap();
        }
        for item in items {
            assert!(host.remove_character(item.model_index));
        }
        assert_eq!(
            host.state
                .managed_resource_stats(handle.key().server_id())
                .logical_gpu_bytes,
            template.gpu_bytes
        );
    }
    let report = json!({"adapter":host.adapter_info.name,"driver":host.adapter_info.driver_info,"backend":format!("{:?}",host.adapter_info.backend),"packed":packed,"width":width,"height":height,"warmup":warmup,"measured_frames_per_row":measured,"shared_template_bytes":template.gpu_bytes,"initial_upload_bytes":initial_bytes,"rows":rows});
    let report = serde_json::to_string_pretty(&report).unwrap();
    if let Some(path) = output {
        std::fs::write(path, &report).unwrap();
    }
    println!("{report}");
    server.clear_and_wait(&mut host).unwrap();
    assert_eq!(host.state.models.len(), base_count);
    host.wait().unwrap();
}
