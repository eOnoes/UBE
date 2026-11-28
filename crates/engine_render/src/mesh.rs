use bytemuck::{Pod, Zeroable};
use engine_assets::ModelVertex;
use wgpu::{Buffer, IndexFormat};

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub tex_coord: [f32; 2],
    pub tex_coord_1: [f32; 2],
    pub tangent: [f32; 4],
    pub tangent_1: [f32; 4],
    pub color: [f32; 4],
}

impl From<ModelVertex> for Vertex {
    fn from(vertex: ModelVertex) -> Self {
        Self {
            position: vertex.position,
            normal: vertex.normal,
            tex_coord: vertex.tex_coord,
            tex_coord_1: vertex.tex_coord_1,
            tangent: vertex.tangent,
            tangent_1: vertex.tangent_1,
            color: vertex.color,
        }
    }
}

/// GPU-owned indexed mesh data.
#[derive(Clone)]
pub struct Mesh {
    pub vertex_buffer: Buffer,
    pub index_buffer: Buffer,
    pub index_count: u32,
    pub index_format: IndexFormat,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asset_vertex_layout_is_preserved() {
        let source = ModelVertex {
            position: [1.0, 2.0, 3.0],
            normal: [0.0, 1.0, 0.0],
            tex_coord: [0.25, 0.75],
            tex_coord_1: [0.75, 0.25],
            tangent: [1., 0., 0., 1.],
            tangent_1: [0., 0., 1., -1.],
            color: [0.25, 1., 0.5, 0.75],
        };

        let vertex = Vertex::from(source);

        assert_eq!(vertex.position, source.position);
        assert_eq!(vertex.normal, source.normal);
        assert_eq!(vertex.tex_coord, source.tex_coord);
        assert_eq!(vertex.tex_coord_1, source.tex_coord_1);
        assert_eq!(vertex.tangent, source.tangent);
        assert_eq!(vertex.tangent_1, source.tangent_1);
        assert_eq!(vertex.color, source.color);
        assert_eq!(std::mem::offset_of!(Vertex, color), 72);
        assert_eq!(size_of::<Vertex>(), 88);
        assert_eq!(std::mem::offset_of!(Vertex, tangent), 40);
        assert_eq!(std::mem::offset_of!(Vertex, tangent_1), 56);
        assert_eq!(size_of::<Vertex>(), size_of::<ModelVertex>());
    }
}
