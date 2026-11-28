//! Actual same-ID resource-version isolation and incompatible-candidate readback.
use super::{Camera, HeadlessAssetHost, RenderItem};
use engine_assets::{
    AssetId, AssetRegistry, AssetRoot, AssetServer, AssetServerConfig, AssetState, CommitBudget,
    Handle, StaticModel,
};
use glam::Mat4;
use std::{
    fs,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

fn variant(original: &[u8], color: [f32; 4], changed: bool) -> Vec<u8> {
    assert_eq!(&original[..4], b"glTF");
    assert_eq!(&original[16..20], b"JSON");
    let len = u32::from_le_bytes(original[12..16].try_into().unwrap()) as usize;
    let mut doc: serde_json::Value = serde_json::from_slice(&original[20..20 + len]).unwrap();
    for material in doc["materials"].as_array_mut().unwrap() {
        material["pbrMetallicRoughness"]["baseColorFactor"] = serde_json::json!(color);
    }
    doc["nodes"][0]["name"] = serde_json::json!(if changed {
        "scope-candidate-root"
    } else {
        "scope-working-root"
    });
    if changed {
        let extra = doc["nodes"].as_array().unwrap().len();
        doc["nodes"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"name":"scope-new-empty"}));
        doc["scenes"][0]["nodes"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!(extra));
    }
    let mut json = serde_json::to_vec(&doc).unwrap();
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let mut bytes = original[..12].to_vec();
    bytes.extend_from_slice(&(json.len() as u32).to_le_bytes());
    bytes.extend_from_slice(b"JSON");
    bytes.extend_from_slice(&json);
    bytes.extend_from_slice(&original[20 + len..]);
    let length = bytes.len() as u32;
    bytes[8..12].copy_from_slice(&length.to_le_bytes());
    bytes
}
fn pump(
    server: &mut AssetServer,
    host: &mut HeadlessAssetHost,
    handle: &Handle<StaticModel>,
    bytes: usize,
) {
    let end = Instant::now() + Duration::from_secs(10);
    while server.state(handle) == Some(AssetState::Pending) {
        assert!(Instant::now() < end, "scoped model never completed");
        server.commit(
            CommitBudget {
                bytes,
                time: Duration::from_millis(20),
            },
            host,
        );
        thread::sleep(Duration::from_millis(2));
    }
}
fn draw(
    host: &mut HeadlessAssetHost,
    index: usize,
    pose: Option<&engine_assets::ResolvedModelPose>,
) -> Vec<u8> {
    let pixels = host
        .capture(
            &[RenderItem {
                model_index: index,
                material_override: None,
                pose,
                transform: Mat4::IDENTITY.to_cols_array_2d(),
            }],
            &Camera::new([0., 0., 4.], [0., 0., 0.]),
            128,
            128,
            true,
        )
        .unwrap();
    let stats = host.frame_stats();
    assert!(stats.draw_calls > 0 && !stats.truncated && !stats.allocation_failed);
    pixels
}

#[test]
#[ignore = "explicit same-ID GPU version/pose rejection and exact old-frame preservation acceptance"]
fn scoped_same_id_models_keep_working_pixels_during_new_gpu_upload_and_rejected_pose_or_source() {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let base = workspace.join("artifacts/phase-4");
    let dir = base.join(format!("scoped-gpu-{}", AssetId::random().unwrap()));
    fs::create_dir(&dir).unwrap();
    fs::create_dir(dir.join("source")).unwrap();
    let original = fs::read(workspace.join("assets/models/BoxTextured.glb")).unwrap();
    let source = dir.join("source/model.glb");
    fs::write(&source, variant(&original, [1., 0.2, 0.2, 1.], false)).unwrap();
    let asset = AssetId::random().unwrap();
    fs::write(
        dir.join("source/model.glb.meta"),
        serde_json::to_vec(&serde_json::json!({"id":asset,"importer":"gltf","settings":{}}))
            .unwrap(),
    )
    .unwrap();
    let root = AssetRoot::discover(Some(&dir.join("source"))).unwrap();
    let mut server = AssetServer::new(
        root.clone(),
        AssetRegistry::scan(&root).unwrap(),
        AssetServerConfig {
            cache_entries: 0,
            cache_bytes: 0,
            ..Default::default()
        },
    )
    .unwrap();
    let mut host = HeadlessAssetHost::new().unwrap();
    let working = server.create_scope().unwrap();
    let old = server
        .load_scoped::<StaticModel>(&working, "model.glb")
        .unwrap();
    let baseline = host.stats(old.key().server_id());
    pump(&mut server, &mut host, &old, usize::MAX);
    assert_eq!(server.state(&old), Some(AssetState::Ready));
    let old_resident = server.resident(&old).unwrap();
    let working_monitor = working.monitor();
    drop(working);
    let mut pose = engine_core::ModelPose::new();
    pose.set_local("scope-working-root", Mat4::IDENTITY.to_cols_array_2d())
        .unwrap();
    let resolved = server
        .with_ready(&old, |model| model.graph.resolve_pose(&pose))
        .unwrap()
        .unwrap();
    let old_layout = resolved.layout_id();
    let before = draw(&mut host, old_resident.token as usize, Some(&resolved));
    fs::write(&source, variant(&original, [0.2, 0.2, 1., 1.], true)).unwrap();
    let candidate = server.create_scope().unwrap();
    let new = server
        .load_scoped::<StaticModel>(&candidate, "model.glb")
        .unwrap();
    assert_ne!(new.key(), old.key());
    let end = Instant::now() + Duration::from_secs(10);
    while server.decode_thread(&new).is_none() {
        assert!(Instant::now() < end);
        server.commit(
            CommitBudget {
                bytes: 0,
                time: Duration::from_millis(20),
            },
            &mut host,
        );
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(server.state(&new), Some(AssetState::Pending));
    assert_eq!(
        draw(&mut host, old_resident.token as usize, Some(&resolved)),
        before
    );
    pump(&mut server, &mut host, &new, usize::MAX);
    assert_eq!(server.state(&new), Some(AssetState::Ready));
    let new_resident = server.resident(&new).unwrap();
    assert_ne!(new_resident.token, old_resident.token);
    assert_ne!(
        server.with_ready(&new, |model| model.graph.layout_id()),
        Some(old_layout)
    );
    assert!(
        server
            .with_ready(&new, |model| model.graph.resolve_pose(&pose).is_err())
            .unwrap()
    );
    let after = draw(&mut host, old_resident.token as usize, Some(&resolved));
    assert_eq!(after, before);
    let candidate_pixels = draw(&mut host, new_resident.token as usize, None);
    assert_ne!(candidate_pixels, before);
    let changed = candidate_pixels
        .as_chunks::<4>()
        .0
        .iter()
        .zip(before.as_chunks::<4>().0.iter())
        .filter(|(a, b)| a != b)
        .count();
    assert!(changed > 100);
    assert!(server.reload(&old).unwrap_err().contains("immutable"));
    fs::write(&source, b"damaged").unwrap();
    let failed_scope = server.create_scope().unwrap();
    let failed = server
        .load_scoped::<StaticModel>(&failed_scope, "model.glb")
        .unwrap();
    pump(&mut server, &mut host, &failed, usize::MAX);
    assert!(matches!(server.state(&failed), Some(AssetState::Failed(_))));
    assert_eq!(
        draw(&mut host, old_resident.token as usize, Some(&resolved)),
        before
    );
    assert_eq!(server.resident(&old), Some(old_resident));
    fs::write(dir.join("working-before.rgba"), &before).unwrap();
    fs::write(dir.join("working-after.rgba"), &after).unwrap();
    fs::write(dir.join("candidate.rgba"), &candidate_pixels).unwrap();
    drop(new);
    drop(failed);
    drop(candidate);
    drop(failed_scope);
    server.commit(Default::default(), &mut host);
    assert_eq!(server.resident(&old), Some(old_resident));
    assert_eq!(
        draw(&mut host, old_resident.token as usize, Some(&resolved)),
        before
    );
    server.clear(&mut host);
    assert!(working_monitor.is_invalidated());
    host.wait().unwrap();
    let final_stats = host.stats(old.key().server_id());
    assert_eq!(final_stats.total_models, baseline.total_models);
    assert_eq!(final_stats.managed_models, 0);
    assert_eq!(final_stats.logical_gpu_bytes, 0);
    assert_eq!(server.stats().cpu_bytes, 0);
    fs::write(dir.join("acceptance.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"same_asset_id":asset,"different_version_keys":true,"old_pixels_exact_during_upload":true,"old_pixels_exact_after_pose_rejection":true,"old_pixels_exact_after_source_failure":true,"candidate_changed_pixels":changed,"width":128,"height":128,"managed_models_after_clear":0,"managed_gpu_bytes_after_clear":0,"managed_cpu_bytes_after_clear":0,"native_window_created":false,"physical_device_opened":false})).unwrap()).unwrap();
    println!("SCOPED_GPU_ACCEPTANCE {}", dir.display());
}
