use super::*;
use std::{fs, path::PathBuf};
struct Fixture {
    dir: PathBuf,
    root: AssetRoot,
}
impl Fixture {
    fn new() -> Self {
        let base = crate::test_artifacts("phase-4");
        let dir = base.join(format!("asset-scope-{}", AssetId::random().unwrap()));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("source")).unwrap();
        let root = AssetRoot::discover(Some(&dir.join("source"))).unwrap();
        fs::write(root.path().join("value.scene.json"), b"1").unwrap();
        fs::write(
            root.path().join("value.scene.json.meta"),
            format!(r#"{{"id":"{}","importer":"scene","settings":{{}}}}"#, id()),
        )
        .unwrap();
        Self { dir, root }
    }
    fn server(&self, config: AssetServerConfig) -> AssetServer {
        let mut server = AssetServer::new(
            self.root.clone(),
            AssetRegistry::scan(&self.root).unwrap(),
            config,
        )
        .unwrap();
        server.register_loader::<u32>(|c| {
            let bytes = c.read_dependency(c.path.as_str(), 128)?;
            let value = serde_json::from_slice::<u32>(&bytes).map_err(|e| e.to_string())?;
            Ok(Decoded::new(value, 4, 100))
        });
        server
    }
    fn value(&self, value: u32) {
        fs::write(self.root.path().join("value.scene.json"), value.to_string()).unwrap();
    }
}
fn id() -> AssetId {
    "00000000000000000000000000000017".parse().unwrap()
}
#[derive(Default)]
struct Backend {
    next: u64,
    progress: HashMap<AssetKey, usize>,
    discarded: Vec<AssetKey>,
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
            pending_gpu_bytes: 100,
            ready: (*progress == p.upload_bytes).then_some(ResidentAsset {
                token: self.next,
                gpu_bytes: 100,
            }),
        })
    }
    fn discard(&mut self, key: AssetKey, _: Option<ResidentAsset>) {
        self.progress.remove(&key);
        self.discarded.push(key);
    }
}
fn until(
    server: &mut AssetServer,
    backend: &mut Backend,
    bytes: usize,
    done: impl Fn(&AssetServer) -> bool,
) {
    let end = Instant::now() + Duration::from_secs(10);
    while !done(server) {
        assert!(Instant::now() < end, "scoped asset attempt did not settle");
        server.commit(
            CommitBudget {
                bytes,
                time: Duration::from_millis(20),
            },
            backend,
        );
        thread::sleep(Duration::from_millis(2));
    }
}
fn value(server: &AssetServer, handle: &Handle<u32>) -> Option<u32> {
    server.with_ready(handle, |v| *v)
}

#[test]
fn scopes_share_aliases_internally_and_keep_old_versions_through_new_and_failed_attempts() {
    let f = Fixture::new();
    let mut s = f.server(Default::default());
    let mut b = Backend::default();
    let a = s.create_scope().unwrap();
    let old = s.load_scoped::<u32>(&a, "value.scene.json").unwrap();
    assert_eq!(
        old,
        s.load_scoped(
            &a,
            AssetRequest::Id {
                id: id(),
                path_hint: "stale.scene.json".into()
            }
        )
        .unwrap()
    );
    let shared = s.load::<u32>("value.scene.json");
    assert_ne!(old, shared);
    until(&mut s, &mut b, 1000, |s| {
        value(s, &old) == Some(1) && value(s, &shared) == Some(1)
    });
    let old_resident = s.resident(&old);
    f.value(2);
    let candidate = s.create_scope().unwrap();
    let new = s
        .load_scoped::<u32>(&candidate, "value.scene.json")
        .unwrap();
    assert_ne!(new, old);
    until(&mut s, &mut b, 0, |s| s.decode_thread(&new).is_some());
    assert_eq!(value(&s, &new), None);
    assert_eq!(value(&s, &old), Some(1));
    assert_eq!(s.resident(&old), old_resident);
    until(&mut s, &mut b, 1000, |s| value(s, &new) == Some(2));
    assert_eq!(value(&s, &old), Some(1));
    f.value(3);
    s.reload(&shared).unwrap();
    until(&mut s, &mut b, 1000, |s| value(s, &shared) == Some(3));
    assert_eq!(value(&s, &old), Some(1));
    assert_eq!(value(&s, &new), Some(2));
    assert_eq!(s.resident(&old), old_resident);
    let before = s.stats();
    assert!(s.reload(&old).unwrap_err().contains("immutable"));
    assert_eq!(s.stats().reload_pending, before.reload_pending);
    fs::write(f.root.path().join("value.scene.json"), b"damaged").unwrap();
    let failed_scope = s.create_scope().unwrap();
    let failed = s
        .load_scoped::<u32>(&failed_scope, "value.scene.json")
        .unwrap();
    until(&mut s, &mut b, 1000, |s| {
        matches!(s.state(&failed), Some(AssetState::Failed(_)))
    });
    assert_eq!(value(&s, &old), Some(1));
    assert_eq!(value(&s, &new), Some(2));
    s.clear(&mut b);
    assert!(a.is_invalidated() && candidate.is_invalidated());
    assert_eq!(s.stats().cpu_bytes, 0);
    assert!(b.progress.is_empty());
    println!("ASSET_SCOPE_ACCEPTANCE {}", f.dir.display());
}

#[test]
fn explicit_metadata_view_is_private_until_adoption_and_only_chosen_scope_stays_valid() {
    let f = Fixture::new();
    let mut s = f.server(Default::default());
    let mut other = f.server(Default::default());
    #[cfg(feature = "development-watch")]
    {
        let handle = s.load::<u32>("value.scene.json");
        let mut backend = Backend::default();
        until(&mut s, &mut backend, 1000, |s| value(s, &handle) == Some(1));
        s.watching.dirty.insert(handle.key());
        assert_eq!(s.reload_state(&handle), Some(ReloadState::Pending));
        assert_eq!(s.state(&handle), Some(AssetState::Ready));
        assert_eq!(value(&s, &handle), Some(1));
        s.watching.dirty.remove(&handle.key());
        assert_eq!(s.reload_state(&handle), Some(ReloadState::Idle));
    }
    let old = s.create_scope().unwrap();
    let old_registry = s.registry.clone();
    let next = Arc::new(AssetRegistry::default());
    let chosen = s.create_scope_with_registry(next.clone()).unwrap();
    assert!(Arc::ptr_eq(&s.registry, &old_registry));
    assert!(chosen.registry().path(id()).is_none());
    assert!(s.registry.path(id()).is_some());
    assert!(
        other
            .adopt_scope_registry(&chosen)
            .unwrap_err()
            .contains("another server")
    );
    assert!(other.registry.path(id()).is_some());
    s.adopt_scope_registry(&chosen).unwrap();
    assert!(Arc::ptr_eq(&s.registry, &next));
    assert!(old.is_invalidated());
    assert!(!chosen.is_invalidated());
    assert_eq!(chosen.monitor(), chosen.clone().monitor());
    assert_ne!(chosen.monitor(), old.monitor());
    assert!(
        s.adopt_scope_registry(&old)
            .unwrap_err()
            .contains("invalidated")
    );
    assert!(Arc::ptr_eq(&s.registry, &next));
    s.set_registry(AssetRegistry::scan(&f.root).unwrap());
    assert!(
        s.adopt_scope_registry(&chosen)
            .unwrap_err()
            .contains("invalidated")
    );
    assert!(s.registry.path(id()).is_some());
}

#[test]
fn registry_replacement_invalidates_unused_scopes_and_cross_server_requests_do_not_allocate() {
    let f = Fixture::new();
    let mut s = f.server(Default::default());
    let mut other = f.server(Default::default());
    let scope = s.create_scope().unwrap();
    assert_eq!(
        scope.registry().path(id()).unwrap().as_str(),
        "value.scene.json"
    );
    let before = other.next;
    assert!(
        other
            .load_scoped::<u32>(&scope, "value.scene.json")
            .unwrap_err()
            .contains("another server")
    );
    assert_eq!(other.next, before);
    let metadata = Arc::downgrade(&scope.registry);
    let monitor = scope.monitor();
    s.set_registry(Default::default());
    assert!(scope.is_invalidated());
    assert!(scope.registry().path(id()).is_some());
    let before = s.next;
    assert!(
        s.load_scoped::<u32>(&scope, "value.scene.json")
            .unwrap_err()
            .contains("invalidated")
    );
    assert_eq!(s.next, before);
    scope.state.generation.store(u64::MAX, Ordering::Release);
    scope.state.invalidate();
    assert_eq!(scope.invalidation_generation(), u64::MAX);
    drop(scope);
    assert!(metadata.upgrade().is_none());
    assert_eq!(monitor.invalidation_generation(), u64::MAX);
}

#[test]
fn scope_owner_limits_identity_exhaustion_and_dropped_owner_cleanup_are_bounded() {
    let f = Fixture::new();
    let mut s = f.server(Default::default());
    let scopes = (0..MAX_SCOPES)
        .map(|_| s.create_scope().unwrap())
        .collect::<Vec<_>>();
    assert!(s.create_scope().unwrap_err().contains("limit"));
    let last = s.next_scope;
    drop(scopes);
    let scope = s.create_scope().unwrap();
    assert_eq!(scope.state.serial, last + 1);
    assert_eq!(s.scopes.len(), 1);
    s.next_scope = u64::MAX;
    assert!(s.create_scope().unwrap_err().contains("exhausted"));
    assert!(!scope.is_invalidated());
    s.next = u64::MAX;
    assert!(
        s.load_scoped::<u32>(&scope, "value.scene.json")
            .unwrap_err()
            .contains("request identity exhausted")
    );
}

#[test]
fn dropping_scope_owners_keeps_held_versions_immutable_and_does_not_pin_tracking_or_registry_cache()
{
    let f = Fixture::new();
    let mut s = f.server(AssetServerConfig {
        cache_entries: 0,
        cache_bytes: 0,
        ..Default::default()
    });
    let mut b = Backend::default();
    let scope = s.create_scope().unwrap();
    let h = s.load_scoped::<u32>(&scope, "value.scene.json").unwrap();
    until(&mut s, &mut b, 1000, |s| value(s, &h) == Some(1));
    let state = Arc::downgrade(&scope.state);
    drop(scope);
    assert!(state.upgrade().is_none());
    let fresh = s.create_scope().unwrap();
    assert_eq!(s.scopes.len(), 1);
    assert!(s.reload(&h).unwrap_err().contains("immutable"));
    assert_eq!(value(&s, &h), Some(1));
    let key = h.key();
    drop(h);
    until(&mut s, &mut b, 1000, |s| s.entries.is_empty());
    assert!(b.discarded.contains(&key));
    assert!(!fresh.is_invalidated());
}

#[cfg(feature = "development-watch")]
#[test]
fn native_notifications_invalidate_scopes_without_replacing_their_working_versions() {
    let f = Fixture::new();
    let mut s = f.server(AssetServerConfig {
        development_cook_cache: Some(f.dir.join("cache")),
        development_watch: Some(crate::DevelopmentWatchConfig {
            debounce: Duration::from_millis(40),
            max_delay: Duration::from_millis(200),
            ..Default::default()
        }),
        ..Default::default()
    });
    let mut b = Backend::default();
    let scope = s.create_scope().unwrap();
    let old = s.load_scoped::<u32>(&scope, "value.scene.json").unwrap();
    let shared = s.load::<u32>("value.scene.json");
    until(&mut s, &mut b, 1000, |s| {
        value(s, &old) == Some(1) && value(s, &shared) == Some(1)
    });
    let old_resident = s.resident(&old);
    let monitor = scope.monitor();
    drop(scope);
    f.value(2);
    until(&mut s, &mut b, 1000, |s| {
        monitor.is_invalidated() && value(s, &shared) == Some(2)
    });
    assert_eq!(value(&s, &old), Some(1));
    assert_eq!(s.resident(&old), old_resident);
    assert_eq!(s.reload_state(&old), Some(ReloadState::Idle));
    let generation = monitor.invalidation_generation();
    let candidate = s.create_scope().unwrap();
    let current = s
        .load_scoped::<u32>(&candidate, "value.scene.json")
        .unwrap();
    until(&mut s, &mut b, 1000, |s| value(s, &current) == Some(2));
    fs::write(f.root.path().join("value.scene.json"), b"damaged").unwrap();
    until(&mut s, &mut b, 1000, |s| {
        monitor.invalidation_generation() > generation
            && matches!(s.reload_state(&shared), Some(ReloadState::Failed(_)))
    });
    assert_eq!(value(&s, &old), Some(1));
    assert_eq!(value(&s, &current), Some(2));
    assert!(candidate.is_invalidated());
    assert_eq!(s.resident(&old), old_resident);
    let unused = s.create_scope().unwrap();
    fs::write(
        f.root.path().join("value.scene.json.meta"),
        format!(r#"{{"id":"{}","importer":"prefab","settings":{{}}}}"#, id()),
    )
    .unwrap();
    until(&mut s, &mut b, 1000, |s| {
        unused.is_invalidated() && s.development_watch_error().is_some()
    });
    assert_eq!(value(&s, &old), Some(1));
    assert_eq!(value(&s, &current), Some(2));
    s.clear(&mut b);
    println!("ASSET_SCOPE_NATIVE_ACCEPTANCE {}", f.dir.display());
}

#[test]
fn unleased_attempts_retire_with_their_scope_and_preserve_reusable_cache_entries() {
    let fixture = Fixture::new();
    let mut server = fixture.server(AssetServerConfig {
        cache_entries: 2,
        ..Default::default()
    });
    let mut backend = Backend::default();
    let regular = server.load::<u32>("value.scene.json");
    let scope = server.create_scope().unwrap();
    let monitor = scope.monitor();
    let scoped = server
        .load_scoped::<u32>(&scope, "value.scene.json")
        .unwrap();
    until(&mut server, &mut backend, 1000, |s| {
        value(s, &regular) == Some(1) && value(s, &scoped) == Some(1)
    });
    let ordinary_key = regular.key();
    let scoped_key = scoped.key();
    drop(regular);
    drop(scope);
    let sweep = |s: &mut AssetServer, b: &mut Backend| {
        s.commit(CommitBudget::default(), b);
    };
    sweep(&mut server, &mut backend);
    assert_eq!(value(&server, &scoped), Some(1));
    drop(scoped);
    sweep(&mut server, &mut backend);
    assert_eq!(
        server.stats().cached,
        2,
        "the live monitor still tracks scoped source changes"
    );
    drop(monitor);
    sweep(&mut server, &mut backend);
    assert_eq!(
        server.stats().cached,
        1,
        "an expired scope cannot request its cached version again"
    );
    assert!(backend.discarded.contains(&scoped_key));
    assert_eq!(server.load::<u32>("value.scene.json").key(), ordinary_key);

    let fresh = server.create_scope().unwrap();
    let handle = server
        .load_scoped::<u32>(&fresh, "value.scene.json")
        .unwrap();
    until(&mut server, &mut backend, 1000, |s| {
        value(s, &handle) == Some(1)
    });
    drop(fresh);
    sweep(&mut server, &mut backend);
    assert_eq!(
        value(&server, &handle),
        Some(1),
        "a live handle owns its version after its scope expires"
    );
    // Under cache pressure, discard the expired version before the older reusable one.
    server.config.cache_entries = 1;
    drop(handle);
    sweep(&mut server, &mut backend);
    assert_eq!(server.stats().cached, 1);
    assert_eq!(server.load::<u32>("value.scene.json").key(), ordinary_key);
}
