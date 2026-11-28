use super::*;
use engine_assets::{MaterialData, StaticModel, TextureBinding, TextureData};
use glam::{Mat4, Vec3};
use std::sync::Arc;

#[path = "material_map_tests.rs"]
mod material_maps;
#[path = "sun_shadow_gpu_tests.rs"]
mod sun_shadow_tests;

fn upload_card(host: &mut HeadlessAssetHost, material: MaterialData) -> RenderItem<'static> {
    oriented_card(host, material, Vec3::new(0.4, 0.8, 0.6).normalize())
}

fn oriented_card(
    host: &mut HeadlessAssetHost,
    material: MaterialData,
    normal: Vec3,
) -> RenderItem<'static> {
    let mut card = StaticModel::placeholder();
    let mesh = &mut card.meshes[0];
    mesh.material = Arc::new(material);
    for v in &mut mesh.vertices {
        v.normal = normal.to_array();
    }
    upload_model(host, &card)
}

fn upload_model(host: &mut HeadlessAssetHost, model: &StaticModel) -> RenderItem<'static> {
    let gpu = crate::model::TexturedModel::from_asset(
        &host.device,
        &host.queue,
        &host.geometry,
        model,
        &mut host.state.resources,
    )
    .unwrap();
    RenderItem {
        model_index: host.state.store_model(gpu).unwrap(),
        material_override: None,
        pose: None,
        transform: Mat4::IDENTITY.to_cols_array_2d(),
    }
}

fn uniform_white_environment(host: &mut HeadlessAssetHost, camera: &Camera) {
    use engine_scene::{Scene, SceneLight, Transform};
    let mut scene = Scene::new();
    for light in [
        SceneLight::Directional {
            color: [1.; 3],
            intensity: 0.,
        },
        SceneLight::Environment {
            sky: [1.; 3],
            ground: [1.; 3],
            fog_color: [0.; 3],
            fog_density: 0.,
            height_falloff: 0.,
        },
    ] {
        let entity = scene.spawn(Transform::default());
        scene.try_set_light(entity, Some(light)).unwrap();
    }
    scene.update_world_transforms();
    host.set_scene_lighting(&crate::SceneLighting::from_scene(&scene, camera));
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn metallic_roughness_changes_highlight_strength_color_and_width() {
    use engine_scene::{Scene, SceneLight, Transform};
    let mut host = HeadlessAssetHost::new_for_screenshots().unwrap();
    let camera = Camera::new([0., 0., 3.], [0., 0., 0.]);
    let mut scene = Scene::new();
    let sun = scene.spawn(Transform::default());
    let env = scene.spawn(Transform::default());
    scene
        .try_set_light(
            sun,
            Some(SceneLight::Directional {
                color: [1.; 3],
                intensity: 0.12,
            }),
        )
        .unwrap();
    scene
        .try_set_light(
            env,
            Some(SceneLight::Environment {
                sky: [0.; 3],
                ground: [0.; 3],
                fog_color: [0.; 3],
                fog_density: 0.,
                height_falloff: 0.,
            }),
        )
        .unwrap();
    // Independent double-precision glTF BRDF, filmic fit and sRGB transfer at the center pixel.
    for (metal, rough, degrees, view_degrees, expected) in [
        (0., 1., 0_f32, 0_f32, [88_u8, 42, 18]),
        (1., 1., 0., 0., [28, 10, 3]),
        (1., 0.44, 0., 0., [212, 157, 91]),
        (0., 0.44, 0., 0., [109, 72, 54]),
        (0.5, 0.68, 0., 0., [96, 48, 22]),
        (1., 0.44, 40., 0., [45, 18, 5]),
        (0., 0.44, 40., 0., [73, 35, 15]),
        (1., 0.44, 0., 40., [56, 24, 8]),
    ] {
        let item = oriented_card(
            &mut host,
            MaterialData {
                base_color_factor: [0.72, 0.28, 0.11, 1.],
                metallic_factor: metal,
                roughness_factor: rough,
                ..Default::default()
            },
            Vec3::Z,
        );
        scene
            .try_set_local_transform(
                sun,
                Transform::default().with_rotation_y(degrees.to_radians()),
            )
            .unwrap();
        scene.update_world_transforms();
        host.set_scene_lighting(&crate::SceneLighting::from_scene(&scene, &camera));
        let (x, z) = view_degrees.to_radians().sin_cos();
        let capture_camera = Camera::new([3. * x, 0., 3. * z], [0.; 3]);
        let pixels = host
            .capture_scene(&capture_camera, &[item], 65, 65, [0.; 4])
            .unwrap()
            .rgba8;
        let center = pixels.as_chunks::<4>().0[32 * 65 + 32];
        assert!(
            center[..3]
                .iter()
                .zip(expected)
                .all(|(a, b)| a.abs_diff(b) <= 2),
            "metal {metal}, roughness {rough}, light {degrees}, view {view_degrees}: {center:?} expected {expected:?}"
        );
    }
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn hdr_card_retains_highlights_through_exposure_and_srgb_transfer() {
    // Independently evaluated filmic fit followed by the IEC sRGB transfer, rounded to 8 bits.
    for (ev, expected) in [
        (-2., [54u8, 165, 206]),
        (0., [141, 232, 245]),
        (2., [221, 252, 255]),
    ] {
        let settings = engine_core::RenderSettings {
            exposure_ev: ev,
            ..Default::default()
        };
        let mut host =
            HeadlessAssetHost::with_render_settings(Default::default(), settings).unwrap();
        // Uniform unit ambient gives known radiances independently of the direct-light BRDF.
        let item = upload_card(
            &mut host,
            MaterialData {
                base_color_factor: [0.18, 1., 0., 1.],
                emissive_factor: [0., 0., 2.],
                ..Default::default()
            },
        );
        let camera = Camera::new([0., 0., 3.], [0., 0., 0.]);
        uniform_white_environment(&mut host, &camera);
        for (w, h) in [(73, 51), (32, 64)] {
            let frame = host
                .capture_scene(&camera, &[item], w, h, [0., 0., 0., 0.25])
                .unwrap();
            assert!(frame.srgb && frame.triangles > 0);
            let pixels = frame.rgba8.as_chunks::<4>().0;
            assert_eq!(pixels[0], [0, 0, 0, 64]);
            let center = pixels[((h / 2) * w + w / 2) as usize];
            assert_eq!(center[3], 255);
            for (actual, reference) in center[..3].iter().zip(expected) {
                assert!(
                    actual.abs_diff(reference) <= 1,
                    "EV {ev}, {w}×{h}: {center:?} expected {expected:?}"
                );
            }
            println!("EV {ev}, {w}×{h}: {center:?}");
        }
    }
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn hdr_card_decodes_base_and_emissive_srgb_before_adding_light() {
    let texel = |rgba: [u8; 4]| {
        TextureBinding::new(Arc::new(TextureData {
            compressed: None,
            mips: vec![],
            width: 1,
            height: 1,
            rgba8: rgba.to_vec(),
        }))
    };
    let mut host = HeadlessAssetHost::new_for_screenshots().unwrap();
    let item = upload_card(
        &mut host,
        MaterialData {
            base_color_texture: Some(texel([128, 0, 255, 255])),
            emissive_texture: Some(texel([0, 128, 255, 255])),
            emissive_factor: [1.; 3],
            ..Default::default()
        },
    );
    let camera = Camera::new([0., 0., 3.], [0., 0., 0.]);
    uniform_white_environment(&mut host, &camera);
    let frame = host
        .capture_scene(&camera, &[item], 65, 65, [0.; 4])
        .unwrap();
    let center = frame.rgba8.as_chunks::<4>().0[32 * 65 + 32];
    // 128 sRGB decodes to 0.21586. The blue diffuse and emissive texels sum to 2.0.
    let expected = [154, 154, 245, 255];
    assert!(
        center.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
        "{center:?}"
    );
    println!("Textured diffuse and emissive swatch: {center:?}");
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn authored_light_channels_follow_hierarchy_cone_range_and_fog() {
    use engine_scene::{Scene, SceneLight, Transform};
    let mut host = HeadlessAssetHost::new_for_screenshots().unwrap();
    let item = upload_card(&mut host, MaterialData::default());
    let camera = Camera::new([0., 0., 3.], [0., 0., 0.]);
    let mut scene = Scene::new();
    let sun = scene.spawn(Transform::default());
    let env = scene.spawn(Transform::default());
    let parent = scene.spawn(Transform::default().with_translation([0., 0., 2.5]));
    let lamp = scene.spawn(Transform::default());
    scene.set_parent(lamp, Some(parent)).unwrap();
    let environment = |sky, ground, fog_color, fog_density, height_falloff| {
        Some(SceneLight::Environment {
            sky,
            ground,
            fog_color,
            fog_density,
            height_falloff,
        })
    };
    scene
        .try_set_light(env, environment([0.; 3], [0.; 3], [0.; 3], 0., 0.))
        .unwrap();
    let mut probe = |s: &Scene| {
        s.update_world_transforms();
        host.set_scene_lighting(&crate::SceneLighting::from_scene(s, &camera));
        host.capture_scene(&camera, &[item], 65, 65, [0.; 4])
            .unwrap()
            .rgba8
            .as_chunks::<4>()
            .0[32 * 65 + 32]
    };
    scene
        .try_set_light(
            sun,
            Some(SceneLight::Directional {
                color: [0., 0., 1.],
                intensity: 1.,
            }),
        )
        .unwrap();
    let blue = probe(&scene);
    assert!(blue[2] > 100 && blue[..2] == [0, 0]);
    scene
        .try_set_local_transform(
            sun,
            Transform::default().with_rotation_y(std::f32::consts::PI),
        )
        .unwrap();
    assert_eq!(probe(&scene), [0, 0, 0, 255]);
    scene
        .try_set_light(
            lamp,
            Some(SceneLight::Point {
                color: [1., 0., 0.],
                intensity: 8.,
                range: 3.,
            }),
        )
        .unwrap();
    let red = probe(&scene);
    assert!(red[0] > 100 && red[1..3] == [0, 0]);
    scene
        .try_set_local_transform(parent, Transform::default().with_translation([0., 0., 5.]))
        .unwrap();
    assert_eq!(probe(&scene), [0, 0, 0, 255]);
    scene
        .try_set_local_transform(parent, Transform::default().with_translation([0., 0., 2.5]))
        .unwrap();
    scene
        .try_set_light(
            lamp,
            Some(SceneLight::Spot {
                color: [0., 1., 0.],
                intensity: 8.,
                range: 3.,
                inner_degrees: 5.,
                outer_degrees: 15.,
                camera_relative: false,
            }),
        )
        .unwrap();
    let green = probe(&scene);
    assert!(green[1] > 100 && green[0] == 0 && green[2] == 0);
    // The inner and outer cosines of this authored beam both round to 1 in f32.
    scene
        .try_set_light(
            lamp,
            Some(SceneLight::Spot {
                color: [0., 1., 0.],
                intensity: 8.,
                range: 3.,
                inner_degrees: 0.002,
                outer_degrees: 0.008,
                camera_relative: false,
            }),
        )
        .unwrap();
    assert_eq!(probe(&scene), green, "narrow beam on axis");
    for (degrees, expected) in [(0.005_f32, true), (0.012, false)] {
        scene
            .try_set_local_transform(
                parent,
                Transform::default()
                    .with_translation([0., 0., 2.5])
                    .with_rotation_y(degrees.to_radians()),
            )
            .unwrap();
        let pixel = probe(&scene);
        if expected {
            assert!(pixel[1] > 0 && pixel[1] < green[1], "{pixel:?}");
        } else {
            assert_eq!(pixel, [0, 0, 0, 255]);
        }
    }
    scene
        .try_set_local_transform(
            parent,
            Transform::default()
                .with_translation([0., 0., 2.5])
                .with_rotation_y(1.5),
        )
        .unwrap();
    assert_eq!(probe(&scene), [0, 0, 0, 255]);
    scene
        .try_set_light(
            env,
            environment([1., 0., 0.], [0., 0., 1.], [0.; 3], 0., 0.),
        )
        .unwrap();
    let ambient = probe(&scene);
    assert!(ambient[0] > ambient[2] && ambient[2] > 0 && ambient[1] == 0);
    scene
        .try_set_light(
            env,
            environment([1., 0., 0.], [0., 0., 1.], [0., 1., 0.], 10., 0.),
        )
        .unwrap();
    let fog = probe(&scene);
    assert!(fog[1] > 200 && fog[0] < 2 && fog[2] < 2);
    println!("sun {blue:?}, point {red:?}, spot {green:?}, hemisphere {ambient:?}, fog {fog:?}");
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn diffuse_ramp_quantizes_incident_light_and_preserves_specular_and_emission() {
    use engine_scene::{Scene, SceneLight, Transform};
    let camera = Camera::new([0., 0., 3.], [0.; 3]);
    let mut scene = Scene::new();
    let env = scene.spawn(Transform::default());
    scene
        .try_set_light(
            env,
            Some(SceneLight::Environment {
                sky: [0.; 3],
                ground: [0.; 3],
                fog_color: [0.; 3],
                fog_density: 0.,
                height_falloff: 0.,
            }),
        )
        .unwrap();
    let sun = scene.spawn(Transform::default());
    scene
        .try_set_light(
            sun,
            Some(SceneLight::Directional {
                color: [1.; 3],
                intensity: 0.4,
            }),
        )
        .unwrap();
    // Reference values use unit roughness, normal incidence for the viewer and
    // double-precision BRDF, filmic and display transfer. Green isolates specular.
    for bands in [0, 4] {
        let mut host = HeadlessAssetHost::with_render_settings(
            Default::default(),
            engine_core::RenderSettings {
                diffuse_bands: bands,
                ..Default::default()
            },
        )
        .unwrap();
        for alpha_mode in [
            engine_assets::AlphaMode::Opaque,
            engine_assets::AlphaMode::Mask,
            engine_assets::AlphaMode::Blend,
        ] {
            let item = oriented_card(
                &mut host,
                MaterialData {
                    base_color_factor: [0.7, 0., 0., 1.],
                    emissive_factor: [0., 0., 0.055],
                    metallic_factor: 0.,
                    roughness_factor: 1.,
                    alpha_mode,
                    ..Default::default()
                },
                Vec3::Z,
            );
            for (cosine, smooth, ramp) in [
                (0.15_f32, [51, 1, 65], [1, 1, 65]),
                (0.18_f32, [59, 1, 65], [93, 1, 65]),
                (0.43_f32, [111, 2, 66], [94, 2, 66]),
                (0.49_f32, [120, 2, 66], [94, 2, 66]),
                (0.51_f32, [123, 2, 67], [142, 2, 67]),
                (0.81_f32, [156, 3, 67], [142, 3, 67]),
                (0.85_f32, [159, 3, 67], [170, 3, 67]),
                (1.00_f32, [171, 4, 68], [171, 4, 68]),
            ] {
                scene
                    .try_set_local_transform(
                        sun,
                        Transform::default().with_rotation_y(cosine.acos()),
                    )
                    .unwrap();
                scene.update_world_transforms();
                host.set_scene_lighting(&crate::SceneLighting::from_scene(&scene, &camera));
                let frame = host
                    .capture_scene(&camera, &[item], 65, 65, [0.; 4])
                    .unwrap();
                let pixel = frame.rgba8.as_chunks::<4>().0[32 * 65 + 32];
                let expected = if bands == 0 { smooth } else { ramp };
                assert!(
                    pixel[..3]
                        .iter()
                        .zip(expected)
                        .all(|(a, b)| a.abs_diff(b) <= 1),
                    "{alpha_mode:?}, {bands} bands, cosine {cosine}: {pixel:?}, expected {expected:?}"
                );
            }
        }
        // Composite a half-transparent pane over a colored wall in linear HDR.
        // The two mask samples straddle the authored cutoff on that same wall.
        scene
            .try_set_local_transform(sun, Transform::default().with_rotation_y(0.43_f32.acos()))
            .unwrap();
        scene.update_world_transforms();
        host.set_scene_lighting(&crate::SceneLighting::from_scene(&scene, &camera));
        for (mode, alpha, smooth, ramp) in [
            (
                engine_assets::AlphaMode::Mask,
                0.49,
                [38, 133, 197],
                [38, 133, 197],
            ),
            (
                engine_assets::AlphaMode::Mask,
                0.51,
                [111, 2, 66],
                [94, 2, 66],
            ),
            (
                engine_assets::AlphaMode::Blend,
                0.5,
                [80, 86, 161],
                [69, 86, 161],
            ),
        ] {
            let item = oriented_card(
                &mut host,
                MaterialData {
                    base_color_factor: [0.7, 0., 0., alpha],
                    emissive_factor: [0., 0., 0.055],
                    metallic_factor: 0.,
                    roughness_factor: 1.,
                    alpha_mode: mode,
                    alpha_cutoff: 0.5,
                    ..Default::default()
                },
                Vec3::Z,
            );
            let frame = host
                .capture_scene(&camera, &[item], 65, 65, [0.03, 0.16, 0.42, 1.])
                .unwrap();
            let center = frame.rgba8.as_chunks::<4>().0[32 * 65 + 32];
            let expected = if bands == 0 { smooth } else { ramp };
            assert!(
                center[..3]
                    .iter()
                    .zip(expected)
                    .all(|(a, b)| a.abs_diff(b) <= 1),
                "{mode:?} {alpha}: {center:?} expected {expected:?}"
            );
        }
    }
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn sky_tracks_camera_direction_and_game_sun_and_meets_distant_fog() {
    use engine_scene::{Scene, SceneLight, Transform};
    let mut host = HeadlessAssetHost::with_render_settings(
        Default::default(),
        engine_core::RenderSettings {
            gradient_sky: true,
            ..Default::default()
        },
    )
    .unwrap();
    let mut scene = Scene::new();
    let env = scene.spawn(Transform::default());
    scene
        .try_set_light(
            env,
            Some(SceneLight::Environment {
                sky: [0., 0., 0.7],
                ground: [0.6, 0., 0.],
                fog_color: [0., 0.25, 0.],
                fog_density: 2.,
                height_falloff: 0.,
            }),
        )
        .unwrap();
    let sun = scene.spawn(Transform::default());
    let light = |intensity| {
        Some(SceneLight::Directional {
            color: [1., 0.3, 0.],
            intensity,
        })
    };
    scene.try_set_light(sun, light(0.)).unwrap();
    scene.update_world_transforms();
    let horizon = Camera::new([0.; 3], [0., 0., 1.]);
    host.set_scene_lighting(&crate::SceneLighting::from_scene(&scene, &horizon));
    let shot = |host: &mut HeadlessAssetHost, view: &Camera, items: &[RenderItem<'_>], w, h| {
        host.capture_scene(view, items, w, h, [0.; 4]).unwrap()
    };
    let sky = shot(&mut host, &horizon, &[], 257, 257);
    assert_eq!((sky.draw_calls, sky.triangles), (1, 1));
    let px = |frame: &crate::CapturedFrame, x, y| {
        frame.rgba8.as_chunks::<4>().0[y * frame.width as usize + x]
    };
    let mid = px(&sky, 128, 128);
    assert!(mid[0] <= 1 && mid[1] > 100 && mid[2] <= 1 && mid[3] == 255);
    let up = px(&sky, 128, 0);
    let down = px(&sky, 128, 256);
    assert!(up[2] > up[1] && down[0] > down[1]);
    let shifted = shot(
        &mut host,
        &Camera::new([45., 8., -12.], [45., 8., -11.]),
        &[],
        257,
        257,
    );
    assert!(
        sky.rgba8 == shifted.rgba8,
        "translation moved the distant sky"
    );
    let mut wall = upload_card(
        &mut host,
        MaterialData {
            base_color_factor: [1., 0., 1., 1.],
            double_sided: true,
            ..Default::default()
        },
    );
    wall.transform = (Mat4::from_translation(Vec3::new(0., 0., 12.))
        * Mat4::from_scale(Vec3::splat(4.)))
    .to_cols_array_2d();
    let fog = shot(&mut host, &horizon, &[wall], 257, 257);
    assert_eq!(fog.draw_calls, 2);
    assert_eq!(px(&fog, 128, 128), mid);
    // Move the same wall close enough for its surface color to remain visible.
    wall.transform = (Mat4::from_translation(Vec3::new(0., 0., 1.))
        * Mat4::from_scale(Vec3::splat(0.8)))
    .to_cols_array_2d();
    let near_wall = shot(&mut host, &horizon, &[wall], 257, 257);
    assert_ne!(
        px(&near_wall, 128, 128),
        mid,
        "foreground geometry must cover the sky"
    );
    // Aim straight along the game-authored sun direction. Then turn the sun away.
    let angle = 0.25_f32;
    let direction = Vec3::new(0., angle.sin(), angle.cos());
    let view = Camera::new([0.; 3], direction.to_array());
    let base = shot(&mut host, &view, &[], 513, 257);
    assert!(scene.set_local_transform(
        sun,
        Transform {
            rotation: glam::Quat::from_rotation_x(-angle).to_array(),
            ..Default::default()
        },
    ));
    scene.try_set_light(sun, light(2.)).unwrap();
    scene.update_world_transforms();
    host.set_scene_lighting(&crate::SceneLighting::from_scene(&scene, &view));
    let day = shot(&mut host, &view, &[], 513, 257);
    assert!(px(&day, 256, 128)[0] > 200 && px(&base, 256, 128)[0] < 5);
    let changed = day
        .rgba8
        .as_chunks::<4>()
        .0
        .iter()
        .zip(base.rgba8.as_chunks::<4>().0)
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        (3..40).contains(&changed),
        "unexpected sun disc footprint {changed}"
    );
    assert!(scene.set_local_transform(sun, Transform::default().with_rotation_y(1.4)));
    scene.update_world_transforms();
    host.set_scene_lighting(&crate::SceneLighting::from_scene(&scene, &view));
    let away = shot(&mut host, &view, &[], 513, 257);
    assert_eq!(px(&away, 256, 128), px(&base, 256, 128));
    let below = Camera::new([0.; 3], [0., -angle.sin(), angle.cos()]);
    let no_disc = shot(&mut host, &below, &[], 257, 257);
    assert!(scene.set_local_transform(
        sun,
        Transform {
            rotation: glam::Quat::from_rotation_x(angle).to_array(),
            ..Default::default()
        }
    ));
    scene.update_world_transforms();
    host.set_scene_lighting(&crate::SceneLighting::from_scene(&scene, &below));
    let after_sunset = shot(&mut host, &below, &[], 257, 257);
    assert!(
        after_sunset.rgba8 == no_disc.rgba8,
        "the sun disc must disappear below the horizon"
    );
    println!("sky horizon {mid:?}, upper {up:?}, lower {down:?}, sun footprint {changed} pixels");
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn antialiasing_resolves_diagonal_coverage_and_switches_with_live_assets() {
    use engine_core::AntiAliasing::{Fxaa, Msaa4, Off};
    let mut host =
        HeadlessAssetHost::with_render_settings(Default::default(), Default::default()).unwrap();
    let item = upload_card(
        &mut host,
        MaterialData {
            emissive_factor: [1.; 3],
            double_sided: true,
            ..Default::default()
        },
    );
    let item = RenderItem {
        transform: (Mat4::from_rotation_z(0.39) * Mat4::from_scale(Vec3::new(2., 1.3, 0.04)))
            .to_cols_array_2d(),
        ..item
    };
    let camera = Camera::new([0., 0., 3.], [0.; 3]);
    let shot = |host: &mut HeadlessAssetHost, w, h| {
        host.capture_scene(&camera, &[item], w, h, [0.; 4])
            .unwrap()
            .rgba8
    };
    let (w, h) = (113usize, 85usize);
    let reference = shot(&mut host, 8 * w as u32, 8 * h as u32);
    let error = |img: &[u8]| {
        let mut total = 0u64;
        for y in 0..h {
            for x in 0..w {
                let mut sum = 0i32;
                for yy in 0..8 {
                    for xx in 0..8 {
                        sum += i32::from(reference[4 * ((8 * y + yy) * (8 * w) + 8 * x + xx) + 3]);
                    }
                }
                total += (64 * i32::from(img[4 * (y * w + x) + 3]) - sum).unsigned_abs() as u64;
            }
        }
        total
    };
    let baseline = shot(&mut host, w as u32, h as u32);
    let original_error = error(&baseline);
    assert!(original_error > 0);
    let mut fxaa_frame = Vec::new();
    for request in [Fxaa, Msaa4, Off] {
        let actual = host.set_anti_aliasing(request).unwrap();
        assert_eq!(actual, host.anti_aliasing());
        let frame = shot(&mut host, w as u32, h as u32);
        assert_eq!(&frame[..4], &[0; 4]);
        let i = 4 * (h / 2 * w + w / 2);
        assert_eq!(&frame[i..i + 4], &baseline[i..i + 4]);
        let residual = error(&frame);
        println!("{request:?} -> {actual:?}, coverage error {residual}, off {original_error}");
        if request == Off {
            assert!(frame == baseline);
        } else {
            assert!(residual * 4 < original_error * 3);
        }
        if request == Fxaa {
            fxaa_frame = frame;
        }
        for (ww, hh) in [(1, 9), (13, 1), (71, 43)] {
            let empty = host
                .capture_scene(&camera, &[], ww, hh, [0.1, 0.2, 0.3, 0.4])
                .unwrap();
            assert!(
                empty
                    .rgba8
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| p == &empty.rgba8[..4])
            );
            assert_eq!(empty.rgba8[3], 102);
        }
    }
    host.supports_msaa4 = false;
    assert_eq!(host.set_anti_aliasing(Msaa4).unwrap(), Fxaa);
    assert!(shot(&mut host, w as u32, h as u32) == fxaa_frame);
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn msaa_samples_alpha_cutout_inside_real_fence_triangles() {
    let mut host = HeadlessAssetHost::new().unwrap();
    let model = engine_assets::load_static_gltf(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets/models/ChainLinkFence.glb"),
    )
    .unwrap();
    let item = upload_model(&mut host, &model);
    let view = Camera::new([0.03, 0., 2.], [0., 0., 0.]);
    let capture = |host: &mut HeadlessAssetHost, extent| {
        host.capture_scene(&view, &[item], extent, extent, [0.; 4])
            .unwrap()
            .rgba8
    };
    let single = capture(&mut host, 128);
    let reference = capture(&mut host, 1024);
    let mode = host
        .set_anti_aliasing(engine_core::AntiAliasing::Msaa4)
        .unwrap();
    let filtered = capture(&mut host, 128);
    let mut errors = [0u64; 2];
    let mut partial = 0;
    // Keep away from the mesh silhouette. Only texture coverage contributes.
    for y in 32..96 {
        for x in 32..96 {
            let i = 4 * (128 * y + x) + 3;
            let mut expected = 0;
            for sy in 0..8 {
                for sx in 0..8 {
                    expected += u32::from(reference[4 * ((8 * y + sy) * 1024 + 8 * x + sx) + 3]);
                }
            }
            for (error, frame) in errors.iter_mut().zip([&single, &filtered]) {
                *error += u64::from((64 * u32::from(frame[i])).abs_diff(expected));
            }
            partial += usize::from(filtered[i] > 0 && filtered[i] < 255);
        }
    }
    println!("fence {mode:?}, coverage errors {errors:?}, {partial} partial wire pixels");
    assert!(errors[0] > 0 && partial > 20);
    if mode == engine_core::AntiAliasing::Msaa4 {
        assert!(errors[1] < errors[0]);
    }
}

#[test]
#[ignore = "GPU pixel selection through cutout and translucent materials"]
fn inspector_pick_respects_material_alpha_and_submission_indices() {
    let mut host = HeadlessAssetHost::new_for_screenshots().unwrap();
    let camera = Camera::new([0., 0., 3.], [0.; 3]);
    let back = upload_card(&mut host, MaterialData::default());
    use engine_assets::AlphaMode::{Blend, Mask};
    for (mode, material_alpha, vertex_alpha, expected) in [
        (Mask, 0.1, 1., 1),
        (Mask, 1., 1., 2),
        (Blend, 0., 1., 1),
        (Blend, 0.3, 1., 2),
        (Mask, 0.75, 0.6, 1),
        (Mask, 0.75, 0.8, 2),
        (Blend, 1., 0., 1),
    ] {
        let mut card = StaticModel::placeholder();
        for v in &mut card.meshes[0].vertices {
            v.color[3] = vertex_alpha;
        }
        card.meshes[0].material = Arc::new(MaterialData {
            alpha_mode: mode,
            alpha_cutoff: 0.5,
            base_color_factor: [1., 1., 1., material_alpha],
            ..Default::default()
        });
        let mut front = upload_model(&mut host, &card);
        front.transform = Mat4::from_translation(Vec3::Z).to_cols_array_2d();
        let items = [(front, 0.), (back, 1.), (front, 1.)];
        let hit = host
            .pick_item(
                &camera,
                crate::RenderItems::WithCoverage(&items),
                [144, 96],
                [72, 48],
            )
            .unwrap();
        assert_eq!(
            hit,
            Some(expected),
            "{mode:?} material {material_alpha}, vertex {vertex_alpha}"
        );
    }
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn vertex_paint_matches_linear_material_color_and_alpha_on_the_gpu() {
    use engine_assets::AlphaMode;
    for aa in [
        engine_core::AntiAliasing::Off,
        engine_core::AntiAliasing::Msaa4,
    ] {
        let mut host = HeadlessAssetHost::with_render_settings(
            Default::default(),
            engine_core::RenderSettings {
                anti_aliasing: aa,
                ..Default::default()
            },
        )
        .unwrap();
        let camera = Camera::new([0., 0., 3.], [0.; 3]);
        uniform_white_environment(&mut host, &camera);
        let mut card = StaticModel::placeholder();
        for v in &mut card.meshes[0].vertices {
            v.normal = [0., 0., 1.];
        }
        let clear = [0., 0., 0., 0.];
        let empty = host
            .capture_scene(&camera, &[], 65, 65, clear)
            .unwrap()
            .rgba8;
        let center = (32 * 65 + 32) * 4;
        for (mode, alpha, visible) in [
            (AlphaMode::Opaque, 0., true),
            (AlphaMode::Mask, 0.25, false),
            (AlphaMode::Mask, 0.75, true),
            (AlphaMode::Blend, 0.4, true),
        ] {
            let mut render = |paint, factor| {
                for v in &mut card.meshes[0].vertices {
                    v.color = paint;
                }
                card.meshes[0].material = Arc::new(MaterialData {
                    base_color_factor: factor,
                    alpha_mode: mode,
                    alpha_cutoff: 0.5,
                    metallic_factor: 0.,
                    ..Default::default()
                });
                let item = upload_model(&mut host, &card);
                host.capture_scene(&camera, &[item], 65, 65, clear)
                    .unwrap()
                    .rgba8
            };
            let paint = [0.25, 0.5, 0.75, alpha];
            let material = [0.8, 0.5, 0.4, 1.];
            let product = std::array::from_fn(|i| paint[i] * material[i]);
            let reference = render([1.; 4], product);
            let actual = render(paint, material);
            assert_eq!(actual != empty, visible);
            assert!(
                actual
                    .iter()
                    .zip(&reference)
                    .all(|(a, b)| a.abs_diff(*b) <= 1),
                "{aa:?} {mode:?}: {:?} vs {:?}",
                &actual[center..center + 4],
                &reference[center..center + 4]
            );
        }
    }
}
