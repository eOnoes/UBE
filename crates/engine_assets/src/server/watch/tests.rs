//! Actual Windows notifications -> background registry/cook -> same owner-thread handle.
use super::*;
use crate::{MaterialAsset, TextureAsset};
use std::{fs, path::PathBuf};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let base = crate::test_artifacts("");
        let path = base.join(format!("watch-test-{}", AssetId::random().unwrap()));
        fs::create_dir(&path).unwrap();
        fs::create_dir(path.join("source")).unwrap();
        Self(path)
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join("source").join(name)
    }
    fn root(&self) -> AssetRoot {
        AssetRoot::discover(Some(&self.0.join("source"))).unwrap()
    }
    fn png(&self, name: &str, value: u8) {
        image::RgbaImage::from_pixel(8, 8, image::Rgba([value, 0, 0, 255]))
            .save(self.path(name))
            .unwrap();
    }
    fn config(&self) -> AssetServerConfig {
        AssetServerConfig {
            development_cook_cache: Some(self.0.join("cache")),
            development_watch: Some(crate::DevelopmentWatchConfig {
                debounce: Duration::from_millis(40),
                max_delay: Duration::from_millis(200),
                ..Default::default()
            }),
            ..Default::default()
        }
    }
    fn server(&self, mut config: AssetServerConfig) -> AssetServer {
        config.cache_entries = 64;
        AssetServer::new(
            self.root(),
            AssetRegistry::scan(&self.root()).unwrap(),
            config,
        )
        .unwrap()
    }
    fn metadata(&self) {
        crate::create_metadata(&self.root(), &[]).unwrap();
    }
    fn material(&self, name: &str, reference: serde_json::Value) {
        fs::write(
            self.path(name),
            serde_json::to_vec(
                &serde_json::json!({"version":1,"base_color_texture":{"asset":reference}}),
            )
            .unwrap(),
        )
        .unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let base = crate::test_artifacts("");
        let path = self.0.canonicalize().unwrap();
        assert_eq!(path.parent(), Some(base.as_path()));
        assert!(
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("watch-test-")
        );
        fs::remove_dir_all(path).unwrap();
    }
}
#[derive(Default)]
struct Backend {
    progress: HashMap<AssetKey, usize>,
    next: u64,
}
impl AssetUploader for Backend {
    fn step(
        &mut self,
        key: AssetKey,
        p: &AssetPayload,
        a: UploadAllowance,
    ) -> Result<UploadStep, String> {
        let progress = self.progress.entry(key).or_default();
        let bytes = a.bytes.min(p.upload_bytes - *progress);
        *progress += bytes;
        self.next += 1;
        Ok(UploadStep {
            bytes,
            reused_bytes: 0,
            pending_gpu_bytes: 0,
            ready: (*progress == p.upload_bytes).then_some(ResidentAsset {
                token: self.next,
                gpu_bytes: 0,
            }),
        })
    }
    fn discard(&mut self, key: AssetKey, _: Option<ResidentAsset>) {
        self.progress.remove(&key);
    }
}
fn until(s: &mut AssetServer, b: &mut Backend, done: impl Fn(&AssetServer) -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !done(s) {
        assert!(
            Instant::now() < end,
            "watch never reconciled: {:?} {:?}",
            s.development_watch_stats(),
            s.development_watch_error()
        );
        s.commit(
            CommitBudget {
                bytes: 128,
                time: Duration::from_millis(20),
            },
            b,
        );
        thread::sleep(Duration::from_millis(5));
    }
}
fn material_pixel(s: &AssetServer, h: &Handle<MaterialAsset>) -> Option<u8> {
    s.with_ready(h, |m| {
        m.material.base_color_texture.as_ref().unwrap().image.rgba8[0]
    })
}

#[test]
fn native_image_event_reloads_dependent_material_but_leaves_an_unrelated_handle_untouched() {
    let f = Fixture::new();
    f.png("pixel.png", 24);
    f.png("other.png", 96);
    f.material(
        "surface.material.json",
        serde_json::json!({"path":"pixel.png"}),
    );
    f.metadata();
    let mut s = f.server(f.config());
    let mut b = Backend::default();
    let h = s.load::<MaterialAsset>("surface.material.json");
    let other = s.load::<TextureAsset>("other.png");
    until(&mut s, &mut b, |s| {
        material_pixel(s, &h) == Some(24) && s.state(&other) == Some(AssetState::Ready)
    });
    let key = h.key();
    let other_resident = s.resident(&other);
    let old = s.resident(&h);
    assert!(
        s.entries[&key]
            .dependencies
            .iter()
            .any(|p| p == "pixel.png")
    );
    f.png("pixel.png", 200);
    until(&mut s, &mut b, |s| material_pixel(s, &h) == Some(200));
    assert_eq!(h.key(), key);
    assert_eq!(s.load::<MaterialAsset>("surface.material.json"), h);
    assert_eq!(s.resident(&other), other_resident);
    assert_ne!(s.resident(&h), old);
    assert!(s.development_watch_stats().reloads > 0);
    assert!(s.development_watch_error().is_none());
    let events = s.development_watch_stats().events;
    // Allow delayed native delivery to drain, then assert cache writes cause no loop.
    let end = Instant::now() + Duration::from_millis(300);
    while Instant::now() < end {
        s.commit(Default::default(), &mut b);
        thread::sleep(Duration::from_millis(5));
    }
    assert!(s.development_watch_stats().events <= events + 2);
    s.clear(&mut b);
    assert!(b.progress.is_empty());
}

#[test]
fn corrupt_source_retains_working_asset_and_a_later_native_repair_recovers() {
    let f = Fixture::new();
    f.png("pixel.png", 24);
    f.metadata();
    let mut s = f.server(f.config());
    let mut b = Backend::default();
    let h = s.load::<TextureAsset>("pixel.png");
    until(&mut s, &mut b, |s| s.state(&h) == Some(AssetState::Ready));
    let old = s.resident(&h);
    fs::write(f.path("pixel.png"), b"invalid PNG").unwrap();
    until(&mut s, &mut b, |s| {
        matches!(s.reload_state(&h), Some(ReloadState::Failed(_)))
    });
    assert_eq!(s.state(&h), Some(AssetState::Ready));
    assert_eq!(s.resident(&h), old);
    assert_eq!(s.with_ready(&h, |t| t.image.rgba8[0]), Some(24));
    f.png("pixel.png", 180);
    until(&mut s, &mut b, |s| {
        s.with_ready(&h, |t| t.image.rgba8[0]) == Some(180)
    });
    assert_eq!(s.reload_state(&h), Some(ReloadState::Applied));
    s.clear(&mut b);
}

#[test]
fn initial_decode_failure_recovers_on_a_real_source_edit_without_changing_the_handle() {
    let f = Fixture::new();
    fs::write(f.path("pixel.png"), b"invalid PNG").unwrap();
    f.metadata();
    let mut s = f.server(f.config());
    let mut b = Backend::default();
    let h = s.load::<TextureAsset>("pixel.png");
    until(&mut s, &mut b, |s| {
        matches!(s.state(&h), Some(AssetState::Failed(_)))
    });
    let key = h.key();
    f.png("pixel.png", 140);
    until(&mut s, &mut b, |s| {
        s.with_ready(&h, |t| t.image.rgba8[0]) == Some(140)
    });
    assert_eq!(h.key(), key);
    assert_eq!(s.load::<TextureAsset>("pixel.png"), h);
    s.clear(&mut b);
}

#[test]
fn registry_errors_preserve_old_state_and_id_based_dependency_renames_follow_the_new_path() {
    let f = Fixture::new();
    f.png("pixel.png", 24);
    f.metadata();
    let id = AssetRegistry::scan(&f.root())
        .unwrap()
        .metadata("pixel.png")
        .unwrap()
        .unwrap()
        .id;
    f.material(
        "surface.material.json",
        serde_json::json!({"id":id,"path":"pixel.png"}),
    );
    f.metadata();
    let mut s = f.server(f.config());
    let mut b = Backend::default();
    let h = s.load::<MaterialAsset>("surface.material.json");
    until(&mut s, &mut b, |s| material_pixel(s, &h) == Some(24));
    let old = s.resident(&h);
    let metadata = fs::read(f.path("pixel.png.meta")).unwrap();
    fs::write(f.path("pixel.png.meta"), b"broken").unwrap();
    until(&mut s, &mut b, |s| s.development_watch_error().is_some());
    assert_eq!(s.resident(&h), old);
    assert_eq!(material_pixel(&s, &h), Some(24));
    fs::write(f.path("pixel.png.meta"), metadata).unwrap();
    fs::rename(f.path("pixel.png"), f.path("renamed.png")).unwrap();
    fs::rename(f.path("pixel.png.meta"), f.path("renamed.png.meta")).unwrap();
    f.png("renamed.png", 190);
    until(&mut s, &mut b, |s| material_pixel(s, &h) == Some(190));
    assert!(s.development_watch_error().is_none());
    assert!(
        s.entries[&h.key()]
            .dependencies
            .iter()
            .any(|p| p == "renamed.png")
    );
    s.clear(&mut b);
}

#[test]
fn one_slot_admission_retries_all_affected_handles_without_another_file_event() {
    let f = Fixture::new();
    f.png("pixel.png", 24);
    for name in ["a.material.json", "b.material.json"] {
        f.material(name, serde_json::json!({"path":"pixel.png"}));
    }
    f.metadata();
    let mut config = f.config();
    config.max_pending = 1;
    let mut s = f.server(config);
    let mut b = Backend::default();
    let a = s.load::<MaterialAsset>("a.material.json");
    until(&mut s, &mut b, |s| material_pixel(s, &a) == Some(24));
    let c = s.load::<MaterialAsset>("b.material.json");
    until(&mut s, &mut b, |s| material_pixel(s, &c) == Some(24));
    f.png("pixel.png", 210);
    until(&mut s, &mut b, |s| {
        material_pixel(s, &a) == Some(210) && material_pixel(s, &c) == Some(210)
    });
    assert_eq!(s.development_watch_stats().pending_targets, 0);
    assert_eq!(s.development_watch_stats().rejected, 0);
    s.clear(&mut b);
}

#[test]
fn cached_changed_assets_wait_for_a_new_strong_lease_before_reloading() {
    let f = Fixture::new();
    f.png("pixel.png", 24);
    f.metadata();
    let mut s = f.server(f.config());
    let mut b = Backend::default();
    let h = s.load::<TextureAsset>("pixel.png");
    until(&mut s, &mut b, |s| s.state(&h) == Some(AssetState::Ready));
    let key = h.key();
    drop(h);
    f.png("pixel.png", 170);
    until(&mut s, &mut b, |s| {
        s.development_watch_stats().pending_targets == 1
    });
    assert_eq!(s.development_watch_stats().reloads, 0);
    let h = s.load::<TextureAsset>("pixel.png");
    assert_eq!(h.key(), key);
    until(&mut s, &mut b, |s| {
        s.with_ready(&h, |t| t.image.rgba8[0]) == Some(170)
    });
    s.clear(&mut b);
}

#[test]
fn a_recreated_root_rearms_native_notifications_and_preserves_source_identity() {
    let f = Fixture::new();
    f.png("pixel.png", 24);
    f.metadata();
    let metadata = fs::read(f.path("pixel.png.meta")).unwrap();
    let mut s = f.server(f.config());
    let mut b = Backend::default();
    let h = s.load::<TextureAsset>("pixel.png");
    until(&mut s, &mut b, |s| s.state(&h) == Some(AssetState::Ready));
    let key = h.key();
    let source = f.0.join("source").canonicalize().unwrap();
    let destination = f.0.join("old-source");
    assert_eq!(source.parent(), Some(f.0.as_path()));
    assert_eq!(destination.parent(), Some(f.0.as_path()));
    assert_eq!(source.file_name().unwrap(), "source");
    fs::rename(&source, &destination).unwrap();
    fs::create_dir(&source).unwrap();
    fs::write(source.join("pixel.png.meta"), metadata).unwrap();
    f.png("pixel.png", 220);
    until(&mut s, &mut b, |s| {
        s.with_ready(&h, |t| t.image.rgba8[0]) == Some(220)
    });
    f.png("pixel.png", 230);
    until(&mut s, &mut b, |s| {
        s.with_ready(&h, |t| t.image.rgba8[0]) == Some(230)
    });
    assert_eq!(h.key(), key);
    assert!(s.development_watch_error().is_none());
    s.clear(&mut b);
}

#[test]
fn a_cache_inside_the_source_root_does_not_trigger_a_recook_loop() {
    let f = Fixture::new();
    f.png("pixel.png", 24);
    f.metadata();
    fs::create_dir(f.path("cache")).unwrap();
    let mut config = f.config();
    config.development_cook_cache = Some(f.path("cache"));
    let mut s = f.server(config);
    let mut b = Backend::default();
    let h = s.load::<TextureAsset>("pixel.png");
    until(&mut s, &mut b, |s| s.state(&h) == Some(AssetState::Ready));
    fs::write(f.path("cache/ignored.ubec"), b"cache activity").unwrap();
    let end = Instant::now() + Duration::from_millis(300);
    while Instant::now() < end {
        s.commit(Default::default(), &mut b);
        thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(s.development_watch_stats().events, 0);
    assert_eq!(s.development_watch_stats().reloads, 0);
    s.clear(&mut b);
}

#[test]
fn native_custom_dependency_reads_follow_normalized_windows_path_aliases() {
    let f = Fixture::new();
    fs::create_dir(f.path("nested")).unwrap();
    fs::write(f.path("request.scene.json"), b"0").unwrap();
    fs::write(f.path("nested/value.scene.json"), b"7").unwrap();
    f.metadata();
    let mut s = f.server(f.config());
    let mut b = Backend::default();
    s.register_loader::<u32>(|context| {
        let bytes = context.read_dependency(r"nested\value.scene.json", 128)?;
        let value = serde_json::from_slice::<u32>(&bytes).map_err(|e| e.to_string())?;
        Ok(Decoded::new(value, size_of::<u32>(), 0))
    });
    let h = s.load::<u32>("request.scene.json");
    until(&mut s, &mut b, |s| s.with_ready(&h, |v| *v) == Some(7));
    fs::write(f.path("nested/value.scene.json"), b"9").unwrap();
    until(&mut s, &mut b, |s| s.with_ready(&h, |v| *v) == Some(9));
    s.clear(&mut b);
}
