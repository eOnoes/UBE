use super::*;
use sha2::{Digest, Sha256};

fn variant(original: &[u8]) -> Vec<u8> {
    let len = u32::from_le_bytes(original[12..16].try_into().unwrap()) as usize;
    let mut doc: serde_json::Value = serde_json::from_slice(&original[20..20 + len]).unwrap();
    for material in doc["materials"].as_array_mut().unwrap() {
        material["pbrMetallicRoughness"]["baseColorFactor"] = serde_json::json!([1., 0.2, 0.2, 1.]);
    }
    doc["nodes"][0]["name"] = "saved-root".into();
    let mut json = serde_json::to_vec(&doc).unwrap();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let mut bytes = original[..12].to_vec();
    bytes.extend_from_slice(&(json.len() as u32).to_le_bytes());
    bytes.extend_from_slice(b"JSON");
    bytes.extend(json);
    bytes.extend_from_slice(&original[20 + len..]);
    let n = bytes.len() as u32;
    bytes[8..12].copy_from_slice(&n.to_le_bytes());
    bytes
}
fn frame(f: &mut Fixture, host: &mut engine_render::HeadlessAssetHost) -> Vec<u8> {
    let sim = f.app.simulation.as_ref().unwrap();
    let items: Vec<_> = sim
        .model_transforms()
        .into_iter()
        .map(|item| engine_render::RenderItem {
            model_index: f
                .app
                .assets
                .live
                .index(item.entity, &f.app.assets.server, 0),
            material_override: f
                .app
                .assets
                .live
                .material_handle(item.entity)
                .and_then(|h| host.material_binding(h.key())),
            pose: f.app.assets.live.pose(item.entity, &f.app.assets.server),
            transform: item.transform,
        })
        .collect();
    let pixels = host
        .capture(
            &items,
            &f.app.camera_controller.authoritative_camera(),
            192,
            128,
            true,
        )
        .unwrap();
    assert!(host.frame_stats().draw_calls > 0);
    pixels
}
fn image(f: &Fixture, name: &str, pixels: &[u8]) {
    fs::write(f.dir.join(format!("{name}.rgba")), pixels).unwrap();
    image::save_buffer(
        f.dir.join(format!("{name}.png")),
        pixels,
        192,
        128,
        image::ColorType::Rgba8,
    )
    .unwrap();
}
fn key(f: &Fixture) -> engine_assets::AssetKey {
    let scene = f.app.simulation.as_ref().unwrap().scene();
    let entity = scene.find_persistent(f.owner).unwrap();
    f.app.assets.live.entry_handle(entity).unwrap().key()
}
#[test]
#[ignore = "actual EngineApplication save/load workers, scoped prefab/GPU publication and failure preservation; no window or audio device"]
fn native_saved_world_waits_for_gpu_and_publishes_game_player_resources_together() {
    let source =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/models/BoxTextured.glb");
    let mut f = Fixture::new(Some(variant(&fs::read(source).unwrap())));
    let mut host = engine_render::HeadlessAssetHost::new().unwrap();
    let until = Instant::now() + Duration::from_secs(15);
    while f.app.assets.server.stats().pending > 0 {
        assert!(Instant::now() < until);
        f.pump(
            &mut crate::audio_runtime::RuntimeUploader {
                renderer: &mut host,
            },
            16 * 1024 * 1024,
        );
        thread::sleep(Duration::from_millis(1));
    }
    f.handle.save("slot").unwrap();
    f.tick();
    f.wait(&mut crate::audio_runtime::RuntimeUploader {
        renderer: &mut host,
    })
    .result
    .unwrap();
    let expected = f.snapshot();
    let saved_pixels = frame(&mut f, &mut host);
    image(&f, "saved", &saved_pixels);
    f.tick();
    let owner = f
        .app
        .simulation
        .as_ref()
        .unwrap()
        .scene()
        .find_persistent(f.owner)
        .unwrap();
    f.app
        .simulation
        .as_mut()
        .unwrap()
        .scene_mut()
        .set_local_transform(owner, Transform::default().with_translation([0.5, 0., 0.]));
    f.handle.load("slot").unwrap();
    f.tick();
    let working = f.snapshot();
    let working_key = key(&f);
    let working_pixels = frame(&mut f, &mut host);
    assert_ne!(working_pixels, saved_pixels);
    image(&f, "working", &working_pixels);
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        assert!(
            Instant::now() < until,
            "candidate never reached graphics staging"
        );
        f.pump(
            &mut crate::audio_runtime::RuntimeUploader {
                renderer: &mut host,
            },
            0,
        );
        assert!(
            f.handle.poll().unwrap().is_empty(),
            "zero upload budget must not publish a new model version"
        );
        assert_eq!(f.snapshot(), working);
        assert_eq!(key(&f), working_key);
        if f.app
            .saves
            .as_ref()
            .unwrap()
            .loading
            .as_ref()
            .and_then(|l| l.attempt.as_ref())
            .is_some_and(|a| a.prepared.is_some())
        {
            break;
        }
        thread::sleep(Duration::from_millis(1));
    }
    assert!(f.app.assets.server.stats().pending > 0);
    assert_eq!(frame(&mut f, &mut host), working_pixels);
    image(&f, "upload-blocked", &working_pixels);
    // Invalidate a private attempt; even ready working GPU data must stay intact.
    let registry = f.app.assets.registry().clone();
    f.app.assets.server.set_registry(registry);
    let failed = f.wait(&mut crate::audio_runtime::RuntimeUploader {
        renderer: &mut host,
    });
    assert!(failed.result.is_err());
    assert_eq!(f.snapshot(), working);
    assert_eq!(key(&f), working_key);
    assert_eq!(frame(&mut f, &mut host), working_pixels);
    f.handle.load("slot").unwrap();
    f.tick();
    let loaded = f.wait(&mut crate::audio_runtime::RuntimeUploader {
        renderer: &mut host,
    });
    assert!(
        matches!(
            loaded.result,
            Ok(SaveOutcome::Loaded {
                generation: 1,
                completed_tick: 1,
                ..
            })
        ),
        "{:?}",
        loaded.result
    );
    assert_eq!(f.snapshot(), expected);
    assert_ne!(key(&f), working_key);
    let loaded_pixels = frame(&mut f, &mut host);
    assert_eq!(loaded_pixels, saved_pixels);
    image(&f, "loaded", &loaded_pixels);
    let original_records =
        ["slot.save", "slot.bak1", "slot.bak2"].map(|name| (name, fs::read(f.file(name)).unwrap()));
    // A valid checksummed record can still fail named-pose validation on the GPU model.
    let mut pose = engine_core::ModelPose::new();
    pose.set_local("missing-save-node", glam::Mat4::IDENTITY.to_cols_array_2d())
        .unwrap();
    let pose = serde_json::to_value(pose).unwrap();
    for name in ["slot.save", "slot.bak1", "slot.bak2"] {
        f.mutate_record(name, |v| {
            v["scene"]["prefabs"][0]["overrides"]["nodes/door"]["model_pose"] = pose.clone()
        });
    }
    f.app.input.key(input::InputKey::W, true, false);
    f.handle.load("slot").unwrap();
    f.tick();
    let before = f.snapshot();
    let pixels = frame(&mut f, &mut host);
    let before_key = key(&f);
    let rejected = f.wait(&mut crate::audio_runtime::RuntimeUploader {
        renderer: &mut host,
    });
    let error = rejected.result.unwrap_err();
    assert!(error.contains("pose"), "{error}");
    assert_eq!(f.snapshot(), before);
    assert_eq!(key(&f), before_key);
    assert_eq!(frame(&mut f, &mut host), pixels);
    assert!(
        f.app
            .input
            .held_in(input::contexts::GAMEPLAY, input::actions::FORWARD)
    );
    image(&f, "pose-rejected", &pixels);
    let root = f.app.asset_root.clone();
    image::RgbaImage::from_pixel(1, 1, image::Rgba([0, 255, 0, 255]))
        .save(root.path().join("save-uv.png"))
        .unwrap();
    fs::write(root.path().join("save-uv.material.json"),serde_json::to_vec(&serde_json::json!({"version":1,"base_color_texture":{"asset":{"path":"save-uv.png"},"tex_coord":1}})).unwrap()).unwrap();
    engine_assets::create_metadata(
        &root,
        &["save-uv.png".into(), "save-uv.material.json".into()],
    )
    .unwrap();
    let mut extra_errors = Vec::new();
    for kind in ["uv", "model"] {
        for (name, bytes) in &original_records {
            fs::write(f.file(name), bytes).unwrap();
            f.mutate_record(name, |v| {
                let fields = &mut v["scene"]["prefabs"][0]["overrides"]["nodes/door"];
                if kind == "uv" {
                    fields["material"] = "save-uv.material.json".into();
                    fields["material_id"] = serde_json::Value::Null;
                } else {
                    fields["model"] = "missing-save-model.glb".into();
                    fields["model_id"] = serde_json::Value::Null;
                }
            });
        }
        f.handle.load("slot").unwrap();
        f.tick();
        let before = f.snapshot();
        let before_key = key(&f);
        let pixels = frame(&mut f, &mut host);
        let event = f.wait(&mut crate::audio_runtime::RuntimeUploader {
            renderer: &mut host,
        });
        let error = event.result.unwrap_err();
        assert!(
            if kind == "uv" {
                error.to_ascii_lowercase().contains("uv")
            } else {
                error.contains("missing-save-model")
            },
            "{error}"
        );
        assert_eq!(f.snapshot(), before);
        assert_eq!(key(&f), before_key);
        assert_eq!(frame(&mut f, &mut host), pixels);
        assert!(
            f.app
                .input
                .held_in(input::contexts::GAMEPLAY, input::actions::FORWARD)
        );
        image(&f, &format!("{kind}-rejected"), &pixels);
        extra_errors.push(error);
    }
    let report = serde_json::json!({"passed":true,"window_created":false,"physical_device_opened":false,
        "two_prefab_instances":true,"zero_budget_kept_working_pixels":true,"invalidated_attempt_preserved_world":true,
        "named_pose_failure_preserved_world":true,"saved_and_loaded_pixels_equal":true,
        "loaded_tick":1,"saved_sha256":format!("{:x}",Sha256::digest(&saved_pixels)),"working_sha256":format!("{:x}",Sha256::digest(&working_pixels)),
        "loaded_sha256":format!("{:x}",Sha256::digest(&loaded_pixels)),"rejection":error,
        "material_uv_failure_preserved_world":true,"missing_model_preserved_world":true,"extra_rejections":extra_errors});
    fs::write(
        f.dir.join("report.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    f.app.saves.take();
    f.app
        .assets
        .clear(&mut crate::audio_runtime::RuntimeUploader {
            renderer: &mut host,
        });
    host.wait().unwrap();
    let stats = host.stats(before_key.server_id());
    assert_eq!(
        (
            stats.managed_models,
            stats.managed_textures,
            stats.managed_materials,
            stats.uploads,
            stats.logical_gpu_bytes
        ),
        (0, 0, 0, 0, 0)
    );
    assert_eq!(
        (
            f.app.assets.server.stats().cpu_bytes,
            f.app.assets.server.stats().gpu_bytes
        ),
        (0, 0)
    );
    println!("NATIVE_SAVE_WORLD_ACCEPTANCE {}", f.dir.display());
}
