use super::*;
use crate::{AssetRegistry, AssetRoot, create_metadata};
use std::sync::{Arc, Barrier};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let base = crate::test_artifacts("");
        let p = base.join(format!("quota-test-{}", crate::AssetId::random().unwrap()));
        fs::create_dir(&p).unwrap();
        fs::create_dir(p.join("source")).unwrap();
        Self(p)
    }
    fn cache(&self) -> PathBuf {
        self.0.join("cache")
    }
    fn snapshot(&self, value: u8) -> CookSnapshot {
        fs::write(self.0.join("source/a.png"), [value]).unwrap();
        let root = AssetRoot::discover(Some(&self.0.join("source"))).unwrap();
        create_metadata(&root, &[]).unwrap();
        CookSnapshot::capture(
            &root,
            &AssetRegistry::scan(&root).unwrap(),
            "a.png",
            serde_json::json!({}),
            "quota-test-v1",
            Default::default(),
        )
        .unwrap()
    }
    fn build(&self, value: u8, policy: &CookCachePolicy) -> CookOutput {
        get_or_build_with_policy(&self.cache(), &self.snapshot(value), policy, |_| {
            Ok(vec![value; 100])
        })
        .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let base = crate::test_artifacts("");
        let p = self.0.canonicalize().unwrap();
        assert_eq!(p.parent(), Some(base.as_path()));
        assert!(
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("quota-test-")
        );
        fs::remove_dir_all(p).unwrap();
    }
}
fn old(path: &Path, seconds: u64) {
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(seconds))
        .unwrap();
}
#[test]
fn recency_and_byte_entry_quotas_keep_hits_and_returned_bytes_after_eviction() {
    let f = Fixture::new();
    let policy = CookCachePolicy {
        max_entries: 2,
        ..Default::default()
    };
    let a = f.build(1, &policy);
    let b = f.build(2, &policy);
    old(&a.path, 200);
    old(&b.path, 100);
    let hit = get_or_build_with_policy(&f.cache(), &f.snapshot(1), &policy, |_| {
        panic!("warm producer ran")
    })
    .unwrap();
    assert_eq!(hit.status, CacheStatus::Hit);
    let c = f.build(3, &policy);
    assert!(a.path.exists() && c.path.exists());
    assert!(!b.path.exists());
    assert_eq!(b.bytes, vec![2; 100]);
    assert_eq!(c.maintenance.evicted_objects, 1);
    assert!(c.maintenance.within_limits);
    let mut tighter = policy.clone();
    tighter.max_bytes = fs::metadata(&a.path).unwrap().len();
    let r = prune_cache(&f.cache(), &tighter).unwrap();
    assert!(r.within_limits);
    assert_eq!(r.objects_after, 1);
    assert!(r.bytes_after <= tighter.max_bytes);
}
#[test]
fn idle_age_and_recognized_orphans_are_pruned_without_touching_foreign_files() {
    let f = Fixture::new();
    let a = f.build(1, &Default::default());
    old(&a.path, 120);
    fs::write(f.cache().join("notes.txt"), b"keep me").unwrap();
    fs::write(f.cache().join(".ube-cook-foreign.tmp"), b"keep too").unwrap();
    fs::create_dir(f.cache().join("unrelated-folder")).unwrap();
    fs::write(
        f.cache().join(".ube-cook-123-456.tmp"),
        b"interrupted publication",
    )
    .unwrap();
    let p = CookCachePolicy {
        max_idle_age: Some(Duration::from_secs(60)),
        ..Default::default()
    };
    let before = inspect_cache(&f.cache(), &p).unwrap();
    assert_eq!(before.temporary_files, 1);
    assert!(a.path.exists());
    let r = prune_cache(&f.cache(), &p).unwrap();
    assert_eq!(r.evicted_objects, 1);
    assert_eq!(r.reclaimed_temporaries, 1);
    assert_eq!(r.foreign_entries, 3);
    assert_eq!(r.bytes_after, 0);
    assert_eq!(fs::read(f.cache().join("notes.txt")).unwrap(), b"keep me");
    assert!(f.cache().join("unrelated-folder").is_dir());
}
#[test]
fn too_large_objects_and_unrecognized_entries_fail_without_deleting_foreign_content() {
    let f = Fixture::new();
    let a = f.build(1, &Default::default());
    let original = fs::read(&a.path).unwrap();
    let p = CookCachePolicy {
        max_bytes: 1,
        ..Default::default()
    };
    assert!(
        get_or_build_with_policy(&f.cache(), &f.snapshot(2), &p, |_| Ok(vec![2; 100]))
            .unwrap_err()
            .contains("single cook object")
    );
    assert_eq!(fs::read(&a.path).unwrap(), original);
    let unknown = f.cache().join(format!("{}.ubec", "0".repeat(64)));
    fs::write(&unknown, b"unrecognized user data").unwrap();
    old(&unknown, 300);
    let p = CookCachePolicy {
        max_entries: 1,
        ..Default::default()
    };
    let r = prune_cache(&f.cache(), &p).unwrap();
    assert_eq!(r.unrecognized_objects, 1);
    assert_eq!(fs::read(&unknown).unwrap(), b"unrecognized user data");
    assert!(!a.path.exists());
    assert!(r.within_limits);
}
#[test]
fn simultaneous_producers_enforce_one_shared_quota_and_preserve_payloads() {
    let f = Fixture::new();
    let a = f.snapshot(1);
    let b = f.snapshot(2);
    let cache = f.cache();
    let gate = Arc::new(Barrier::new(2));
    let run = |snapshot: CookSnapshot, value: u8| {
        let gate = gate.clone();
        let cache = cache.clone();
        std::thread::spawn(move || {
            get_or_build_with_policy(
                &cache,
                &snapshot,
                &CookCachePolicy {
                    max_entries: 1,
                    ..Default::default()
                },
                |_| {
                    gate.wait();
                    Ok(vec![value; 100])
                },
            )
            .unwrap()
        })
    };
    let x = run(a, 1);
    let y = run(b, 2);
    assert_eq!(x.join().unwrap().bytes, vec![1; 100]);
    assert_eq!(y.join().unwrap().bytes, vec![2; 100]);
    let r = inspect_cache(
        &cache,
        &CookCachePolicy {
            max_entries: 1,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r.objects_after, 1);
    assert!(r.within_limits);
}
#[cfg(windows)]
#[test]
fn busy_files_and_reparse_entries_are_not_forced_and_quota_denials_are_visible() {
    use std::os::windows::fs::OpenOptionsExt;
    let f = Fixture::new();
    let a = f.build(1, &Default::default());
    old(&a.path, 100);
    let held = File::options()
        .read(true)
        .share_mode(1)
        .open(&a.path)
        .unwrap();
    let p = CookCachePolicy {
        max_entries: 1,
        ..Default::default()
    };
    let result = get_or_build_with_policy(&f.cache(), &f.snapshot(2), &p, |_| Ok(vec![2; 100]));
    assert!(result.err().unwrap().contains("quota cannot be satisfied"));
    assert!(a.path.exists());
    drop(held);
    let b = f.build(2, &p);
    assert!(!a.path.exists());
    assert!(b.maintenance.within_limits);
    let directory = f.cache().join(format!("{}.ubec", "0".repeat(64)));
    fs::create_dir(&directory).unwrap();
    let r = prune_cache(&f.cache(), &p).unwrap();
    assert_eq!(r.unsafe_entries, 1);
    assert!(!r.within_limits);
    assert!(directory.is_dir());
}
#[test]
fn invalid_policies_are_rejected_before_cache_creation() {
    let f = Fixture::new();
    let p = CookCachePolicy {
        max_entries: 0,
        ..Default::default()
    };
    assert!(
        get_or_build_with_policy(&f.cache(), &f.snapshot(1), &p, |_| panic!(
            "invalid-policy producer ran"
        ))
        .is_err()
    );
    assert!(!f.cache().exists());
    assert!(prune_cache(&f.cache(), &p).is_err());
    assert!(!f.cache().exists());
    assert!(
        CookCachePolicy {
            max_bytes: 0,
            ..Default::default()
        }
        .validate()
        .is_err()
    );
}

#[test]
fn maintenance_waits_for_an_active_cache_operation_and_owned_bytes_remain_valid() {
    let f = Fixture::new();
    let output = f.build(7, &Default::default());
    std::thread::scope(|scope| {
        let lock = CacheLock::acquire(&f.cache()).unwrap();
        let cache = f.cache();
        let (started, entry) = std::sync::mpsc::channel();
        let (done, exit) = std::sync::mpsc::channel();
        scope.spawn(move || {
            started.send(()).unwrap();
            done.send(prune_cache(
                &cache,
                &CookCachePolicy {
                    max_idle_age: Some(Duration::ZERO),
                    ..Default::default()
                },
            ))
            .unwrap();
        });
        entry.recv_timeout(Duration::from_secs(1)).unwrap();
        assert!(exit.recv_timeout(Duration::from_millis(50)).is_err());
        assert!(output.path.exists());
        drop(lock);
        assert!(
            exit.recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap()
                .within_limits
        );
    });
    assert!(!output.path.exists());
    assert_eq!(output.bytes, vec![7; 100]);
}

#[cfg(windows)]
#[test]
fn directory_lease_prevents_cache_root_replacement_during_maintenance() {
    let f = Fixture::new();
    let output = f.build(1, &Default::default());
    let cache = f.cache().canonicalize().unwrap();
    let moved = f.0.join("moved-cache");
    assert_eq!(cache.parent(), Some(f.0.as_path()));
    assert_eq!(moved.parent(), Some(f.0.as_path()));
    let held = CacheLock::acquire(&cache).unwrap();
    assert!(fs::rename(&cache, &moved).is_err());
    assert!(output.path.exists());
    drop(held);
    fs::rename(&cache, &moved).unwrap();
    assert!(moved.is_dir());
}
