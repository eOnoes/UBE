use super::*;
use std::sync::mpsc;

struct Packet(Vec<u8>);
#[derive(Default)]
struct Backend;
impl AssetUploader for Backend {
    fn step(
        &mut self,
        _: AssetKey,
        _: &AssetPayload,
        _: UploadAllowance,
    ) -> Result<UploadStep, String> {
        Ok(UploadStep {
            bytes: 0,
            reused_bytes: 0,
            pending_gpu_bytes: 0,
            ready: Some(ResidentAsset {
                token: 1,
                gpu_bytes: 0,
            }),
        })
    }
    fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {}
}
fn server(limit: usize) -> AssetServer {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let root = AssetRoot::select(Some(&path), None, &path, &path).unwrap();
    let mut server = AssetServer::new(
        root,
        AssetRegistry::default(),
        AssetServerConfig {
            max_decoded_bytes: limit,
            cache_bytes: 0,
            cache_entries: 0,
            ..Default::default()
        },
    )
    .unwrap();
    let sequence = AtomicUsize::new(0);
    server.register_loader::<Packet>(move |_| {
        let byte = sequence.fetch_add(1, Ordering::SeqCst) as u8;
        Ok(Decoded::new(Packet(vec![byte; 100]), 100, 0))
    });
    server
}
fn tick(server: &mut AssetServer) {
    server.commit(
        CommitBudget {
            bytes: 1024,
            time: Duration::from_millis(20),
        },
        &mut Backend,
    );
}
fn wait(server: &mut AssetServer, ready: impl Fn(&AssetServer) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready(server) {
        assert!(Instant::now() < deadline);
        tick(server);
        thread::sleep(Duration::from_millis(1));
    }
}
#[test]
fn worker_reads_the_exact_ready_allocation_without_cloning_the_model() {
    let mut server = server(1024);
    let handle = server.load::<Packet>("snapshot.packet");
    assert!(server.ready_snapshot(&handle).unwrap().is_none());
    wait(&mut server, |s| s.state(&handle) == Some(AssetState::Ready));
    let original = server
        .with_ready(&handle, |p| p.0.as_ptr() as usize)
        .unwrap();
    let snapshot = server.ready_snapshot(&handle).unwrap().unwrap();
    let alias = server.ready_snapshot(&handle).unwrap().unwrap();
    assert!(snapshot.same_revision(&alias));
    assert_eq!(snapshot.key(), handle.key());
    assert_eq!(snapshot.declared_cpu_bytes(), 100);
    assert_eq!(server.stats().cpu_bytes, 100);
    assert_eq!(server.cpu_snapshots.borrow().len(), 1);
    let owner = thread::current().id();
    let worker = thread::spawn(move || {
        assert_ne!(thread::current().id(), owner);
        assert_eq!(snapshot.0.as_ptr() as usize, original);
        assert_eq!(snapshot.0, vec![0; 100]);
    });
    worker.join().unwrap();
    drop(alias);
    drop(handle);
    tick(&mut server);
    assert_eq!(server.stats().cpu_bytes, 0);
    assert_eq!(server.stats().live, 0);
}
#[test]
fn old_and_new_revision_bytes_remain_counted_through_reload_clear_and_worker_release() {
    let mut server = server(1024);
    let handle = server.load::<Packet>("snapshot.packet");
    wait(&mut server, |s| s.state(&handle) == Some(AssetState::Ready));
    let old = server.ready_snapshot(&handle).unwrap().unwrap();
    let old_revision = server.ready_revision(&handle).unwrap();
    server.reload(&handle).unwrap();
    wait(&mut server, |s| {
        s.reload_state(&handle) == Some(ReloadState::Applied)
    });
    let new = server.ready_snapshot(&handle).unwrap().unwrap();
    assert!(!old.same_revision(&new));
    assert_ne!(server.ready_revision(&handle).unwrap(), old_revision);
    assert_eq!(old.key(), new.key());
    assert_eq!(old.0, vec![0; 100]);
    assert_eq!(new.0, vec![1; 100]);
    assert_eq!(server.stats().cpu_bytes, 200);
    server.clear_and_wait(&mut Backend).unwrap();
    assert_eq!(server.stats().live, 0);
    assert_eq!(server.stats().gpu_bytes, 0);
    assert_eq!(server.stats().cpu_bytes, 200);
    drop(new);
    assert_eq!(server.stats().cpu_bytes, 100);
    let (send, receive) = mpsc::channel();
    let (released, done) = mpsc::channel();
    let worker = thread::spawn(move || {
        assert_eq!(old.0, vec![0; 100]);
        receive.recv().unwrap();
        drop(old);
        released.send(()).unwrap();
    });
    assert_eq!(server.stats().cpu_bytes, 100);
    send.send(()).unwrap();
    done.recv_timeout(Duration::from_secs(5)).unwrap();
    worker.join().unwrap();
    // In particular, this must invalidate a cached total after a worker drop.
    assert_eq!(server.stats().cpu_bytes, 0);
    assert!(server.cpu_snapshots.borrow().is_empty());
}
#[test]
fn retained_revision_admission_is_bounded_and_recovers_after_release() {
    let mut server = server(150);
    let handle = server.load::<Packet>("snapshot.packet");
    wait(&mut server, |s| s.state(&handle) == Some(AssetState::Ready));
    let old = server.ready_snapshot(&handle).unwrap().unwrap();
    let alias = server.ready_snapshot(&handle).unwrap().unwrap();
    server.reload(&handle).unwrap();
    wait(&mut server, |s| {
        s.reload_state(&handle) == Some(ReloadState::Applied)
    });
    let error = server.ready_snapshot(&handle).err().unwrap();
    assert!(error.contains("retained-revision budget"));
    assert_eq!(server.with_ready(&handle, |p| p.0[0]), Some(1));
    assert_eq!(server.stats().cpu_bytes, 200);
    drop(old);
    assert!(server.ready_snapshot(&handle).is_err());
    drop(alias);
    let latest = server.ready_snapshot(&handle).unwrap().unwrap();
    assert_eq!(latest.0[0], 1);
    assert_eq!(server.stats().cpu_bytes, 100);
    drop(latest);
    drop(handle);
    tick(&mut server);
    assert_eq!(server.stats().cpu_bytes, 0);
}
