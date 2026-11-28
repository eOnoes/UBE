use super::*;

// Track the same pavement points while the camera moves parallel to the image plane.
// With a level camera, lateral pixels per metre = distance below horizon / eye height.
const EYE_Y: f32 = 1.4;
const FLOOR_Y: f32 = -0.16;
const EYE_Z: f32 = 10.5;
const FRAMES: usize = 61;

fn red_at(frame: &[u8], x: f32, y: u32) -> f32 {
    let i = (y * W + x.floor() as u32) as usize * 4;
    f32::from(frame[i]) + x.fract() * (f32::from(frame[i + 4]) - f32::from(frame[i]))
}

pub(super) fn check(root: &Path, saved: &Path, folder: &Path) {
    let walk = folder.join("shadow-walk");
    fs::create_dir(&walk).unwrap();
    let mut pavement = engine::load_scene(saved).unwrap();
    for entity in pavement.entities() {
        if pavement
            .model(entity)
            .is_some_and(|model| model.as_str() != "models/ModularPavement.glb")
        {
            pavement.set_model(entity, None);
        }
    }
    let ground_path = walk.join("pavement.scene.json");
    engine::save_scene(&ground_path, &pavement).unwrap();

    // The control pair isolates self-shadow on a surface with no external casters.
    let mut ground = open_shadow(root, Some(&ground_path), true, false);
    let mut ground_control = open_shadow(root, Some(&ground_path), false, false);
    let mut street = open_shadow(root, Some(saved), true, false);
    let mut street_control = open_shadow(root, Some(saved), false, false);
    let fov = config(root).unwrap().camera_config().vertical_fov_degrees;
    let focal = (H as f32 * 0.5) / (0.5 * fov.to_radians()).tan();
    let mut previous = Vec::new();
    let mut previous_control = Vec::new();
    let mut previously_visible = Vec::new();
    let mut shadow_changes = [0_u64; 256];
    let mut control_changes = [0_u64; 256];
    let mut self_shadow_max = 0_u8;
    let mut face_samples = 0_u64;
    let mut seam_max = 0_u8;
    let mut seam_changes = 0_u64;
    let mut seam_samples = 0_u64;
    let mut shadow_locations_min = usize::MAX;
    for index in 0..FRAMES {
        let eye_x = -1.2 + 2.4 * index as f32 / (FRAMES - 1) as f32;
        let shot = |host: &mut GameHost| {
            host.capture_view([eye_x, EYE_Y, EYE_Z], [eye_x, EYE_Y, EYE_Z - 1.], W, H)
                .unwrap()
                .rgba8
        };
        let frame = shot(&mut street);
        let control = shot(&mut street_control);
        if index == FRAMES / 2 {
            image::save_buffer(
                walk.join("sun-disabled.png"),
                &control,
                W,
                H,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        let ground_pixels = shot(&mut ground);
        let ground_lit = shot(&mut ground_control);
        if index == FRAMES / 2 {
            for (name, pixels) in [
                ("ground-sun", &ground_pixels),
                ("ground-control", &ground_lit),
            ] {
                image::save_buffer(
                    walk.join(format!("{name}.png")),
                    pixels,
                    W,
                    H,
                    image::ColorType::Rgba8,
                )
                .unwrap();
            }
        }
        image::save_buffer(
            walk.join(format!("walk-{index:03}.png")),
            &frame,
            W,
            H,
            image::ColorType::Rgba8,
        )
        .unwrap();
        let mut signal = Vec::new();
        let mut control_signal = Vec::new();
        let mut visible = Vec::new();
        let mut shadow_locations = 0;
        for y in H / 2 + 1..H - 1 {
            let scale = (y as f32 + 0.5 - H as f32 * 0.5) / (EYE_Y - FLOOR_Y);
            let world_z = EYE_Z - focal / scale;
            // Sample pavement on both sides of the fence. Reject obscured points below.
            if !(2.7..5.65).contains(&world_z) {
                continue;
            }
            for x in (200..440).step_by(2) {
                let screen_x = x as f32 - eye_x * scale;
                assert!(screen_x >= 0. && screen_x + 1. < W as f32);
                let lit = red_at(&control, screen_x, y);
                let shade = (lit - red_at(&frame, screen_x, y)).max(0.);
                // Both pixels used by linear interpolation must show the isolated
                // pavement color with shadows disabled, including at wire edges.
                let start = (y * W + screen_x.floor() as u32) as usize * 4;
                let on_ground = control[start..start + 8] == ground_lit[start..start + 8];
                let self_shade =
                    (red_at(&ground_lit, screen_x, y) - red_at(&ground_pixels, screen_x, y)).abs();
                // Neighbouring pavement tiles meet at every even world coordinate.
                // A pixel footprint crossing a seam can include a vertical tile face.
                let world_x = (x as f32 + 0.5 - W as f32 * 0.5) / scale;
                let seam_distance = |v: f32| (v - 2. * (v * 0.5).round()).abs();
                let footprint_x = 1.5 / scale;
                let footprint_z = (EYE_Z - world_z) / (y as f32 - H as f32 * 0.5);
                if seam_distance(world_x) > footprint_x && seam_distance(world_z) > footprint_z {
                    face_samples += 1;
                    self_shadow_max = self_shadow_max.max(self_shade.ceil() as u8);
                } else {
                    seam_samples += 1;
                    seam_max = seam_max.max(self_shade.ceil() as u8);
                    seam_changes += u64::from(self_shade > 1.);
                }
                let i = signal.len();
                if on_ground && shade > 5. {
                    shadow_locations += 1;
                }
                if index > 0
                    && on_ground
                    && previously_visible[i]
                    && (shade > 5. || previous[i] > 5.)
                {
                    let delta: f32 = shade - previous[i];
                    shadow_changes[delta.abs().round() as usize] += 1;
                    let drift: f32 = lit - previous_control[i];
                    control_changes[drift.abs().round() as usize] += 1;
                }
                visible.push(on_ground);
                signal.push(shade);
                control_signal.push(lit);
            }
        }
        shadow_locations_min = shadow_locations_min.min(shadow_locations);
        previously_visible = visible;
        previous = signal;
        previous_control = control_signal;
    }
    for host in [ground, ground_control, street, street_control] {
        host.shutdown().unwrap();
    }
    let percentile = |hist: &[u64; 256], percent: u64| {
        let limit = (hist.iter().sum::<u64>() * percent).div_ceil(100);
        let mut count = 0;
        hist.iter()
            .position(|&n| {
                count += n;
                count >= limit
            })
            .unwrap()
    };
    let measured: u64 = shadow_changes.iter().sum();
    let report = serde_json::json!({
        "frames": FRAMES, "lateral_distance_m": 2.4, "samples_per_frame": previous.len(),
        "min_shaded_samples_per_frame": shadow_locations_min, "shaded_frame_pairs": measured,
        "face_samples": face_samples, "ground_face_self_shadow_max": self_shadow_max,
        "seam_samples": seam_samples, "seam_changes_over_one": seam_changes, "ground_seam_max": seam_max, "control_delta_p99": percentile(&control_changes, 99),
        "shadow_delta_p95": percentile(&shadow_changes, 95), "shadow_delta_p99": percentile(&shadow_changes, 99),
        "shadow_delta_max": shadow_changes.iter().rposition(|&count| count > 0),
    });
    fs::write(
        walk.join("measurements.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    println!("Walking shadow measurements {report}");
    assert!(
        shadow_locations_min > 100 && measured > 6000,
        "too little moving shadow coverage"
    );
    assert!(
        face_samples > 100_000 && self_shadow_max <= 1,
        "unoccluded pavement darkened under its own shadow"
    );
    // Record tile-edge artifacts separately, including a bound on sparse outliers.
    assert!(seam_samples > 1000 && seam_max <= 8 && seam_changes * 1000 <= seam_samples);
    assert!(
        percentile(&control_changes, 99) <= 2,
        "pavement tracking control drifted"
    );
    assert!(
        percentile(&shadow_changes, 99) <= 8,
        "stationary shadows flickered under camera motion"
    );
}
