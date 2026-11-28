use super::*;
use crate::{
    AssetKey, AssetPayload, AssetRegistry, AssetRoot, AssetServer, AssetServerConfig, AssetState,
    AssetUploader, Handle, MaterialAsset, ResidentAsset, StaticModel, TextureAsset,
    UploadAllowance, UploadStep,
};
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
struct Fixture {
    directory: PathBuf,
    root: PathBuf,
    cache: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let parent = crate::test_artifacts("");
        let directory = parent.join(format!(
            "runtime-cook-test-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&directory).unwrap();
        let root = directory.join("assets");
        fs::create_dir(&root).unwrap();
        let cache = directory.join("cache");
        let f = Self {
            directory,
            root,
            cache,
        };
        f.png(90);
        fs::write(
            f.root.join("model.glb"),
            include_bytes!("../../../assets/models/BoxTextured.glb"),
        )
        .unwrap();
        fs::write(
            f.root.join("sound.wav"),
            include_bytes!("../../../assets/audio/footstep.wav"),
        )
        .unwrap();
        fs::write(
            f.root.join("surface.material.json"),
            br#"{"version":1,"base_color_texture":{"asset":{"path":"image.png"}}}"#,
        )
        .unwrap();
        crate::create_metadata(&f.asset_root(), &[]).unwrap();
        f.image_options(serde_json::json!({"format":"rgba8"}));
        let id = f.registry().metadata("image.png").unwrap().unwrap().id;
        fs::write(f.root.join("surface.material.json"),serde_json::to_vec(&serde_json::json!({"version":1,"base_color_texture":{"asset":{"id":id,"path":"stale.png"}}})).unwrap()).unwrap();
        f
    }
    fn png(&self, value: u8) {
        image::ImageBuffer::from_fn(8, 8, |x, y| {
            image::Rgba([value, x as u8 * 30, y as u8 * 30, 255u8])
        })
        .save(self.root.join("image.png"))
        .unwrap();
    }
    fn image_options(&self, options: serde_json::Value) {
        let p = self.root.join("image.png.meta");
        let mut d: serde_json::Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
        d["settings"] = serde_json::json!({"cook":options});
        fs::write(p, serde_json::to_vec(&d).unwrap()).unwrap();
    }
    fn asset_root(&self) -> AssetRoot {
        AssetRoot::discover(Some(&self.root)).unwrap()
    }
    fn registry(&self) -> AssetRegistry {
        AssetRegistry::scan(&self.asset_root()).unwrap()
    }
    fn server(&self, enabled: bool, limit: usize) -> AssetServer {
        let mut s = AssetServer::new(
            self.asset_root(),
            self.registry(),
            AssetServerConfig {
                development_cook_cache: enabled.then(|| self.cache.clone()),
                cache_bytes: 0,
                max_decoded_bytes: limit,
                ..Default::default()
            },
        )
        .unwrap();
        s.register_loader::<engine_audio::AudioClip>(move |c| {
            let clip = if let Some(b) = c.cooked_bytes(CookAssetKind::Audio, limit)? {
                engine_audio::AudioClip::decode_bytes_limited(&b, c.path.as_str(), limit)
            } else {
                engine_audio::AudioClip::load_limited(
                    c.root.resolve(c.path.as_str()).map_err(|e| e.to_string())?,
                    limit,
                )
            }
            .map_err(|e| e.to_string())?;
            let size = clip.retained_bytes();
            Ok(crate::Decoded::new(clip, size, 0))
        });
        s
    }
    fn objects(&self) -> Vec<PathBuf> {
        if !self.cache.exists() {
            return Vec::new();
        }
        let mut paths = fs::read_dir(&self.cache)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "ubec"))
            .collect::<Vec<_>>();
        paths.sort();
        paths
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let parent = crate::test_artifacts("");
        let path = self.directory.canonicalize().unwrap();
        assert_eq!(path.parent(), Some(parent.as_path()));
        assert!(
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("runtime-cook-test-")
        );
        fs::remove_dir_all(path).unwrap();
    }
}
struct Sink;
impl AssetUploader for Sink {
    fn step(
        &mut self,
        _: AssetKey,
        p: &AssetPayload,
        a: UploadAllowance,
    ) -> Result<UploadStep, String> {
        assert!(a.bytes >= p.upload_bytes);
        Ok(UploadStep {
            bytes: p.upload_bytes,
            reused_bytes: 0,
            pending_gpu_bytes: 0,
            ready: Some(ResidentAsset {
                token: 0,
                gpu_bytes: 0,
            }),
        })
    }
    fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {}
}
fn finish(s: &mut AssetServer) {
    let until = Instant::now() + Duration::from_secs(8);
    while s.stats().pending > 0 {
        assert!(Instant::now() < until);
        s.commit(Default::default(), &mut Sink);
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn ready<T>(s: &AssetServer, h: &Handle<T>) {
    assert_eq!(s.state(h), Some(AssetState::Ready));
    assert_ne!(s.decode_thread(h), Some(std::thread::current().id()));
}
fn image_load(f: &Fixture) -> DevelopmentCookStats {
    let mut s = f.server(true, 16 * 1024 * 1024);
    let h = s.load::<TextureAsset>("image.png");
    finish(&mut s);
    ready(&s, &h);
    s.development_cook_stats()
}
#[test]
fn cold_and_new_server_warm_typed_workers_retain_source_identity_sharing_and_cleanup() {
    let f = Fixture::new();
    let mut first_model = None;
    for warm in [false, true] {
        let mut s = f.server(true, 16 * 1024 * 1024);
        let m = s.load::<StaticModel>("model.glb");
        let t = s.load::<TextureAsset>("image.png");
        let a = s.load::<engine_audio::AudioClip>("sound.wav");
        let mat = s.load::<MaterialAsset>("surface.material.json");
        let alias = s.load::<TextureAsset>(crate::AssetRequest::Id {
            id: f.registry().metadata("image.png").unwrap().unwrap().id,
            path_hint: "stale.png".into(),
        });
        assert_eq!(t, alias);
        finish(&mut s);
        ready(&s, &m);
        ready(&s, &t);
        ready(&s, &a);
        ready(&s, &mat);
        let model = s.with_ready(&m, Clone::clone).unwrap();
        if let Some(previous) = &first_model {
            assert_eq!(&model, previous);
        } else {
            first_model = Some(model);
        }
        assert_eq!(
            s.with_ready(&a, engine_audio::AudioClip::frames),
            Some(5292)
        );
        let texture = s
            .with_ready(&t, |v| Arc::as_ptr(&v.image) as usize)
            .unwrap();
        let material = s
            .with_ready(&mat, |v| {
                Arc::as_ptr(&v.material.base_color_texture.as_ref().unwrap().image) as usize
            })
            .unwrap();
        assert_eq!(texture, material);
        let stats = s.development_cook_stats();
        assert_eq!(stats.requests, 4);
        assert_eq!(stats.failures, 0);
        assert_eq!(stats.raced, 0);
        if warm {
            assert_eq!((stats.hits, stats.producers, stats.builds), (4, 0, 0));
        } else {
            assert_eq!((stats.hits, stats.producers, stats.builds), (0, 4, 4));
        }
        assert_eq!(s.stats().cooking, stats);
        let weak = t.downgrade();
        drop((m, t, a, mat, alias));
        s.commit(Default::default(), &mut Sink);
        assert!(weak.upgrade().is_none());
        assert_eq!(
            (s.stats().cpu_bytes, s.stats().gpu_bytes, s.stats().live),
            (0, 0, 0)
        );
    }
    assert_eq!(f.objects().len(), 4);
}
#[test]
fn dependency_and_settings_changes_invalidate_and_corrupt_objects_repair() {
    let f = Fixture::new();
    let a = image_load(&f);
    assert_eq!(a.builds, 1);
    let first = f.objects()[0].clone();
    let original = fs::read(&first).unwrap();
    f.png(120);
    assert_eq!(image_load(&f).builds, 1);
    assert_eq!(f.objects().len(), 2);
    f.png(90);
    let mut corrupt = original.clone();
    *corrupt.last_mut().unwrap() ^= 1;
    fs::write(&first, corrupt).unwrap();
    let repaired = image_load(&f);
    assert_eq!((repaired.repairs, repaired.producers), (1, 1));
    assert_eq!(fs::read(&first).unwrap(), original);
    f.image_options(serde_json::json!({"format":"bc7"}));
    assert_eq!(image_load(&f).builds, 1);
    assert_eq!(f.objects().len(), 3);
    // Material dependency bytes (including image metadata) also participate in its recipe.
    for value in [20, 40] {
        f.png(value);
        let mut s = f.server(true, 16 * 1024 * 1024);
        let m = s.load::<MaterialAsset>("surface.material.json");
        finish(&mut s);
        ready(&s, &m);
        assert_eq!(s.development_cook_stats().builds, 1);
    }
    assert_eq!(f.objects().len(), 5);
}
#[test]
fn enabled_errors_never_fall_back_and_disabled_mode_remains_raw() {
    let f = Fixture::new();
    f.image_options(serde_json::json!({"unknown":1}));
    let mut raw = f.server(false, 16 * 1024 * 1024);
    let h = raw.load::<TextureAsset>("image.png");
    finish(&mut raw);
    ready(&raw, &h);
    assert_eq!(raw.development_cook_stats(), Default::default());
    assert!(!f.cache.exists());
    let mut cooked = f.server(true, 16 * 1024 * 1024);
    let h = cooked.load::<TextureAsset>("image.png");
    finish(&mut cooked);
    assert!(matches!(cooked.state(&h), Some(AssetState::Failed(_))));
    assert_eq!(cooked.development_cook_stats().failures, 1);
    assert!(f.objects().is_empty());
}
#[test]
fn stale_metadata_invalid_options_and_tight_budgets_do_not_publish() {
    let f = Fixture::new();
    let mut stale = f.server(true, 16 * 1024 * 1024);
    f.image_options(serde_json::json!({"format":"bc7"}));
    let h = stale.load::<TextureAsset>("image.png");
    finish(&mut stale);
    assert!(matches!(stale.state(&h), Some(AssetState::Failed(_))));
    assert!(f.objects().is_empty());
    f.image_options(serde_json::json!({"bad":1}));
    let mut invalid = f.server(true, 16 * 1024 * 1024);
    let h = invalid.load::<TextureAsset>("image.png");
    finish(&mut invalid);
    assert!(matches!(invalid.state(&h), Some(AssetState::Failed(_))));
    assert_eq!(invalid.development_cook_stats().producers, 0);
    assert!(f.objects().is_empty());
    f.image_options(serde_json::json!({"format":"rgba8"}));
    let mut limited = f.server(true, 128);
    let h = limited.load::<TextureAsset>("image.png");
    finish(&mut limited);
    assert!(matches!(limited.state(&h), Some(AssetState::Failed(_))));
    assert!(f.objects().is_empty());
}

#[test]
fn cancellation_before_capture_skips_publication_and_worker_remains_usable() {
    use std::sync::{Mutex, mpsc};
    let f = Fixture::new();
    let mut s = f.server(true, 16 * 1024 * 1024);
    let (started_tx, started_rx) = mpsc::sync_channel(1);
    let (go_tx, go_rx) = mpsc::sync_channel(1);
    let go_rx = Mutex::new(go_rx);
    let (done_tx, done_rx) = mpsc::sync_channel(1);
    s.register_loader::<u32>(move |c| {
        started_tx.send(()).unwrap();
        go_rx.lock().unwrap().recv().unwrap();
        let result = c.cooked_bytes(CookAssetKind::Texture, 16 * 1024 * 1024);
        done_tx
            .send(result.as_ref().is_err_and(|e| e.contains("cancelled")))
            .unwrap();
        result.map(|_| crate::Decoded::new(1, 4, 0))
    });
    let h = s.load::<u32>("image.png");
    started_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    drop(h);
    s.commit(Default::default(), &mut Sink);
    go_tx.send(()).unwrap();
    assert!(done_rx.recv_timeout(Duration::from_secs(3)).unwrap());
    let until = Instant::now() + Duration::from_secs(3);
    while s.stats().outstanding_jobs > 0 {
        assert!(Instant::now() < until);
        s.commit(Default::default(), &mut Sink);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(f.objects().is_empty());
    assert_eq!(s.development_cook_stats().producers, 0);
    let h = s.load::<TextureAsset>("image.png");
    finish(&mut s);
    ready(&s, &h);
    assert_eq!(s.development_cook_stats().builds, 1);
}
#[test]
fn already_compiled_model_and_material_bypass_cache_without_changing_source_identity() {
    let f = Fixture::new();
    let root = f.asset_root();
    let registry = f.registry();
    let snapshot = crate::cook_cache::CookSnapshot::capture_selected_model(
        &root,
        &registry,
        "model.glb",
        serde_json::json!({}),
        crate::model_codec::MODEL_COOK_VERSION,
        Default::default(),
    )
    .unwrap();
    fs::write(
        f.root.join("compiled.ubem"),
        crate::model_codec::cook_model(&snapshot, Default::default(), 16 * 1024 * 1024).unwrap(),
    )
    .unwrap();
    let snapshot = crate::cook_cache::CookSnapshot::capture(
        &root,
        &registry,
        "surface.material.json",
        serde_json::json!({}),
        crate::material_codec::MATERIAL_COOK_VERSION,
        Default::default(),
    )
    .unwrap();
    fs::write(
        f.root.join("compiled.ubemat"),
        crate::material_codec::cook_material(&snapshot, 16 * 1024 * 1024).unwrap(),
    )
    .unwrap();
    crate::create_metadata(&root, &[]).unwrap();
    let mut s = f.server(true, 16 * 1024 * 1024);
    let m = s.load::<StaticModel>("compiled.ubem");
    let mat = s.load::<MaterialAsset>("compiled.ubemat");
    finish(&mut s);
    ready(&s, &m);
    ready(&s, &mat);
    assert_eq!(s.development_cook_stats(), Default::default());
    assert!(!f.cache.exists());
}
