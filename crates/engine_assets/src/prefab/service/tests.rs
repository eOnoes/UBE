use super::*;
use crate::{
    AssetId, AssetPayload, AssetRequest, AssetServerConfig, AssetState, AssetUploader,
    CommitBudget, Handle, ReloadState, ResidentAsset, UploadAllowance, UploadStep,
};
use engine_scene::{Component, ComponentInspection};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    fs,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Health(u32);
impl Component for Health {
    const TYPE_NAME: &'static str = "test.prefab.asset.health";
}
fn schema() -> Arc<ComponentRegistry> {
    let mut schema = ComponentRegistry::new();
    schema
        .register_serde::<Health>(ComponentInspection::default(), |value| {
            if value.0 <= 200 {
                Ok(())
            } else {
                Err("health exceeds200".into())
            }
        })
        .unwrap();
    Arc::new(schema)
}
struct Fixture {
    dir: PathBuf,
    root: AssetRoot,
}
impl Fixture {
    fn new() -> Self {
        let base = crate::test_artifacts("phase-4");
        let dir = base.join(format!("prefab-service-{}", AssetId::random().unwrap()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("source")).unwrap();
        let root = AssetRoot::discover(Some(&dir.join("source"))).unwrap();
        let f = Self { dir, root };
        f.write("root.prefab.json",json!({"version":1,"id":id(17),"nodes":[{"key":"wall","parent":null,"data":{}}],"mounts":[{"key":"entry","asset":id(18),"parent":"wall"}]}));
        f.leaf(100);
        f.meta("root.prefab.json", 17, "prefab");
        f.meta("leaf.prefab.json", 18, "prefab");
        f
    }
    fn write(&self, path: &str, value: serde_json::Value) {
        fs::write(
            self.root.path().join(path),
            serde_json::to_vec(&value).unwrap(),
        )
        .unwrap();
    }
    fn meta(&self, path: &str, asset: u32, importer: &str) {
        self.write(
            &format!("{path}.meta"),
            json!({"id":id(asset),"importer":importer,"settings":{}}),
        );
    }
    fn leaf(&self, value: u32) {
        self.write("leaf.prefab.json",json!({"version":1,"id":id(18),"nodes":[{"key":"door","parent":null,"data":{"components":[{"type_name":Health::TYPE_NAME,"value":value}]}}]}));
    }
    fn server(&self, config: AssetServerConfig) -> AssetServer {
        let mut s = AssetServer::new(
            self.root.clone(),
            AssetRegistry::scan(&self.root).unwrap(),
            config,
        )
        .unwrap();
        s.register_prefab_loader(schema());
        s
    }
}
fn id(n: u32) -> AssetId {
    format!("{n:032x}").parse().unwrap()
}
#[derive(Default)]
struct Cpu {
    steps: usize,
}
impl AssetUploader for Cpu {
    fn step(
        &mut self,
        _: crate::AssetKey,
        payload: &AssetPayload,
        _: UploadAllowance,
    ) -> Result<UploadStep, String> {
        assert!(payload.downcast_ref::<PrefabAsset>().is_some());
        assert_eq!(payload.upload_bytes, 0);
        self.steps += 1;
        Ok(UploadStep {
            bytes: 0,
            reused_bytes: 0,
            pending_gpu_bytes: 0,
            ready: Some(ResidentAsset {
                token: 0,
                gpu_bytes: 0,
            }),
        })
    }
    fn discard(&mut self, _: crate::AssetKey, _: Option<ResidentAsset>) {}
}
fn until(s: &mut AssetServer, b: &mut Cpu, done: impl Fn(&AssetServer) -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !done(s) {
        assert!(
            Instant::now() < end,
            "prefab service did not settle: {:?}",
            s.stats()
        );
        s.commit(
            CommitBudget {
                bytes: 0,
                time: Duration::from_millis(20),
            },
            b,
        );
        thread::sleep(Duration::from_millis(2));
    }
}
fn health(s: &AssetServer, h: &Handle<PrefabAsset>) -> Option<u32> {
    s.with_ready(h, |p| {
        p.blueprint()
            .node("mounts/entry/nodes/door")
            .unwrap()
            .data()
            .components[0]
            .value
            .as_u64()
            .unwrap() as u32
    })
}

#[test]
fn prefab_payload_uses_schema_worker_shared_identity_version_and_last_good_replacement() {
    let f = Fixture::new();
    let mut s = f.server(Default::default());
    let mut b = Cpu::default();
    let h = s.load::<PrefabAsset>("root.prefab.json");
    let alias = s.load::<PrefabAsset>(AssetRequest::Id {
        id: id(17),
        path_hint: "stale.prefab.json".into(),
    });
    assert_eq!(h, alias);
    until(&mut s, &mut b, |s| health(s, &h) == Some(100));
    assert_ne!(s.decode_thread(&h), Some(thread::current().id()));
    assert!(s.stats().cpu_bytes > 0);
    assert_eq!(s.stats().gpu_bytes, 0);
    let old = s.with_ready(&h, |p| p.version()).unwrap();
    let key = h.key();
    let blueprint = s.with_ready(&h, |p| p.shared_blueprint()).unwrap();
    assert_eq!(blueprint.nodes().len(), 3);
    f.leaf(75);
    s.reload(&h).unwrap();
    until(&mut s, &mut b, |s| health(s, &h) == Some(75));
    assert_eq!(h.key(), key);
    let current = s.with_ready(&h, |p| p.version()).unwrap();
    assert_ne!(current, old);
    assert_eq!(
        blueprint
            .node("mounts/entry/nodes/door")
            .unwrap()
            .data()
            .components[0]
            .value,
        json!(100)
    );
    fs::write(f.root.path().join("leaf.prefab.json"), b"damaged").unwrap();
    s.reload(&h).unwrap();
    until(&mut s, &mut b, |s| {
        matches!(s.reload_state(&h), Some(ReloadState::Failed(_)))
    });
    assert_eq!(health(&s, &h), Some(75));
    assert_eq!(s.with_ready(&h, |p| p.version()), Some(current));
    f.leaf(75);
    s.reload(&h).unwrap();
    until(&mut s, &mut b, |s| {
        s.reload_state(&h) == Some(ReloadState::Applied)
    });
    assert_eq!(s.with_ready(&h, |p| p.version()), Some(current));
    s.clear(&mut b);
    assert_eq!(s.stats().cpu_bytes, 0);
    assert_eq!(s.stats().gpu_bytes, 0);
    println!("PREFAB_SERVICE_ACCEPTANCE {}", f.dir.display());
}

#[test]
fn prefab_payload_rejects_unknown_schema_wrong_kind_missing_dependencies_and_byte_admission() {
    let f = Fixture::new();
    let mut s = f.server(Default::default());
    s.register_prefab_loader(Arc::default());
    let mut b = Cpu::default();
    let h = s.load::<PrefabAsset>("root.prefab.json");
    until(&mut s, &mut b, |s| {
        matches!(s.state(&h), Some(AssetState::Failed(_)))
    });
    assert!(matches!(s.state(&h),Some(AssetState::Failed(e)) if e.contains(Health::TYPE_NAME)));
    assert_eq!(b.steps, 0);
    let mut small = f.server(AssetServerConfig {
        max_decoded_bytes: 128,
        ..Default::default()
    });
    let h = small.load::<PrefabAsset>("root.prefab.json");
    until(&mut small, &mut b, |s| {
        matches!(s.state(&h), Some(AssetState::Failed(_)))
    });
    assert!(matches!(small.state(&h),Some(AssetState::Failed(e)) if e.contains("byte")));
    assert_eq!(b.steps, 0);
    f.write("wrong.scene.json", json!({}));
    f.meta("wrong.scene.json", 20, "scene");
    let mut wrong = f.server(Default::default());
    let h = wrong.load::<PrefabAsset>("wrong.scene.json");
    until(&mut wrong, &mut b, |s| {
        matches!(s.state(&h), Some(AssetState::Failed(_)))
    });
    assert!(
        matches!(wrong.state(&h),Some(AssetState::Failed(e)) if e.contains("requires a prefab"))
    );
    f.meta("root.prefab.json", 17, "prefab");
    f.meta("leaf.prefab.json", 19, "prefab");
    let mut missing = f.server(Default::default());
    let h = missing.load::<PrefabAsset>("root.prefab.json");
    until(&mut missing, &mut b, |s| {
        matches!(s.state(&h), Some(AssetState::Failed(_)))
    });
    assert!(
        matches!(missing.state(&h),Some(AssetState::Failed(e)) if e.contains("missing prefab dependency"))
    );
}

#[cfg(feature = "development-watch")]
#[test]
fn native_nested_definition_and_metadata_events_replace_or_recover_the_same_prefab_handle() {
    let f = Fixture::new();
    fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/models/BoxTextured.glb"),
        f.root.path().join("prop.glb"),
    )
    .unwrap();
    f.meta("prop.glb", 20, "gltf");
    let mut leaf: serde_json::Value =
        serde_json::from_slice(&fs::read(f.root.path().join("leaf.prefab.json")).unwrap()).unwrap();
    leaf["nodes"][0]["data"]["model"] = json!("prop.glb");
    f.write("leaf.prefab.json", leaf);
    let mut s = f.server(AssetServerConfig {
        development_cook_cache: Some(f.dir.join("cache")),
        development_watch: Some(crate::DevelopmentWatchConfig {
            debounce: Duration::from_millis(40),
            max_delay: Duration::from_millis(200),
            ..Default::default()
        }),
        ..Default::default()
    });
    let mut b = Cpu::default();
    let h = s.load::<PrefabAsset>("root.prefab.json");
    until(&mut s, &mut b, |s| health(s, &h) == Some(100));
    let key = h.key();
    let initial = s.with_ready(&h, |p| p.version()).unwrap();
    f.write(
        "prop.glb.meta",
        json!({"id":id(20),"importer":"gltf","settings":{"fixture_revision":2}}),
    );
    until(&mut s, &mut b, |s| {
        s.with_ready(&h, |p| p.version()) != Some(initial)
    });
    assert_eq!(health(&s, &h), Some(100));
    f.leaf(60);
    until(&mut s, &mut b, |s| health(s, &h) == Some(60));
    assert_eq!(h.key(), key);
    assert_ne!(s.with_ready(&h, |p| p.version()), Some(initial));
    let good = s.with_ready(&h, |p| p.version()).unwrap();
    f.meta("leaf.prefab.json", 18, "scene");
    until(&mut s, &mut b, |s| s.development_watch_error().is_some());
    assert_eq!(health(&s, &h), Some(60));
    assert_eq!(s.with_ready(&h, |p| p.version()), Some(good));
    f.meta("leaf.prefab.json", 18, "prefab");
    f.leaf(55);
    until(&mut s, &mut b, |s| health(s, &h) == Some(55));
    assert!(s.development_watch_stats().reloads >= 2);
    assert_eq!(h.key(), key);
    fs::write(f.root.path().join("leaf.prefab.json"), b"damaged").unwrap();
    until(&mut s, &mut b, |s| {
        matches!(s.reload_state(&h), Some(ReloadState::Failed(_)))
    });
    assert_eq!(health(&s, &h), Some(55));
    f.leaf(50);
    until(&mut s, &mut b, |s| health(s, &h) == Some(50));
    assert!(s.development_watch_error().is_none());
    println!("PREFAB_NATIVE_WATCH_ACCEPTANCE {}", f.dir.display());
}

#[test]
fn prefab_versions_follow_selected_surface_metadata_without_decoding_surface_bytes() {
    let f = Fixture::new();
    fs::write(
        f.root.path().join("prop.glb"),
        b"surface decoding belongs to its own lease",
    )
    .unwrap();
    f.meta("prop.glb", 20, "gltf");
    let mut leaf: serde_json::Value =
        serde_json::from_slice(&fs::read(f.root.path().join("leaf.prefab.json")).unwrap()).unwrap();
    leaf["nodes"][0]["data"]["model"] = json!("stale.glb");
    leaf["nodes"][0]["data"]["model_id"] = json!(id(20));
    f.write("leaf.prefab.json", leaf);
    let mut s = f.server(Default::default());
    let mut b = Cpu::default();
    let h = s.load::<PrefabAsset>("root.prefab.json");
    until(&mut s, &mut b, |s| health(s, &h) == Some(100));
    let old = s.with_ready(&h, |p| p.version()).unwrap();
    fs::write(
        f.root.path().join("prop.glb"),
        b"changed mesh content is separately versioned",
    )
    .unwrap();
    s.reload(&h).unwrap();
    until(&mut s, &mut b, |s| {
        s.reload_state(&h) == Some(ReloadState::Applied)
    });
    assert_eq!(s.with_ready(&h, |p| p.version()), Some(old));
    fs::rename(
        f.root.path().join("prop.glb"),
        f.root.path().join("renamed.glb"),
    )
    .unwrap();
    fs::rename(
        f.root.path().join("prop.glb.meta"),
        f.root.path().join("renamed.glb.meta"),
    )
    .unwrap();
    s.set_registry(AssetRegistry::scan(&f.root).unwrap());
    s.reload(&h).unwrap();
    until(&mut s, &mut b, |s| {
        s.reload_state(&h) == Some(ReloadState::Applied)
    });
    assert_ne!(s.with_ready(&h, |p| p.version()), Some(old));
    assert_eq!(health(&s, &h), Some(100));
}

#[cfg(all(feature = "asset-check", feature = "pack-build"))]
#[test]
fn prefab_service_serves_captured_and_source_free_packed_definitions_with_the_game_schema() {
    let f = Fixture::new();
    f.leaf(75);
    let serve = |root: AssetRoot| {
        let mut s = AssetServer::new(
            root.clone(),
            AssetRegistry::scan(&root).unwrap(),
            Default::default(),
        )
        .unwrap();
        s.register_prefab_loader(schema());
        let h = s.load::<PrefabAsset>("root.prefab.json");
        let mut b = Cpu::default();
        until(&mut s, &mut b, |s| health(s, &h) == Some(75));
        let version = s.with_ready(&h, |p| p.version()).unwrap();
        assert_eq!(s.stats().gpu_bytes, 0);
        s.clear(&mut b);
        version
    };
    let original = serve(f.root.clone());
    #[cfg(windows)]
    {
        let captured = f.root.pin_for_replay(Default::default()).unwrap();
        assert_eq!(serve(captured.root().clone()), original);
    }
    fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/budgets.toml"),
        f.root.path().join("budgets.toml"),
    )
    .unwrap();
    let mut bytes = std::io::Cursor::new(Vec::new());
    crate::pack_builder::build_pack_with_registry(
        &f.root,
        &AssetRegistry::scan(&f.root).unwrap(),
        &f.dir.join("cache"),
        &Default::default(),
        schema(),
        &mut bytes,
    )
    .unwrap();
    let pack = f.dir.join("assets.pak");
    fs::write(&pack, bytes.into_inner()).unwrap();
    assert_eq!(
        f.root.path().canonicalize().unwrap().parent(),
        Some(f.dir.as_path())
    );
    let offline = f.dir.join("source-offline");
    assert!(!offline.exists());
    fs::rename(f.root.path(), &offline).unwrap();
    fs::write(
        offline.join("leaf.prefab.json"),
        b"damaged source must not be read",
    )
    .unwrap();
    let packed = AssetRoot::discover(Some(&pack)).unwrap();
    assert_eq!(
        crate::pack_builder::check_pack_with_registry(&packed, schema()).unwrap(),
        2
    );
    serve(packed);
    println!("PREFAB_SERVICE_PACK_ACCEPTANCE {}", f.dir.display());
}
