//! Frames encode bitangent = cross(normal, tangent.xyz) * tangent.w.
use crate::ModelVertex;
use glam::{Mat4, Vec3};
pub(crate) fn valid(frame: [f32; 4], normal: [f32; 3]) -> bool {
    if frame == [0.; 4] {
        return true;
    }
    let t = Vec3::from_slice(&frame[..3]);
    frame.iter().all(|v| v.is_finite())
        && matches!(frame[3], -1. | 1.)
        && (t.length_squared() - 1.).abs() <= 1e-3
        && Vec3::from(normal)
            .try_normalize()
            .is_some_and(|n| n.dot(t).abs() <= 1e-3)
}
pub(crate) fn validate(v: &ModelVertex) -> bool {
    valid(v.tangent, v.normal) && valid(v.tangent_1, v.normal)
}
pub(crate) fn bake(frame: [f32; 4], world: Mat4, normal: Vec3) -> Result<[f32; 4], String> {
    if frame == [0.; 4] {
        return Ok(frame);
    }
    let t = world.transform_vector3(Vec3::from_slice(&frame[..3]));
    let t = (t - normal * normal.dot(t))
        .try_normalize()
        .ok_or("invalid tangent while baking")?;
    Ok([
        t.x,
        t.y,
        t.z,
        frame[3] * if world.determinant() < 0. { -1. } else { 1. },
    ])
}
#[cfg(feature = "model-cook")]
mod producer {
    use super::*;
    use crate::TexturedMesh;
    const MAX_CORNERS: usize = 3_000_000;
    struct Geometry<'a> {
        mesh: &'a TexturedMesh,
        faces: Vec<usize>,
        set: usize,
        output: Vec<[f32; 4]>,
    }
    impl Geometry<'_> {
        fn vertex(&self, face: usize, corner: usize) -> &ModelVertex {
            &self.mesh.vertices[self.mesh.indices[self.faces[face] * 3 + corner] as usize]
        }
    }
    fn uv(v: &ModelVertex, set: usize) -> [f32; 2] {
        if set == 0 { v.tex_coord } else { v.tex_coord_1 }
    }
    fn nondegenerate(mesh: &TexturedMesh, face: usize, set: usize) -> bool {
        let p = [0, 1, 2].map(|i| &mesh.vertices[mesh.indices[face * 3 + i] as usize]);
        let [a, b, c] = p.map(|v| glam::DVec2::from_array(uv(v, set).map(f64::from)));
        let [x, y, z] = p.map(|v| glam::DVec3::from_array(v.position.map(f64::from)));
        (b - a).perp_dot(c - a) != 0. && (y - x).cross(z - x).length_squared() != 0.
    }
    impl mikktspace::Geometry for Geometry<'_> {
        fn num_faces(&self) -> usize {
            self.faces.len()
        }
        fn num_vertices_of_face(&self, _: usize) -> usize {
            3
        }
        fn position(&self, face: usize, corner: usize) -> [f32; 3] {
            self.vertex(face, corner).position
        }
        fn normal(&self, face: usize, corner: usize) -> [f32; 3] {
            Vec3::from(self.vertex(face, corner).normal)
                .normalize()
                .to_array()
        }
        fn tex_coord(&self, face: usize, corner: usize) -> [f32; 2] {
            uv(self.vertex(face, corner), self.set)
        }
        fn set_tangent_encoded(&mut self, frame: [f32; 4], face: usize, corner: usize) {
            if valid(frame, self.vertex(face, corner).normal) {
                self.output[self.faces[face] * 3 + corner] = frame;
            }
        }
    }
    pub(crate) fn generate_with_influences(
        mesh: &mut TexturedMesh,
        limit: usize,
        skin: Option<&mut Vec<crate::rig::VertexInfluences>>,
    ) -> Result<(), String> {
        if skin
            .as_ref()
            .is_some_and(|w| w.len() != mesh.vertices.len())
        {
            return Err("skin and tangent vertex counts differ".into());
        }
        let stride = size_of::<ModelVertex>()
            + if skin.is_some() {
                size_of::<crate::rig::VertexInfluences>()
            } else {
                0
            };
        let mut weights = Vec::new();
        if mesh.indices.len() > MAX_CORNERS {
            return Err("tangent generation corner limit exceeded".into());
        }
        if mesh
            .indices
            .len()
            .checked_mul(4)
            .and_then(|n| n.checked_add(stride))
            .is_none_or(|n| n > limit)
        {
            return Err("tangent topology exceeds model output budget".into());
        }
        let required = mesh
            .material
            .normal_texture
            .as_ref()
            .map(|t| t.tex_coord as usize);
        let mut frames = [Vec::new(), Vec::new()];
        for (set, output) in frames.iter_mut().enumerate() {
            if mesh.uv_sets & (1 << set) == 0 {
                continue;
            }
            if mesh.indices.iter().all(|&i| {
                let v = &mesh.vertices[i as usize];
                if set == 0 {
                    v.tangent[3] != 0.
                } else {
                    v.tangent_1[3] != 0.
                }
            }) {
                continue;
            }
            if mesh.vertices.iter().any(|v| {
                v.position
                    .iter()
                    .chain(uv(v, set).iter())
                    .any(|f| f.abs() > 1_000_000.)
                    || Vec3::from(v.normal).try_normalize().is_none()
            }) {
                return Err("tangent generation coordinates/normal exceed safe input range".into());
            }
            let faces = (0..mesh.indices.len() / 3)
                .filter(|&f| nondegenerate(mesh, f, set))
                .collect();
            let mut g = Geometry {
                mesh,
                faces,
                set,
                output: vec![[0.; 4]; mesh.indices.len()],
            };
            if !g.faces.is_empty() && !mikktspace::generate_tangents(&mut g) {
                return Err("MikkTSpace failed to generate tangent frames".into());
            }
            *output = g.output;
        }
        let mut vertices = Vec::new();
        let mut indices = Vec::with_capacity(mesh.indices.len());
        let mut remap = std::collections::HashMap::new();
        for (corner, &index) in mesh.indices.iter().enumerate() {
            let mut v = mesh.vertices[index as usize];
            for (set, output) in frames.iter().enumerate() {
                let frame = if set == 0 {
                    &mut v.tangent
                } else {
                    &mut v.tangent_1
                };
                if mesh.uv_sets & (1 << set) == 0 {
                    *frame = [0.; 4];
                } else if frame[3] == 0. {
                    *frame = output[corner];
                }
                if required == Some(set) && *frame == [0.; 4] {
                    return Err(format!(
                        "normal map requires an available tangent basis for UV{set}"
                    ));
                }
            }
            let mut key = [0u32; 22];
            for (out, &f) in key.iter_mut().zip(
                v.position
                    .iter()
                    .chain(&v.normal)
                    .chain(&v.tex_coord)
                    .chain(&v.tex_coord_1)
                    .chain(&v.tangent)
                    .chain(&v.tangent_1)
                    .chain(&v.color),
            ) {
                *out = f.to_bits();
            }
            let next = vertices.len();
            // Keep original skin vertices distinct until the joint-aware mesh optimizer.
            let source = if skin.is_some() { index } else { 0 };
            let new = *remap.entry((key, source)).or_insert_with(|| {
                vertices.push(v);
                if let Some(w) = skin.as_ref() {
                    weights.push(w[index as usize]);
                }
                next as u32
            });
            if vertices
                .len()
                .checked_mul(stride)
                .and_then(|n| n.checked_add(mesh.indices.len() * 4))
                .is_none_or(|n| n > limit)
            {
                return Err("tangent seam expansion exceeds model output budget".into());
            }
            indices.push(new);
        }
        mesh.vertices = vertices;
        mesh.indices = indices;
        if let Some(w) = skin {
            *w = weights;
        }
        Ok(())
    }
}
#[cfg(feature = "model-cook")]
pub(crate) use producer::generate_with_influences;
#[cfg(all(feature = "model-cook", test))]
pub(crate) fn generate(mesh: &mut crate::TexturedMesh, limit: usize) -> Result<(), String> {
    generate_with_influences(mesh, limit, None)
}
#[cfg(all(test, feature = "model-cook"))]
mod tests;
