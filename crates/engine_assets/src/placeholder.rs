use crate::{ModelVertex, StaticModel, TextureData, TexturedMesh};
impl StaticModel {
    /// Asset-free, outward-facing unit cube with an embedded magenta/black checker.
    pub fn placeholder() -> Self {
        let faces = [
            (
                [0., 0., 1.],
                [
                    [-0.5, -0.5, 0.5],
                    [0.5, -0.5, 0.5],
                    [0.5, 0.5, 0.5],
                    [-0.5, 0.5, 0.5],
                ],
            ),
            (
                [0., 0., -1.],
                [
                    [0.5, -0.5, -0.5],
                    [-0.5, -0.5, -0.5],
                    [-0.5, 0.5, -0.5],
                    [0.5, 0.5, -0.5],
                ],
            ),
            (
                [1., 0., 0.],
                [
                    [0.5, -0.5, 0.5],
                    [0.5, -0.5, -0.5],
                    [0.5, 0.5, -0.5],
                    [0.5, 0.5, 0.5],
                ],
            ),
            (
                [-1., 0., 0.],
                [
                    [-0.5, -0.5, -0.5],
                    [-0.5, -0.5, 0.5],
                    [-0.5, 0.5, 0.5],
                    [-0.5, 0.5, -0.5],
                ],
            ),
            (
                [0., 1., 0.],
                [
                    [-0.5, 0.5, 0.5],
                    [0.5, 0.5, 0.5],
                    [0.5, 0.5, -0.5],
                    [-0.5, 0.5, -0.5],
                ],
            ),
            (
                [0., -1., 0.],
                [
                    [-0.5, -0.5, -0.5],
                    [0.5, -0.5, -0.5],
                    [0.5, -0.5, 0.5],
                    [-0.5, -0.5, 0.5],
                ],
            ),
        ];
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for (normal, corners) in faces {
            let base = vertices.len() as u32;
            for (position, tex_coord) in
                corners
                    .into_iter()
                    .zip([[0., 1.], [1., 1.], [1., 0.], [0., 0.]])
            {
                vertices.push(ModelVertex {
                    position,
                    normal,
                    tex_coord,
                    tex_coord_1: tex_coord,
                    ..Default::default()
                });
            }
            indices.extend([base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        let rgba8 = (0..8)
            .flat_map(|y| {
                (0..8).flat_map(move |x| {
                    if (x / 2 + y / 2) % 2 == 0 {
                        [255, 0, 255, 255]
                    } else {
                        [0, 0, 0, 255]
                    }
                })
            })
            .collect();
        Self::from_meshes(vec![TexturedMesh {
            uv_sets: 3,
            name: "Built-in asset placeholder".into(),
            vertices,
            indices,
            material: std::sync::Arc::new(crate::MaterialData::textured(std::sync::Arc::new(
                TextureData {
                    compressed: None,
                    mips: Vec::new(),
                    width: 8,
                    height: 8,
                    rgba8,
                },
            ))),
        }])
        .expect("fixed embedded placeholder has a valid identity graph")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checker_cube_faces_are_outward_and_self_contained() {
        let model = StaticModel::placeholder();
        let m = &model.meshes[0];
        assert_eq!(m.vertices.len(), 24);
        assert_eq!(m.indices.len(), 36);
        for t in m.indices.as_chunks::<3>().0 {
            let a = m.vertices[t[0] as usize];
            let b = m.vertices[t[1] as usize];
            let c = m.vertices[t[2] as usize];
            let u = std::array::from_fn::<_, 3, _>(|i| b.position[i] - a.position[i]);
            let v = std::array::from_fn::<_, 3, _>(|i| c.position[i] - a.position[i]);
            let cross = [
                u[1] * v[2] - u[2] * v[1],
                u[2] * v[0] - u[0] * v[2],
                u[0] * v[1] - u[1] * v[0],
            ];
            assert!((0..3).map(|i| cross[i] * a.normal[i]).sum::<f32>() > 0.);
        }
        assert!(
            m.material
                .base_color_texture
                .as_ref()
                .unwrap()
                .image
                .rgba8
                .as_chunks::<4>()
                .0
                .contains(&[255, 0, 255, 255])
        );
        assert!(
            m.material
                .base_color_texture
                .as_ref()
                .unwrap()
                .image
                .rgba8
                .as_chunks::<4>()
                .0
                .contains(&[0, 0, 0, 255])
        );
    }
}
