use super::*;
use crate::{
    StaticModel, TexturedMesh,
    model_codec::{ModelCookMode, ModelCookOptions, decode_model, encode_model},
};
const LIMIT: usize = 4 * 1024 * 1024;
fn seam() -> TexturedMesh {
    let mut mesh = StaticModel::placeholder().meshes.remove(0);
    mesh.vertices = [[0., 0.], [1., 0.], [0., 1.], [-1., 0.]]
        .into_iter()
        .enumerate()
        .map(|(i, p)| {
            let uv = [[0., 0.], [1., 0.], [0., 1.], [1., 0.]][i];
            ModelVertex {
                position: [p[0], p[1], 0.],
                normal: [0., 0., 1.],
                tex_coord: uv,
                tex_coord_1: [uv[1], uv[0]],
                ..Default::default()
            }
        })
        .collect();
    mesh.indices = vec![0, 1, 2, 0, 2, 3];
    mesh.uv_sets = 3;
    mesh
}

#[test]
fn optimized_corners_preserve_coincident_vertices_with_different_joints() {
    use crate::{model_codec::encode_geometry, rig::VertexInfluences};
    let mut mesh = seam();
    mesh.vertices.extend_from_within(0..3);
    mesh.indices.extend([4, 5, 6]);
    let weights: Vec<_> = (0..7u16)
        .map(|joint| VertexInfluences {
            joints: [joint, 0, 0, 0],
            weights: [1., 0., 0., 0.],
        })
        .collect();
    // Each tuple pins a source joint to the correct side of the tangent seam.
    let mut expected = vec![
        (0, 1),
        (1, 1),
        (2, 1),
        (0, -1),
        (2, -1),
        (3, -1),
        (4, 1),
        (5, 1),
        (6, 1),
    ];
    expected.sort();
    for optimize in [false, true] {
        let mut skin = [Some(weights.clone())];
        let bytes = encode_geometry(
            StaticModel::from_meshes(vec![mesh.clone()]).unwrap(),
            ModelCookOptions {
                optimize,
                ..Default::default()
            },
            LIMIT,
            &mut skin,
        )
        .unwrap();
        let cooked = decode_model(&bytes, LIMIT).unwrap().model;
        let geometry = &cooked.meshes[0];
        let stream = skin[0].as_ref().unwrap();
        assert_eq!(stream.len(), geometry.vertices.len());
        let mut actual = Vec::new();
        for &i in &geometry.indices {
            let v = geometry.vertices[i as usize];
            let w = stream[i as usize];
            let j = w.joints[0];
            assert_eq!(w, weights[j as usize]);
            assert_eq!(v.position, mesh.vertices[j as usize].position);
            actual.push((j, v.tangent[3] as i32));
        }
        actual.sort();
        assert_eq!(actual, expected);
    }
}
#[test]
fn mirrored_uv_corners_split_without_changing_triangle_order_and_uv1_is_independent() {
    let mut mesh = seam();
    let original = mesh.clone();
    generate(&mut mesh, LIMIT).unwrap();
    assert_eq!(mesh.vertices.len(), 6);
    for (corner, &index) in mesh.indices.iter().enumerate() {
        let v = mesh.vertices[index as usize];
        let source = original.vertices[original.indices[corner] as usize];
        assert_eq!(v.position, source.position);
        assert_eq!(v.tex_coord, source.tex_coord);
        assert_eq!(v.tangent[3], if corner < 3 { 1. } else { -1. });
        assert_eq!(v.tangent_1[3], -v.tangent[3]);
        assert!(validate(&v));
    }
    let v = mesh.vertices[mesh.indices[0] as usize];
    assert!(v.tangent[0] > 0.99 && v.tangent_1[1] > 0.99);
}
#[test]
fn authored_frames_survive_and_mirrored_nonuniform_bake_changes_handedness() {
    let mut mesh = seam();
    mesh.indices.truncate(3);
    for v in &mut mesh.vertices {
        v.tangent = [0., 1., 0., 1.];
    }
    let mut model = StaticModel::from_meshes(vec![mesh]).unwrap();
    let world = Mat4::from_scale_rotation_translation(
        Vec3::new(-2., 3., 4.),
        glam::Quat::from_rotation_z(0.3),
        Vec3::new(5., 1., 0.),
    );
    model.graph.set_local(0, world.to_cols_array_2d()).unwrap();
    let bytes = encode_model(
        model,
        ModelCookOptions {
            mode: ModelCookMode::Bake,
            ..Default::default()
        },
        LIMIT,
    )
    .unwrap();
    let model = decode_model(&bytes, LIMIT).unwrap().model;
    let expected = world.transform_vector3(Vec3::Y).normalize();
    for v in &model.meshes[0].vertices {
        assert!((Vec3::from_slice(&v.tangent[..3]) - expected).length() < 1e-5);
        assert_eq!(v.tangent[3], -1.);
        assert!(validate(v));
    }
}
#[test]
fn missing_or_degenerate_uv_is_unavailable_and_requested_normal_map_basis_fails_transactionally() {
    let mut mesh = seam();
    for v in &mut mesh.vertices {
        v.tex_coord = [0.; 2];
    }
    generate(&mut mesh, LIMIT).unwrap();
    assert!(mesh.vertices.iter().all(|v| v.tangent == [0.; 4]));
    let mut material = (*mesh.material).clone();
    material.normal_texture = material.base_color_texture.clone();
    mesh.material = std::sync::Arc::new(material);
    let before = mesh.clone();
    assert!(
        generate(&mut mesh, LIMIT)
            .unwrap_err()
            .contains("normal map requires")
    );
    assert_eq!(mesh, before);
    mesh.material = std::sync::Arc::new(Default::default());
    mesh.uv_sets = 0;
    generate(&mut mesh, LIMIT).unwrap();
    assert!(
        mesh.vertices
            .iter()
            .all(|v| v.tangent == [0.; 4] && v.tangent_1 == [0.; 4])
    );
}
#[test]
fn seam_expansion_budget_and_invalid_frame_guards_preserve_the_input() {
    let mut oversized = seam();
    oversized.indices = vec![0; 3_000_003];
    assert!(
        generate(&mut oversized, LIMIT)
            .unwrap_err()
            .contains("corner limit")
    );
    assert_eq!(oversized.indices.len(), 3_000_003);
    drop(oversized);
    let mut mesh = seam();
    let before = mesh.clone();
    assert!(generate(&mut mesh, 1).unwrap_err().contains("budget"));
    assert_eq!(mesh, before);
    for frame in [
        [f32::NAN, 0., 0., 1.],
        [1., 0., 0., 2.],
        [2., 0., 0., 1.],
        [0., 0., 1., 1.],
    ] {
        assert!(!valid(frame, [0., 0., 1.]));
    }
    let model = StaticModel::from_meshes(vec![seam()]).unwrap();
    let bytes = encode_model(model, Default::default(), LIMIT).unwrap();
    let meta = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    for (word, value) in [(0, f32::NAN), (3, 2.), (0, 3.)] {
        let mut bad = bytes.clone();
        let pos = 96 + meta + 40 + word * 4;
        bad[pos..pos + 4].copy_from_slice(&value.to_le_bytes());
        let h = crate::cook_cache::content_hash(&bad[96..]);
        bad[32..96].copy_from_slice(h.as_bytes());
        assert!(decode_model(&bad, LIMIT).is_err());
    }
}
#[test]
fn frozen_v1_and_v2_frames_are_explicitly_unavailable_with_collision_preserved() {
    for (bytes, collision) in [
        (
            include_bytes!("../../tests/fixtures/model-v1.ubem").as_slice(),
            false,
        ),
        (
            include_bytes!("../../tests/fixtures/model-v2.ubem").as_slice(),
            true,
        ),
    ] {
        let model = decode_model(bytes, LIMIT).unwrap().model;
        assert_eq!(!model.collision.is_empty(), collision);
        assert!(
            model
                .meshes
                .iter()
                .flat_map(|m| &m.vertices)
                .all(|v| v.tangent == [0.; 4] && v.tangent_1 == [0.; 4])
        );
        if collision {
            model.collision_mesh(0).unwrap();
        }
    }
}
#[test]
fn both_uv_frames_survive_codec_optimization_and_repeatable_production() {
    let source = StaticModel::from_meshes(vec![seam()]).unwrap();
    let a = encode_model(source.clone(), Default::default(), LIMIT).unwrap();
    let b = encode_model(source, Default::default(), LIMIT).unwrap();
    assert_eq!(a, b);
    let output = decode_model(&a, LIMIT).unwrap();
    assert_eq!(output.model.meshes[0].vertices.len(), 6);
    assert!(
        output.model.meshes[0]
            .vertices
            .iter()
            .all(|v| validate(v) && v.tangent[3] != 0. && v.tangent_1[3] != 0.)
    );
    assert_eq!(
        output.model.meshes[0].vertices.len() * 88 + 24,
        output.model.meshes[0].vertices.len() * size_of::<ModelVertex>()
            + output.model.meshes[0].indices.len() * 4
    );
}
#[test]
fn a_rehashed_v3_normal_map_cannot_disable_its_requested_basis() {
    let mut mesh = seam();
    let texture = mesh.material.base_color_texture.clone();
    std::sync::Arc::make_mut(&mut mesh.material).normal_texture = texture;
    let mut bytes = encode_model(
        StaticModel::from_meshes(vec![mesh]).unwrap(),
        Default::default(),
        LIMIT,
    )
    .unwrap();
    let meta = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    bytes[96 + meta + 40..96 + meta + 56].fill(0);
    let h = crate::cook_cache::content_hash(&bytes[96..]);
    bytes[32..96].copy_from_slice(h.as_bytes());
    assert!(
        decode_model(&bytes, LIMIT)
            .err()
            .unwrap()
            .contains("normal map requires")
    );
}

#[test]
fn optimized_coincident_corners_keep_their_distinct_vertex_paint() {
    let mut mesh = seam();
    mesh.vertices.truncate(3);
    mesh.vertices.extend_from_within(..3);
    for v in &mut mesh.vertices[3..] {
        v.color = [0.25, 0.5, 0.75, 0.125];
    }
    mesh.indices = vec![0, 1, 2, 3, 4, 5];
    let model = StaticModel::from_meshes(vec![mesh]).unwrap();
    let bytes = encode_model(
        model,
        ModelCookOptions {
            collision: crate::CollisionCookMode::None,
            ..Default::default()
        },
        LIMIT,
    )
    .unwrap();
    let mesh = &decode_model(&bytes, LIMIT).unwrap().model.meshes[0];
    assert_eq!(mesh.vertices.len(), 6);
    let mut colors: Vec<_> = mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|triangle| {
            let c = mesh.vertices[triangle[0] as usize].color;
            assert!(
                triangle
                    .iter()
                    .all(|&i| mesh.vertices[i as usize].color == c)
            );
            c
        })
        .collect();
    colors.sort_by(|a, b| a[0].total_cmp(&b[0]));
    assert_eq!(colors, [[0.25, 0.5, 0.75, 0.125], [1.; 4]]);
}
