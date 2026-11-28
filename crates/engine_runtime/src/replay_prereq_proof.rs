//! Real captured-root worker/GPU/readiness/context proof, never a visible-window acceptance.
use crate::{
    asset_runtime::RuntimeAssets, audio_runtime::RuntimeUploader, simulation::Simulation, *,
};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
fn ready(r: &RuntimeAssets, scene: &Scene) -> Result<bool, String> {
    AssetView::read(&r.live, &r.server).scene_ready(scene)
}
fn complete(r: &mut RuntimeAssets, scene: &Scene, host: &mut engine_render::HeadlessAssetHost) {
    let end = Instant::now() + Duration::from_secs(10);
    while !ready(r, scene).unwrap() {
        assert!(Instant::now() < end, "captured resource ready timeout");
        r.server
            .commit(Default::default(), &mut RuntimeUploader { renderer: host });
        r.refresh_live_poses(scene);
        r.refresh_live_materials(scene);
        std::thread::sleep(Duration::from_millis(1));
    }
}
#[derive(Default)]
struct Probe {
    samples: Vec<(u64, u64, u64)>,
}
impl GamePlugin for Probe {
    fn fixed_update_with_context(
        &mut self,
        scene: &mut Scene,
        _: Duration,
        context: &GameContext<'_>,
    ) -> GameFeedback {
        assert!(context.assets().scene_ready(scene).unwrap());
        let tick = context.simulation_tick();
        let value = tick.sample(7);
        self.samples.push((tick.number(), tick.seed(), value));
        let e = scene.entities()[0];
        assert!(
            context
                .assets()
                .with_model(e, |m| !m.meshes.is_empty())
                .unwrap()
        );
        scene
            .try_set_local_transform(
                e,
                Transform::default().with_translation([(value % 100) as f32 / 100. - 0.5, 0., 0.]),
            )
            .unwrap();
        GameFeedback::default()
    }
}
#[test]
#[ignore = "explicit captured asset root/model/material/pose/GPU/clock proof; UBE_REPLAY_PREREQ_OUT"]
fn captured_root_ready_seed_gpu_proof() {
    let out = PathBuf::from(std::env::var_os("UBE_REPLAY_PREREQ_OUT").expect("fresh proof output"));
    fs::create_dir(&out).unwrap();
    let source = out.join("source");
    fs::create_dir(&source).unwrap();
    let original =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models/BoxTextured.glb");
    fs::copy(&original, source.join("model.glb")).unwrap();
    let material = engine_assets::MaterialDocument {
        base_color_factor: [0.8, 0.2, 0.1, 1.],
        metallic_factor: 0.,
        ..Default::default()
    };
    fs::write(
        source.join("paint.material.json"),
        serde_json::to_vec(&material).unwrap(),
    )
    .unwrap();
    for (name, id, importer) in [
        ("model.glb", 1u128, "gltf"),
        ("paint.material.json", 2u128, "material"),
    ] {
        let meta = engine_assets::AssetMetadata {
            id: format!("{id:032x}").parse().unwrap(),
            importer: importer.into(),
            settings: Default::default(),
        };
        fs::write(
            source.join(format!("{name}.meta")),
            serde_json::to_vec(&meta).unwrap(),
        )
        .unwrap();
    }
    let root = AssetRoot::select(Some(&source), None, &source, &source).unwrap();
    let pin = root.pin_for_replay(Default::default()).unwrap();
    let private = pin.root().path().to_path_buf();
    let fingerprint = pin.fingerprint().to_string();
    let snapshot_stats = pin.stats();
    assert_eq!(snapshot_stats.files, 4);
    fs::write(source.join("model.glb"), b"broken original after capture").unwrap();
    assert!(fs::write(private.join("model.glb"), b"cannot replace captured input").is_err());
    let config = AppConfig::new("captured replay prerequisite")
        .with_captured_assets(pin)
        .with_simulation_seed(42);
    let captured = config.resolve_asset_root().unwrap();
    assert!(captured.is_captured());
    let registry = AssetRegistry::scan(&captured).unwrap();
    let mut r = RuntimeAssets::new(
        captured.clone(),
        registry,
        AssetServerConfig {
            cache_bytes: 0,
            ..Default::default()
        },
    )
    .unwrap();
    let mut scene = Scene::new();
    let e = scene.spawn(Transform::default());
    scene.set_model(e, Some(ModelReference::new("model.glb").unwrap()));
    scene
        .try_set_material(
            e,
            Some(MaterialReference::new("paint.material.json").unwrap()),
        )
        .unwrap();
    assert!(!ready(&r, &scene).unwrap());
    r.live.sync(&scene, &mut r.server);
    assert!(!ready(&r, &scene).unwrap());
    let handle = r.live.entry_handle(e).unwrap();
    let mut host = engine_render::HeadlessAssetHost::new().unwrap();
    complete(&mut r, &scene, &mut host);
    assert!(r.live.index(e, &r.server, 0) > 0);
    assert!(!host.has_upload(handle.key()));
    assert_eq!(host.stats(handle.key().server_id()).managed_models, 1);
    assert_eq!(host.stats(handle.key().server_id()).managed_materials, 1);
    assert_eq!(host.stats(handle.key().server_id()).uploads, 0);
    assert_ne!(
        r.server.decode_thread(&handle),
        Some(std::thread::current().id())
    );
    assert!(r.server.reload(&handle).is_err());
    assert!(engine_assets::create_metadata(&captured, &[]).is_err());
    let mut invalid = ModelPose::new();
    invalid
        .set_local("missing_node", glam::Mat4::IDENTITY.to_cols_array_2d())
        .unwrap();
    scene.try_set_model_pose(e, invalid).unwrap();
    assert!(!ready(&r, &scene).unwrap());
    r.refresh_live_poses(&scene);
    assert!(ready(&r, &scene).is_err());
    scene.try_set_model_pose(e, ModelPose::new()).unwrap();
    r.refresh_live_poses(&scene);
    assert!(ready(&r, &scene).unwrap());
    let run = |frames: usize, mult: u32, r: &RuntimeAssets| {
        let mut sim = Simulation::from_scene(scene.clone(), None);
        let mut probe = Probe::default();
        let actions = input::ActionState::default();
        for _ in 0..frames {
            sim.advance_with_clock(
                crate::simulation::SIMULATION_STEP * mult,
                |step, scene, tick| {
                    let context = GameContext {
                        player: PlayerSnapshot {
                            position: [0.; 3],
                            yaw: 0.,
                            pitch: 0.,
                            camera_mode: CameraMode::FirstPerson,
                            stance: PlayerStance::Standing,
                            sprint_energy: 100.,
                            sprinting: false,
                            grounded: true,
                        },
                        simulation_tick: SimulationTick::new(config.simulation_seed(), tick),
                        actions: &actions,
                        assets: AssetView::read(&r.live, &r.server),
                    };
                    probe.fixed_update_with_context(scene, step, &context);
                },
            );
        }
        probe.samples
    };
    let a = run(60, 1, &r);
    let b = run(30, 2, &r);
    assert_eq!(a.len(), 60);
    assert_eq!(a, b);
    assert!(a.iter().all(|s| s.1 == 42));
    let pixels = host
        .capture(
            &[engine_render::RenderItem {
                model_index: r.live.index(e, &r.server, 0),
                material_override: host.material_binding(r.live.material_handle(e).unwrap().key()),
                pose: r.live.pose(e, &r.server),
                transform: scene.world_matrix(e).unwrap(),
            }],
            &engine_render::Camera::default(),
            320,
            240,
            true,
        )
        .unwrap();
    assert!(host.frame_stats().draw_calls > 0);
    image::save_buffer(
        out.join("capture.png"),
        &pixels,
        320,
        240,
        image::ColorType::Rgba8,
    )
    .unwrap();
    let gpu_before = host.stats(handle.key().server_id()).logical_gpu_bytes;
    assert!(gpu_before > 0);
    drop(handle);
    r.clear(&mut RuntimeUploader {
        renderer: &mut host,
    });
    host.wait().unwrap();
    assert_eq!(r.server.stats().cpu_bytes, 0);
    drop(r);
    drop(captured);
    drop(config);
    assert!(!private.exists());
    fs::write(out.join("report.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"content_fingerprint":fingerprint,"captured_files":snapshot_stats.files,"captured_bytes":snapshot_stats.bytes,"original_edit_allowed":true,"original_edit_did_not_change_loaded_model":true,"captured_write_rejected":true,"worker_decode":true,"real_gpu_upload":true,"gpu_bytes_before_clear":gpu_before,"pending_ready_and_invalid_pose_observed":true,"immutable_reload_and_metadata_rejected":true,"sample_ticks":a,"cadence_samples_identical":true,"final_asset_cpu_bytes":0,"private_capture_removed_after_last_owner":true,"window_created":false,"physical_device_opened":false,"native_record_replay_session":"NOT EXERCISED BY THIS PREREQUISITE PROOF"})).unwrap()).unwrap();
    println!(
        "REPLAY_PREREQUISITES_PASS fingerprint={fingerprint} GPUready=true seeded_ticks=60 capture_cleanup=true window=false"
    );
}
