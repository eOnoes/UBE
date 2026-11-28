//! Actual loose glTF -> development cook -> native watcher -> public game boundary.
//! Private access below only observes worker failure/teardown, never publishes assets.
use super::*;
use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex},
};

struct Probe {
    target: EntityRef,
    distances: Arc<Mutex<Vec<f32>>>,
}
impl GamePlugin for Probe {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        assert!(ctx.assets().scene_ready(ctx.scene()).unwrap());
        let hit = ctx
            .physics()
            .raycast([-5., 1., 0.], [1., 0., 0.], 10., Default::default())
            .unwrap()
            .unwrap();
        assert_eq!(hit.entity, self.target);
        self.distances.lock().unwrap().push(hit.distance);
        Some(GameFeedback::default())
    }
}

// Preserve the fixture's binary buffers/textures and change authored graph data.
fn variant(original: &[u8], scale: f32, wrong_node: bool) -> Vec<u8> {
    let len = u32::from_le_bytes(original[12..16].try_into().unwrap()) as usize;
    let mut doc: serde_json::Value = serde_json::from_slice(&original[20..20 + len]).unwrap();
    doc["nodes"][1].as_object_mut().unwrap().remove("matrix");
    doc["nodes"][1]["scale"] = serde_json::json!([scale, 1., 1.]);
    if wrong_node {
        let mesh = doc["nodes"][1]
            .as_object_mut()
            .unwrap()
            .remove("mesh")
            .unwrap();
        doc["nodes"][0]["mesh"] = mesh;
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
    let total = bytes.len() as u32;
    bytes[8..12].copy_from_slice(&total.to_le_bytes());
    bytes
}
fn mesh_ref(scene: &Scene, entity: Entity) -> MeshColliderReference {
    let Some(ColliderShape::CookedMesh { source }) = scene.collider_shape(entity) else {
        panic!("mesh reference disappeared");
    };
    source
}
fn capture(host: &mut GameHost, out: &Path, name: &str) -> Vec<u8> {
    let frame = host
        .capture_view([4., 3., 6.], [0., 1., 0.], 192, 192)
        .unwrap();
    assert!(frame.draw_calls > 0 && frame.triangles > 0);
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
fn pump_until(host: &mut GameHost, mut done: impl FnMut(&GameHost) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(35);
    loop {
        if host.poll().unwrap() {
            host.tick().unwrap();
        }
        if done(host) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "mesh watcher timed out: {:?}",
            host.app.assets.server.stats()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn distance(distances: &Mutex<Vec<f32>>) -> f32 {
    *distances.lock().unwrap().last().unwrap()
}
fn changed(a: &[u8], b: &[u8]) -> usize {
    a.as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .filter(|(a, b)| a != b)
        .count()
}
fn write_source(out: &Path, path: &Path, name: &str, bytes: Vec<u8>) {
    fs::write(out.join(format!("{name}.glb")), &bytes).unwrap();
    fs::write(path, bytes).unwrap();
}

#[test]
#[ignore = "explicit GPU/native watcher mesh replacement, rejection and byte-only repair; no desktop/audio"]
fn native_mesh_reload_preserves_the_working_game_and_recovers_from_source_and_selection_errors() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let out = base.join("artifacts/phase-5").join(format!(
        "mesh-native-reload-{}",
        engine_assets::AssetId::random().unwrap()
    ));
    fs::create_dir_all(out.join("source")).unwrap();
    fs::create_dir(out.join("userdata")).unwrap();
    let root = AssetRoot::discover(Some(&out.join("source"))).unwrap();
    let original = fs::read(base.join("assets/models/BoxTextured.glb")).unwrap();
    let path = root.path().join("body.glb");
    write_source(&out, &path, "initial-source", variant(&original, 1., false));
    engine_assets::create_metadata(&root, &[]).unwrap();
    let meta = root.path().join("body.glb.meta");
    let mut metadata: serde_json::Value =
        serde_json::from_slice(&fs::read(&meta).unwrap()).unwrap();
    metadata["settings"]["cook"] = serde_json::json!({"collision":"both"});
    fs::write(&meta, serde_json::to_vec_pretty(&metadata).unwrap()).unwrap();
    let metadata_before = fs::read(&meta).unwrap();
    let mut scene = Scene::new();
    let entity = scene.spawn(Transform::default().with_translation([0., 1., 0.]));
    scene.set_model(entity, Some(ModelReference::new("body.glb").unwrap()));
    scene
        .try_set_collider_shape(
            entity,
            Some(ColliderShape::CookedMesh {
                source: MeshColliderReference::new(
                    "body.glb",
                    MeshColliderSelection {
                        node: ModelNodeSelector::SourceIndex(1),
                        primitive: 0,
                        kind: CookedMeshKind::TriangleMesh,
                    },
                )
                .unwrap(),
            }),
        )
        .unwrap();
    let target = scene.entity_ref(entity).unwrap();
    let distances = Arc::new(Mutex::new(Vec::new()));
    let config = AppConfig::new("Mesh watcher proof")
        .with_identity("UBEAcceptance", "MeshWatch")
        .unwrap()
        .with_user_data_base(out.join("userdata"))
        .with_asset_root(root.path())
        .without_audio()
        .with_asset_server_config(engine_assets::AssetServerConfig {
            cache_bytes: 0,
            cache_entries: 0,
            development_cook_cache: Some(out.join("cache")),
            development_watch: Some(engine_assets::DevelopmentWatchConfig {
                debounce: Duration::from_millis(40),
                max_delay: Duration::from_millis(200),
                ..Default::default()
            }),
            ..Default::default()
        })
        .with_scene(scene)
        .with_game_plugin(Probe {
            target: target.clone(),
            distances: distances.clone(),
        });
    let mut host = GameHost::new(config, [0., 1., 6.]).unwrap();
    host.wait_ready(Duration::from_secs(30)).unwrap();
    host.tick().unwrap();
    assert!((distance(&distances) - 4.5).abs() < 0.001);
    let before = capture(&mut host, &out, "initial");
    let document = host.scene().to_document().unwrap();
    fs::write(
        out.join("scene.json"),
        serde_json::to_vec_pretty(&document).unwrap(),
    )
    .unwrap();
    let reference = mesh_ref(host.scene(), entity);
    let initial_geometry = reference.resolved_identity();
    assert!(reference.id().is_some());
    assert!(host.app.assets.server.stats().watching.active);

    write_source(
        &out,
        &path,
        "replacement-source",
        variant(&original, 2., false),
    );
    pump_until(&mut host, |_| (distance(&distances) - 4.).abs() < 0.001);
    let replaced = capture(&mut host, &out, "replacement");
    assert!(changed(&before, &replaced) > 100);
    let geometry = mesh_ref(host.scene(), entity).resolved_identity();
    assert_ne!(initial_geometry, geometry);
    assert_eq!(mesh_ref(host.scene(), entity), reference);
    assert_eq!(host.scene().to_document().unwrap(), document);

    let failures = host.app.assets.server.stats().cooking.failures;
    write_source(&out, &path, "corrupt-source", b"damaged GLB input".to_vec());
    pump_until(&mut host, |h| {
        h.app.assets.server.stats().cooking.failures > failures
    });
    pump_until(&mut host, |h| {
        h.app.assets.watched_rejection_for_test().is_some()
    });
    let corrupt_stamp = host.app.assets.watched_rejection_for_test().unwrap();
    assert_eq!(capture(&mut host, &out, "corrupt-rejected"), replaced);
    assert!((distance(&distances) - 4.).abs() < 0.001);
    assert_eq!(mesh_ref(host.scene(), entity).resolved_identity(), geometry);
    assert_eq!(host.scene().to_document().unwrap(), document);

    // A valid model with the selected node no longer owning a mesh must fail
    // geometry preparation, not silently use a box or publish only its pixels.
    let old_tick = host.completed_tick();
    write_source(
        &out,
        &path,
        "selection-source",
        variant(&original, 2., true),
    );
    pump_until(&mut host, |h| {
        h.app
            .assets
            .watched_rejection_for_test()
            .is_some_and(|stamp| stamp != corrupt_stamp)
    });
    assert_eq!(capture(&mut host, &out, "selection-rejected"), replaced);
    assert_eq!(mesh_ref(host.scene(), entity).resolved_identity(), geometry);
    assert_eq!(host.scene().to_document().unwrap(), document);
    assert!(host.completed_tick() > old_tick);

    write_source(
        &out,
        &path,
        "repaired-source",
        variant(&original, 3., false),
    );
    pump_until(&mut host, |_| (distance(&distances) - 3.5).abs() < 0.001);
    let repaired = capture(&mut host, &out, "repaired");
    assert!(changed(&replaced, &repaired) > 100);
    assert_ne!(mesh_ref(host.scene(), entity).resolved_identity(), geometry);
    assert_eq!(mesh_ref(host.scene(), entity), reference);
    assert_eq!(host.scene().to_document().unwrap(), document);
    assert_eq!(fs::read(&meta).unwrap(), metadata_before);
    let stats = host.app.assets.server.stats();
    let rays = distances.lock().unwrap().clone();
    let shutdown = host.shutdown().unwrap();
    assert_eq!(shutdown.live, 0);
    assert_eq!(shutdown.outstanding_jobs, 0);
    let report = serde_json::json!({"passed":true,"scope":"actual loose glTF/development cook/native watcher/public GameHost",
        "profile":if cfg!(debug_assertions) {"debug"} else {"release"},
        "rays":rays,"metadata_unchanged":true,"stable_entity_and_reference":true,
        "corrupt_rejected":true,"selection_rejected":true,"byte_only_repair":true,
        "scene_intent_unchanged":true,"frame_width":192,"frame_height":192,
        "initial_replacement_changed_pixels":changed(&before,&replaced),
        "replacement_repair_changed_pixels":changed(&replaced,&repaired),
        "cook_builds":stats.cooking.builds,"cook_failures":stats.cooking.failures,
        "watch_reload_count":stats.watching.reloads,"shutdown_live":shutdown.live,
        "shutdown_jobs":shutdown.outstanding_jobs,"fresh_os_process":false,"mesh_replay":false});
    fs::write(
        out.join("acceptance.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    println!("MESH_NATIVE_RELOAD_ACCEPTANCE {}", out.display());
}
