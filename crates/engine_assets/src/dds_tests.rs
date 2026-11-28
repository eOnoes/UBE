use super::*;
use crate::{
    AssetKey, AssetPayload, AssetRegistry, AssetRoot, AssetServer, AssetServerConfig, AssetState,
    AssetUploader, MaterialAsset, ResidentAsset, TextureAsset, UploadAllowance, UploadStep,
};
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
fn header(w: u32, h: u32, format: u32, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; 148];
    out[..4].copy_from_slice(b"DDS ");
    out[84..88].copy_from_slice(b"DX10");
    for (offset, value) in [
        (4, 124u32),
        (12, h),
        (16, w),
        (28, 1),
        (76, 32),
        (80, 4),
        (128, format),
        (132, 3),
        (140, 1),
    ] {
        out[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(payload);
    out
}
#[test]
fn rgba_base_only_fallback_generates_correct_color_space_and_opaque_alpha() {
    let mut bytes = header(2, 1, 29, &[0, 0, 0, 0, 255, 255, 255, 0]);
    let d = DdsTexture::parse(&bytes, 4096).unwrap();
    let t = d.to_rgba8(4096).unwrap();
    assert_eq!(d.color_space, TextureColorSpace::Srgb);
    assert_eq!(t.mips[0].srgb, [188, 188, 188, 0]);
    assert!(DdsTexture::parse(&bytes, 15).is_err());
    bytes[144..148].copy_from_slice(&3u32.to_le_bytes());
    let t = DdsTexture::parse(&bytes, 4096)
        .unwrap()
        .to_rgba8(4096)
        .unwrap();
    assert!(t.rgba8.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
}
#[test]
fn independent_bc4_bc5_known_blocks_decode_and_crop_odd_edges() {
    let r = [128u8, 128, 0, 0, 0, 0, 0, 0];
    let bytes = header(3, 1, 80, &r);
    let t = DdsTexture::parse(&bytes, 4096)
        .unwrap()
        .to_rgba8(4096)
        .unwrap();
    assert_eq!(t.rgba8, [128, 128, 128, 255].repeat(3));
    let rg = [64u8, 64, 0, 0, 0, 0, 0, 0, 192, 192, 0, 0, 0, 0, 0, 0];
    let bytes = header(3, 1, 83, &rg);
    let t = DdsTexture::parse(&bytes, 4096)
        .unwrap()
        .to_rgba8(4096)
        .unwrap();
    assert_eq!(t.rgba8, [64, 192, 0, 255].repeat(3));
    assert_eq!(t.mips[0].linear, [64, 192, 0, 255]);
}
#[test]
fn header_counts_topology_formats_and_every_truncation_reject_before_decode() {
    let good = header(4, 4, 28, &[255; 64]);
    for n in 0..good.len() {
        assert!(DdsTexture::parse(&good[..n], 4096).is_err(), "length {n}");
    }
    for (offset, value) in [
        (4, 123u32),
        (16, 0),
        (12, 16385),
        (24, 2),
        (28, 2),
        (28, u32::MAX),
        (76, 31),
        (112, 0x200),
        (128, 95),
        (132, 4),
        (136, 4),
        (140, 2),
        (144, 2),
        (144, 8),
    ] {
        let mut bad = good.clone();
        bad[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        assert!(
            DdsTexture::parse(&bad, 4096).is_err(),
            "offset {offset} value {value}"
        );
    }
    let mut trailing = good.clone();
    trailing.push(0);
    assert!(DdsTexture::parse(&trailing, 4096).is_err());
    assert!(
        DdsTexture::parse(&header(4, 4, 98, &[0; 16]), 4096)
            .unwrap_err()
            .contains("BC7 block mode")
    );
}
#[test]
fn mutated_public_views_cannot_bypass_fallback_size_checks() {
    let bytes = header(4, 4, 28, &[255; 64]);
    let mut d = DdsTexture::parse(&bytes, 4096).unwrap();
    d.width = u32::MAX;
    assert!(d.to_rgba8(4096).is_err());
    d.width = 4;
    d.levels.clear();
    assert!(d.to_rgba8(4096).is_err());
    d.levels.push(&bytes[148..149]);
    assert!(d.to_rgba8(4096).is_err());
}

#[test]
fn retained_blocks_share_the_decode_bound_and_regeneration_invalidates_them() {
    let mut bytes = header(4, 4, 80, &[128, 128, 0, 0, 0, 0, 0, 0].repeat(3));
    bytes[28..32].copy_from_slice(&3u32.to_le_bytes());
    let d = DdsTexture::parse(&bytes, 4096).unwrap();
    assert!(d.to_rgba8(127).unwrap_err().contains("retained blocks"));
    let image = d.to_rgba8(128).unwrap();
    assert_eq!(image.stored_pixel_and_block_bytes(), 128);
    assert_eq!(image.compressed.as_ref().unwrap().bytes(), 24);
    assert!(image.validate().is_ok());
    assert!(image.generate_mips(104).unwrap().compressed.is_none());
}

#[test]
fn incomplete_nonaligned_and_opaque_bc7_sources_keep_safe_rgba_fallback() {
    let base = header(4, 4, 80, &[128, 128, 0, 0, 0, 0, 0, 0]);
    assert!(
        DdsTexture::parse(&base, 4096)
            .unwrap()
            .to_rgba8(4096)
            .unwrap()
            .compressed
            .is_none()
    );
    let mut odd = header(3, 1, 80, &[128, 128, 0, 0, 0, 0, 0, 0].repeat(2));
    odd[28..32].copy_from_slice(&2u32.to_le_bytes());
    assert!(
        DdsTexture::parse(&odd, 4096)
            .unwrap()
            .to_rgba8(4096)
            .unwrap()
            .compressed
            .is_none()
    );
    let mut bc7 = header(
        4,
        4,
        98,
        &[64, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0].repeat(3),
    );
    bc7[28..32].copy_from_slice(&3u32.to_le_bytes());
    assert!(
        DdsTexture::parse(&bc7, 4096)
            .unwrap()
            .to_rgba8(4096)
            .unwrap()
            .compressed
            .is_some()
    );
    bc7[144..148].copy_from_slice(&3u32.to_le_bytes());
    let image = DdsTexture::parse(&bc7, 4096)
        .unwrap()
        .to_rgba8(4096)
        .unwrap();
    assert!(image.compressed.is_none());
    assert!(image.rgba8.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
}

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "ube-dds-{}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        Self(fs::canonicalize(path).unwrap())
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let temp = fs::canonicalize(std::env::temp_dir()).unwrap();
        if self.0.parent() == Some(temp.as_path())
            && self
                .0
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("ube-dds-")
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
#[test]
fn typed_worker_and_material_share_bounded_dds_fallback_and_release() {
    let f = Fixture::new();
    fs::write(
        f.0.join("image.dds"),
        header(3, 1, 80, &[128, 128, 0, 0, 0, 0, 0, 0]),
    )
    .unwrap();
    fs::write(f.0.join("bad.dds"), b"DDS ").unwrap();
    fs::write(
        f.0.join("surface.material.json"),
        br#"{"version":1,"base_color_texture":{"asset":{"path":"image.dds"}}}"#,
    )
    .unwrap();
    let root = AssetRoot::discover(Some(&f.0)).unwrap();
    let registry = AssetRegistry::scan_legacy(&root).unwrap();
    let mut server = AssetServer::new(
        root,
        registry,
        AssetServerConfig {
            cache_bytes: 0,
            max_decoded_bytes: 4096,
            ..Default::default()
        },
    )
    .unwrap();
    let texture = server.load::<TextureAsset>("image.dds");
    let material = server.load::<MaterialAsset>("surface.material.json");
    let bad = server.load::<TextureAsset>("bad.dds");
    #[derive(Default)]
    struct Sink(HashMap<AssetKey, usize>);
    impl AssetUploader for Sink {
        fn step(
            &mut self,
            k: AssetKey,
            p: &AssetPayload,
            a: UploadAllowance,
        ) -> Result<UploadStep, String> {
            let done = self.0.entry(k).or_default();
            let n = (p.upload_bytes - *done).min(a.bytes);
            *done += n;
            Ok(UploadStep {
                bytes: n,
                reused_bytes: 0,
                pending_gpu_bytes: 0,
                ready: (*done == p.upload_bytes).then_some(ResidentAsset {
                    token: 1,
                    gpu_bytes: 0,
                }),
            })
        }
        fn discard(&mut self, k: AssetKey, _: Option<ResidentAsset>) {
            self.0.remove(&k);
        }
    }
    let mut sink = Sink::default();
    let end = Instant::now() + Duration::from_secs(3);
    while server.state(&texture) == Some(AssetState::Pending)
        || server.state(&material) == Some(AssetState::Pending)
        || server.state(&bad) == Some(AssetState::Pending)
    {
        assert!(Instant::now() < end);
        server.commit(Default::default(), &mut sink);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(server.state(&texture), Some(AssetState::Ready));
    assert_eq!(server.state(&material), Some(AssetState::Ready));
    assert!(matches!(server.state(&bad),Some(AssetState::Failed(e)) if e.contains("DDS")));
    let image = server
        .with_ready(&texture, |t| {
            assert_eq!(t.color_space, TextureColorSpace::Linear);
            t.image.clone()
        })
        .unwrap();
    assert!(
        server
            .with_ready(&material, |m| Arc::ptr_eq(
                &image,
                &m.material.base_color_texture.as_ref().unwrap().image
            ))
            .unwrap()
    );
    let weak = Arc::downgrade(&image);
    assert_ne!(
        server.decode_thread(&texture),
        Some(std::thread::current().id())
    );
    drop((texture, material, bad, image));
    server.commit(Default::default(), &mut sink);
    assert_eq!((server.stats().cpu_bytes, server.stats().gpu_bytes), (0, 0));
    assert!(weak.upgrade().is_none());
}

#[cfg(feature = "texture-cook")]
#[test]
fn real_encoders_are_deterministic_keep_channels_and_pad_tiny_odd_mips() {
    for (w, h) in [(1, 1), (5, 3), (7, 1), (1, 5), (8, 8)] {
        let rgba8 = (0..h)
            .flat_map(|y| {
                (0..w).flat_map(move |x| {
                    [
                        32 + (x * 16) as u8,
                        64 + (y * 16) as u8,
                        96,
                        64 + (x * 16) as u8,
                    ]
                })
            })
            .collect();
        let image = TextureData {
            compressed: None,
            width: w,
            height: h,
            rgba8,
            mips: Vec::new(),
        }
        .generate_mips(1024 * 1024)
        .unwrap();
        for format in [
            DdsFormat::Rgba8,
            DdsFormat::Bc4,
            DdsFormat::Bc5,
            DdsFormat::Bc7,
        ] {
            let space = if matches!(format, DdsFormat::Bc4 | DdsFormat::Bc5) {
                TextureColorSpace::Linear
            } else {
                TextureColorSpace::Srgb
            };
            let encoded = encode_dds(&image, format, space, 1024 * 1024).unwrap();
            assert_eq!(
                encoded,
                encode_dds(&image, format, space, 1024 * 1024).unwrap()
            );
            let parsed = DdsTexture::parse(&encoded, 1024 * 1024).unwrap();
            assert_eq!(
                (parsed.width, parsed.height, parsed.levels.len()),
                (w, h, 1 + image.mips.len())
            );
            let decoded = parsed.to_rgba8(1024 * 1024).unwrap();
            for level in 0..=image.mips.len() {
                let original = image.level(level, space).unwrap();
                let actual = decoded.level(level, space).unwrap();
                let channels = match format {
                    DdsFormat::Bc4 => 1,
                    DdsFormat::Bc5 => 2,
                    _ => 4,
                };
                for (a, b) in original
                    .rgba8
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .zip(actual.rgba8.as_chunks::<4>().0)
                {
                    for c in 0..channels {
                        assert!(
                            a[c].abs_diff(b[c]) <= 12,
                            "{format:?} {w}x{h} level {level} channel {c}: {} vs {}",
                            a[c],
                            b[c]
                        );
                    }
                }
                if format == DdsFormat::Rgba8 {
                    assert_eq!(actual.rgba8, original.rgba8);
                }
            }
            if w == 8 && h == 8 && format != DdsFormat::Rgba8 {
                assert!(encoded.len() - 148 < image.upload_bytes());
            }
        }
        assert!(encode_dds(&image, DdsFormat::Bc4, TextureColorSpace::Srgb, 1024 * 1024).is_err());
        assert!(encode_dds(&image, DdsFormat::Bc7, TextureColorSpace::Srgb, 1).is_err());
    }
}
