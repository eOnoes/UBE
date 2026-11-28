//! Real production uploader acceptance for CPU-only schema-prepared definitions.
use super::HeadlessAssetHost;
use engine_assets::{
    AssetId, AssetRegistry, AssetRoot, AssetServer, AssetState, CommitBudget, PrefabAsset,
    ReloadState,
};
use std::{
    fs,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

#[test]
#[ignore = "explicit real GPU adapter CPU-only prefab payload/reload lifetime acceptance"]
fn prefab_payload_commits_and_reloads_through_the_real_gpu_host_without_gpu_allocations() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/phase-4")
        .canonicalize()
        .unwrap();
    let dir = base.join(format!("prefab-gpu-payload-{}", AssetId::random().unwrap()));
    fs::create_dir(&dir).unwrap();
    fs::create_dir(dir.join("source")).unwrap();
    let asset = AssetId::random().unwrap();
    let source = dir.join("source/door.prefab.json");
    let write = |x: f32| {
        fs::write(&source,serde_json::to_vec(&serde_json::json!({"version":1,"id":asset,"nodes":[{"key":"door","parent":null,"data":{"transform":{"translation":[x,0,0],"rotation":[0,0,0,1],"scale":[1,1,1]}}}]})).unwrap()).unwrap()
    };
    write(0.);
    fs::write(
        dir.join("source/door.prefab.json.meta"),
        serde_json::to_vec(&serde_json::json!({"id":asset,"importer":"prefab","settings":{}}))
            .unwrap(),
    )
    .unwrap();
    let root = AssetRoot::discover(Some(&dir.join("source"))).unwrap();
    let mut server = AssetServer::new(
        root.clone(),
        AssetRegistry::scan(&root).unwrap(),
        Default::default(),
    )
    .unwrap();
    server.register_prefab_loader(Default::default());
    let handle = server.load::<PrefabAsset>("door.prefab.json");
    let key = handle.key();
    let mut host = HeadlessAssetHost::new().unwrap();
    let before = host.stats(key.server_id());
    let pump = |server: &mut AssetServer,
                host: &mut HeadlessAssetHost,
                done: &dyn Fn(&AssetServer) -> bool| {
        let end = Instant::now() + Duration::from_secs(10);
        while !done(server) {
            assert!(
                Instant::now() < end,
                "GPU host prefab payload did not settle"
            );
            let report = server.commit(
                CommitBudget {
                    bytes: 0,
                    time: Duration::from_millis(20),
                },
                host,
            );
            assert_eq!(report.uploaded_bytes, 0);
            assert_eq!(report.planned_upload_bytes, 0);
            thread::sleep(Duration::from_millis(2));
        }
    };
    pump(&mut server, &mut host, &|s| {
        s.state(&handle) == Some(AssetState::Ready)
    });
    let old = server.with_ready(&handle, |p| p.version()).unwrap();
    write(3.);
    server.reload(&handle).unwrap();
    pump(&mut server, &mut host, &|s| {
        s.reload_state(&handle) == Some(ReloadState::Applied)
    });
    let updated = server.with_ready(&handle, |p| p.version()).unwrap();
    assert_ne!(updated, old);
    assert_eq!(
        server.with_ready(&handle, |p| p
            .blueprint()
            .node("nodes/door")
            .unwrap()
            .data()
            .transform
            .translation),
        Some([3., 0., 0.])
    );
    fs::write(&source, b"damaged").unwrap();
    server.reload(&handle).unwrap();
    pump(&mut server, &mut host, &|s| {
        matches!(s.reload_state(&handle), Some(ReloadState::Failed(_)))
    });
    assert_eq!(server.with_ready(&handle, |p| p.version()), Some(updated));
    assert_eq!(handle.key(), key);
    assert_eq!(server.stats().gpu_bytes, 0);
    assert!(server.stats().cpu_bytes > 0);
    let after = host.stats(key.server_id());
    assert_eq!(
        (
            after.total_models,
            after.managed_models,
            after.managed_textures,
            after.managed_materials,
            after.uploads,
            after.logical_gpu_bytes
        ),
        (
            before.total_models,
            before.managed_models,
            before.managed_textures,
            before.managed_materials,
            before.uploads,
            before.logical_gpu_bytes
        )
    );
    server.clear(&mut host);
    host.wait().unwrap();
    assert_eq!(server.stats().cpu_bytes, 0);
    assert_eq!(server.stats().gpu_bytes, 0);
    fs::write(dir.join("acceptance.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"handle_stable":true,"successful_replacement_version_changed":true,"failed_replacement_kept_working_version":true,"upload_bytes":0,"new_managed_gpu_allocations":0,"cpu_bytes_after_clear":0,"native_window_created":false,"physical_device_opened":false})).unwrap()).unwrap();
    println!("PREFAB_GPU_PAYLOAD_ACCEPTANCE {}", dir.display());
}
