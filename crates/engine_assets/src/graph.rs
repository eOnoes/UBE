//! Exact affine model hierarchy; mesh instances reference shared primitive payloads.
use crate::{ModelVertex, StaticModel, TexturedMesh};
use glam::{Mat4, Vec3};
use thiserror::Error;

pub const MAX_MODEL_NODES: usize = 100_000;
pub const MAX_MODEL_INSTANCES: usize = 1_000_000;
#[derive(Clone, Debug, PartialEq)]
pub struct ModelNode {
    pub source_index: usize,
    pub name: Option<String>,
    /// Parent index in this graph, always preceding the child.
    pub parent: Option<usize>,
    pub local: [[f32; 4]; 4],
    pub primitives: Vec<usize>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelInstance {
    pub node: usize,
    pub primitive: usize,
    pub transform: [[f32; 4]; 4],
    pub hierarchy_order: u32,
}
#[derive(Clone, Debug)]
pub struct ModelGraph {
    nodes: Vec<ModelNode>,
    instances: Vec<ModelInstance>,
    primitive_count: usize,
    pub(super) worlds: Vec<Mat4>,
    pub(super) order: Vec<u32>,
    pub(super) ends: Vec<u32>,
    pub(super) name_order: Vec<usize>,
    pub(super) source_order: Vec<usize>,
    layout: u64,
}
#[derive(Clone, Debug, Error, PartialEq)]
#[error("invalid model graph: {0}")]
pub struct ModelGraphError(pub String);

/// Reject projective, singular, overflowing and nonfinite affine transforms.
pub fn checked_model_matrix(matrix: [[f32; 4]; 4]) -> Result<Mat4, ModelGraphError> {
    engine_core::AffineTransform::new(matrix).map_err(|e| ModelGraphError(e.to_string()))?;
    Ok(Mat4::from_cols_array_2d(&matrix))
}
impl ModelGraph {
    pub fn new(nodes: Vec<ModelNode>, primitive_count: usize) -> Result<Self, ModelGraphError> {
        if nodes.len() > MAX_MODEL_NODES {
            return Err(ModelGraphError(format!(
                "node count exceeds {MAX_MODEL_NODES}"
            )));
        }
        let (mut instances, worlds) = Self::calculate(&nodes, primitive_count, None)?;
        let (order, ends, name_order, source_order) = super::model_pose::topology(&nodes)?;
        for instance in &mut instances {
            instance.hierarchy_order = order[instance.node];
        }
        Ok(Self {
            nodes,
            instances,
            primitive_count,
            worlds,
            order,
            ends,
            name_order,
            source_order,
            layout: next_layout()?,
        })
    }
    pub fn flat(primitive_count: usize) -> Result<Self, ModelGraphError> {
        if primitive_count > MAX_MODEL_INSTANCES {
            return Err(ModelGraphError(
                "flat primitive count exceeds instance limit".into(),
            ));
        }
        Self::new(
            vec![ModelNode {
                source_index: 0,
                name: None,
                parent: None,
                local: Mat4::IDENTITY.to_cols_array_2d(),
                primitives: (0..primitive_count).collect(),
            }],
            primitive_count,
        )
    }
    pub fn nodes(&self) -> &[ModelNode] {
        &self.nodes
    }
    pub fn instances(&self) -> &[ModelInstance] {
        &self.instances
    }
    pub fn node_named(&self, name: &str) -> Result<usize, ModelGraphError> {
        self.node_selected(&engine_core::ModelNodeSelector::Name(name.into()))
    }

    /// Atomically edits one local matrix and recomposes all descendant world matrices.
    pub fn set_local(&mut self, node: usize, local: [[f32; 4]; 4]) -> Result<(), ModelGraphError> {
        if node >= self.nodes.len() {
            return Err(ModelGraphError(format!("unknown node index {node}")));
        }
        let (mut instances, worlds) =
            Self::calculate(&self.nodes, self.primitive_count, Some((node, local)))?;
        let layout = next_layout()?;
        for instance in &mut instances {
            instance.hierarchy_order = self.order[instance.node];
        }
        self.nodes[node].local = local;
        self.instances = instances;
        self.worlds = worlds;
        self.layout = layout;
        Ok(())
    }
    pub fn set_named_local(
        &mut self,
        name: &str,
        local: [[f32; 4]; 4],
    ) -> Result<(), ModelGraphError> {
        self.set_local(self.node_named(name)?, local)
    }
    fn calculate(
        nodes: &[ModelNode],
        primitive_count: usize,
        edit: Option<(usize, [[f32; 4]; 4])>,
    ) -> Result<(Vec<ModelInstance>, Vec<Mat4>), ModelGraphError> {
        let mut worlds: Vec<Mat4> = Vec::with_capacity(nodes.len());
        let mut instances = Vec::new();
        for (index, node) in nodes.iter().enumerate() {
            let local = checked_model_matrix(
                edit.filter(|(i, _)| *i == index)
                    .map_or(node.local, |(_, m)| m),
            )
            .map_err(|e| ModelGraphError(format!("node {index} ({:?}): {e}", node.name)))?;
            let world = if let Some(parent) = node.parent {
                if parent >= index {
                    return Err(ModelGraphError(format!(
                        "node {index} parent must precede its child"
                    )));
                }
                worlds[parent] * local
            } else {
                local
            };
            checked_model_matrix(world.to_cols_array_2d())
                .map_err(|e| ModelGraphError(format!("node {index} composed world: {e}")))?;
            worlds.push(world);
            for &primitive in &node.primitives {
                if primitive >= primitive_count {
                    return Err(ModelGraphError(format!(
                        "node {index} references missing primitive {primitive}"
                    )));
                }
                if instances.len() == MAX_MODEL_INSTANCES {
                    return Err(ModelGraphError(format!(
                        "instance count exceeds {MAX_MODEL_INSTANCES}"
                    )));
                }
                instances.push(ModelInstance {
                    node: index,
                    primitive,
                    transform: world.to_cols_array_2d(),
                    hierarchy_order: 0,
                });
            }
        }
        Ok((instances, worlds))
    }
    pub fn layout_id(&self) -> u64 {
        self.layout
    }
    pub fn node_world(&self, node: usize) -> Option<[[f32; 4]; 4]> {
        self.worlds.get(node).map(|m| m.to_cols_array_2d())
    }
    pub(crate) fn retained_bytes(&self) -> usize {
        self.worlds.capacity() * size_of::<Mat4>()
            + (self.order.capacity() + self.ends.capacity()) * 4
            + (self.name_order.capacity() + self.source_order.capacity()) * size_of::<usize>()
            + self.nodes.capacity() * size_of::<ModelNode>()
            + self.instances.capacity() * size_of::<ModelInstance>()
            + self
                .nodes
                .iter()
                .map(|n| {
                    n.name.as_ref().map_or(0, String::capacity)
                        + n.primitives.capacity() * size_of::<usize>()
                })
                .sum::<usize>()
    }
}
impl StaticModel {
    /// Procedural primitives at identity; imported models retain their selected hierarchy.
    pub fn from_meshes(meshes: Vec<TexturedMesh>) -> Result<Self, ModelGraphError> {
        Ok(Self {
            graph: ModelGraph::flat(meshes.len())?,
            meshes,
            collision: Vec::new(),
        })
    }
    /// Explicit bake mode. Duplicates transformed geometry per instance; images remain shared.
    pub fn baked(&self) -> Result<Self, ModelGraphError> {
        let mut meshes = Vec::with_capacity(self.graph.instances.len());
        for instance in self.graph.instances() {
            let source = self
                .meshes
                .get(instance.primitive)
                .ok_or_else(|| ModelGraphError("missing primitive while baking".into()))?;
            let world = checked_model_matrix(instance.transform)?;
            let normal = world.inverse().transpose();
            let vertices = source
                .vertices
                .iter()
                .map(|v| {
                    let position = world.transform_point3(Vec3::from(v.position));
                    let normal = normal
                        .transform_vector3(Vec3::from(v.normal))
                        .try_normalize()
                        .ok_or_else(|| ModelGraphError("invalid normal while baking".into()))?;
                    if !position.is_finite() || !normal.is_finite() {
                        return Err(ModelGraphError("nonfinite baked vertex".into()));
                    }
                    Ok(ModelVertex {
                        position: position.to_array(),
                        normal: normal.to_array(),
                        color: v.color,
                        tex_coord: v.tex_coord,
                        tex_coord_1: v.tex_coord_1,
                        tangent: crate::tangents::bake(v.tangent, world, normal)
                            .map_err(ModelGraphError)?,
                        tangent_1: crate::tangents::bake(v.tangent_1, world, normal)
                            .map_err(ModelGraphError)?,
                    })
                })
                .collect::<Result<Vec<_>, ModelGraphError>>()?;
            let mut indices = source.indices.clone();
            if world.determinant() < 0. {
                for triangle in indices.as_chunks_mut::<3>().0 {
                    triangle.swap(1, 2);
                }
            }
            meshes.push(TexturedMesh {
                uv_sets: source.uv_sets,
                name: source.name.clone(),
                vertices,
                indices,
                material: source.material.clone(),
            });
        }
        Self::from_meshes(meshes)
    }
    /// Account shared materials and all retained image data once per model payload.
    pub fn retained_bytes(&self) -> usize {
        let mut materials = std::collections::HashSet::new();
        let mut images = std::collections::HashSet::new();
        size_of::<Self>()
            + self.collision.capacity() * size_of::<crate::MeshCollisionData>()
            + self
                .collision
                .iter()
                .map(crate::MeshCollisionData::retained_bytes)
                .sum::<usize>()
            + self.graph.retained_bytes()
            + self.meshes.capacity() * size_of::<TexturedMesh>()
            + self
                .meshes
                .iter()
                .map(|m| {
                    let mut bytes = m.name.capacity()
                        + m.vertices.capacity() * size_of::<ModelVertex>()
                        + m.indices.capacity() * 4;
                    if materials.insert(std::sync::Arc::as_ptr(&m.material)) {
                        bytes += size_of::<crate::MaterialData>() + 2 * size_of::<usize>();
                        for t in m.material.textures() {
                            if images.insert(std::sync::Arc::as_ptr(&t.image)) {
                                bytes += t.image.retained_bytes() + 2 * size_of::<usize>();
                            }
                        }
                    }
                    bytes
                })
                .sum::<usize>()
    }
}

impl PartialEq for ModelGraph {
    fn eq(&self, other: &Self) -> bool {
        self.nodes == other.nodes
            && self.instances == other.instances
            && self.primitive_count == other.primitive_count
    }
}
fn next_layout() -> Result<u64, ModelGraphError> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        .map_err(|_| ModelGraphError("model graph layout identity exhausted".into()))
}
