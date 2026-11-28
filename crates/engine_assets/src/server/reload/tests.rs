use super::*;
use std::sync::Condvar;

struct ReleaseGate(Arc<(Mutex<bool>, Condvar)>);
impl Drop for ReleaseGate {
    fn drop(&mut self) {
        *self.0.0.lock().unwrap() = true;
        self.0.1.notify_all();
    }
}

struct Packet(Vec<u8>);
#[derive(Default)]
struct Backend {
    progress: HashMap<AssetKey, usize>,
    discarded: Vec<(AssetKey, Option<ResidentAsset>)>,
    next: u64,
    reject: u8,
}
impl AssetUploader for Backend {
    fn transfer_bytes(&mut self, _: AssetKey, p: &AssetPayload) -> Result<usize, String> {
        match self.reject {
            1 => Err("bad transfer plan".into()),
            2 => Ok(p.cpu_bytes.max(p.upload_bytes) + 1),
            _ => Ok(p.upload_bytes),
        }
    }
    fn step(
        &mut self,
        key: AssetKey,
        p: &AssetPayload,
        a: UploadAllowance,
    ) -> Result<UploadStep, String> {
        if self.reject == 3 {
            return Err("device upload rejected".into());
        }
        let done = self.progress.entry(key).or_default();
        let bytes = a.bytes.min(p.upload_bytes - *done);
        *done += bytes;
        self.next += 1;
        Ok(UploadStep {
            bytes: bytes + usize::from(self.reject == 4),
            reused_bytes: 0,
            pending_gpu_bytes: p.upload_bytes,
            ready: (*done == p.upload_bytes).then_some(ResidentAsset {
                token: self.next,
                gpu_bytes: p.upload_bytes,
            }),
        })
    }
    fn discard(&mut self, key: AssetKey, resident: Option<ResidentAsset>) {
        self.progress.remove(&key);
        self.discarded.push((key, resident));
    }
}
fn server(config: AssetServerConfig) -> AssetServer {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let root = AssetRoot::select(Some(&dir), None, &dir, &dir).unwrap();
    AssetServer::new(root, AssetRegistry::default(), config).unwrap()
}
fn tick(s: &mut AssetServer, b: &mut Backend, bytes: usize) -> CommitReport {
    s.commit(
        CommitBudget {
            bytes,
            time: Duration::from_millis(30),
        },
        b,
    )
}
fn until(
    s: &mut AssetServer,
    b: &mut Backend,
    mut done: impl FnMut(&AssetServer) -> bool,
    bytes: usize,
) {
    let end = Instant::now() + Duration::from_secs(5);
    while !done(s) {
        assert!(Instant::now() < end, "reload did not finish");
        tick(s, b, bytes);
        thread::sleep(Duration::from_millis(1));
    }
}
fn sequential(s: &mut AssetServer) {
    let n = AtomicUsize::new(0);
    s.register_loader::<Packet>(move |_| {
        let v = n.fetch_add(1, Ordering::SeqCst) as u8;
        Ok(Decoded::new(Packet(vec![v; 100]), 100, 100))
    });
}
fn initial(s: &mut AssetServer, b: &mut Backend) -> Handle<Packet> {
    let h = s.load("reload.packet");
    until(s, b, |s| s.state(&h) != Some(AssetState::Pending), 1000);
    assert_eq!(s.state(&h), Some(AssetState::Ready));
    h
}
fn value(s: &AssetServer, h: &Handle<Packet>) -> u8 {
    s.with_ready(h, |p| p.0[0]).unwrap()
}

#[test]
fn reload_keeps_public_identity_old_resource_and_counts_both_versions_until_complete() {
    let mut s = server(Default::default());
    let mut b = Backend::default();
    sequential(&mut s);
    let h = initial(&mut s, &mut b);
    let old = s.resident(&h).unwrap();
    let alias = s.load::<Packet>("reload.packet");
    let weak = h.downgrade();
    s.reload(&h).unwrap();
    until(&mut s, &mut b, |s| s.stats().cpu_bytes == 200, 0);
    assert_eq!(s.stats().ready, 1);
    assert_eq!(s.stats().pending, 0);
    assert_eq!(s.stats().live, 1);
    assert_eq!(s.stats().reload_pending, 1);
    for _ in 0..3 {
        let r = tick(&mut s, &mut b, 30);
        assert!(r.uploaded_bytes <= 30);
        assert_eq!(value(&s, &h), 0);
        assert_eq!(s.resident(&h), Some(old));
        assert_eq!(s.reload_state(&h), Some(ReloadState::Pending));
        assert_eq!(s.stats().gpu_bytes, 200);
        assert!(b.discarded.is_empty());
    }
    let r = tick(&mut s, &mut b, 10);
    assert_eq!(r.reloaded, 1);
    assert_eq!(r.completed, 0);
    assert_eq!(value(&s, &alias), 1);
    assert_eq!(h.key(), weak.upgrade().unwrap().key());
    assert_eq!(h, s.load::<Packet>("reload.packet"));
    assert_eq!(s.reload_state(&h), Some(ReloadState::Applied));
    assert_ne!(s.resident(&h), Some(old));
    assert_eq!(s.stats().cpu_bytes, 100);
    assert_eq!(s.stats().gpu_bytes, 100);
    assert_eq!(b.discarded, vec![(h.key(), Some(old))]);
    // A second successful refresh must release the first staging identity, not the public key.
    let prior = s.resident(&h);
    s.reload(&h).unwrap();
    until(
        &mut s,
        &mut b,
        |s| s.reload_state(&h) == Some(ReloadState::Applied),
        1000,
    );
    assert_eq!(value(&s, &h), 2);
    assert_ne!(s.resident(&h), prior);
    assert_ne!(b.discarded[1].0, h.key());
    s.clear(&mut b);
    assert!(b.progress.is_empty());
    assert_eq!(s.stats().cpu_bytes, 0);
    assert_eq!(s.stats().gpu_bytes, 0);
}

#[test]
fn decoding_and_backend_failures_keep_ready_version_and_allow_recovery() {
    for reject in 0..=4 {
        let mut s = server(Default::default());
        let mut b = Backend::default();
        sequential(&mut s);
        let h = initial(&mut s, &mut b);
        let old = s.resident(&h);
        if reject == 0 {
            s.register_loader::<Packet>(|_| Err("broken source".into()));
        }
        b.reject = reject;
        s.reload(&h).unwrap();
        until(
            &mut s,
            &mut b,
            |s| matches!(s.reload_state(&h), Some(ReloadState::Failed(_))),
            1000,
        );
        assert_eq!(s.state(&h), Some(AssetState::Ready));
        assert_eq!(s.resident(&h), old);
        assert_eq!(value(&s, &h), 0);
        assert_eq!(s.stats().cpu_bytes, 100);
        assert_eq!(s.stats().gpu_bytes, 100);
        assert_eq!(s.stats().failed, 0);
        assert!(!b.discarded.iter().any(|(k, _)| *k == h.key()));
        b.reject = 0;
        sequential(&mut s);
        s.reload(&h).unwrap();
        until(
            &mut s,
            &mut b,
            |s| s.reload_state(&h) == Some(ReloadState::Applied),
            1000,
        );
        assert_eq!(s.stats().reload_pending, 0);
        s.clear(&mut b);
        assert!(b.progress.is_empty());
    }
}

#[test]
fn failed_reload_error_is_charged_to_the_inactive_cache_budget() {
    let mut s = server(AssetServerConfig {
        cache_bytes: 600,
        ..Default::default()
    });
    let mut b = Backend::default();
    sequential(&mut s);
    let h = initial(&mut s, &mut b);
    assert!(s.entries[&h.key()].cache_cost() < 600);
    s.register_loader::<Packet>(|_| Err("source error ".repeat(100)));
    s.reload(&h).unwrap();
    until(
        &mut s,
        &mut b,
        |s| matches!(s.reload_state(&h), Some(ReloadState::Failed(_))),
        1000,
    );
    assert!(s.entries[&h.key()].cache_cost() > 600);
    assert_eq!(value(&s, &h), 0);
    drop(h);
    tick(&mut s, &mut b, 1000);
    assert!(s.entries.is_empty());
    assert!(b.progress.is_empty());
    assert_eq!(s.stats().cached_bytes, 0);
}

#[test]
fn superseded_partial_upload_is_discarded_and_never_published() {
    let mut s = server(Default::default());
    let mut b = Backend::default();
    sequential(&mut s);
    let h = initial(&mut s, &mut b);
    let old = s.resident(&h);
    s.reload(&h).unwrap();
    until(&mut s, &mut b, |s| s.stats().cpu_bytes == 200, 0);
    tick(&mut s, &mut b, 30);
    let first = s.reloads[&h.key()];
    s.reload(&h).unwrap();
    let latest = s.reloads[&h.key()];
    assert_ne!(first, latest);
    tick(&mut s, &mut b, 0);
    assert_eq!(s.resident(&h), old);
    assert!(b.discarded.contains(&(first, None)));
    assert_eq!(value(&s, &h), 0);
    until(
        &mut s,
        &mut b,
        |s| s.reload_state(&h) == Some(ReloadState::Applied),
        1000,
    );
    assert_eq!(value(&s, &h), 2);
    assert_eq!(s.entries.len(), 1);
    s.clear(&mut b);
    assert!(b.progress.is_empty());
}

#[test]
fn superseded_worker_completion_cannot_overwrite_a_newer_ready_version() {
    let mut s = server(Default::default());
    let mut b = Backend::default();
    sequential(&mut s);
    let h = initial(&mut s, &mut b);
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let _release_on_panic = ReleaseGate(gate.clone());
    let g = gate.clone();
    let (tx, rx) = mpsc::channel();
    s.register_loader::<Packet>(move |_| {
        tx.send(()).unwrap();
        let (lock, cv) = &*g;
        let _guard = cv.wait_while(lock.lock().unwrap(), |open| !*open).unwrap();
        Ok(Decoded::new(Packet(vec![9; 100]), 100, 100))
    });
    s.reload(&h).unwrap();
    rx.recv_timeout(Duration::from_secs(5)).unwrap();
    s.register_loader::<Packet>(|_| Ok(Decoded::new(Packet(vec![7; 100]), 100, 100)));
    s.reload(&h).unwrap();
    until(
        &mut s,
        &mut b,
        |s| s.reload_state(&h) == Some(ReloadState::Applied),
        1000,
    );
    *gate.0.lock().unwrap() = true;
    gate.1.notify_all();
    until(&mut s, &mut b, |s| s.stats().outstanding_jobs == 0, 1000);
    assert_eq!(value(&s, &h), 7);
    assert_eq!(s.stats().queued_cpu_bytes, 0);
    assert_eq!(s.reload_state(&h), Some(ReloadState::Applied));
    assert_eq!(s.entries.len(), 1);
    s.clear(&mut b);
}

#[test]
fn reload_admission_is_bounded_and_rejection_preserves_the_accepted_attempt() {
    let mut s = server(AssetServerConfig {
        max_pending: 1,
        ..Default::default()
    });
    let mut b = Backend::default();
    sequential(&mut s);
    let h = initial(&mut s, &mut b);
    s.reload(&h).unwrap();
    let accepted = s.reloads[&h.key()];
    for _ in 0..20 {
        assert!(s.reload(&h).unwrap_err().contains("limit"));
    }
    assert_eq!(s.entries.len(), 2);
    assert_eq!(s.reloads[&h.key()], accepted);
    assert!(!s.entries[&accepted].cancelled.load(Ordering::Acquire));
    until(
        &mut s,
        &mut b,
        |s| s.reload_state(&h) == Some(ReloadState::Applied),
        1000,
    );
    assert_eq!(value(&s, &h), 1);
    s.clear(&mut b);
}

#[test]
fn last_lease_cancels_replacement_even_when_original_is_retained_in_cache() {
    let mut s = server(Default::default());
    let mut b = Backend::default();
    sequential(&mut s);
    let h = initial(&mut s, &mut b);
    let key = h.key();
    let old = s.resident(&h);
    s.reload(&h).unwrap();
    until(&mut s, &mut b, |s| s.stats().cpu_bytes == 200, 0);
    tick(&mut s, &mut b, 20);
    let stage = s.reloads[&key];
    drop(h);
    tick(&mut s, &mut b, 1000);
    assert!(b.discarded.contains(&(stage, None)));
    let h = s.load::<Packet>("reload.packet");
    assert_eq!(h.key(), key);
    assert_eq!(value(&s, &h), 0);
    assert_eq!(s.resident(&h), old);
    assert_eq!(s.reload_state(&h), Some(ReloadState::Idle));
    assert_eq!(s.stats().cpu_bytes, 100);
    s.clear(&mut b);
}

#[test]
fn clear_releases_both_versions_and_stale_completions_do_not_resurrect_them() {
    let mut s = server(Default::default());
    let mut b = Backend::default();
    sequential(&mut s);
    let h = initial(&mut s, &mut b);
    s.reload(&h).unwrap();
    until(&mut s, &mut b, |s| s.stats().cpu_bytes == 200, 0);
    tick(&mut s, &mut b, 1);
    s.clear(&mut b);
    assert_eq!(b.discarded.len(), 2);
    assert!(b.progress.is_empty());
    assert_eq!(s.state(&h), None);
    assert_eq!(s.reload_state(&h), None);
    until(&mut s, &mut b, |s| s.stats().outstanding_jobs == 0, 1000);
    assert_eq!(s.stats().cpu_bytes, 0);
    assert_eq!(s.stats().gpu_bytes, 0);
    assert_eq!(s.stats().reload_pending, 0);
    assert!(s.entries.is_empty());
}

#[test]
fn foreign_and_unready_handles_are_rejected_without_mutating_the_server() {
    let mut s = server(Default::default());
    let mut other = server(Default::default());
    let mut b = Backend::default();
    sequential(&mut s);
    sequential(&mut other);
    let foreign = initial(&mut other, &mut b);
    assert!(s.reload(&foreign).unwrap_err().contains("unknown"));
    let h = s.load::<Packet>("pending.packet");
    assert!(s.reload(&h).unwrap_err().contains("Ready"));
    until(
        &mut s,
        &mut b,
        |s| s.state(&h) == Some(AssetState::Ready),
        1000,
    );
    s.set_registry(AssetRegistry::default());
    assert_eq!(s.reload_state(&h), Some(ReloadState::Idle));
    s.clear(&mut b);
    other.clear(&mut b);
}

struct Fixture(std::path::PathBuf);
impl Fixture {
    fn new() -> Self {
        let base = crate::test_artifacts("");
        let path = base.join(format!("reload-test-{}", AssetId::random().unwrap()));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn root(&self) -> AssetRoot {
        AssetRoot::discover(Some(&self.0)).unwrap()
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
                .starts_with("reload-test-")
        );
        std::fs::remove_dir_all(path).unwrap();
    }
}

#[test]
fn registered_identity_follows_renames_but_missing_ids_cannot_switch_to_another_asset() {
    let f = Fixture::new();
    let root = f.root();
    std::fs::write(f.0.join("a.dds"), b"custom decoder fixture").unwrap();
    crate::create_metadata(&root, &[]).unwrap();
    let registry = AssetRegistry::scan(&root).unwrap();
    let id = registry.metadata("a.dds").unwrap().unwrap().id;
    let mut s = AssetServer::new(root.clone(), registry, Default::default()).unwrap();
    s.register_loader::<Packet>(|context| {
        Ok(Decoded::new(
            Packet(vec![u8::from(context.path.as_str() == "renamed.dds"); 100]),
            100,
            100,
        ))
    });
    let mut b = Backend::default();
    let h = s.load::<Packet>("a.dds");
    until(
        &mut s,
        &mut b,
        |s| s.state(&h) == Some(AssetState::Ready),
        1000,
    );
    s.set_registry(AssetRegistry::default());
    assert!(s.reload(&h).unwrap_err().contains("absent"));
    assert_eq!(value(&s, &h), 0);
    std::fs::rename(f.0.join("a.dds"), f.0.join("renamed.dds")).unwrap();
    std::fs::rename(f.0.join("a.dds.meta"), f.0.join("renamed.dds.meta")).unwrap();
    s.set_registry(AssetRegistry::scan(&root).unwrap());
    s.reload(&h).unwrap();
    until(
        &mut s,
        &mut b,
        |s| s.reload_state(&h) == Some(ReloadState::Applied),
        1000,
    );
    assert_eq!(value(&s, &h), 1);
    assert_eq!(s.load::<Packet>("renamed.dds"), h);
    assert_eq!(
        s.load::<Packet>(AssetRequest::Id {
            id,
            path_hint: "a.dds".into()
        }),
        h
    );
    s.clear(&mut b);
}

#[test]
fn packed_roots_refuse_reload_without_starting_any_work() {
    let f = Fixture::new();
    let mut stream = std::io::Cursor::new(Vec::new());
    crate::pack::write_pack(&mut stream, std::iter::empty()).unwrap();
    let path = f.0.join("assets.pak");
    std::fs::write(&path, stream.into_inner()).unwrap();
    let root = AssetRoot::discover(Some(&path)).unwrap();
    let mut s = AssetServer::new(root, AssetRegistry::default(), Default::default()).unwrap();
    sequential(&mut s);
    let mut b = Backend::default();
    let h = initial(&mut s, &mut b);
    assert!(s.reload(&h).unwrap_err().contains("immutable"));
    assert_eq!(s.reload_state(&h), Some(ReloadState::Idle));
    assert_eq!(s.stats().outstanding_jobs, 0);
    assert_eq!(s.entries.len(), 1);
    s.clear(&mut b);
}

#[test]
fn clear_during_decode_then_new_load_ignores_the_old_completion() {
    let mut s = server(Default::default());
    let mut b = Backend::default();
    sequential(&mut s);
    let h = initial(&mut s, &mut b);
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let g = gate.clone();
    let _release_on_panic = ReleaseGate(gate.clone());
    let (tx, rx) = mpsc::channel();
    s.register_loader::<Packet>(move |_| {
        tx.send(()).unwrap();
        let (lock, cv) = &*g;
        let _guard = cv.wait_while(lock.lock().unwrap(), |open| !*open).unwrap();
        Ok(Decoded::new(Packet(vec![9; 100]), 100, 100))
    });
    s.reload(&h).unwrap();
    rx.recv_timeout(Duration::from_secs(5)).unwrap();
    s.clear(&mut b);
    s.register_loader::<Packet>(|_| Ok(Decoded::new(Packet(vec![7; 100]), 100, 100)));
    let new = initial(&mut s, &mut b);
    assert_ne!(h.key(), new.key());
    *gate.0.lock().unwrap() = true;
    gate.1.notify_all();
    until(&mut s, &mut b, |s| s.stats().outstanding_jobs == 0, 1000);
    assert_eq!(value(&s, &new), 7);
    assert_eq!(s.state(&h), None);
    assert_eq!(s.stats().queued_cpu_bytes, 0);
    assert_eq!(s.entries.len(), 1);
    s.clear(&mut b);
}
