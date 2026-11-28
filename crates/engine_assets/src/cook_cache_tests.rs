use super::*;
#[cfg(windows)]
#[path = "cook_cache_contention_tests.rs"]
mod contention;
use crate::create_metadata;
use std::sync::{
    Arc, Barrier,
    atomic::{AtomicUsize, Ordering},
};

#[cfg(feature = "texture-cook")]
#[test]
fn real_texture_producer_uses_captured_pixels_and_preserves_complete_matching_dds() {
    let f = Fixture::new();
    let png = |pixel| {
        let mut data = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(8, 8, image::Rgba(pixel))
            .write_to(&mut data, image::ImageFormat::Png)
            .unwrap();
        data.into_inner()
    };
    fs::write(f.0.join("image.png"), png([255, 0, 0, 255])).unwrap();
    let options = TextureCookOptions::from_settings(serde_json::json!({"format":"rgba8"})).unwrap();
    let s = CookSnapshot::capture(
        &f.root(),
        &f.registry(),
        "image.png",
        serde_json::to_value(options).unwrap(),
        COOK_VERSION,
        Default::default(),
    )
    .unwrap();
    fs::write(f.0.join("image.png"), png([0, 0, 255, 255])).unwrap();
    let built = get_or_build(&f.cache(), &s, |s| cook_texture(s, options)).unwrap();
    let image = crate::DdsTexture::parse(&built.bytes, 4096)
        .unwrap()
        .to_rgba8(4096)
        .unwrap();
    assert!(
        image
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [255, 0, 0, 255])
    );
    fs::write(f.0.join("import.dds"), &built.bytes).unwrap();
    let imported = f.snapshot("import.dds");
    assert_eq!(cook_texture(&imported, options).unwrap(), built.bytes);
    let defaults =
        TextureCookOptions::for_source(serde_json::json!({}), &built.bytes, 4096).unwrap();
    assert_eq!(defaults.format, crate::DdsFormat::Rgba8);
    assert_eq!(cook_texture(&imported, defaults).unwrap(), built.bytes);
    assert!(
        TextureCookOptions::from_settings(serde_json::json!({"format":"bc4","color_space":"srgb"}))
            .is_err()
    );
    assert!(TextureCookOptions::from_settings(serde_json::json!({"unknown":true})).is_err());
}
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "ube-cook-test-{}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&p).unwrap();
        let p = fs::canonicalize(p).unwrap();
        fs::write(p.join("image.png"), b"abc").unwrap();
        Self(p)
    }
    fn root(&self) -> AssetRoot {
        AssetRoot::discover(Some(&self.0)).unwrap()
    }
    fn registry(&self) -> AssetRegistry {
        create_metadata(&self.root(), &[]).unwrap();
        AssetRegistry::scan(&self.root()).unwrap()
    }
    fn snapshot(&self, source: &str) -> CookSnapshot {
        CookSnapshot::capture(
            &self.root(),
            &self.registry(),
            source,
            serde_json::json!({}),
            COOK_VERSION,
            Default::default(),
        )
        .unwrap()
    }
    fn cache(&self) -> PathBuf {
        self.0.join("cache")
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("COOK_CACHE_FAILURE_FIXTURE {}", self.0.display());
            return;
        }
        let temp = fs::canonicalize(std::env::temp_dir()).unwrap();
        if self.0.parent() == Some(temp.as_path())
            && self
                .0
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("ube-cook-test-")
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
#[test]
fn keys_include_canonical_options_version_source_metadata_and_exact_snapshot() {
    assert_eq!(
        content_hash(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    let f = Fixture::new();
    let registry = f.registry();
    let make = |o, v| {
        CookSnapshot::capture(&f.root(), &registry, "image.png", o, v, Default::default()).unwrap()
    };
    let a = make(
        serde_json::from_str(r#"{"z":{"b":2,"a":1},"a":0}"#).unwrap(),
        "one",
    );
    let b = make(
        serde_json::from_str(r#"{"a":0,"z":{"a":1,"b":2}}"#).unwrap(),
        "one",
    );
    assert_eq!(a.key(), b.key());
    assert_ne!(a.key(), make(a.recipe.options.clone(), "two").key());
    assert_ne!(a.key(), make(serde_json::json!({"a":1}), "one").key());
    fs::write(f.0.join("image.png"), b"changed").unwrap();
    assert_eq!(a.source_bytes(), b"abc");
    assert_ne!(a.key(), make(a.recipe.options.clone(), "one").key());
    let output = get_or_build(&f.cache(), &a, |s| Ok(s.source_bytes().to_vec())).unwrap();
    assert_eq!(output.bytes, b"abc");
    let first = f.snapshot("image.png");
    let path = f.0.join("image.png.meta");
    let mut meta: AssetMetadata = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    meta.settings
        .insert("category".into(), serde_json::json!("building"));
    fs::write(path, serde_json::to_vec(&meta).unwrap()).unwrap();
    assert_ne!(first.key(), f.snapshot("image.png").key());
    assert!(
        CookSnapshot::capture(
            &f.root(),
            &registry,
            "image.png",
            serde_json::json!({}),
            COOK_VERSION,
            Default::default()
        )
        .err()
        .unwrap()
        .contains("metadata changed")
    );
}
#[test]
fn gltf_and_id_first_material_snapshot_all_external_dependencies() {
    let f = Fixture::new();
    fs::write(f.0.join("data.bin"), [0u8; 4]).unwrap();
    fs::write(f.0.join("model.gltf"),br#"{"asset":{"version":"2.0"},"buffers":[{"uri":"data.bin","byteLength":4}],"images":[{"uri":"image.png"}]}"#).unwrap();
    let first = f.snapshot("model.gltf");
    assert_eq!(first.recipe.inputs.len(), 5);
    fs::write(f.0.join("data.bin"), [1u8; 4]).unwrap();
    assert_ne!(first.key(), f.snapshot("model.gltf").key());
    let r = f.registry();
    let id = r.metadata("image.png").unwrap().unwrap().id;
    fs::write(
        f.0.join("surface.material.json"),
        serde_json::to_vec(&serde_json::json!({"version":1,
        "base_color_texture":{"asset":{"id":id,"path":"wrong.png"}}}))
        .unwrap(),
    )
    .unwrap();
    let material = f.snapshot("surface.material.json");
    assert!(material.input("image.png").is_some());
    assert!(material.input("image.png.meta").is_some());
    let path = f.0.join("escape.gltf");
    fs::write(
        path,
        br#"{"asset":{"version":"2.0"},"buffers":[{"uri":"../escape.bin","byteLength":4}]}"#,
    )
    .unwrap();
    let r = f.registry();
    assert!(
        CookSnapshot::capture(
            &f.root(),
            &r,
            "escape.gltf",
            serde_json::json!({}),
            COOK_VERSION,
            Default::default()
        )
        .is_err()
    );
}
#[test]
fn source_snapshot_limits_are_inclusive_and_fail_before_publication() {
    let f = Fixture::new();
    let a = f.snapshot("image.png");
    let limits = CookLimits {
        input_bytes: a.files.values().map(Vec::len).sum(),
        file_bytes: a.files.values().map(Vec::len).max().unwrap(),
        files: 2,
        path_bytes: a.files.keys().map(String::len).sum(),
        output_bytes: 3,
    };
    let r = f.registry();
    let capture = |l| {
        CookSnapshot::capture(
            &f.root(),
            &r,
            "image.png",
            serde_json::json!({}),
            COOK_VERSION,
            l,
        )
    };
    assert!(capture(limits).is_ok());
    for l in [
        CookLimits {
            input_bytes: limits.input_bytes - 1,
            ..limits
        },
        CookLimits {
            file_bytes: limits.file_bytes - 1,
            ..limits
        },
        CookLimits { files: 1, ..limits },
        CookLimits {
            path_bytes: limits.path_bytes - 1,
            ..limits
        },
        CookLimits {
            input_bytes: usize::MAX,
            ..limits
        },
    ] {
        assert!(capture(l).is_err());
    }
    assert!(!f.cache().exists());
}
#[test]
fn verified_hit_skips_producer_and_corrupt_objects_rebuild_without_temp_leaks() {
    let f = Fixture::new();
    let s = f.snapshot("image.png");
    let count = AtomicUsize::new(0);
    let build = |_: &CookSnapshot| {
        count.fetch_add(1, Ordering::Relaxed);
        Ok(b"payload".to_vec())
    };
    let first = get_or_build(&f.cache(), &s, build).unwrap();
    assert_eq!(first.status, CacheStatus::Built);
    assert_eq!(
        get_or_build(&f.cache(), &s, |_| panic!("hit ran producer"))
            .unwrap()
            .status,
        CacheStatus::Hit
    );
    let complete = fs::read(&first.path).unwrap();
    for kind in 0..5 {
        let mut bad = complete.clone();
        match kind {
            0 => bad[0] ^= 1,
            1 => {
                bad.pop();
            }
            2 => bad[12..16].copy_from_slice(&u32::MAX.to_le_bytes()),
            3 => bad[16..24].copy_from_slice(&u64::MAX.to_le_bytes()),
            _ => *bad.last_mut().unwrap() ^= 1,
        }
        fs::write(&first.path, &bad).unwrap();
        let repaired = get_or_build(&f.cache(), &s, build).unwrap_or_else(|error| {
            panic!(
                "{error}; target={} metadata={:?}",
                first.path.display(),
                fs::metadata(&first.path)
            );
        });
        assert_eq!(
            (repaired.status, repaired.bytes),
            (CacheStatus::RebuiltCorrupt, b"payload".to_vec())
        );
        assert_eq!(fs::read(&first.path).unwrap(), complete);
    }
    assert_eq!(count.load(Ordering::Relaxed), 6);
    assert!(
        !fs::read_dir(f.cache()).unwrap().any(|e| e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".tmp"))
    );
}
#[test]
fn rejected_producer_and_oversized_output_never_publish_or_replace() {
    let f = Fixture::new();
    let mut s = f.snapshot("image.png");
    s.limits.output_bytes = 3;
    assert!(get_or_build(&f.cache(), &s, |_| Err("bad producer".into())).is_err());
    assert!(get_or_build(&f.cache(), &s, |_| Ok(vec![0; 4])).is_err());
    assert!(!f.cache().join(format!("{}.ubec", s.key())).exists());
    let output = get_or_build(&f.cache(), &s, |_| Ok(b"abc".to_vec())).unwrap();
    fs::write(&output.path, b"broken").unwrap();
    assert!(get_or_build(&f.cache(), &s, |_| Err("still bad".into())).is_err());
    assert_eq!(fs::read(output.path).unwrap(), b"broken");
}
#[test]
fn concurrent_publishers_share_identical_complete_object_and_reject_different_bytes() {
    for same in [true, false] {
        let f = Fixture::new();
        let s = Arc::new(f.snapshot("image.png"));
        let barrier = Arc::new(Barrier::new(2));
        let joins: Vec<_> = (0..2)
            .map(|i| {
                let s = s.clone();
                let barrier = barrier.clone();
                let cache = f.cache();
                std::thread::spawn(move || {
                    get_or_build(&cache, &s, |_| {
                        barrier.wait();
                        Ok(vec![if same { 0 } else { i }; 8])
                    })
                })
            })
            .collect();
        let mut ok = 0;
        let mut failed = 0;
        for j in joins {
            match j.join().unwrap() {
                Ok(_) => ok += 1,
                Err(e) => {
                    assert!(e.contains("non-deterministic"));
                    failed += 1;
                }
            }
        }
        assert_eq!((ok, failed), if same { (2, 0) } else { (1, 1) });
        assert_eq!(
            get_or_build(&f.cache(), &s, |_| panic!("missing winner"))
                .unwrap()
                .bytes
                .len(),
            8
        );
    }
}
#[test]
fn non_regular_cache_entries_and_missing_metadata_are_not_replaced() {
    let f = Fixture::new();
    let s = f.snapshot("image.png");
    fs::create_dir(f.cache()).unwrap();
    let object = f.cache().join(format!("{}.ubec", s.key()));
    fs::create_dir(&object).unwrap();
    assert!(get_or_build(&f.cache(), &s, |_| panic!("invalid entry ran producer")).is_err());
    assert!(object.is_dir());
    fs::remove_file(f.0.join("image.png.meta")).unwrap();
    let r = AssetRegistry::scan_legacy(&f.root()).unwrap();
    assert!(
        CookSnapshot::capture(
            &f.root(),
            &r,
            "image.png",
            serde_json::json!({}),
            COOK_VERSION,
            Default::default()
        )
        .is_err()
    );
}
