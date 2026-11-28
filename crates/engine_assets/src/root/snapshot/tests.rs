use super::*;
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let base = crate::test_artifacts("");
        let path = base.join(format!(
            "asset-snapshot-test-{}",
            crate::AssetId::random().unwrap()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn root(&self) -> AssetRoot {
        AssetRoot::select(Some(&self.0), None, &self.0, &self.0).unwrap()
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
                .starts_with("asset-snapshot-test-")
        );
        fs::remove_dir_all(p).unwrap();
    }
}
#[test]
fn captured_files_stay_stable_originals_editable_namespace_and_clone_cleanup_are_real() {
    let f = Fixture::new();
    fs::write(f.0.join("a.bin"), b"old").unwrap();
    fs::create_dir(f.0.join("models")).unwrap();
    fs::write(f.0.join("models/a.gltf"), b"{}").unwrap();
    fs::write(f.0.join("models/dep.bin"), b"123").unwrap();
    let pin = f.root().pin_for_replay(Default::default()).unwrap();
    let private = pin.root().path().to_path_buf();
    assert_ne!(private, f.0);
    assert_eq!(pin.origin(), f.0);
    assert_eq!(
        pin.stats(),
        AssetSnapshotStats {
            files: 3,
            directories: 2,
            bytes: 8
        }
    );
    fs::write(f.0.join("a.bin"), b"new").unwrap();
    fs::write(f.0.join("new.bin"), b"new source").unwrap();
    assert_eq!(&*pin.root().read_view("a.bin", 32).unwrap(), b"old");
    assert!(pin.root().resolve("new.bin").is_err());
    assert!(fs::write(private.join("a.bin"), b"overwrite").is_err());
    fs::write(private.join("rogue.bin"), b"not captured").unwrap();
    assert!(pin.root().read_view("rogue.bin", 32).is_err());
    let model = pin.root().resolve("models/a.gltf").unwrap();
    assert!(
        pin.root()
            .resolve_dependency(&model, "dep.bin")
            .unwrap()
            .is_some()
    );
    assert!(
        pin.root()
            .resolve_dependency(&model, "../rogue.bin")
            .is_err()
    );
    let clone = pin.root().clone();
    let again = clone.pin_for_replay(Default::default()).unwrap();
    assert_eq!(pin.fingerprint(), again.fingerprint());
    drop(again);
    drop(pin);
    assert!(private.exists());
    drop(clone);
    assert!(!private.exists());
    assert!(f.0.join("a.bin").exists());
}
#[test]
fn fingerprint_tracks_all_captured_bytes_names_metadata_and_not_physical_location() {
    let a = Fixture::new();
    let b = Fixture::new();
    for f in [&a, &b] {
        fs::write(f.0.join("x.bin"), b"same").unwrap();
        fs::write(f.0.join("x.bin.meta"), b"metadata").unwrap();
    }
    let x = a.root().pin_for_replay(Default::default()).unwrap();
    let y = b.root().pin_for_replay(Default::default()).unwrap();
    assert_eq!(x.fingerprint(), y.fingerprint());
    fs::write(b.0.join("x.bin.meta"), b"different").unwrap();
    let z = b.root().pin_for_replay(Default::default()).unwrap();
    assert_ne!(x.fingerprint(), z.fingerprint());
    assert_eq!(&*y.root().read_view("x.bin.meta", 32).unwrap(), b"metadata");
}
#[test]
fn limits_bound_enumeration_copy_and_reuse_without_modifying_originals() {
    let f = Fixture::new();
    fs::write(f.0.join("x.bin"), b"1234").unwrap();
    let root = f.root();
    assert!(
        root.pin_for_replay(AssetSnapshotLimits {
            max_entries: 1,
            max_bytes: 32
        })
        .is_err()
    );
    assert!(
        root.pin_for_replay(AssetSnapshotLimits {
            max_entries: 8,
            max_bytes: 3
        })
        .is_err()
    );
    assert!(
        root.pin_for_replay(AssetSnapshotLimits {
            max_entries: 0,
            max_bytes: 32
        })
        .is_err()
    );
    assert!(
        root.pin_for_replay(AssetSnapshotLimits {
            max_entries: 8,
            max_bytes: 0
        })
        .is_err()
    );
    assert_eq!(fs::read(f.0.join("x.bin")).unwrap(), b"1234");
    let pin = root.pin_for_replay(Default::default()).unwrap();
    assert!(
        pin.root()
            .pin_for_replay(AssetSnapshotLimits {
                max_entries: 1,
                max_bytes: 32
            })
            .is_err()
    );
    assert!(
        pin.root()
            .pin_for_replay(AssetSnapshotLimits {
                max_entries: 8,
                max_bytes: 3
            })
            .is_err()
    );
}
#[test]
fn packed_capture_fingerprints_actual_private_mapping_after_source_replacement() {
    fn write(path: &Path, bytes: &[u8]) {
        let mut file = File::create(path).unwrap();
        crate::pack::write_pack(
            &mut file,
            [Ok(crate::pack::PackInput {
                path: "font.ttf".into(),
                kind: crate::pack::PackKind::Font,
                metadata: crate::AssetMetadata {
                    id: "00000000000000000000000000000001".parse().unwrap(),
                    importer: "font".into(),
                    settings: Default::default(),
                },
                bytes: bytes.to_vec(),
            })],
        )
        .unwrap();
    }
    let f = Fixture::new();
    let path = f.0.join("input.pak");
    write(&path, b"first");
    let root = AssetRoot::select(Some(&path), None, &f.0, &f.0).unwrap();
    let pin = root.pin_for_replay(Default::default()).unwrap();
    let before = pin.fingerprint().to_string();
    write(&path, b"other");
    assert_eq!(
        before,
        root.pin_for_replay(Default::default())
            .unwrap()
            .fingerprint()
    );
    assert_eq!(&*pin.root().read_view("font.ttf", 32).unwrap(), b"first");
    let next = AssetRoot::select(Some(&path), None, &f.0, &f.0)
        .unwrap()
        .pin_for_replay(Default::default())
        .unwrap();
    assert_ne!(before, next.fingerprint());
}

#[test]
fn capture_rejects_reparse_and_overdeep_sources_without_following_targets() {
    use std::os::windows::process::CommandExt;
    let f = Fixture::new();
    let target = Fixture::new();
    fs::write(target.0.join("sentinel.bin"), b"leave target intact").unwrap();
    let link = f.0.join("junction");
    struct Link(PathBuf);
    impl Drop for Link {
        fn drop(&mut self) {
            if fs::symlink_metadata(&self.0).is_ok() {
                let _ = fs::remove_dir(&self.0);
            }
        }
    }
    // Windows PowerShell's junction provider cannot preserve verbatim-path
    // targets returned by canonicalize. Use the equivalent drive path only
    // for junction creation; keep canonical paths for containment checks.
    let quote = |p: &Path| {
        let path = p.to_string_lossy();
        let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
        format!("'{}'", path.replace('\'', "''"))
    };
    let script = format!(
        "New-Item -ItemType Junction -Path {} -Target {} -ErrorAction Stop | Out-Null",
        quote(&link),
        quote(&target.0)
    );
    let result = std::process::Command::new("powershell.exe")
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &script,
        ])
        .creation_flags(0x08000000)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    let guard = Link(link.clone());
    assert_eq!(fs::canonicalize(&link).unwrap(), target.0);
    let error = f.root().pin_for_replay(Default::default()).unwrap_err();
    assert!(error.to_string().contains("reparse"));
    drop(guard);
    assert_eq!(
        fs::read(target.0.join("sentinel.bin")).unwrap(),
        b"leave target intact"
    );
    let mut folder = f.0.clone();
    for _ in 0..65 {
        folder = folder.join("next");
        fs::create_dir(&folder).unwrap();
    }
    assert!(
        f.root()
            .pin_for_replay(Default::default())
            .unwrap_err()
            .to_string()
            .contains("depth")
    );
}
