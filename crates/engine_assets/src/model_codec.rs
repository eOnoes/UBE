//! Bounded little-endian static-model payload. No filesystem or native optimizer in the reader.
#[cfg(all(test, feature = "model-cook"))]
#[path = "model_codec_tests.rs"]
mod tests;
#[cfg(feature = "model-cook")]
use crate::AlphaMode;
#[cfg(feature = "model-cook")]
use crate::resource_codec::Writer;
use crate::resource_codec::{ImageRecord, MaterialRecord, Reader, image_layout};
use crate::{CollisionCookMode, ModelGraph, ModelNode, ModelVertex, StaticModel, TexturedMesh};
use serde::{Deserialize, Serialize};
#[cfg(feature = "model-cook")]
use std::collections::HashMap;
#[cfg(feature = "model-cook")]
use std::sync::Arc;
const MAGIC: &[u8; 8] = b"UBEMDL\0\0";
const HEADER: usize = 96;
const META_LIMIT: usize = 16 * 1024 * 1024;
const HARD_LIMIT: usize = 512 * 1024 * 1024;
pub const MODEL_COOK_VERSION: &str = "ube-model-6/meshopt-0.7.0-native-1.3/linear-rgba/materials-1/dual-mips-1/collision-1-parry-0.31.1/tangents-1-mikktspace-0.3.0/rig-7-painted-clip-markers/dds-source-1/emissive-strength-1/surface-topology-1";
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ModelCookMode {
    #[default]
    Hierarchy,
    Bake,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ModelCookOptions {
    pub mode: ModelCookMode,
    pub optimize: bool,
    pub collision: CollisionCookMode,
}
impl Default for ModelCookOptions {
    fn default() -> Self {
        Self {
            mode: ModelCookMode::Hierarchy,
            optimize: true,
            collision: CollisionCookMode::Auto,
        }
    }
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ModelBounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
}
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OptimizationStats {
    /// Before tangent seam expansion/removal; absent in legacy v1/v2 metrics.
    #[serde(default)]
    pub source_vertices: u64,
    pub vertices_before: u64,
    pub vertices_after: u64,
    pub cache_misses_before: u64,
    pub cache_misses_after: u64,
}
pub struct CookedModel {
    pub animation: Option<crate::rig::codec::AnimationData>,
    pub model: StaticModel,
    pub bounds: Vec<ModelBounds>,
    pub world_bounds: ModelBounds,
    pub options: ModelCookOptions,
    pub stats: OptimizationStats,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct MeshRecord {
    name: String,
    uv_sets: u8,
    vertices: usize,
    indices: usize,
    material: usize,
    bounds: ModelBounds,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    collision: Option<crate::collision::CollisionRecord>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NodeRecord {
    source_index: usize,
    name: Option<String>,
    parent: Option<usize>,
    local: [[f32; 4]; 4],
    primitives: Vec<usize>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    options: ModelCookOptions,
    stats: OptimizationStats,
    meshes: Vec<MeshRecord>,
    nodes: Vec<NodeRecord>,
    materials: Vec<MaterialRecord>,
    images: Vec<ImageRecord>,
}
fn bounds(vertices: &[ModelVertex]) -> Result<ModelBounds, String> {
    let first = vertices.first().ok_or("empty model vertices")?.position;
    let mut b = ModelBounds {
        min: first,
        max: first,
    };
    for v in vertices {
        for i in 0..3 {
            b.min[i] = b.min[i].min(v.position[i]);
            b.max[i] = b.max[i].max(v.position[i]);
        }
    }
    Ok(b)
}
fn world_bounds(model: &StaticModel, local: &[ModelBounds]) -> Result<ModelBounds, String> {
    let mut output: Option<ModelBounds> = None;
    for instance in model.graph.instances() {
        let b = local
            .get(instance.primitive)
            .ok_or("graph references unknown mesh")?;
        let m = glam::Mat4::from_cols_array_2d(&instance.transform);
        for x in [b.min[0], b.max[0]] {
            for y in [b.min[1], b.max[1]] {
                for z in [b.min[2], b.max[2]] {
                    let p = m.transform_point3(glam::Vec3::new(x, y, z));
                    if !p.is_finite() {
                        return Err("model world bounds overflow".into());
                    }
                    let v = p.to_array();
                    let dst = output.get_or_insert(ModelBounds { min: v, max: v });
                    for (i, value) in v.iter().enumerate() {
                        dst.min[i] = dst.min[i].min(*value);
                        dst.max[i] = dst.max[i].max(*value);
                    }
                }
            }
        }
    }
    output.ok_or_else(|| "model has no graph instances".into())
}
fn validate_mesh(mesh: &TexturedMesh) -> Result<(), String> {
    let path = std::path::Path::new("<cooked-model>");
    crate::validate_vertices(path, "cooked primitive", &mesh.vertices)
        .map_err(|e| e.to_string())?;
    crate::validate_indices(path, "cooked primitive", &mesh.vertices, &mesh.indices)
        .map_err(|e| e.to_string())?;
    if mesh.vertices.is_empty()
        || mesh.vertices.len() > u32::MAX as usize
        || mesh.uv_sets & !3 != 0
        || mesh.uv_sets & mesh.material.required_uv_sets() != mesh.material.required_uv_sets()
    {
        return Err("invalid cooked primitive UV/vertex layout".into());
    }
    mesh.material.validate()?;
    Ok(())
}

pub fn decode_model(bytes: &[u8], limit: usize) -> Result<CookedModel, String> {
    if limit > HARD_LIMIT || bytes.len() > limit || bytes.len() < HEADER || &bytes[..8] != MAGIC {
        return Err("invalid/oversized cooked model header".into());
    }
    let mut head = Reader {
        bytes: &bytes[8..32],
        offset: 0,
    };
    let version = head.word()?;
    if matches!(version, 4 | 5 | 7) {
        return crate::rig::codec::decode(bytes, limit);
    }
    if !matches!(version, 1..=3 | 6) {
        return Err("unsupported cooked model version".into());
    }
    let meta_bytes = head.word()? as usize;
    let geometry = u64::from_le_bytes(head.take(8)?.try_into().map_err(|_| "geometry size")?);
    let image_bytes = u64::from_le_bytes(head.take(8)?.try_into().map_err(|_| "image size")?);
    if meta_bytes > META_LIMIT || geometry > limit as u64 || image_bytes > limit as u64 {
        return Err("cooked model section exceeds limit".into());
    }
    let end = HEADER
        .checked_add(meta_bytes)
        .and_then(|n| n.checked_add(geometry as usize))
        .and_then(|n| n.checked_add(image_bytes as usize))
        .ok_or("model section overflow")?;
    if end != bytes.len()
        || crate::cook_cache::content_hash(&bytes[HEADER..]).as_bytes() != &bytes[32..96]
    {
        return Err("cooked model size/hash mismatch".into());
    }
    let mut m: Manifest =
        serde_json::from_slice(&bytes[HEADER..HEADER + meta_bytes]).map_err(|e| e.to_string())?;
    if m.meshes.is_empty()
        || m.meshes.len() > 100000
        || m.nodes.len() > crate::MAX_MODEL_NODES
        || m.images.len() > 4096
        || m.materials.len() > 100000
    {
        return Err("cooked model record count exceeds limit".into());
    }
    let mut names = 0usize;
    let mut expected_geometry = 0usize;
    let mut decoded_geometry = 0usize;
    let mut collision_bytes = 0usize;
    if version == 1 {
        m.options.collision = CollisionCookMode::None;
    }
    for p in &m.meshes {
        if p.vertices == 0
            || p.vertices > u32::MAX as usize
            || p.indices == 0
            || !p.indices.is_multiple_of(3)
            || p.material >= m.materials.len()
        {
            return Err("invalid cooked mesh counts/reference".into());
        }
        expected_geometry = expected_geometry
            .checked_add(
                p.vertices
                    .checked_mul(match version {
                        6 => 88,
                        3 => 72,
                        _ => 40,
                    })
                    .ok_or("vertex byte overflow")?,
            )
            .and_then(|n| n.checked_add(p.indices.checked_mul(4)?))
            .ok_or("geometry byte overflow")?;
        decoded_geometry = decoded_geometry
            .checked_add(
                p.vertices
                    .checked_mul(size_of::<ModelVertex>())
                    .ok_or("decoded vertex byte overflow")?,
            )
            .and_then(|n| n.checked_add(p.indices.checked_mul(4)?))
            .ok_or("decoded geometry overflow")?;
        if version == 1 && p.collision.is_some()
            || version >= 2
                && p.collision.is_some() != (m.options.collision != CollisionCookMode::None)
        {
            return Err("cooked collision layout conflicts with model version/options".into());
        }
        if let Some(c) = &p.collision {
            let size = c.bytes()?;
            decoded_geometry = decoded_geometry
                .checked_add(size)
                .ok_or("decoded collision overflow")?;
            collision_bytes = collision_bytes
                .checked_add(size)
                .ok_or("collision size overflow")?;
            expected_geometry = expected_geometry
                .checked_add(size)
                .ok_or("geometry size overflow")?;
        }
        names = names.saturating_add(p.name.len());
        if p.name.len() > 4096 {
            return Err("cooked primitive name exceeds limit".into());
        }
    }
    for n in &m.nodes {
        names = names.saturating_add(n.name.as_ref().map_or(0, String::len));
        if n.name.as_ref().is_some_and(|s| s.len() > 4096) {
            return Err("cooked node name exceeds limit".into());
        }
    }
    if names > 1024 * 1024
        || expected_geometry != geometry as usize
        || collision_bytes > crate::collision::MAX_BYTES
    {
        return Err("cooked string/geometry layout mismatch".into());
    }
    let mut expected_images = 0usize;
    for i in &m.images {
        expected_images = expected_images
            .checked_add(image_layout(i)?)
            .ok_or("cooked image byte overflow")?;
    }
    if expected_images != image_bytes as usize {
        return Err("cooked image section layout mismatch".into());
    }
    if decoded_geometry
        .checked_add(expected_images)
        .is_none_or(|n| n > limit)
    {
        return Err("decoded model geometry/images exceed limit".into());
    }
    let materials = crate::resource_codec::decode_resources(
        &m.images,
        m.materials,
        &bytes[HEADER + meta_bytes + geometry as usize..],
        limit,
    )?;
    let mut data = Reader {
        bytes: &bytes[HEADER + meta_bytes..HEADER + meta_bytes + geometry as usize],
        offset: 0,
    };
    let mut meshes = Vec::new();
    let mut local = Vec::new();
    let mut collision = Vec::new();
    let mut collision_work = crate::collision::VALIDATION_WORK;
    for p in m.meshes {
        let mut vertices = Vec::with_capacity(p.vertices);
        for _ in 0..p.vertices {
            vertices.push(ModelVertex {
                position: [data.float()?, data.float()?, data.float()?],
                normal: [data.float()?, data.float()?, data.float()?],
                tex_coord: [data.float()?, data.float()?],
                tex_coord_1: [data.float()?, data.float()?],
                tangent: if version >= 3 {
                    [data.float()?, data.float()?, data.float()?, data.float()?]
                } else {
                    [0.; 4]
                },
                tangent_1: if version >= 3 {
                    [data.float()?, data.float()?, data.float()?, data.float()?]
                } else {
                    [0.; 4]
                },
                color: if version == 6 {
                    [data.float()?, data.float()?, data.float()?, data.float()?]
                } else {
                    [1.; 4]
                },
            });
        }
        let indices = (0..p.indices)
            .map(|_| data.word())
            .collect::<Result<Vec<_>, _>>()?;
        let mesh = TexturedMesh {
            name: p.name,
            uv_sets: p.uv_sets,
            vertices,
            indices,
            material: materials[p.material].clone(),
        };
        validate_mesh(&mesh)?;
        if version >= 3
            && mesh.material.normal_texture.as_ref().is_some_and(|t| {
                mesh.vertices.iter().any(|v| {
                    if t.tex_coord == 0 {
                        v.tangent[3] == 0.
                    } else {
                        v.tangent_1[3] == 0.
                    }
                })
            })
        {
            return Err("normal map requires an available cooked tangent basis".into());
        }
        let actual = bounds(&mesh.vertices)?;
        if actual != p.bounds {
            return Err("cooked bounds conflict with geometry".into());
        }
        if let Some(c) = p.collision {
            collision.push(crate::collision::read(
                c,
                &mut data,
                &mesh,
                m.options.collision,
                &mut collision_work,
            )?);
        }
        local.push(actual);
        meshes.push(mesh);
    }
    let nodes = m
        .nodes
        .into_iter()
        .map(|n| ModelNode {
            source_index: n.source_index,
            name: n.name,
            parent: n.parent,
            local: n.local,
            primitives: n.primitives,
        })
        .collect();
    let graph = ModelGraph::new(nodes, meshes.len()).map_err(|e| e.to_string())?;
    let model = StaticModel {
        meshes,
        graph,
        collision,
    };
    let world_bounds = world_bounds(&model, &local)?;
    let vertices = model
        .meshes
        .iter()
        .map(|m| m.vertices.len() as u64)
        .sum::<u64>();
    if m.stats.vertices_after != vertices
        || version >= 3 && m.stats.source_vertices == 0
        || m.stats.vertices_before < vertices
        || m.stats.cache_misses_after > m.stats.cache_misses_before
    {
        return Err("inconsistent cooked optimization metrics".into());
    }
    Ok(CookedModel {
        animation: None,
        model,
        bounds: local,
        world_bounds,
        options: m.options,
        stats: m.stats,
    })
}

/// Parse model metadata without changing the static-model options or legacy manifests.
#[cfg(feature = "model-cook")]
pub fn parse_cook_settings(value: &serde_json::Value) -> Result<(ModelCookOptions, u32), String> {
    let mut fields = value.clone();
    let rate = if let Some(raw) = fields
        .as_object_mut()
        .and_then(|v| v.remove("animation_sample_rate"))
    {
        let rate = raw
            .as_u64()
            .filter(|n| (1..=240).contains(n))
            .ok_or("animation_sample_rate must be an integer from 1 to 240")?;
        rate as u32
    } else {
        crate::rig::codec::DEFAULT_SAMPLE_RATE
    };
    Ok((
        serde_json::from_value(fields).map_err(|e| format!("model settings.cook: {e}"))?,
        rate,
    ))
}
#[cfg(feature = "model-cook")]
pub fn cook_model(
    snapshot: &crate::cook_cache::CookSnapshot,
    options: ModelCookOptions,
    limit: usize,
) -> Result<Vec<u8>, String> {
    let model = crate::load_model_input(
        std::path::Path::new(&snapshot.recipe().source),
        None,
        limit,
        Some(snapshot),
        crate::ImportMode::Detect,
    )
    .map_err(|e| e.to_string())?;
    if !model.clips.is_empty()
        || model
            .geometry
            .graph
            .nodes()
            .iter()
            .enumerate()
            .any(|(i, _)| model.skin(i).is_some())
    {
        let (_, rate) = parse_cook_settings(&snapshot.recipe().options)?;
        crate::rig::codec::encode(model, options, rate, limit)
    } else {
        encode_model(model.geometry, options, limit)
    }
}
#[cfg(feature = "model-cook")]
pub fn encode_model(
    model: StaticModel,
    options: ModelCookOptions,
    limit: usize,
) -> Result<Vec<u8>, String> {
    encode_geometry(model, options, limit, &mut [])
}

#[cfg(feature = "model-cook")]
pub(crate) fn encode_geometry(
    mut model: StaticModel,
    options: ModelCookOptions,
    limit: usize,
    skin: &mut [Option<Vec<crate::rig::VertexInfluences>>],
) -> Result<Vec<u8>, String> {
    if !skin.is_empty() && (skin.len() != model.meshes.len() || options.mode == ModelCookMode::Bake)
    {
        return Err("animated geometry requires a matching hierarchy".into());
    }
    model.collision = Vec::new();
    if !(HEADER..=HARD_LIMIT).contains(&limit)
        || model.meshes.is_empty()
        || model.meshes.len() > 100000
    {
        return Err("invalid model cook limit/count".into());
    }
    for p in &model.meshes {
        validate_mesh(p)?;
    }
    let mut name_bytes = 0usize;
    for p in &model.meshes {
        if p.name.len() > 4096 {
            return Err("model primitive name exceeds limit".into());
        }
        name_bytes = name_bytes.saturating_add(p.name.len());
    }
    for n in model.graph.nodes() {
        if n.name.as_ref().is_some_and(|s| s.len() > 4096) {
            return Err("model node name exceeds limit".into());
        }
        name_bytes = name_bytes.saturating_add(n.name.as_ref().map_or(0, String::len));
    }
    if name_bytes > 1024 * 1024 || model.retained_bytes() > limit {
        return Err("model retained data/names exceed cook limit".into());
    }
    if options.mode == ModelCookMode::Bake {
        if model.graph.instances().len() > 100000 {
            return Err("baked primitive count exceeds limit".into());
        }
        let mut size = 0usize;
        let mut names = 0usize;
        for i in model.graph.instances() {
            let p = model
                .meshes
                .get(i.primitive)
                .ok_or("graph primitive out of range")?;
            names = names.saturating_add(p.name.len() + 64);
            if names > 1024 * 1024 {
                return Err("baked primitive names exceed limit before expansion".into());
            }
            size = size
                .checked_add(
                    p.vertices
                        .len()
                        .checked_mul(size_of::<ModelVertex>())
                        .ok_or("bake vertex overflow")?,
                )
                .and_then(|n| n.checked_add(p.indices.len().checked_mul(4)?))
                .ok_or("bake size overflow")?;
            if size > limit {
                return Err("baked geometry exceeds limit before expansion".into());
            }
        }
        model = model.baked().map_err(|e| e.to_string())?;
    }
    let has_colors = model
        .meshes
        .iter()
        .any(|mesh| mesh.vertices.iter().any(|v| v.color != [1.; 4]));
    let mut manifest = Manifest {
        options,
        stats: Default::default(),
        meshes: Vec::new(),
        nodes: Vec::new(),
        materials: Vec::new(),
        images: Vec::new(),
    };
    let mut materials = HashMap::new();
    let mut material_data = Vec::new();
    let mut geometry = Writer {
        bytes: Vec::new(),
        limit,
    };
    let mut collision_bytes = 0usize;
    let mut collision_work = crate::collision::VALIDATION_WORK;
    for (primitive, mesh) in model.meshes.iter_mut().enumerate() {
        let source_vertices = mesh.vertices.len();
        let mut weights = skin.get_mut(primitive).and_then(Option::as_mut);
        crate::tangents::generate_with_influences(
            mesh,
            limit.saturating_sub(geometry.bytes.len()),
            weights.as_deref_mut(),
        )?;
        let vertex_count = mesh.vertices.len();
        let before = meshopt::analyze_vertex_cache(&mesh.indices, vertex_count, 16, 0, 0)
            .vertices_transformed as u64;
        if options.optimize {
            let vertices = std::mem::take(&mut mesh.vertices);
            let indices = std::mem::take(&mut mesh.indices);
            let reorder = mesh.material.alpha_mode != AlphaMode::Blend;
            (mesh.vertices, mesh.indices) = if let Some(weights) = weights {
                let joined: Vec<_> = vertices
                    .into_iter()
                    .zip(std::mem::take(weights))
                    .map(|(vertex, skin)| WeightedVertex { vertex, skin })
                    .collect();
                let (joined, indices) = optimize_vertices(joined, indices, reorder, before);
                let (vertices, remapped) = joined.into_iter().map(|v| (v.vertex, v.skin)).unzip();
                *weights = remapped;
                (vertices, indices)
            } else {
                optimize_vertices(vertices, indices, reorder, before)
            };
        }
        manifest.stats.source_vertices += source_vertices as u64;
        manifest.stats.vertices_before += vertex_count as u64;
        manifest.stats.vertices_after += mesh.vertices.len() as u64;
        manifest.stats.cache_misses_before += before;
        manifest.stats.cache_misses_after +=
            meshopt::analyze_vertex_cache(&mesh.indices, mesh.vertices.len(), 16, 0, 0)
                .vertices_transformed as u64;
        let key = Arc::as_ptr(&mesh.material) as usize;
        let material = *materials.entry(key).or_insert_with(|| {
            let i = material_data.len();
            material_data.push(mesh.material.clone());
            i
        });
        for v in &mesh.vertices {
            for f in v
                .position
                .iter()
                .chain(&v.normal)
                .chain(&v.tex_coord)
                .chain(&v.tex_coord_1)
                .chain(&v.tangent)
                .chain(&v.tangent_1)
            {
                geometry.word(f.to_bits())?;
            }
            if has_colors {
                for value in v.color {
                    geometry.word(value.to_bits())?;
                }
            }
        }
        for i in &mesh.indices {
            geometry.word(*i)?;
        }
        let collision = if options.collision == CollisionCookMode::None {
            None
        } else {
            let data = crate::collision::derive_bounded(
                mesh,
                options.collision,
                &mut collision_work,
                crate::collision::MAX_BYTES.saturating_sub(collision_bytes),
            )?;
            let record = crate::collision::write(&data, &mut geometry)?;
            collision_bytes = collision_bytes
                .checked_add(record.bytes()?)
                .ok_or("collision size overflow")?;
            if collision_bytes > crate::collision::MAX_BYTES {
                return Err("model collision data exceeds limit".into());
            }
            Some(record)
        };
        manifest.meshes.push(MeshRecord {
            name: mesh.name.clone(),
            uv_sets: mesh.uv_sets,
            vertices: mesh.vertices.len(),
            indices: mesh.indices.len(),
            material,
            bounds: bounds(&mesh.vertices)?,
            collision,
        });
    }
    for n in model.graph.nodes() {
        manifest.nodes.push(NodeRecord {
            source_index: n.source_index,
            name: n.name.clone(),
            parent: n.parent,
            local: n.local,
            primitives: n.primitives.clone(),
        });
    }
    let resources = crate::resource_codec::encode_resources(&material_data, limit)?;
    manifest.materials = resources.materials;
    manifest.images = resources.images;
    let image_bytes = resources.bytes;
    let mut meta = Writer {
        bytes: Vec::new(),
        limit: META_LIMIT,
    };
    serde_json::to_writer(&mut meta, &manifest).map_err(|e| e.to_string())?;
    let mut out = Writer {
        bytes: Vec::new(),
        limit,
    };
    out.push(MAGIC)?;
    out.word(if has_colors { 6 } else { 3 })?;
    out.word(meta.bytes.len() as u32)?;
    out.push(&(geometry.bytes.len() as u64).to_le_bytes())?;
    out.push(&(image_bytes.len() as u64).to_le_bytes())?;
    out.push(&[0; 64])?;
    out.push(&meta.bytes)?;
    out.push(&geometry.bytes)?;
    out.push(&image_bytes)?;
    let hash = crate::cook_cache::content_hash(&out.bytes[HEADER..]);
    out.bytes[32..96].copy_from_slice(hash.as_bytes());
    // Validate the producer's exact artifact through the independent bounded reader before publishing.
    decode_model(&out.bytes, limit)?;
    Ok(out.bytes)
}

#[cfg(feature = "model-cook")]
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct WeightedVertex {
    vertex: ModelVertex,
    skin: crate::rig::VertexInfluences,
}
#[cfg(feature = "model-cook")]
const _: () = assert!(
    size_of::<WeightedVertex>()
        == size_of::<ModelVertex>() + size_of::<crate::rig::VertexInfluences>()
);

#[cfg(feature = "model-cook")]
fn optimize_vertices<T: Clone + Default>(
    input: Vec<T>,
    original: Vec<u32>,
    reorder: bool,
    before: u64,
) -> (Vec<T>, Vec<u32>) {
    let (count, remap) = meshopt::generate_vertex_remap(&input, Some(&original));
    let vertices = meshopt::remap_vertex_buffer(&input, count, &remap);
    let mut indices = meshopt::remap_index_buffer(Some(&original), input.len(), &remap);
    if reorder {
        let optimized = meshopt::optimize_vertex_cache(&indices, vertices.len());
        let misses = |i: &[u32]| {
            meshopt::analyze_vertex_cache(i, vertices.len(), 16, 0, 0).vertices_transformed
        };
        if misses(&optimized) <= misses(&indices) {
            indices = optimized;
        }
    }
    let vertices = meshopt::optimize_vertex_fetch(&mut indices, &vertices);
    let after = meshopt::analyze_vertex_cache(&indices, vertices.len(), 16, 0, 0)
        .vertices_transformed as u64;
    if after <= before {
        (vertices, indices)
    } else {
        (input, original)
    }
}
