use super::*;
use engine_scene::{Scene, SceneLight, Transform};

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn near_sun_shadows_include_offscreen_casters_masked_holes_and_motion() {
    let settings = engine_core::SunShadowSettings {
        distance: 8.,
        ..Default::default()
    };
    let mut host = HeadlessAssetHost::with_render_settings(
        Default::default(),
        engine_core::RenderSettings {
            sun_shadow: Some(settings),
            ..Default::default()
        },
    )
    .unwrap();
    let view = Camera::new([0., 0., 4.], [0.; 3]);
    let mut scene = Scene::new();
    let env = scene.spawn(Transform::default());
    scene
        .try_set_light(
            env,
            Some(SceneLight::Environment {
                sky: [0.03; 3],
                ground: [0.03; 3],
                fog_color: [0.; 3],
                fog_density: 0.,
                height_falloff: 0.,
            }),
        )
        .unwrap();
    let sun = scene.spawn(Transform::default().with_rotation_y(2.0f32.atan()));
    let light = |intensity| {
        Some(SceneLight::Directional {
            color: [1.; 3],
            intensity,
        })
    };
    scene.try_set_light(sun, light(1.)).unwrap();
    let local = scene.spawn(Transform::default().with_translation([0.2, 0., 2.]));
    scene
        .try_set_light(
            local,
            Some(SceneLight::Point {
                color: [0., 0.4, 1.],
                intensity: 0.6,
                range: 6.,
            }),
        )
        .unwrap();
    scene.update_world_transforms();
    host.set_scene_lighting(&crate::SceneLighting::from_scene(&scene, &view));
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/models/ChainLinkFence.glb");
    let mut panel = engine_assets::load_static_gltf(path).unwrap();
    let mut wire = upload_model(&mut host, &panel);
    panel.meshes[0].material = Arc::new(MaterialData {
        metallic_factor: 0.,
        emissive_factor: [0.02, 0., 0.],
        double_sided: true,
        ..Default::default()
    });
    let mut receiver = upload_model(&mut host, &panel);
    receiver.transform = Mat4::from_scale(Vec3::splat(4.)).to_cols_array_2d();
    wire.transform = Mat4::from_translation(Vec3::new(3.4, 0., 1.7)).to_cols_array_2d();
    let mut solid = receiver;
    solid.transform = wire.transform;
    let shot = |host: &mut HeadlessAssetHost, items: &[RenderItem<'_>]| {
        host.capture_scene(&view, items, 256, 256, [0.; 4]).unwrap()
    };
    let lit = shot(&mut host, &[receiver]);
    let blocked = shot(&mut host, &[receiver, solid]);
    let cutout = shot(&mut host, &[receiver, wire]);
    let mut transparent_panel = panel.clone();
    Arc::make_mut(&mut transparent_panel.meshes[0].material).alpha_mode =
        engine_assets::AlphaMode::Mask;
    for vertex in &mut transparent_panel.meshes[0].vertices {
        vertex.color[3] = 0.;
    }
    let mut painted = upload_model(&mut host, &transparent_panel);
    painted.transform = wire.transform;
    assert!(
        shot(&mut host, &[receiver, painted]).rgba8 == lit.rgba8,
        "a fully transparent painted cutout cast a sun shadow"
    );

    assert_eq!(lit.draw_calls, 1);
    assert_eq!(blocked.draw_calls, 1);
    assert_eq!(blocked.sun_shadow.draw_calls, 1); // The receiver and solid caster share a mesh and material.
    assert_eq!(cutout.sun_shadow.draw_calls, 2);
    assert_eq!(blocked.sun_shadow.triangles, 4);
    assert!(blocked.sun_shadow.gpu_bytes >= 2048 * 2048 * 4);
    let mut glass_material = (*panel.meshes[0].material).clone();
    glass_material.alpha_mode = engine_assets::AlphaMode::Blend;
    glass_material.base_color_factor[3] = 0.4;
    panel.meshes[0].material = Arc::new(glass_material);
    let mut glass = upload_model(&mut host, &panel);
    glass.transform = wire.transform;
    let through_glass = shot(&mut host, &[receiver, glass]);
    assert_eq!(through_glass.sun_shadow.triangles, 2);
    assert!(
        through_glass.rgba8 == lit.rgba8,
        "blended glass blocked the sun"
    );
    let center = (128 * 256 + 128) * 4;
    assert!(
        lit.rgba8[center] > blocked.rgba8[center] + 35,
        "lit {:?}, shadow {:?}",
        &lit.rgba8[center..center + 4],
        &blocked.rgba8[center..center + 4]
    );
    let mut holes = 0;
    let mut wires = 0;
    let mut filtered = 0;
    for y in 99..157 {
        for x in 83..173 {
            let i = (y * 256 + x) * 4;
            let dark = blocked.rgba8[i];
            let full = lit.rgba8[i];
            let masked = cutout.rgba8[i];
            assert!(full.saturating_sub(dark) > 35);
            if full.abs_diff(masked) <= 1 {
                holes += 1;
            }
            if full.saturating_sub(masked) > 8 {
                wires += 1;
            }
            if full.saturating_sub(masked) > 5 && masked.saturating_sub(dark) > 5 {
                filtered += 1;
            }
        }
    }
    assert!(
        holes > 500 && wires > 300 && filtered > 100,
        "holes {holes}, wire {wires}, filtered {filtered}"
    );
    solid.transform = (Mat4::from_translation(Vec3::new(3.4, 0., 1.7))
        * Mat4::from_rotation_y(1.2))
    .to_cols_array_2d();
    let turned = shot(&mut host, &[receiver, solid]);
    assert!(
        blocked
            .rgba8
            .iter()
            .zip(&turned.rgba8)
            .filter(|(a, b)| a.abs_diff(**b) > 10)
            .count()
            > 300
    );
    let clear = shot(&mut host, &[receiver]);
    assert!(lit.rgba8 == clear.rgba8);
    scene.try_set_light(sun, light(0.)).unwrap();
    host.set_scene_lighting(&crate::SceneLighting::from_scene(&scene, &view));
    let no_sun = shot(&mut host, &[receiver]);
    assert_eq!(no_sun.sun_shadow.draw_calls, 0);
    for i in center..center + 4 {
        assert!(no_sun.rgba8[i].abs_diff(blocked.rgba8[i]) <= 1);
    }
    if let Some(dir) = std::env::var_os("UBE_SHADOW_EVIDENCE") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (name, img) in [
            ("lit", lit),
            ("solid", blocked),
            ("cutout", cutout),
            ("turned", turned),
        ] {
            let mut ppm = format!("P6\n{} {}\n255\n", img.width, img.height).into_bytes();
            for pixel in img.rgba8.as_chunks::<4>().0 {
                ppm.extend_from_slice(&pixel[..3]);
            }
            std::fs::write(dir.join(format!("{name}.ppm")), ppm).unwrap();
        }
    }
    println!(
        "offscreen cutout: {holes} holes, {wires} shaded wire samples, {filtered} filtered samples"
    );
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn grazing_sun_does_not_stripe_a_planar_receiver() {
    let mut captures = Vec::new();
    for enabled in [false, true] {
        let mut host = HeadlessAssetHost::with_render_settings(
            Default::default(),
            engine_core::RenderSettings {
                sun_shadow: enabled.then_some(engine_core::SunShadowSettings {
                    distance: 32.,
                    depth_bias: 0.00001,
                    normal_bias: 0.,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .unwrap();
        let mut mesh = engine_assets::load_static_gltf(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../assets/models/ChainLinkFence.glb"),
        )
        .unwrap();
        mesh.meshes[0].material = Arc::new(MaterialData {
            metallic_factor: 0.,
            ..Default::default()
        });
        let mut receiver = upload_model(&mut host, &mesh);
        receiver.transform = Mat4::from_scale(Vec3::splat(5.)).to_cols_array_2d();
        let mut pixels = Vec::new();
        for (angle, eye, w, h) in [
            (1.48, [0., 0., 3.], 160, 96),
            (-1.40, [2., 1., 3.], 129, 157),
        ] {
            let camera = Camera::new(eye, [0.; 3]);
            let mut scene = Scene::new();
            let sun = scene.spawn(Transform::default().with_rotation_y(angle));
            scene
                .try_set_light(
                    sun,
                    Some(SceneLight::Directional {
                        color: [1.; 3],
                        intensity: 3.,
                    }),
                )
                .unwrap();
            scene.update_world_transforms();
            host.set_scene_lighting(&crate::SceneLighting::from_scene(&scene, &camera));
            pixels.extend(
                host.capture_scene(&camera, &[receiver], w, h, [0.; 4])
                    .unwrap()
                    .rgba8,
            );
        }
        captures.push(pixels);
    }
    let defects = captures[0]
        .iter()
        .zip(&captures[1])
        .filter(|(a, b)| a.abs_diff(**b) > 1)
        .count();
    assert_eq!(
        defects, 0,
        "adding a planar surface to its own shadow map changed its shading"
    );
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn moving_receiver_keeps_its_shadow_across_both_cascade_splits() {
    let distance = 40.;
    let mut host = HeadlessAssetHost::with_render_settings(
        Default::default(),
        engine_core::RenderSettings {
            sun_shadow: Some(engine_core::SunShadowSettings {
                cascades: true,
                distance,
                ..Default::default()
            }),
            ..Default::default()
        },
    )
    .unwrap();
    let view = Camera::new([0., 0., 4.], [0.; 3]);
    let mut scene = Scene::new();
    let env = scene.spawn(Transform::default());
    scene
        .try_set_light(
            env,
            Some(SceneLight::Environment {
                sky: [0.03; 3],
                ground: [0.03; 3],
                fog_color: [0.; 3],
                fog_density: 0.,
                height_falloff: 0.,
            }),
        )
        .unwrap();
    let sun = scene.spawn(Transform::default().with_rotation_y(2.0f32.atan()));
    scene
        .try_set_light(
            sun,
            Some(SceneLight::Directional {
                color: [1.; 3],
                intensity: 1.,
            }),
        )
        .unwrap();
    scene.update_world_transforms();
    host.set_scene_lighting(&crate::SceneLighting::from_scene(&scene, &view));
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/models/ChainLinkFence.glb");
    let mut panel = engine_assets::load_static_gltf(path).unwrap();
    panel.meshes[0].material = Arc::new(MaterialData {
        metallic_factor: 0.,
        emissive_factor: [0.02, 0., 0.],
        double_sided: true,
        ..Default::default()
    });
    let mut receiver = upload_model(&mut host, &panel);
    receiver.transform = Mat4::from_scale(Vec3::splat(4.)).to_cols_array_2d();

    let mut solid = receiver;
    solid.transform = Mat4::from_translation(Vec3::new(3.4, 0., 1.7)).to_cols_array_2d();

    let near = view.settings().near_plane;
    let split = |fraction| near + fraction * (distance - near);
    let shadow_at = |host: &mut HeadlessAssetHost, z: f32| {
        let camera = Camera::new([0., 0., z], [0.; 3]);
        host.set_scene_lighting(&crate::SceneLighting::from_scene(&scene, &camera));
        let shot = |host: &mut HeadlessAssetHost, items: &[RenderItem<'_>]| {
            host.capture_scene(&camera, items, 128, 128, [0.; 4])
                .unwrap()
        };
        let lit = shot(host, &[receiver]);
        let cast = shot(host, &[receiver, solid]);
        let stats = cast.sun_shadow;
        assert!(stats.gpu_bytes >= 3 * 2048 * 2048 * 4 && !stats.truncated);
        assert_eq!(
            stats.draw_calls,
            stats.cascade_draw_calls.iter().sum::<usize>()
        );
        let i = (64 * 128 + 64) * 4;
        println!(
            "camera {z:.3}, lit {}, blocked {}, calls {:?}",
            lit.rgba8[i], cast.rgba8[i], stats.cascade_draw_calls
        );
        (
            lit.rgba8[i].saturating_sub(cast.rgba8[i]),
            stats.cascade_draw_calls,
        )
    };
    for (index, fraction) in [0.15, 0.42].into_iter().enumerate() {
        let end = split(fraction);
        let mut levels = Vec::new();
        for z in [end - 0.12, end - 0.02, end, end + 0.02, end + 0.12] {
            let (delta, calls) = shadow_at(&mut host, z);
            assert!(delta > 35 && calls[index + 1] > 0);
            levels.push(delta);
        }
        assert!(levels.iter().max().unwrap() - levels.iter().min().unwrap() <= 2);
    }
    let fade = (distance - split(0.42)) * 0.1;
    let levels = [1., 0.75, 0.5, 0.25, 0.0, -0.1]
        .map(|portion| shadow_at(&mut host, distance - portion * fade).0);
    assert!(levels[0] > 35 && levels[..5].windows(2).all(|pair| pair[0] > pair[1]));
    assert_eq!(&levels[4..], &[0, 0]);
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn flashlight_blocks_only_the_mounted_beam_and_respects_fence_holes() {
    let mut unshadowed_wall = Vec::new();
    let view = Camera::new([0., 0., 4.], [0.; 3]);
    for enabled in [false, true] {
        let mut host = HeadlessAssetHost::with_render_settings(
            Default::default(),
            engine_core::RenderSettings {
                flashlight_shadow: enabled,
                ..Default::default()
            },
        )
        .unwrap();
        let mut scene = Scene::new();
        let sun = scene.spawn(Transform::default());
        scene
            .try_set_light(
                sun,
                Some(SceneLight::Directional {
                    color: [0., 1., 0.],
                    intensity: 0.45,
                }),
            )
            .unwrap();
        let other = scene.spawn(Transform::default().with_translation([0., 0., 2.]));
        scene
            .try_set_light(
                other,
                Some(SceneLight::Spot {
                    color: [0., 0., 1.],
                    intensity: 4.,
                    range: 9.,
                    inner_degrees: 25.,
                    outer_degrees: 45.,
                    camera_relative: false,
                }),
            )
            .unwrap();
        let lamp = scene.spawn(
            Transform::default()
                .with_translation([3.4, 0., 0.])
                .with_rotation_y((3.4f32 / 4.).atan()),
        );
        let beam = |intensity| {
            Some(SceneLight::Spot {
                color: [1., 0., 0.],
                intensity,
                range: 12.,
                inner_degrees: 22.,
                outer_degrees: 35.,
                camera_relative: true,
            })
        };
        scene.try_set_light(lamp, beam(28.)).unwrap();
        scene.update_world_transforms();
        host.set_scene_lighting(&crate::SceneLighting::from_scene(&scene, &view));
        let mut panel = engine_assets::load_static_gltf(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../assets/models/ChainLinkFence.glb"),
        )
        .unwrap();
        let mut fence = upload_model(&mut host, &panel);
        panel.meshes[0].material = Arc::new(MaterialData {
            metallic_factor: 0.,
            double_sided: true,
            ..Default::default()
        });
        let mut wall = upload_model(&mut host, &panel);
        wall.transform = Mat4::from_scale(Vec3::splat(4.)).to_cols_array_2d();
        fence.transform = Mat4::from_translation(Vec3::new(1.7, 0., 2.)).to_cols_array_2d();
        let mut door = wall;
        door.transform = fence.transform;
        let shot = |host: &mut HeadlessAssetHost, items: &[RenderItem<'_>]| {
            host.capture_scene(&view, items, 256, 256, [0.; 4]).unwrap()
        };
        let open = shot(&mut host, &[wall]);
        let closed = shot(&mut host, &[wall, door]);
        let masked = shot(&mut host, &[wall, fence]);
        let i = (128 * 256 + 128) * 4;
        if enabled {
            assert!(
                closed.flashlight_shadow.draw_calls > 0
                    && closed.flashlight_shadow.gpu_bytes >= 1024 * 1024 * 4
            );
            assert!(open.rgba8[i].saturating_sub(closed.rgba8[i]) > 35);
            assert_eq!(closed.sun_shadow.draw_calls, 0);
            assert!(
                open.rgba8
                    .iter()
                    .zip(&unshadowed_wall)
                    .all(|(a, b)| a.abs_diff(*b) <= 1),
                "the angled beam must not stripe the receiving wall"
            );
        } else {
            unshadowed_wall = open.rgba8.clone();
            assert_eq!(closed.flashlight_shadow.gpu_bytes, 0);
            assert_eq!(&closed.rgba8[i..i + 4], &open.rgba8[i..i + 4]);
            continue;
        }
        assert_eq!(&closed.rgba8[i + 1..i + 3], &open.rgba8[i + 1..i + 3]);
        assert!(closed.rgba8[i + 1] > 35 && closed.rgba8[i + 2] > 35);
        let mut holes = 0;
        let mut wires = 0;
        for y in 107..149 {
            for x in 106..149 {
                let j = (y * 256 + x) * 4;
                if open.rgba8[j].saturating_sub(closed.rgba8[j]) < 35 {
                    continue;
                }
                holes += usize::from(open.rgba8[j].abs_diff(masked.rgba8[j]) <= 2);
                wires += usize::from(open.rgba8[j].saturating_sub(masked.rgba8[j]) > 12);
            }
        }
        assert!(holes > 50 && wires > 50, "{holes} holes, {wires} wires");
        let mut rotated = door;
        rotated.transform = (Mat4::from_translation(Vec3::new(1.7, 0., 2.))
            * Mat4::from_rotation_y(1.3))
        .to_cols_array_2d();
        let turned = shot(&mut host, &[wall, rotated]);
        assert!(
            closed
                .rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .zip(turned.rgba8.as_chunks::<4>().0.iter())
                .filter(|(a, b)| a[0].abs_diff(b[0]) > 15)
                .count()
                > 300
        );
        scene.try_set_light(lamp, beam(0.)).unwrap();
        host.set_scene_lighting(&crate::SceneLighting::from_scene(&scene, &view));
        let off = shot(&mut host, &[wall, door]);
        assert_eq!(off.flashlight_shadow.draw_calls, 0);
        assert_eq!(&off.rgba8[i..i + 4], &closed.rgba8[i..i + 4]);
        println!(
            "flashlight center open {:?}, closed {:?}, {holes} fence holes, {wires} shadowed wire samples",
            &open.rgba8[i..i + 3],
            &closed.rgba8[i..i + 3]
        );
    }
}
