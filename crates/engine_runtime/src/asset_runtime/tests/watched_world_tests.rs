use super::*;
use crate::asset_runtime::{WatchedOutcome, watched::WatchedWorld};
use engine_assets::{AssetId, PrefabAsset};
use engine_scene::{
    Component, ComponentRegistry, PrefabDocument, PrefabLibrary, PrefabNode, PrefabNodeData,
};
use std::{fs, sync::Arc};
#[cfg(feature = "development-cook")]
mod mesh_tests;

#[derive(Clone, serde::Serialize, serde::Deserialize, Debug, PartialEq)]
struct Health {
    current: u32,
    maximum: u32,
}
impl Component for Health {
    const TYPE_NAME: &'static str = "watch.health";
}
#[derive(Clone, Debug, PartialEq)]
struct Transient(u32, Entity);
impl Component for Transient {
    const TYPE_NAME: &'static str = "watch.transient";
}

struct World {
    f: Fixture,
    r: RuntimeAssets,
    scene: Scene,
    doc: PrefabDocument,
    roots: [Entity; 2],
    members: [Entity; 2],
    definition: Handle<PrefabAsset>,
}
impl World {
    fn new(native: bool, keep: bool) -> Self {
        let f = if keep {
            let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../artifacts/phase-4")
                .canonicalize()
                .unwrap();
            let dir = base.join(format!("watched-world-{}", AssetId::random().unwrap()));
            fs::create_dir(&dir).unwrap();
            fs::create_dir(dir.join("source")).unwrap();
            let root = AssetRoot::discover(Some(&dir.join("source"))).unwrap();
            let original = fs::read(base.join("../../assets/models/BoxTextured.glb")).unwrap();
            for name in ["a.glb", "b.glb"] {
                fs::write(root.path().join(name), &original).unwrap();
            }
            create_metadata(&root, &[]).unwrap();
            Fixture { dir, root }
        } else {
            Fixture::new()
        };
        let mut schema = ComponentRegistry::new();
        schema
            .register_serde::<Health>(Default::default(), |h| {
                if h.current <= h.maximum {
                    Ok(())
                } else {
                    Err("health exceeds maximum".into())
                }
            })
            .unwrap();
        let schema = Arc::new(schema);
        let mut doc=PrefabDocument{version:engine_scene::PREFAB_FORMAT_VERSION,id:"00000000000000000000000000000017".parse().unwrap(),nodes:vec![PrefabNode{
            key:"door".into(),name:"Door".into(),parent:None,data:PrefabNodeData{
                model:Some("a.glb".into()),components:vec![serde_json::from_value(serde_json::json!({"type_name":Health::TYPE_NAME,"value":{"current":100,"maximum":100}})).unwrap()],..Default::default()
            }
        }],mounts:vec![]};
        if native {
            doc.nodes[0]
                .data
                .model_pose
                .set_local(
                    "watch-working-root",
                    glam::Mat4::IDENTITY.to_cols_array_2d(),
                )
                .unwrap();
            #[cfg(feature = "resource-churn")]
            {
                let source = fs::read(f.root.path().join("a.glb")).unwrap();
                fs::write(
                    f.root.path().join("a.glb"),
                    variant(&source, [1., 0.2, 0.2, 1.], false),
                )
                .unwrap();
                Fixture {
                    dir: f.root.path().to_path_buf(),
                    root: f.root.clone(),
                }
                .materials();
            }
        }
        fs::write(
            f.root.path().join("door.prefab.json"),
            serde_json::to_vec(&doc).unwrap(),
        )
        .unwrap();
        fs::write(
            f.root.path().join("door.prefab.json.meta"),
            serde_json::to_vec(&serde_json::json!({"id":doc.id,"importer":"prefab","settings":{}}))
                .unwrap(),
        )
        .unwrap();
        let mut library = PrefabLibrary::new(schema.clone());
        library.insert(&doc).unwrap();
        let blueprint = library.prepare(doc.id).unwrap();
        let mut scene = Scene::with_component_registry(schema);
        let roots = [
            scene
                .instantiate_prefab(&blueprint, Transform::default(), None)
                .unwrap(),
            scene
                .instantiate_prefab(
                    &blueprint,
                    Transform::default().with_translation([2., 0., 0.]),
                    None,
                )
                .unwrap(),
        ];
        let members = roots.map(|root| {
            scene
                .prefab_member(root, "nodes/door")
                .unwrap()
                .resolved(&scene)
                .unwrap()
        });
        scene
            .insert_runtime_component(members[0], Transient(1, members[1]))
            .unwrap();
        let mut config = AssetServerConfig {
            cache_bytes: 0,
            cache_entries: 0,
            ..Default::default()
        };
        if native {
            config.development_cook_cache = Some(f.dir.join("cache"));
            config.development_watch = Some(engine_assets::DevelopmentWatchConfig {
                debounce: Duration::from_millis(40),
                max_delay: Duration::from_millis(200),
                ..Default::default()
            });
        }
        let mut r = RuntimeAssets::new(
            f.root.clone(),
            AssetRegistry::scan(&f.root).unwrap(),
            config,
        )
        .unwrap();
        // Exercise the same publication path without native events in ordinary
        // CPU tests; the explicit GPU test below enables the actual watcher.
        r.watched = WatchedWorld::new(true);
        r.live.scoped_live = true;
        r.server
            .register_prefab_loader(scene.component_registry().clone());
        enrich_scene(&mut scene, r.registry()).unwrap();
        let definition = r.server.load(AssetRequest::Id {
            id: doc.id,
            path_hint: "door.prefab.json".into(),
        });
        Self {
            f,
            r,
            scene,
            doc,
            roots,
            members,
            definition,
        }
    }
    fn write(&self) {
        fs::write(
            self.f.root.path().join("door.prefab.json"),
            serde_json::to_vec(&self.doc).unwrap(),
        )
        .unwrap();
    }
    fn refresh(&mut self) {
        self.write();
        self.r
            .server
            .set_registry(AssetRegistry::scan(&self.f.root).unwrap());
        self.r.server.reload(&self.definition).unwrap();
    }
    fn step(&mut self, uploader: &mut impl AssetUploader, bytes: usize) -> Option<WatchedOutcome> {
        self.r.live.sync(&self.scene, &mut self.r.server);
        self.r.server.commit(
            CommitBudget {
                bytes,
                time: Duration::from_millis(20),
            },
            uploader,
        );
        self.r.poll_watched(&self.scene)
    }
    fn settle(&mut self, uploader: &mut impl AssetUploader, success: bool) -> String {
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            assert!(
                Instant::now() < end,
                "watched publication did not settle: {:?}",
                self.r.server.stats()
            );
            match self.step(uploader, usize::MAX) {
                Some(WatchedOutcome::Ready(scene)) => {
                    assert!(success, "invalid candidate published");
                    self.scene = scene;
                    return String::new();
                }
                Some(WatchedOutcome::Rejected(error)) => {
                    assert!(!success, "{error}");
                    return error;
                }
                None => thread::sleep(Duration::from_millis(2)),
            }
        }
    }
    fn key(&self) -> AssetKey {
        self.r.live.entries[&self.members[0]].handle.key()
    }
    fn health(&self, member: usize) -> Health {
        self.scene
            .component::<Health>(self.members[member])
            .unwrap()
            .clone()
    }
    fn maximum(&mut self, value: u32) {
        self.doc.nodes[0].data.components[0]=serde_json::from_value(serde_json::json!({"type_name":Health::TYPE_NAME,"value":{"current":100,"maximum":value}})).unwrap();
    }
}

#[test]
fn watched_publication_waits_for_resources_and_rebases_latest_game_state_on_surviving_handles() {
    let mut w = World::new(false, false);
    let mut sink = Sink::default();
    w.settle(&mut sink, true);
    assert_eq!(
        w.scene.prefab_assets().collect::<Vec<_>>(),
        vec![w.doc.id, w.doc.id]
    );
    let old = w.key();
    let version =
        w.r.server
            .with_ready(&w.definition, |p| p.version())
            .unwrap();
    w.doc.nodes[0].data.model = Some("b.glb".into());
    w.maximum(200);
    w.refresh();
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(Instant::now() < end);
        assert!(w.step(&mut sink, 0).is_none());
        if w.r
            .server
            .with_ready(&w.definition, |p| p.version())
            .is_some_and(|v| v != version)
            && w.r.server.stats().pending > 0
        {
            break;
        }
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(w.key(), old);
    w.scene
        .insert_component(
            w.members[0],
            Health {
                current: 65,
                maximum: 100,
            },
        )
        .unwrap();
    w.scene
        .insert_runtime_component(w.members[0], Transient(42, w.members[1]))
        .unwrap();
    w.scene.set_local_transform(
        w.roots[0],
        Transform::default().with_translation([3., 0., 0.]),
    );
    let external = w.scene.spawn(Transform::default());
    w.scene.set_parent(external, Some(w.members[0])).unwrap();
    w.settle(&mut sink, true);
    assert_eq!(
        w.health(0),
        Health {
            current: 65,
            maximum: 200
        }
    );
    assert_eq!(
        w.health(1),
        Health {
            current: 100,
            maximum: 200
        }
    );
    assert_eq!(
        w.scene.component::<Transient>(w.members[0]),
        Some(&Transient(42, w.members[1]))
    );
    assert_eq!(w.scene.parent(external), Some(w.members[0]));
    assert_ne!(w.key(), old);
    assert_eq!(
        w.scene.local_transform(w.roots[0]).unwrap().translation,
        [3., 0., 0.]
    );
    let key = w.key();
    let added = w.scene.spawn(Transform::default());
    w.scene
        .set_model(added, w.scene.model(w.members[0]).cloned());
    w.r.live.sync(&w.scene, &mut w.r.server);
    assert_eq!(w.r.live.entries[&added].handle.key(), key);
    // An incompatible source pose rejects atomically, and unchanged intent does
    // not hot-loop new resource requests. Editing live intent permits recovery.
    let before = w.scene.to_document().unwrap();
    w.doc.nodes[0]
        .data
        .model_pose
        .set_local(
            "missing-model-node",
            glam::Mat4::IDENTITY.to_cols_array_2d(),
        )
        .unwrap();
    w.refresh();
    let error = w.settle(&mut sink, false);
    assert!(error.contains("pose"), "{error}");
    assert_eq!(w.scene.to_document().unwrap(), before);
    assert_eq!(w.key(), key);
    for _ in 0..10 {
        assert!(w.step(&mut sink, usize::MAX).is_none());
        assert_eq!(w.key(), key);
    }
    let mut repaired = engine_core::ModelPose::new();
    repaired
        .set_local(
            engine_core::ModelNodeSelector::SourceIndex(0),
            glam::Mat4::IDENTITY.to_cols_array_2d(),
        )
        .unwrap();
    w.scene
        .try_set_model_pose(w.members[0], repaired.clone())
        .unwrap();
    w.scene.try_set_model_pose(w.members[1], repaired).unwrap();
    w.settle(&mut sink, true);
    assert_eq!(w.health(0).current, 65);
    w.r.clear(&mut sink);
    assert_eq!(w.r.server.stats().cpu_bytes, 0);
}

#[test]
fn watched_material_rejection_keeps_working_keys_and_manual_reload_cancels_pending_watch() {
    let mut w = World::new(false, false);
    let mut sink = Sink::default();
    w.settle(&mut sink, true);
    w.f.materials();
    w.r.server
        .set_registry(AssetRegistry::scan(&w.f.root).unwrap());
    w.doc.nodes[0].data.material = Some("green.material.json".into());
    w.refresh();
    w.settle(&mut sink, true);
    let old = w.key();
    let material = w.r.live.material_handle(w.members[0]).unwrap().key();
    w.doc.nodes[0].data.material = Some("uv1.material.json".into());
    w.refresh();
    assert!(w.settle(&mut sink, false).contains("UV mask"));
    assert_eq!(w.key(), old);
    assert_eq!(
        w.r.live.material_handle(w.members[0]).unwrap().key(),
        material
    );
    w.doc.nodes[0].data.material = Some("uv0.material.json".into());
    w.refresh();
    for _ in 0..20 {
        assert!(w.step(&mut sink, 0).is_none());
        thread::sleep(Duration::from_millis(2));
    }
    let path = w.f.dir.join("manual.scene.json");
    save_scene(&path, &Fixture::scene("a.glb")).unwrap();
    w.r.begin_reload(w.f.root.clone(), path).unwrap();
    assert!(w.r.poll_watched(&w.scene).is_none());
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(Instant::now() < end);
        w.r.server.commit(Default::default(), &mut sink);
        match w.r.poll_reload() {
            Some(ReloadOutcome::Ready { scene, .. }) => {
                w.scene = scene;
                break;
            }
            Some(ReloadOutcome::Rejected(e)) => panic!("{e}"),
            None => thread::sleep(Duration::from_millis(2)),
        }
    }
    assert!(w.scene.prefab_assets().next().is_none());
    assert!(w.r.live.scoped_live);
    assert!(w.r.poll_watched(&w.scene).is_none());
    w.r.clear(&mut sink);
    assert_eq!(w.r.server.stats().cpu_bytes, 0);
}

#[cfg(feature = "resource-churn")]
fn variant(original: &[u8], color: [f32; 4], changed: bool) -> Vec<u8> {
    let len = u32::from_le_bytes(original[12..16].try_into().unwrap()) as usize;
    let mut doc: serde_json::Value = serde_json::from_slice(&original[20..20 + len]).unwrap();
    for material in doc["materials"].as_array_mut().unwrap() {
        material["pbrMetallicRoughness"]["baseColorFactor"] = serde_json::json!(color);
    }
    doc["nodes"][0]["name"] = serde_json::json!(if changed {
        "watch-candidate-root"
    } else {
        "watch-working-root"
    });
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
#[cfg(feature = "resource-churn")]
fn frame(w: &World, host: &mut engine_render::HeadlessAssetHost) -> Vec<u8> {
    let e = w.members[0];
    let material_override =
        w.r.live
            .material_handle(e)
            .and_then(|h| host.material_binding(h.key()));
    let pixels = host
        .capture(
            &[engine_render::RenderItem {
                model_index: w.r.live.index(e, &w.r.server, 0),
                material_override,
                pose: w.r.live.pose(e, &w.r.server),
                transform: glam::Mat4::IDENTITY.to_cols_array_2d(),
            }],
            &engine_render::Camera::new([0., 0., 4.], [0., 0., 0.]),
            128,
            128,
            true,
        )
        .unwrap();
    let stats = host.frame_stats();
    assert!(stats.draw_calls > 0 && !stats.truncated && !stats.allocation_failed);
    pixels
}
#[cfg(feature = "resource-churn")]
#[test]
#[ignore = "explicit actual native notifications, isolated GPU versions, latest-game rebase and supersession; no window/audio device"]
fn native_watched_publication_preserves_pixels_rejects_bad_sources_and_publishes_only_latest_game_state()
 {
    let mut w = World::new(true, true);
    let mut host = engine_render::HeadlessAssetHost::new().unwrap();
    let server = w.key_or_server();
    let baseline = host.stats(server);
    w.settle(&mut host, true);
    let old = w.key();
    let before = frame(&w, &mut host);
    fs::write(w.f.dir.join("working-before.rgba"), &before).unwrap();
    let original = fs::read(w.f.root.path().join("a.glb")).unwrap();
    fs::write(
        w.f.root.path().join("a.glb"),
        variant(&original, [0.2, 0.2, 1., 1.], true),
    )
    .unwrap();
    let error = w.settle(&mut host, false);
    assert!(error.contains("pose"), "{error}");
    assert_eq!(w.key(), old);
    let rejected = frame(&w, &mut host);
    assert_eq!(before, rejected);
    fs::write(w.f.dir.join("working-after-rejection.rgba"), &rejected).unwrap();
    let mut repaired = engine_core::ModelPose::new();
    repaired
        .set_local(
            "watch-candidate-root",
            glam::Mat4::IDENTITY.to_cols_array_2d(),
        )
        .unwrap();
    for member in w.members {
        w.scene
            .try_set_model_pose(member, repaired.clone())
            .unwrap();
    }
    w.scene
        .insert_component(
            w.members[0],
            Health {
                current: 65,
                maximum: 100,
            },
        )
        .unwrap();
    w.scene
        .insert_runtime_component(w.members[0], Transient(42, w.members[1]))
        .unwrap();
    w.settle(&mut host, true);
    assert_eq!(w.health(0).current, 65);
    assert_ne!(w.key(), old);
    let blue = frame(&w, &mut host);
    let changed = before
        .as_chunks::<4>()
        .0
        .iter()
        .zip(blue.as_chunks::<4>().0)
        .filter(|(a, b)| a != b)
        .count();
    assert!(changed > 100);
    fs::write(w.f.dir.join("candidate-blue.rgba"), &blue).unwrap();
    // Introduce a previously unused, damaged model. Its repair changes ONLY
    // mesh bytes: no definition, metadata, live reference or game intent edit.
    let blue_key = w.key();
    fs::write(w.f.root.path().join("b.glb"), b"damaged new model").unwrap();
    w.doc.nodes[0].data.model = Some("b.glb".into());
    w.write();
    assert!(w.settle(&mut host, false).contains("b.glb"));
    assert_eq!(w.key(), blue_key);
    assert_eq!(frame(&w, &mut host), blue);
    fs::write(
        w.f.root.path().join("b.glb"),
        variant(&original, [0.2, 0.2, 1., 1.], true),
    )
    .unwrap();
    w.settle(&mut host, true);
    assert_ne!(w.key(), blue_key);
    assert_eq!(frame(&w, &mut host), blue);
    let blue_key = w.key();
    w.doc.nodes[0].data.material = Some("uv1.material.json".into());
    w.write();
    assert!(w.settle(&mut host, false).contains("UV mask"));
    assert_eq!(w.key(), blue_key);
    assert_eq!(frame(&w, &mut host), blue);
    let prior =
        w.r.server
            .with_ready(&w.definition, |p| p.version())
            .unwrap();
    w.doc.nodes[0].data.material = Some("uv0.material.json".into());
    w.maximum(200);
    w.write();
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        assert!(Instant::now() < end);
        assert!(w.step(&mut host, 0).is_none());
        if w.r
            .server
            .with_ready(&w.definition, |p| p.version())
            .is_some_and(|v| v != prior)
            && w.r.server.stats().pending > 0
        {
            break;
        }
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(frame(&w, &mut host), blue);
    let superseded =
        w.r.server
            .with_ready(&w.definition, |p| p.version())
            .unwrap();
    fs::write(
        w.f.root.path().join("a.glb"),
        variant(&original, [0.2, 1., 0.2, 1.], true),
    )
    .unwrap();
    w.doc.nodes[0].data.model = Some("a.glb".into());
    w.doc.nodes[0].data.material = Some("green.material.json".into());
    w.doc.nodes[0].data.transform = Transform::default().with_translation([0.5, 0., 0.]);
    w.maximum(250);
    w.write();
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        assert!(Instant::now() < end);
        assert!(w.step(&mut host, 0).is_none());
        if w.r
            .server
            .with_ready(&w.definition, |p| p.version())
            .is_some_and(|v| v != superseded)
            && w.r.server.stats().pending > 0
        {
            break;
        }
        thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(w.key(), blue_key);
    let pending = frame(&w, &mut host);
    assert_eq!(pending, blue);
    fs::write(w.f.dir.join("working-during-stall.rgba"), &pending).unwrap();
    w.scene
        .insert_component(
            w.members[0],
            Health {
                current: 60,
                maximum: 100,
            },
        )
        .unwrap();
    w.scene
        .insert_runtime_component(w.members[0], Transient(99, w.members[1]))
        .unwrap();
    let external = w.scene.spawn(Transform::default());
    w.scene.set_parent(external, Some(w.members[0])).unwrap();
    w.settle(&mut host, true);
    assert_eq!(
        w.health(0),
        Health {
            current: 60,
            maximum: 250
        }
    );
    assert_eq!(
        w.health(1),
        Health {
            current: 100,
            maximum: 250
        }
    );
    assert_eq!(
        w.scene.component::<Transient>(w.members[0]),
        Some(&Transient(99, w.members[1]))
    );
    assert_eq!(w.scene.parent(external), Some(w.members[0]));
    assert_eq!(
        w.scene.local_transform(w.members[0]).unwrap().translation,
        [0.5, 0., 0.]
    );
    let green = frame(&w, &mut host);
    assert_ne!(green, blue);
    fs::write(w.f.dir.join("candidate-final.rgba"), &green).unwrap();
    let good_key = w.key();
    let good_document = w.scene.to_document().unwrap();
    fs::write(w.f.root.path().join("door.prefab.json"), b"damaged prefab").unwrap();
    let error = w.settle(&mut host, false);
    assert!(error.contains("prefab"));
    assert_eq!(w.key(), good_key);
    assert_eq!(w.scene.to_document().unwrap(), good_document);
    let failed = frame(&w, &mut host);
    assert_eq!(failed, green);
    fs::write(w.f.dir.join("working-after-source-failure.rgba"), &failed).unwrap();
    w.write();
    w.settle(&mut host, true);
    assert_eq!(
        w.health(0),
        Health {
            current: 60,
            maximum: 250
        }
    );
    assert_eq!(frame(&w, &mut host), green);
    let events = w.r.server.development_watch_stats().events;
    assert!(events > 0);
    w.r.clear(&mut host);
    host.wait().unwrap();
    let final_stats = host.stats(server);
    assert_eq!(final_stats.total_models, baseline.total_models);
    assert_eq!(final_stats.managed_models, 0);
    assert_eq!(final_stats.logical_gpu_bytes, 0);
    assert_eq!(w.r.server.stats().cpu_bytes, 0);
    fs::write(w.f.dir.join("acceptance.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"native_events":events,"new_asset_byte_only_repair_verified":true,"same_id_bad_pose_pixels_exact":true,"bad_uv_pixels_exact":true,"stalled_pixels_exact":true,"bad_source_pixels_exact":true,"candidate_changed_pixels":changed,"superseded_maximum":200,"published_maximum":250,"latest_current":60,"runtime_ticks":99,"surviving_handles_and_external_child":true,"width":128,"height":128,"managed_cpu_bytes_after_clear":0,"managed_gpu_bytes_after_clear":0,"managed_models_after_clear":0,"native_window_created":false,"physical_device_opened":false})).unwrap()).unwrap();
    println!("WATCHED_WORLD_ACCEPTANCE {}", w.f.dir.display());
}
#[cfg(feature = "resource-churn")]
impl World {
    fn key_or_server(&mut self) -> u64 {
        self.r.live.sync(&self.scene, &mut self.r.server);
        self.key().server_id()
    }
}
#[cfg(feature = "resource-churn")]
#[test]
#[ignore = "actual initial missing-prefab markers, healthy sibling updates and native watched repair; no window/audio device"]
fn native_initial_missing_prefabs_preserve_intent_draw_markers_and_restore_without_reset() {
    let mut w = World::new(true, true);
    let schema = w.scene.component_registry().clone();
    let mut healthy = w.doc.clone();
    healthy.id = "00000000000000000000000000000018".parse().unwrap();
    fs::write(
        w.f.root.path().join("healthy.prefab.json"),
        serde_json::to_vec(&healthy).unwrap(),
    )
    .unwrap();
    fs::write(
        w.f.root.path().join("healthy.prefab.json.meta"),
        serde_json::to_vec(&serde_json::json!({"id":healthy.id,"importer":"prefab","settings":{}}))
            .unwrap(),
    )
    .unwrap();
    let mut library = PrefabLibrary::new(schema.clone());
    library.insert(&healthy).unwrap();
    let healthy_root = w
        .scene
        .instantiate_prefab(
            &library.prepare(healthy.id).unwrap(),
            Transform::default().with_translation([-2., 0., 0.]),
            None,
        )
        .unwrap();
    w.scene
        .insert_component(
            w.members[0],
            Health {
                current: 65,
                maximum: 100,
            },
        )
        .unwrap();
    let external = w
        .scene
        .spawn(Transform::default().with_translation([0., 1., 0.]));
    w.scene.set_parent(external, Some(w.members[0])).unwrap();
    let external_id = w.scene.persistent_id(external).unwrap();
    let roots = w.roots.map(|e| w.scene.persistent_id(e).unwrap());
    let healthy_id = w.scene.persistent_id(healthy_root).unwrap();
    let original = w.scene.to_document().unwrap();
    let path = w.f.dir.join("initial.scene.json");
    save_scene(&path, &w.scene).unwrap();
    fs::write(
        w.f.root.path().join("world.scene.json"),
        fs::read(&path).unwrap(),
    )
    .unwrap();
    create_metadata(&w.f.root, &["world.scene.json".into()]).unwrap();
    fs::remove_file(w.f.root.path().join("door.prefab.json")).unwrap();
    fs::remove_file(w.f.root.path().join("door.prefab.json.meta")).unwrap();
    let registry = AssetRegistry::scan(&w.f.root).unwrap();
    assert!(load_scene_file_from_asset_root(&w.f.root, &registry, &path, schema.clone()).is_err());
    let mut config = crate::AppConfig::new("Missing prefab startup")
        .with_scene_path(&path)
        .with_component_registry(schema.clone());
    w.scene = crate::live_runtime::initial_scene(&mut config, &w.f.root, &registry).unwrap();
    assert_eq!(w.scene.unavailable_prefabs().count(), 2);
    assert_eq!(w.scene.to_document().unwrap(), original);
    let from_root = load_scene_from_root_view(
        &w.f.root,
        Some(&registry),
        std::path::Path::new("world.scene.json"),
        schema.clone(),
        true,
    )
    .unwrap();
    assert_eq!(from_root.to_document().unwrap(), original);
    assert!(
        load_scene_from_root_view(
            &w.f.root,
            Some(&registry),
            std::path::Path::new("world.scene.json"),
            schema.clone(),
            false
        )
        .is_err()
    );
    let captured = w.f.root.pin_for_replay(Default::default()).unwrap();
    let captured_registry = AssetRegistry::scan_legacy(captured.root()).unwrap();
    let captured_scene = load_initial_scene_file_from_asset_root(
        captured.root(),
        &captured_registry,
        &path,
        schema.clone(),
    )
    .unwrap();
    assert_eq!(captured_scene.to_document().unwrap(), original);
    assert!(
        load_initial_scene_file_from_asset_root(
            captured.root(),
            &captured_registry,
            &path,
            Arc::default()
        )
        .is_err()
    );
    let captured_runtime = RuntimeAssets::new(
        captured.root().clone(),
        captured_registry,
        AssetServerConfig {
            development_watch: Some(Default::default()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!captured_runtime.watched.enabled);
    drop(captured_runtime);
    #[cfg(feature = "asset-tools")]
    {
        let source = w.f.dir.join("pak-source");
        fs::create_dir(&source).unwrap();
        for name in [
            "a.glb",
            "a.glb.meta",
            "healthy.prefab.json",
            "healthy.prefab.json.meta",
        ] {
            fs::copy(w.f.root.path().join(name), source.join(name)).unwrap();
        }
        fs::copy(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/budgets.toml"),
            source.join("budgets.toml"),
        )
        .unwrap();
        let root = AssetRoot::discover(Some(&source)).unwrap();
        let registry = AssetRegistry::scan(&root).unwrap();
        let mut output = std::io::Cursor::new(Vec::new());
        engine_assets::pack_builder::build_pack_with_registry(
            &root,
            &registry,
            &w.f.dir.join("pack-cache"),
            &Default::default(),
            schema.clone(),
            &mut output,
        )
        .unwrap();
        let pak = w.f.dir.join("healthy-only.pak");
        fs::write(&pak, output.into_inner()).unwrap();
        let offline = w.f.dir.join("pak-source-offline");
        assert_eq!(root.path().parent(), Some(w.f.dir.as_path()));
        assert_eq!(offline.parent(), Some(w.f.dir.as_path()));
        fs::rename(root.path(), &offline).unwrap();
        let root = AssetRoot::discover(Some(&pak)).unwrap();
        let registry = AssetRegistry::scan(&root).unwrap();
        let scene =
            load_initial_scene_file_from_asset_root(&root, &registry, &path, schema.clone())
                .unwrap();
        assert_eq!(scene.to_document().unwrap(), original);
        assert!(load_scene_file_from_asset_root(&root, &registry, &path, schema.clone()).is_err());
        let runtime = RuntimeAssets::new(
            root,
            registry,
            AssetServerConfig {
                development_watch: Some(Default::default()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(!runtime.watched.enabled);
        drop(runtime);
    }
    w.roots = roots.map(|id| w.scene.find_persistent(id).unwrap());
    let healthy_root = w.scene.find_persistent(healthy_id).unwrap();
    let external = w.scene.find_persistent(external_id).unwrap();
    assert!(w.scene.deferred_prefab_parent(external).is_some());
    w.r = RuntimeAssets::new(
        w.f.root.clone(),
        registry,
        AssetServerConfig {
            cache_bytes: 0,
            cache_entries: 0,
            development_cook_cache: Some(w.f.dir.join("recovery-cache")),
            development_watch: Some(engine_assets::DevelopmentWatchConfig {
                debounce: Duration::from_millis(40),
                max_delay: Duration::from_millis(200),
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .unwrap();
    let mut host = engine_render::HeadlessAssetHost::new().unwrap();
    w.r.live.sync(&w.scene, &mut w.r.server);
    let server =
        w.r.live
            .entries
            .values()
            .next()
            .unwrap()
            .handle
            .key()
            .server_id();
    let baseline = host.stats(server);
    w.settle(&mut host, true);
    assert_eq!(w.scene.unavailable_prefabs().count(), 2);
    assert!(
        crate::AssetView::read(&w.r.live, &w.r.server)
            .scene_ready(&w.scene)
            .unwrap_err()
            .contains("prefab")
    );
    fn draw(w: &World, host: &mut engine_render::HeadlessAssetHost, markers: bool) -> Vec<u8> {
        let simulation = crate::Simulation::from_scene(w.scene.clone(), None);
        let models = simulation.model_transforms();
        let items = models
            .iter()
            .filter(|item| markers || w.scene.prefab_unavailable(item.entity).is_none())
            .map(|item| engine_render::RenderItem {
                model_index: w.r.live.index(item.entity, &w.r.server, 0),
                material_override: None,
                pose: w.r.live.pose(item.entity, &w.r.server),
                transform: item.transform,
            })
            .collect::<Vec<_>>();
        let pixels = host
            .capture(
                &items,
                &engine_render::Camera::new([0., 0., 6.], [0., 0., 0.]),
                256,
                128,
                true,
            )
            .unwrap();
        assert!(
            host.frame_stats().draw_calls > 0
                && !host.frame_stats().truncated
                && !host.frame_stats().allocation_failed
        );
        pixels
    }
    let markers = draw(&w, &mut host, true);
    let healthy_only = draw(&w, &mut host, false);
    let changed = markers
        .as_chunks::<4>()
        .0
        .iter()
        .zip(healthy_only.as_chunks::<4>().0)
        .filter(|(a, b)| a != b)
        .count();
    assert!(changed > 100);
    fs::write(w.f.dir.join("initial-markers.rgba"), &markers).unwrap();
    fs::write(w.f.dir.join("healthy-only.rgba"), &healthy_only).unwrap();
    w.scene
        .insert_runtime_component(w.roots[0], Transient(42, w.roots[1]))
        .unwrap();
    w.scene.set_local_transform(
        w.roots[0],
        Transform::default().with_translation([0.25, 0., 0.]),
    );
    healthy.nodes[0].data.components[0] = serde_json::from_value(
        serde_json::json!({"type_name":Health::TYPE_NAME,"value":{"current":100,"maximum":180}}),
    )
    .unwrap();
    fs::write(
        w.f.root.path().join("healthy.prefab.json"),
        serde_json::to_vec(&healthy).unwrap(),
    )
    .unwrap();
    let end = Instant::now() + Duration::from_secs(15);
    loop {
        assert!(Instant::now() < end);
        match w.step(&mut host, usize::MAX) {
            Some(WatchedOutcome::Ready(scene)) => w.scene = scene,
            Some(WatchedOutcome::Rejected(e)) => panic!("{e}"),
            None => thread::sleep(Duration::from_millis(2)),
        }
        let member = w
            .scene
            .prefab_member(healthy_root, "nodes/door")
            .unwrap()
            .resolved(&w.scene)
            .unwrap();
        if w.scene.component::<Health>(member).unwrap().maximum == 180 {
            break;
        }
    }
    assert_eq!(w.scene.unavailable_prefabs().count(), 2);
    let before_repair = w.scene.to_document().unwrap();
    assert_eq!(before_repair.prefabs[0], original.prefabs[0]);
    assert_eq!(w.scene.find_persistent(external_id), Some(external));
    w.maximum(250);
    w.write();
    fs::write(
        w.f.root.path().join("door.prefab.json.meta"),
        serde_json::to_vec(&serde_json::json!({"id":w.doc.id,"importer":"prefab","settings":{}}))
            .unwrap(),
    )
    .unwrap();
    let end = Instant::now() + Duration::from_secs(15);
    while w.scene.unavailable_prefabs().next().is_some() {
        assert!(Instant::now() < end, "missing source was not repaired");
        match w.step(&mut host, usize::MAX) {
            Some(WatchedOutcome::Ready(scene)) => w.scene = scene,
            Some(WatchedOutcome::Rejected(e)) => panic!("{e}"),
            None => thread::sleep(Duration::from_millis(2)),
        }
    }
    w.members = w.roots.map(|root| {
        w.scene
            .prefab_member(root, "nodes/door")
            .unwrap()
            .resolved(&w.scene)
            .unwrap()
    });
    assert_eq!(
        w.health(0),
        Health {
            current: 65,
            maximum: 250
        }
    );
    assert_eq!(
        w.health(1),
        Health {
            current: 100,
            maximum: 250
        }
    );
    assert_eq!(w.scene.find_persistent(roots[0]), Some(w.roots[0]));
    assert_eq!(
        w.scene.component::<Transient>(w.roots[0]),
        Some(&Transient(42, w.roots[1]))
    );
    assert_eq!(w.scene.parent(external), Some(w.members[0]));
    assert_eq!(
        w.scene.local_transform(w.roots[0]).unwrap().translation,
        [0.25, 0., 0.]
    );
    assert!(
        crate::AssetView::read(&w.r.live, &w.r.server)
            .scene_ready(&w.scene)
            .unwrap()
    );
    let final_frame = draw(&w, &mut host, true);
    assert_ne!(markers, final_frame);
    fs::write(w.f.dir.join("repaired.rgba"), &final_frame).unwrap();
    let save = w.f.dir.join("repaired.scene.json");
    save_scene(&save, &w.scene).unwrap();
    let fresh_registry = AssetRegistry::scan(&w.f.root).unwrap();
    let restored =
        load_scene_file_from_asset_root(&w.f.root, &fresh_registry, &save, schema).unwrap();
    assert_eq!(
        restored.to_document().unwrap(),
        w.scene.to_document().unwrap()
    );
    fs::write(w.f.root.path().join("door.prefab.json"), b"bad replacement").unwrap();
    assert!(w.settle(&mut host, false).contains("prefab"));
    assert_eq!(w.scene.unavailable_prefabs().count(), 0);
    let rejected = draw(&w, &mut host, true);
    assert_eq!(rejected, final_frame);
    fs::write(w.f.dir.join("after-rejection.rgba"), &rejected).unwrap();
    let events = w.r.server.development_watch_stats().events;
    assert!(events > 0);
    w.r.clear(&mut host);
    host.wait().unwrap();
    let final_stats = host.stats(server);
    assert_eq!(final_stats.total_models, baseline.total_models);
    assert_eq!(final_stats.managed_models, 0);
    assert_eq!(final_stats.logical_gpu_bytes, 0);
    assert_eq!(w.r.server.stats().cpu_bytes, 0);
    fs::write(w.f.dir.join("missing-acceptance.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"native_events":events,"captured_root_verified":true,"packed_root_verified":cfg!(feature="asset-tools"),"initial_placeholders":2,"placeholder_changed_pixels":changed,"healthy_sibling_updated_while_missing":true,"root_and_external_handles_preserved":true,"saved_diff_roundtrip":true,"latest_current":65,"repaired_maximum":250,"runtime_ticks":42,"saved_root_x":0.25,"repaired_snapshot_restart":true,"resolved_rejection_pixels_exact":true,"managed_models_after_clear":0,"managed_gpu_bytes_after_clear":0,"managed_cpu_bytes_after_clear":0,"width":256,"height":128,"native_window_created":false,"physical_device_opened":false})).unwrap()).unwrap();
    println!("MISSING_PREFAB_ACCEPTANCE {}", w.f.dir.display());
}
