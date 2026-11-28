//! Actual Windows sharing denial, not a mocked error or relaxed repair assertion.
use super::*;
use std::{
    os::windows::fs::OpenOptionsExt,
    time::{Duration, Instant},
};

fn corrupt(f: &Fixture, snapshot: &CookSnapshot) -> (PathBuf, Vec<u8>, Vec<u8>) {
    let built = get_or_build(&f.cache(), snapshot, |_| Ok(b"payload".to_vec())).unwrap();
    let complete = fs::read(&built.path).unwrap();
    let mut damaged = complete.clone();
    damaged[0] ^= 1;
    fs::write(&built.path, &damaged).unwrap();
    (built.path, complete, damaged)
}
fn hold_delete(path: &Path) -> fs::File {
    // Readers/writers remain allowed, but atomic replacement is denied while
    // this handle lives. The fixture never changes ACLs or permissions.
    fs::OpenOptions::new()
        .read(true)
        .share_mode(1 | 2)
        .open(path)
        .unwrap()
}
fn no_temporaries(f: &Fixture) {
    assert!(
        !fs::read_dir(f.cache()).unwrap().any(|e| e
            .unwrap()
            .path()
            .extension()
            .is_some_and(|s| s == "tmp"))
    );
}
#[test]
fn transient_windows_delete_sharing_denial_recovers_atomically_after_release() {
    for hold in [150, 1000] {
        transient_denial(hold);
    }
}
fn transient_denial(hold_ms: u64) {
    let f = Fixture::new();
    let snapshot = f.snapshot("image.png");
    let (path, complete, damaged) = corrupt(&f, &snapshot);
    let held = hold_delete(&path);
    let (started, ready) = std::sync::mpsc::sync_channel(1);
    std::thread::scope(|scope| {
        let worker = scope.spawn(|| {
            get_or_build(&f.cache(), &snapshot, |_| {
                started.send(()).unwrap();
                Ok(b"payload".to_vec())
            })
        });
        ready.recv_timeout(Duration::from_secs(5)).unwrap();
        std::thread::sleep(Duration::from_millis(hold_ms));
        assert_eq!(
            fs::read(&path).unwrap(),
            damaged,
            "a denied repair changed the old object"
        );
        let premature = worker.is_finished();
        drop(held);
        let output = worker.join().unwrap();
        assert!(
            !premature,
            "corrupt repair gave up before the temporary sharing denial ended: {output:?}"
        );
        let output = output.unwrap();
        assert_eq!(output.status, CacheStatus::RebuiltCorrupt);
        assert_eq!(output.bytes, b"payload");
    });
    assert_eq!(fs::read(&path).unwrap(), complete);
    no_temporaries(&f);
    assert_eq!(
        get_or_build(&f.cache(), &snapshot, |_| panic!(
            "repaired object did not verify"
        ))
        .unwrap()
        .status,
        CacheStatus::Hit
    );
}
#[test]
fn persistent_windows_delete_sharing_denial_is_bounded_and_preserves_the_object() {
    let f = Fixture::new();
    let snapshot = f.snapshot("image.png");
    let (path, complete, damaged) = corrupt(&f, &snapshot);
    let held = hold_delete(&path);
    let start = Instant::now();
    let error = get_or_build(&f.cache(), &snapshot, |_| Ok(b"payload".to_vec())).unwrap_err();
    assert!(error.contains("replace corrupt cook object"), "{error}");
    assert!(
        start.elapsed() < Duration::from_secs(3),
        "persistent denial did not terminate"
    );
    assert_eq!(fs::read(&path).unwrap(), damaged);
    no_temporaries(&f);
    drop(held);
    assert_eq!(
        get_or_build(&f.cache(), &snapshot, |_| Ok(b"payload".to_vec()))
            .unwrap()
            .status,
        CacheStatus::RebuiltCorrupt
    );
    assert_eq!(fs::read(&path).unwrap(), complete);
    no_temporaries(&f);
}
