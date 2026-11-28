use super::*;
#[cfg(feature = "resource-churn")]
#[test]
#[ignore = "explicit real GPU parity for legacy scene1/2/3/4 file loaders and current5 documents"]
fn native_legacy_scene_versions_preserve_identity_pose_material_and_exact_pixels() {
    use engine_render::{Camera, HeadlessAssetHost, RenderItem};
    let f = Fixture::new();
    f.materials();
    let mut r = f.runtime();
    let mut host = HeadlessAssetHost::new().unwrap();
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts/phase-4")
        .canonicalize()
        .unwrap();
    let out = base.join(format!(
        "scene-migration-native-{}",
        engine_assets::AssetId::random().unwrap()
    ));
    std::fs::create_dir(&out).unwrap();
    let mut author = Scene::new();
    let root = author.spawn(Transform::default().with_scale(1.25));
    let child = author.spawn(Transform::default().with_translation([0.2, 0., 0.]));
    author.set_parent(child, Some(root)).unwrap();
    author.set_model(child, Some(ModelReference::new("a.glb").unwrap()));
    let mut frames = Vec::new();
    let mut server_id = None;
    let mut baseline = None;
    fn draw(r: &RuntimeAssets, host: &mut HeadlessAssetHost, scene: &Scene) -> Vec<u8> {
        let simulation = crate::Simulation::from_scene(scene.clone(), None);
        let models = simulation.model_transforms();
        let items = models
            .iter()
            .map(|m| RenderItem {
                model_index: r.live.index(m.entity, &r.server, 0),
                material_override: r
                    .live
                    .material_handle(m.entity)
                    .and_then(|h| host.material_binding(h.key())),
                pose: r.live.pose(m.entity, &r.server),
                transform: m.transform,
            })
            .collect::<Vec<_>>();
        let pixels = host
            .capture(
                &items,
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
    fn prepare(r: &mut RuntimeAssets, host: &mut HeadlessAssetHost, scene: &Scene) {
        r.live.sync(scene, &mut r.server);
        let end = Instant::now() + Duration::from_secs(10);
        while r.server.stats().pending > 0 {
            assert!(Instant::now() < end);
            r.server.commit(Default::default(), host);
            thread::sleep(Duration::from_millis(2));
        }
        assert!(r.live.all_ready(&r.server).unwrap());
        r.live.refresh_poses(scene, &r.server, true).unwrap();
        r.live.refresh_materials(scene, &r.server, true).unwrap();
        assert!(r.live.scene_ready(scene, &r.server).unwrap());
    }
    for version in 1..=4 {
        if version == 3 {
            let mut pose = engine_core::ModelPose::new();
            pose.set_local(
                engine_core::ModelNodeSelector::SourceIndex(0),
                glam::Mat4::from_translation(glam::Vec3::new(0.25, 0., 0.)).to_cols_array_2d(),
            )
            .unwrap();
            author.try_set_model_pose(child, pose).unwrap();
        }
        if version == 4 {
            author
                .try_set_material(
                    child,
                    Some(engine_scene::MaterialReference::new("green.material.json").unwrap()),
                )
                .unwrap();
        }
        let mut expected = author.clone();
        enrich_scene(&mut expected, r.registry()).unwrap();
        let canonical = expected.to_document().unwrap();
        let mut legacy = canonical.clone();
        legacy.version = version;
        legacy.identity = None;
        for e in &mut legacy.entities {
            e.persistent_id = None;
            if version == 1 {
                e.model_id = None;
            }
        }
        let mut raw = serde_json::to_value(&legacy).unwrap();
        for e in raw["entities"].as_array_mut().unwrap() {
            e["transform"]["scale"] = e["transform"]["scale"][0].clone();
        }
        let path = out.join(format!("legacy-v{version}.scene.json"));
        std::fs::write(&path, serde_json::to_vec_pretty(&raw).unwrap()).unwrap();
        save_scene(
            out.join(format!("current-v{version}.scene.json")),
            &expected,
        )
        .unwrap();
        let mut loaded =
            load_scene_file_from_asset_root(&f.root, r.registry(), &path, Default::default())
                .unwrap();
        enrich_scene(&mut loaded, r.registry()).unwrap();
        assert_eq!(loaded.to_document().unwrap(), canonical);
        r.live.sync(&expected, &mut r.server);
        if server_id.is_none() {
            let id = r
                .live
                .entries
                .values()
                .next()
                .unwrap()
                .handle
                .key()
                .server_id();
            server_id = Some(id);
            baseline = Some(host.stats(id).total_models);
        }
        prepare(&mut r, &mut host, &expected);
        let before = draw(&r, &mut host, &expected);
        prepare(&mut r, &mut host, &loaded);
        let after = draw(&r, &mut host, &loaded);
        assert_eq!(before, after);
        std::fs::write(out.join(format!("current-v{version}.rgba")), before).unwrap();
        std::fs::write(out.join(format!("legacy-v{version}.rgba")), &after).unwrap();
        frames.push(after);
    }
    assert_eq!(frames[0], frames[1]);
    assert_ne!(frames[1], frames[2]);
    assert_ne!(frames[2], frames[3]);
    r.clear(&mut host);
    host.wait().unwrap();
    let stats = host.stats(server_id.unwrap());
    assert_eq!(stats.total_models, baseline.unwrap());
    assert_eq!(stats.managed_models, 0);
    assert_eq!(stats.logical_gpu_bytes, 0);
    assert_eq!(r.server.stats().cpu_bytes, 0);
    std::fs::write(out.join("acceptance.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"source_versions":[1,2,3,4],"current_version":5,"all_scene_documents_equal":true,"all_legacy_current_pixels_exact":true,"identity_only_version_preserves_pixels":true,"pose_and_material_each_change_pixels":true,"legacy_numeric_scales_verified":true,"managed_cpu_bytes_after_clear":0,"managed_gpu_bytes_after_clear":0,"managed_models_after_clear":0,"width":128,"height":128,"native_window_created":false,"physical_device_opened":false})).unwrap()).unwrap();
    println!("SCENE_MIGRATION_ACCEPTANCE {}", out.display());
}
