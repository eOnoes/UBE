use super::*;
use std::io::Cursor;
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let base = crate::test_artifacts("");
        let p = base.join(format!(
            "pack-codec-test-{}-{}",
            std::process::id(),
            engine_core::AssetId::random().unwrap()
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn file(&self, b: &[u8]) -> PathBuf {
        let p = self.0.join("assets.pak");
        fs::write(&p, b).unwrap();
        p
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
                .starts_with("pack-codec-test-")
        );
        fs::remove_dir_all(p).unwrap();
    }
}
fn input(id: u128, path: &str, bytes: &[u8]) -> PackInput {
    PackInput {
        path: path.into(),
        kind: PackKind::Font,
        metadata: AssetMetadata {
            id: format!("{id:032x}").parse().unwrap(),
            importer: "font".into(),
            settings: BTreeMap::new(),
        },
        bytes: bytes.to_vec(),
    }
}
fn packed() -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    let report = write_pack(
        &mut out,
        [
            Ok(input(1, "fonts/a.ttf", b"font bytes")),
            Ok(input(2, "fonts/b.ttf", b"font bytes")),
            Ok(input(3, "fonts/c.ttf", b"different")),
        ],
    )
    .unwrap();
    assert_eq!(
        (report.entries, report.unique_blobs, report.payload_bytes),
        (3, 2, 19)
    );
    out.into_inner()
}
fn alter_index(bytes: &[u8], f: impl FnOnce(&mut serde_json::Value)) -> Vec<u8> {
    let payload = u64::from_le_bytes(bytes[16..24].try_into().unwrap()) as usize;
    let start = HEADER + payload;
    let mut v = serde_json::from_slice(&bytes[start..]).unwrap();
    f(&mut v);
    let index = serde_json::to_vec(&v).unwrap();
    let mut out = bytes[..start].to_vec();
    out[12..16].copy_from_slice(&(index.len() as u32).to_le_bytes());
    out[24..HEADER].copy_from_slice(crate::cook_cache::content_hash(&index).as_bytes());
    out.extend(index);
    out
}
#[test]
fn deterministic_streamed_roundtrip_preserves_ids_and_deduplicates_blob_views() {
    let f = Fixture::new();
    let bytes = packed();
    assert_eq!(bytes, packed());
    let path = f.file(&bytes);
    let pack = MappedPack::open(&path).unwrap();
    assert_eq!(pack.entries().count(), 3);
    let id = format!("{:032x}", 2).parse().unwrap();
    assert_eq!(pack.entry(id).unwrap().path, "fonts/b.ttf");
    let a = pack.read("fonts/a.ttf", 10).unwrap();
    let b = pack.read("fonts/b.ttf", 10).unwrap();
    assert_eq!(&*a, b"font bytes");
    assert_eq!(a.as_ptr(), b.as_ptr());
    assert!(pack.read("fonts/a.ttf", 9).is_err());
    assert!(
        pack.read("missing.ttf", 100)
            .unwrap_err()
            .contains("missing")
    );
    assert!(pack.read("../escape", 100).is_err());
    pack.verify_all().unwrap();
}
#[test]
fn mapped_private_snapshot_survives_original_replacement_and_outlives_catalog() {
    let f = Fixture::new();
    let path = f.file(&packed());
    let pack = MappedPack::open(&path).unwrap();
    let private = pack.backing.path.clone();
    let view = pack.read("fonts/a.ttf", 100).unwrap();
    assert!(fs::OpenOptions::new().write(true).open(&private).is_err());
    fs::write(&path, b"replaced original bundle").unwrap();
    assert_eq!(&*view, b"font bytes");
    drop(pack);
    assert_eq!(&*view, b"font bytes");
    assert!(private.exists());
    drop(view);
    assert!(!private.exists());
}
#[test]
fn index_header_ranges_paths_ids_and_metadata_corruption_fail() {
    let f = Fixture::new();
    let good = packed();
    let mut bad = Vec::new();
    for n in [0, 7, HEADER - 1, good.len() - 1] {
        bad.push(good[..n].to_vec());
    }
    let mut b = good.clone();
    b[0] ^= 1;
    bad.push(b);
    let mut b = good.clone();
    b[8..12].copy_from_slice(&2u32.to_le_bytes());
    bad.push(b);
    let mut b = good.clone();
    b[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
    bad.push(b);
    let mut b = good.clone();
    b[16..24].copy_from_slice(&u64::MAX.to_le_bytes());
    bad.push(b);
    let mut b = good.clone();
    b[24] ^= 1;
    bad.push(b);
    for change in 0..10 {
        bad.push(alter_index(&good, |v| match change {
            0 => v["entries"][0]["path"] = "../escape".into(),
            1 => v["entries"][0]["path"] = "assets/fonts/a.ttf".into(),
            2 => v["entries"][1]["metadata"]["id"] = v["entries"][0]["metadata"]["id"].clone(),
            3 => v["entries"][1]["path"] = v["entries"][0]["path"].clone(),
            4 => v["entries"][2]["offset"] = 9.into(),
            5 => v["entries"][2]["offset"] = u64::MAX.into(),
            6 => v["entries"][0]["sha256"] = "X".repeat(64).into(),
            7 => v["entries"][0]["size"] = 0.into(),
            8 => v["entries"][0]["kind"] = "audio".into(),
            _ => v["entries"][0]["metadata"]["id"] = "0".repeat(32).into(),
        }));
    }
    for (i, bytes) in bad.iter().enumerate() {
        assert!(MappedPack::open(f.file(bytes)).is_err(), "bad index {i}");
    }
}
#[test]
fn lazy_blob_hash_failure_is_sticky_and_never_returns_corrupt_bytes() {
    let f = Fixture::new();
    let mut bytes = packed();
    bytes[HEADER] ^= 1;
    let pack = MappedPack::open(f.file(&bytes)).unwrap();
    for _ in 0..2 {
        assert!(pack.read("fonts/a.ttf", 100).unwrap_err().contains("hash"));
    }
    assert!(pack.read("fonts/c.ttf", 100).is_ok());
    assert!(pack.verify_all().is_err());
}
#[test]
fn writer_rejects_unsorted_duplicate_paths_invalid_types_and_producer_errors() {
    let mut out = Cursor::new(Vec::new());
    assert!(write_pack(&mut out, [Ok(input(2, "b", b"a")), Ok(input(1, "a", b"b"))]).is_err());
    assert!(
        write_pack(
            &mut Cursor::new(Vec::new()),
            [Ok(input(1, "a", b"a")), Ok(input(2, "a", b"b"))]
        )
        .is_err()
    );
    let mut item = input(1, "a", b"a");
    item.kind = PackKind::Audio;
    assert!(write_pack(&mut Cursor::new(Vec::new()), [Ok(item)]).is_err());
    assert!(
        write_pack(
            &mut Cursor::new(Vec::new()),
            [Ok(input(1, "a", b"a")), Err("producer failed".into())]
        )
        .unwrap_err()
        .contains("producer failed")
    );
}
#[test]
fn packed_root_registry_uses_original_ids_and_never_falls_back_to_loose_files() {
    let f = Fixture::new();
    let path = f.file(&packed());
    fs::create_dir(f.0.join("fonts")).unwrap();
    fs::write(
        f.0.join("fonts/missing.ttf"),
        b"loose fallback must not be read",
    )
    .unwrap();
    let root = crate::AssetRoot::discover(Some(&path)).unwrap();
    assert!(root.is_packed());
    assert!(root.mapped_bytes() > 0);
    let registry = crate::AssetRegistry::scan(&root).unwrap();
    let id = format!("{:032x}", 2).parse().unwrap();
    assert_eq!(
        registry
            .resolve(Some(id), "stale-name.ttf")
            .unwrap()
            .as_str(),
        "fonts/b.ttf"
    );
    assert_eq!(
        root.read_limited("assets/fonts/b.ttf", 100).unwrap(),
        b"font bytes"
    );
    assert!(root.resolve("fonts/b.ttf").is_err());
    assert!(
        root.read_view("fonts/missing.ttf", 100)
            .unwrap_err()
            .is_not_found()
    );
    assert!(root.read_view("../escape", 100).is_err());
}

#[test]
fn automatic_pack_precedence_fails_closed_instead_of_using_neighboring_loose_assets() {
    let f = Fixture::new();
    let exe = f.0.join("exe");
    let cwd = f.0.join("cwd");
    fs::create_dir(&exe).unwrap();
    fs::create_dir(&cwd).unwrap();
    fs::create_dir(exe.join("assets")).unwrap();
    let path = exe.join("assets.pak");
    fs::write(&path, packed()).unwrap();
    let root = crate::AssetRoot::select(None, None, &exe, &cwd).unwrap();
    assert!(root.is_packed());
    assert_eq!(root.source(), crate::AssetRootSource::Executable);
    drop(root);
    fs::write(&path, b"invalid bundle").unwrap();
    assert!(crate::AssetRoot::select(None, None, &exe, &cwd).is_err());
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(crate::AssetRoot::select(None, None, &exe, &cwd).is_err());
}
#[test]
fn exact_path_metadata_and_read_limits_and_empty_archive_are_explicit() {
    let f = Fixture::new();
    let mut item = input(1, &"a".repeat(4096), b"x");
    item.metadata
        .settings
        .insert("x".into(), serde_json::Value::String(String::new()));
    let overhead = serde_json::to_vec(&item.metadata).unwrap().len();
    item.metadata.settings.insert(
        "x".into(),
        serde_json::Value::String("a".repeat(64 * 1024 - overhead)),
    );
    let mut stream = Cursor::new(Vec::new());
    write_pack(&mut stream, [Ok(item)]).unwrap();
    let root = crate::AssetRoot::discover(Some(&f.file(&stream.into_inner()))).unwrap();
    assert_eq!(root.read_limited("a".repeat(4096), 1).unwrap(), b"x");
    assert!(matches!(
        root.read_limited("a".repeat(4096), 0),
        Err(crate::AssetPathError::TooLarge { .. })
    ));
    drop(root);
    let mut item = input(1, "a", b"x");
    item.metadata
        .settings
        .insert("x".into(), serde_json::Value::String("a".repeat(64 * 1024)));
    assert!(write_pack(&mut Cursor::new(Vec::new()), [Ok(item)]).is_err());
    assert!(
        write_pack(
            &mut Cursor::new(Vec::new()),
            [Ok(input(1, &"x".repeat(4097), b"x"))]
        )
        .is_err()
    );
    let mut stream = Cursor::new(Vec::new());
    let report = write_pack(&mut stream, std::iter::empty()).unwrap();
    assert_eq!(report.entries, 0);
    let pack = MappedPack::open(f.file(&stream.into_inner())).unwrap();
    assert_eq!(pack.entries().count(), 0);
    pack.verify_all().unwrap();
}

#[test]
fn packed_root_dependency_queries_do_not_follow_replaced_original_path_into_loose_files() {
    let f = Fixture::new();
    let path = f.file(&packed());
    let root = crate::AssetRoot::discover(Some(&path)).unwrap();
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let model = path.join("model.gltf");
    fs::write(&model, b"loose replacement").unwrap();
    fs::write(path.join("leaf.bin"), b"must not be resolved").unwrap();
    assert!(root.resolve_dependency(&model, "leaf.bin").is_err());
    assert_eq!(
        root.read_limited("fonts/a.ttf", 100).unwrap(),
        b"font bytes"
    );
    assert!(root.resolve("model.gltf").is_err());
}
