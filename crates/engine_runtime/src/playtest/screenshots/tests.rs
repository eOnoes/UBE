use super::*;
struct Fixture {
    base: PathBuf,
    path: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../artifacts")
            .canonicalize()
            .unwrap();
        let path = base.join(format!(
            "screenshot-test-{}",
            engine_assets::AssetId::random().unwrap()
        ));
        std::fs::create_dir(&path).unwrap();
        Self { base, path }
    }
    fn request(&self, tick: u64, name: &str) -> ScreenshotRequest {
        ScreenshotRequest::new(tick, self.path.join(name), 2, 1)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let path = self.path.canonicalize().unwrap();
        assert_eq!(path.parent(), Some(self.base.as_path()));
        assert!(
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("screenshot-test-")
        );
        std::fs::remove_dir_all(path).unwrap();
    }
}
fn frame(pixels: Vec<u8>) -> engine_render::CapturedFrame {
    engine_render::CapturedFrame {
        sun_shadow: Default::default(),
        flashlight_shadow: Default::default(),
        width: 2,
        height: 1,
        rgba8: pixels,
        srgb: true,
        draw_calls: 1,
        triangles: 12,
    }
}
fn pixels() -> Vec<u8> {
    vec![200, 30, 20, 255, 10, 20, 30, 255]
}
#[test]
fn protected_png_reference_snapshot_frozen_camera_and_pixel_tolerances() {
    let f = Fixture::new();
    let reference_path = f.path.join("reference.png");
    image::save_buffer(&reference_path, &pixels(), 2, 1, image::ColorType::Rgba8).unwrap();
    let bytes = std::fs::read(&reference_path).unwrap();
    let request = f
        .request(3, "capture.png")
        .compare_to(&reference_path, Default::default());
    let mut m = Manager::new(vec![request.clone()], 5).unwrap();
    m.reached(2);
    assert!(!m.pending());
    m.reached(3);
    assert!(m.pending());
    let camera = engine_render::Camera::new([1., 2., 3.], [0., 0., 0.]);
    m.freeze(camera);
    m.freeze(engine_render::Camera::default());
    std::fs::write(&reference_path, b"edited after snapshot").unwrap();
    m.accept(frame(pixels())).unwrap();
    assert!(m.all_passed());
    let result = m.results().remove(0);
    assert_eq!(result.camera_position, Some([1., 2., 3.]));
    assert_eq!(result.reference_sha256, Some(digest(&bytes)));
    assert_eq!(result.comparison.unwrap().differing_pixels, 0);
    let output = std::fs::read(&request.output).unwrap();
    assert_eq!(result.png_sha256, Some(digest(&output)));
    assert_eq!(
        image::load_from_memory(&output)
            .unwrap()
            .to_rgba8()
            .into_raw(),
        pixels()
    );
    std::fs::write(&reference_path, &bytes).unwrap();
    assert!(Manager::new(vec![request], 5).is_err());
    assert_eq!(std::fs::read(f.path.join("capture.png")).unwrap(), output);
    let mut changed = pixels();
    changed[0] += 2;
    assert!(
        !compare(&changed, &pixels(), ImageTolerance::default())
            .unwrap()
            .passed
    );
    assert!(
        compare(
            &changed,
            &pixels(),
            ImageTolerance {
                max_channel_error: 2,
                max_differing_pixels: 0
            }
        )
        .unwrap()
        .passed
    );
    assert!(
        compare(
            &changed,
            &pixels(),
            ImageTolerance {
                max_channel_error: 0,
                max_differing_pixels: 1
            }
        )
        .unwrap()
        .passed
    );
}
#[test]
fn image_only_failure_retains_candidate_metrics_and_unreached_requests() {
    let f = Fixture::new();
    let reference = f.path.join("reference.png");
    image::save_buffer(&reference, &pixels(), 2, 1, image::ColorType::Rgba8).unwrap();
    let mut m = Manager::new(
        vec![
            f.request(1, "one.png")
                .compare_to(reference, Default::default()),
            f.request(2, "two.png"),
        ],
        3,
    )
    .unwrap();
    m.reached(1);
    m.freeze(engine_render::Camera::default());
    let mut changed = pixels();
    changed[0] = 0;
    assert!(m.accept(frame(changed)).is_err());
    assert!(m.failed());
    assert!(!m.all_passed());
    let results = m.results();
    assert_eq!(results[0].status, "mismatch");
    assert_eq!(results[0].comparison.as_ref().unwrap().differing_pixels, 1);
    assert!(results[0].png_sha256.is_some());
    assert_eq!(results[1].status, "not_reached");
}
#[test]
fn screenshot_plans_reject_invalid_ticks_dimensions_duplicates_and_reference_headers() {
    let f = Fixture::new();
    for tick in [0, 4] {
        assert!(Manager::new(vec![f.request(tick, "never.png")], 3).is_err());
    }
    for width in [0, 2049, u32::MAX] {
        let mut r = f.request(1, "never.png");
        r.width = width;
        assert!(Manager::new(vec![r], 3).is_err());
    }
    assert!(Manager::new(vec![f.request(1, "one.png"), f.request(1, "two.png")], 3).is_err());
    assert!(
        Manager::new(
            (1..=33)
                .map(|t| f.request(t, &format!("{t}.png")))
                .collect(),
            40
        )
        .is_err()
    );
    let mut r = f.request(1, "never.png").compare_to(
        f.path.join("bad.png"),
        ImageTolerance {
            max_channel_error: 0,
            max_differing_pixels: 3,
        },
    );
    assert!(Manager::new(vec![r.clone()], 3).is_err());
    r.reference.as_mut().unwrap().tolerance = Default::default();
    std::fs::write(f.path.join("bad.png"), b"not PNG").unwrap();
    assert!(Manager::new(vec![r.clone()], 3).is_err());
    image::save_buffer(
        f.path.join("bad.png"),
        &[0; 12],
        3,
        1,
        image::ColorType::Rgba8,
    )
    .unwrap();
    assert!(Manager::new(vec![r], 3).is_err());
    let p = f.path.join("plan.json");
    std::fs::write(
        &p,
        br#"[{"tick":1,"width":2,"height":1,"output":"x.png","unknown":true}]"#,
    )
    .unwrap();
    assert!(load_screenshot_plan(&p).is_err());
    std::fs::write(&p, vec![b' '; 65537]).unwrap();
    assert!(load_screenshot_plan(&p).is_err());
    assert!(!f.path.join("never.png").exists());
    let bounded = f
        .request(1, "bounded.png")
        .compare_to(f.path.join("bounded-reference.png"), Default::default());
    image::save_buffer(
        f.path.join("bounded-reference.png"),
        &pixels(),
        2,
        1,
        image::ColorType::Rgba8,
    )
    .unwrap();
    assert!(reference(&bounded, 7).is_err());
    let sparse = File::create(f.path.join("bounded-reference.png")).unwrap();
    sparse.set_len(MAX_PNG_BYTES as u64 + 1).unwrap();
    drop(sparse);
    assert!(Manager::new(vec![bounded], 3).is_err());
    assert!(!f.path.join("bounded.png").exists());
}
