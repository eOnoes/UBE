use super::*;

fn strip(left: [u8; 4], right: [u8; 4]) -> TextureBinding {
    TextureBinding::new(Arc::new(TextureData {
        width: 2,
        height: 1,
        rgba8: [left, right].concat(),
        compressed: None,
        mips: vec![],
    }))
}

fn card(host: &mut HeadlessAssetHost, m: MaterialData, normal: Vec3) -> RenderItem<'static> {
    let mut model = StaticModel::placeholder();
    model.meshes[0].material = Arc::new(m);
    let basis = glam::Quat::from_rotation_arc(Vec3::Z, normal);
    for v in &mut model.meshes[0].vertices {
        v.normal = normal.to_array();
        v.tex_coord = [0.25, 0.5];
        v.tex_coord_1 = [0.75, 0.5];
        v.tangent = (basis * Vec3::X).extend(1.).to_array();
        v.tangent_1 = (basis * Vec3::Y).extend(-1.).to_array();
    }
    upload_model(host, &model)
}

fn pixel(host: &mut HeadlessAssetHost, camera: &Camera, item: RenderItem<'_>) -> [u8; 4] {
    let image = host
        .capture_scene(camera, &[item], 65, 65, [0.; 4])
        .unwrap();
    image.rgba8.as_chunks::<4>().0[32 * 65 + 32]
}

fn near(actual: [u8; 4], expected: [u8; 4]) {
    assert!(
        actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1),
        "{actual:?} expected {expected:?}"
    );
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn packed_linear_channels_use_selected_uv_and_share_images_by_color_space() {
    let mut host = HeadlessAssetHost::new_for_screenshots().unwrap();
    let camera = Camera::new([0., 0., 3.], [0.; 3]);
    let image = strip([180, 73, 120, 255], [57, 159, 211, 255]);
    let factor = MaterialData {
        base_color_texture: Some(image.clone()),
        metallic_factor: 0.8,
        roughness_factor: 0.7,
        ..Default::default()
    };
    for (uv, g, b) in [(0, 73., 120.), (1, 159., 211.)] {
        let mut binding = image.clone();
        binding.tex_coord = uv;
        let mapped = card(
            &mut host,
            MaterialData {
                metallic_roughness_texture: Some(binding),
                ..factor.clone()
            },
            Vec3::Z,
        );
        let control = card(
            &mut host,
            MaterialData {
                metallic_factor: 0.8 * b / 255.,
                roughness_factor: 0.7 * g / 255.,
                ..factor.clone()
            },
            Vec3::Z,
        );
        let expected = pixel(&mut host, &camera, control);
        near(pixel(&mut host, &camera, mapped), expected);
    }
    uniform_white_environment(&mut host, &camera);
    for (uv, red) in [(0, 180.), (1, 57.)] {
        let mut binding = image.clone();
        binding.tex_coord = uv;
        let m = MaterialData {
            base_color_factor: [0.5, 0.2, 0.1, 1.],
            emissive_factor: [0., 0.15, 0.05],
            ..Default::default()
        };
        let mapped = card(
            &mut host,
            MaterialData {
                occlusion_texture: Some(binding),
                occlusion_strength: 0.75,
                ..m.clone()
            },
            Vec3::Z,
        );
        let ao = 1. + 0.75 * (red / 255. - 1.);
        let control = card(
            &mut host,
            MaterialData {
                base_color_factor: [0.5 * ao, 0.2 * ao, 0.1 * ao, 1.],
                ..m
            },
            Vec3::Z,
        );
        let expected = pixel(&mut host, &camera, control);
        near(pixel(&mut host, &camera, mapped), expected);
    }
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn tangent_normal_maps_match_explicit_surface_normals_for_both_uv_frames() {
    let mut host = HeadlessAssetHost::new_for_screenshots().unwrap();
    let camera = Camera::new([0., 0., 3.], [0.; 3]);
    let image = strip([230, 180, 211, 255], [95, 155, 238, 255]);
    let material = MaterialData {
        metallic_factor: 0.,
        roughness_factor: 0.55,
        ..Default::default()
    };
    let mut samples = Vec::new();
    for (uv, rgb) in [(0, [230., 180., 211.]), (1, [95., 155., 238.])] {
        for scale in [0., 0.6, 1.] {
            let mut binding = image.clone();
            binding.tex_coord = uv;
            let item = card(
                &mut host,
                MaterialData {
                    normal_texture: Some(binding),
                    normal_scale: scale,
                    ..material.clone()
                },
                Vec3::Z,
            );
            let n = Vec3::from(rgb) * (2. / 255.) - Vec3::ONE;
            let normal = if uv == 0 {
                Vec3::new(n.x * scale, n.y * scale, n.z)
            } else {
                Vec3::new(n.y * scale, n.x * scale, n.z)
            };
            let control = card(&mut host, material.clone(), normal.normalize());
            let expected = pixel(&mut host, &camera, control);
            let actual = pixel(&mut host, &camera, item);
            near(actual, expected);
            samples.push(actual);
        }
    }
    assert!(samples[2] != samples[0] && samples[2] != samples[5]);
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn two_channel_bc5_normal_reconstructs_the_positive_z_component() {
    let mut host = HeadlessAssetHost::new_for_screenshots().unwrap();
    let camera = Camera::new([0., 0., 3.], [0.; 3]);
    let bytes = crate::upload::bc_gpu_tests::fixture(83);
    let texture = engine_assets::DdsTexture::parse(&bytes, 4096)
        .unwrap()
        .to_rgba8(4096)
        .unwrap();
    let binding = TextureBinding::new(Arc::new(texture));
    let material = MaterialData {
        metallic_factor: 0.,
        roughness_factor: 0.55,
        ..Default::default()
    };
    let x = 64.0_f32 * 2. / 255. - 1.;
    let y = 192.0_f32 * 2. / 255. - 1.;
    let z = (1. - x * x - y * y).sqrt();
    for scale in [0., 1.] {
        let item = card(
            &mut host,
            MaterialData {
                normal_texture: Some(binding.clone()),
                normal_scale: scale,
                ..material.clone()
            },
            Vec3::Z,
        );
        let control = card(
            &mut host,
            material.clone(),
            Vec3::new(x * scale, y * scale, z).normalize(),
        );
        let expected = pixel(&mut host, &camera, control);
        near(pixel(&mut host, &camera, item), expected);
    }
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn missing_tangents_handle_mirrored_and_degenerate_uvs_in_the_player() {
    let mut host = HeadlessAssetHost::new_for_screenshots().unwrap();
    let camera = Camera::new([0., 0., 3.], [0.; 3]);
    let rgb = [221, 164, 207, 255];
    let binding = strip(rgb, rgb);
    let material = MaterialData {
        metallic_factor: 0.,
        roughness_factor: 0.55,
        ..Default::default()
    };
    let n = (Vec3::new(221., 164., 207.) * (2. / 255.) - Vec3::ONE).normalize();
    for x_axis in [-1., 0., 1.] {
        let mut model = StaticModel::placeholder();
        model.meshes[0].material = Arc::new(MaterialData {
            normal_texture: Some(binding.clone()),
            ..material.clone()
        });
        for v in &mut model.meshes[0].vertices {
            v.normal = Vec3::Z.to_array();
            v.tangent = [0.; 4];
            v.tex_coord = [x_axis * v.position[0], v.position[1]];
        }
        let item = upload_model(&mut host, &model);
        let explicit = if x_axis == 0. {
            Vec3::Z
        } else {
            Vec3::new(x_axis * n.x, n.y, n.z)
        };
        let control = card(&mut host, material.clone(), explicit);
        let expected = pixel(&mut host, &camera, control);
        near(pixel(&mut host, &camera, item), expected);
    }
}
