pub mod animation;
mod collision;
mod compressed;
pub mod rig;
mod tangents;
pub use collision::{CollisionCookMode, CollisionStatus, MeshCollisionData, TriangleGeometry};
pub mod cook_cache;
pub mod material_codec;
pub mod model_codec;
pub mod pack;
#[cfg(feature = "pack-build")]
pub mod pack_builder;
pub mod prefab;
pub mod world_catalog;
pub use prefab::PrefabAsset;
mod resource_codec;
mod runtime_cook;
mod scene_validation;
mod watcher;
pub use cook_cache::{CacheMaintenanceReport, CookCachePolicy};
pub use runtime_cook::{CookAssetKind, DevelopmentCookStats};
pub use watcher::{DevelopmentWatchConfig, DevelopmentWatchStats};
#[cfg(feature = "asset-check")]
pub mod validation;
pub use compressed::CompressedTexture;
mod dds;
pub use dds::{DDS_INPUT_LIMIT, DdsFormat, DdsTexture};
#[cfg(feature = "texture-cook")]
pub use dds::{cook_dds, encode_dds};
mod mipmaps;
pub use mipmaps::{TextureLevel, TextureMip};
mod image_decode;
mod model_decode;
mod model_topology;
mod resource_assets;
mod shared;
pub use resource_assets::{
    MaterialAsset, MaterialDocument, ResourceReference, TextureAsset, TextureColorSpace,
    TextureSource, material_upload_bytes,
};
mod material;
mod material_import;
pub use material::{
    AlphaMode, MATERIAL_TEXTURE_SLOTS, MATERIAL_UNIFORM_BYTES, MaterialData, SamplerSettings,
    TextureBinding, TextureFilter, WrapMode, white_texture,
};
mod model_pose;
pub use model_pose::ResolvedModelPose;
mod graph;
pub use graph::{
    MAX_MODEL_NODES, ModelGraph, ModelGraphError, ModelInstance, ModelNode, checked_model_matrix,
};
mod placeholder;
mod registry;
mod root;
mod server;
pub use engine_core::{AssetId, AssetIdError};
pub use registry::{AssetMetadata, AssetRegistry, MetadataOutcome, RegistryError, create_metadata};
pub use root::{AssetBytes, AssetPathError, AssetRoot, AssetRootSource, VirtualAssetPath};
pub use server::{
    AssetKey, AssetPayload, AssetReadSnapshot, AssetRequest, AssetScope, AssetScopeMonitor,
    AssetServer, AssetServerConfig, AssetState, AssetStats, AssetUploader, CommitBudget,
    CommitReport, Decoded, Handle, LoadContext, ReloadState, ResidentAsset, ServerError,
    SharedCpuAllocation, UploadAllowance, UploadStep, WeakHandle,
};
use std::path::{Path, PathBuf};

use thiserror::Error;

/// CPU-side vertex data shared by asset importers and render backends.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub tex_coord: [f32; 2],
    pub tex_coord_1: [f32; 2],
    /// UV0 tangent and handedness; all zero means unavailable.
    pub tangent: [f32; 4],
    /// Independent UV1 tangent frame for material overrides.
    pub tangent_1: [f32; 4],
    /// Linear glTF COLOR_0 multiplier. An unpainted vertex is opaque white.
    pub color: [f32; 4],
}

impl Default for ModelVertex {
    fn default() -> Self {
        Self {
            position: [0.; 3],
            normal: [0.; 3],
            tex_coord: [0.; 2],
            tex_coord_1: [0.; 2],
            tangent: [0.; 4],
            tangent_1: [0.; 4],
            color: [1.; 4],
        }
    }
}

/// Decoded, uncompressed RGBA8 texture data with top-left UV origin.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TextureData {
    /// Eligible validated DDS blocks; fallback RGBA remains authoritative without BC support.
    pub compressed: Option<CompressedTexture>,
    /// Lower levels; empty means a procedural level-zero-only image.
    pub mips: Vec<TextureMip>,
    pub width: u32,
    pub height: u32,
    pub rgba8: Vec<u8>,
}

/// One indexed triangle primitive and its base-color texture.
#[derive(Clone, Debug, PartialEq)]
pub struct TexturedMesh {
    /// Presence of authored UV0/UV1; zero-filled missing vertex channels are not availability.
    pub uv_sets: u8,
    pub name: String,
    pub vertices: Vec<ModelVertex>,
    pub indices: Vec<u32>,
    pub material: std::sync::Arc<MaterialData>,
}

/// A static model containing one or more independently renderable primitives.
#[derive(Clone, Debug, PartialEq)]
pub struct StaticModel {
    pub meshes: Vec<TexturedMesh>,
    pub graph: ModelGraph,
    /// Per-primitive authored-local collision; empty for raw/legacy models.
    pub collision: Vec<MeshCollisionData>,
}

/// A contextual failure to import or validate a static textured model.
#[derive(Debug, Error)]
pub enum AssetError {
    #[error("{0}")]
    Path(#[from] AssetPathError),
    #[error("failed to import glTF asset {path}: {source}")]
    Import {
        path: PathBuf,
        #[source]
        source: gltf::Error,
    },
    #[error("invalid textured glTF asset {path}: {details}")]
    Invalid { path: PathBuf, details: String },
}

/// Loads the selected static scene with shared triangle primitives, hierarchy and materials.
///
/// This function performs file I/O and decoding without depending on a graphics backend.
pub fn load_static_gltf(path: impl AsRef<Path>) -> Result<StaticModel, AssetError> {
    let path = path.as_ref();
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("ubem"))
    {
        return model_codec::decode_model(
            &model_decode::read(path, model_decode::DEFAULT_MODEL_BYTES)?,
            model_decode::DEFAULT_MODEL_BYTES,
        )
        .and_then(model_codec::CookedModel::into_static)
        .map_err(|e| invalid(path, e));
    }
    load_static_gltf_impl(path, None, model_decode::DEFAULT_MODEL_BYTES)
}
/// Runtime importer: resolve the model and every external dependency inside one root.
pub fn load_static_gltf_from_root(
    root: &AssetRoot,
    path: impl AsRef<Path>,
) -> Result<StaticModel, AssetError> {
    load_static_gltf_from_root_limited(root, path, model_decode::DEFAULT_MODEL_BYTES)
}
pub(crate) fn load_static_gltf_from_root_limited(
    root: &AssetRoot,
    path: impl AsRef<Path>,
    limit: usize,
) -> Result<StaticModel, AssetError> {
    if root.is_packed() {
        let virtual_path = root.virtual_path(path)?;
        if root
            .resource_kind(virtual_path.as_str())?
            .is_some_and(|k| k != crate::pack::PackKind::Model)
        {
            return Err(invalid(
                Path::new(virtual_path.as_str()),
                "packed resource is not a model",
            ));
        }
        let bytes = root.read_view(virtual_path.as_str(), limit as u64)?;
        return model_codec::decode_model(&bytes, limit)
            .and_then(model_codec::CookedModel::into_static)
            .map_err(|e| invalid(Path::new(virtual_path.as_str()), e));
    }
    let path = root.resolve(path)?;
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("ubem"))
    {
        return model_codec::decode_model(&model_decode::read(&path, limit)?, limit)
            .and_then(model_codec::CookedModel::into_static)
            .map_err(|e| invalid(&path, e));
    }
    load_static_gltf_impl(&path, Some(root), limit)
}
fn load_static_gltf_impl(
    path: &Path,
    root: Option<&AssetRoot>,
    limit: usize,
) -> Result<StaticModel, AssetError> {
    load_static_gltf_input(path, root, limit, None)
}
pub fn load_static_gltf_snapshot(
    snapshot: &cook_cache::CookSnapshot,
    limit: usize,
) -> Result<StaticModel, AssetError> {
    load_static_gltf_input(
        Path::new(&snapshot.recipe().source),
        None,
        limit,
        Some(snapshot),
    )
}
fn load_static_gltf_input(
    path: &Path,
    root: Option<&AssetRoot>,
    limit: usize,
    snapshot: Option<&cook_cache::CookSnapshot>,
) -> Result<StaticModel, AssetError> {
    Ok(load_model_input(path, root, limit, snapshot, ImportMode::Static)?.geometry)
}

#[derive(PartialEq, Eq)]
enum ImportMode {
    Static,
    Animated,
    #[cfg(any(feature = "model-cook", feature = "asset-check"))]
    Detect,
}
fn load_model_input(
    path: &Path,
    root: Option<&AssetRoot>,
    limit: usize,
    snapshot: Option<&cook_cache::CookSnapshot>,
    mode: ImportMode,
) -> Result<rig::AnimatedModel, AssetError> {
    load_model_with_image_check(path, root, limit, snapshot, mode, |_, _| {})
}

fn load_model_with_image_check(
    path: &Path,
    root: Option<&AssetRoot>,
    limit: usize,
    snapshot: Option<&cook_cache::CookSnapshot>,
    mode: ImportMode,
    mut check_image: impl FnMut(&TextureData, usize),
) -> Result<rig::AnimatedModel, AssetError> {
    let import_error = |source| AssetError::Import {
        path: path.to_path_buf(),
        source,
    };
    let input = if let Some(s) = snapshot {
        if s.source_bytes().len() > limit {
            return Err(invalid(path, "snapshot source exceeds limit"));
        }
        std::borrow::Cow::Borrowed(s.source_bytes())
    } else {
        std::borrow::Cow::Owned(model_decode::read(path, limit)?)
    };
    let gltf = gltf::Gltf::from_slice(&input).map_err(import_error)?;
    drop(input);
    let document = gltf.document;
    let animated = match mode {
        ImportMode::Static => false,
        ImportMode::Animated => true,
        #[cfg(any(feature = "model-cook", feature = "asset-check"))]
        ImportMode::Detect => {
            document.animations().next().is_some() || document.skins().next().is_some()
        }
    };
    if let Some(extension) = document
        .extensions_required()
        .find(|name| !material_import::supports_required_extension(name))
    {
        return Err(invalid(
            path,
            format!("unsupported required glTF extension {extension}"),
        ));
    }
    let scene = document
        .default_scene()
        .or_else(|| document.scenes().next())
        .ok_or_else(|| invalid(path, "no scene; expected a default scene or scene 0"))?;
    if !animated && document.animations().next().is_some() {
        return Err(invalid(
            path,
            "static importer does not support animated assets yet",
        ));
    }
    let mut pending: Vec<_> = scene
        .nodes()
        .take(MAX_MODEL_NODES + 1)
        .map(|node| (node, None))
        .collect();
    if pending.len() > MAX_MODEL_NODES {
        return Err(invalid(path, "model root count exceeds limit"));
    }
    pending.reverse();
    let mut selected = Vec::new();
    let mut visited = std::collections::HashSet::new();
    while let Some((node, parent)) = pending.pop() {
        if selected.len() == MAX_MODEL_NODES {
            return Err(invalid(path, "model node count limit exceeded"));
        }
        if !visited.insert(node.index()) {
            return Err(invalid(
                path,
                "cycle or multiply-parented node in selected scene",
            ));
        }
        if !animated && node.skin().is_some() {
            return Err(invalid(
                path,
                format!("node {} uses unsupported skinning", node.index()),
            ));
        }
        checked_model_matrix(node.transform().matrix())
            .map_err(|e| invalid(path, format!("node {}: {e}", node.index())))?;
        let parent_index = selected.len();
        let children: Vec<_> = node.children().take(MAX_MODEL_NODES + 1).collect();
        if children.len().saturating_add(pending.len()) > MAX_MODEL_NODES {
            return Err(invalid(path, "model pending node count exceeds limit"));
        }
        pending.extend(
            children
                .into_iter()
                .rev()
                .map(|child| (child, Some(parent_index))),
        );
        selected.push((node, parent));
    }
    let used_meshes: std::collections::HashSet<_> = selected
        .iter()
        .filter_map(|(node, _)| node.mesh().map(|m| m.index()))
        .collect();
    let mut used_buffers = std::collections::HashSet::new();
    let mut used_images = std::collections::HashMap::new();
    let mut access = |a| include_accessor_buffers(a, &mut used_buffers);
    for mesh in document
        .meshes()
        .filter(|m| used_meshes.contains(&m.index()))
    {
        for primitive in mesh.primitives() {
            if primitive.morph_targets().next().is_some() {
                return Err(invalid(
                    path,
                    "static importer does not support morph targets yet",
                ));
            }
            for (_, accessor) in primitive.attributes() {
                access(accessor);
            }
            if let Some(indices) = primitive.indices() {
                access(indices);
            }
            material_import::select_images(
                &primitive.material(),
                document.images().len(),
                &mut used_images,
            )
            .map_err(|e| invalid(path, e))?;
        }
    }
    for image in document
        .images()
        .filter(|i| used_images.contains_key(&i.index()))
    {
        if let gltf::image::Source::View { view, .. } = image.source() {
            used_buffers.insert(view.buffer().index());
        }
    }
    if animated {
        for skin in selected.iter().filter_map(|(node, _)| node.skin()) {
            if let Some(a) = skin.inverse_bind_matrices() {
                include_accessor_buffers(a, &mut used_buffers);
            }
        }
        animation::include_clip_buffers(&document, &mut used_buffers, Some(&visited));
    }
    // Reserve the aggregate output before sparse iterators or image decoders allocate.
    let mut remaining_payload = limit;
    for mesh in document
        .meshes()
        .filter(|m| used_meshes.contains(&m.index()))
    {
        for primitive in mesh.primitives() {
            model_decode::geometry(path, &primitive, &mut remaining_payload)?;
            for (_, a) in primitive.attributes() {
                model_decode::accessor(path, a)?;
            }
            if let Some(a) = primitive.indices() {
                model_decode::accessor(path, a)?;
            }
        }
    }
    let buffers = load_selected_buffers(
        path,
        root,
        snapshot,
        &document,
        gltf.blob,
        &used_buffers,
        limit,
    )?;
    let mut checked = std::collections::HashSet::new();
    for mesh in document
        .meshes()
        .filter(|m| used_meshes.contains(&m.index()))
    {
        for primitive in mesh.primitives() {
            for a in primitive
                .attributes()
                .map(|(_, a)| a)
                .chain(primitive.indices())
            {
                if checked.insert(a.index()) {
                    model_decode::sparse_indices(path, a, &buffers)?;
                }
            }
        }
    }
    let mut images = std::collections::HashMap::new();
    for image in document
        .images()
        .filter(|i| used_images.contains_key(&i.index()))
    {
        let (decoded, stored_levels) = model_decode::image(
            path,
            root,
            image.source(),
            used_images[&image.index()],
            &buffers,
            remaining_payload,
            snapshot,
        )?;
        model_decode::charge(
            path,
            &mut remaining_payload,
            decoded.stored_pixel_and_block_bytes(),
            "selected images",
        )?;
        check_image(&decoded, stored_levels);
        images.insert(image.index(), std::sync::Arc::new(decoded));
    }
    let mut meshes = Vec::new();
    let mut primitive_map = std::collections::HashMap::new();
    let mut materials = std::collections::HashMap::new();
    for mesh in document
        .meshes()
        .filter(|m| used_meshes.contains(&m.index()))
    {
        let mut primitive_ids = Vec::new();
        for primitive in mesh.primitives() {
            let context = format!("mesh {:?}, primitive {}", mesh.name(), primitive.index());
            let reader = primitive.reader(|buffer| Some(&buffers[buffer.index()]));
            let positions = reader
                .read_positions()
                .ok_or_else(|| invalid(path, format!("{context} has no POSITION attribute")))?
                .collect::<Vec<_>>();
            let flat = primitive.get(&gltf::Semantic::Normals).is_none();
            let normals = if flat {
                vec![[0., 1., 0.]; positions.len()]
            } else {
                reader
                    .read_normals()
                    .ok_or_else(|| invalid(path, "unreadable NORMAL attribute"))?
                    .collect()
            };
            let source_material = primitive.material();
            let key = source_material.index();
            let material = if let Some(material) = materials.get(&key) {
                std::sync::Arc::clone(material)
            } else {
                let material = std::sync::Arc::new(
                    material_import::decode(source_material, &images)
                        .map_err(|e| invalid(path, format!("{context}: {e}")))?,
                );
                materials.insert(key, material.clone());
                material
            };
            let read_uv = |set| -> Result<Vec<[f32; 2]>, AssetError> {
                let uv = match reader.read_tex_coords(set) {
                    Some(uv) => uv.into_f32().collect(),
                    None if material.textures().any(|t| t.tex_coord == set) => {
                        return Err(invalid(
                            path,
                            format!("{context} requires missing TEXCOORD_{set}"),
                        ));
                    }
                    None => vec![[0.; 2]; positions.len()],
                };
                if uv.len() != positions.len() {
                    return Err(invalid(path, format!("{context} attribute counts differ")));
                }
                Ok(uv)
            };
            let uv_sets = u8::from(reader.read_tex_coords(0).is_some())
                | (u8::from(reader.read_tex_coords(1).is_some()) << 1);
            let tex_coords = read_uv(0)?;
            let tex_coords_1 = read_uv(1)?;
            if positions.len() != normals.len() {
                return Err(invalid(path, format!("{context} attribute counts differ")));
            }
            let mut indices =
                model_topology::read_corners(path, &primitive, &buffers, positions.len(), Ok)?;
            let mut vertices = positions
                .into_iter()
                .zip(normals)
                .zip(tex_coords)
                .zip(tex_coords_1)
                .map(
                    |(((position, normal), tex_coord), tex_coord_1)| ModelVertex {
                        position,
                        normal,
                        tex_coord,
                        tex_coord_1,
                        ..Default::default()
                    },
                )
                .collect::<Vec<_>>();
            if primitive.get(&gltf::Semantic::Colors(0)).is_some() {
                let colors = reader
                    .read_colors(0)
                    .ok_or_else(|| invalid(path, format!("{context} unreadable COLOR_0")))?;
                for (vertex, color) in vertices.iter_mut().zip(colors.into_rgba_f32()) {
                    vertex.color = color;
                }
            }
            if !flat && let Some(authored) = reader.read_tangents() {
                let authored = authored.collect::<Vec<_>>();
                if authored.len() != vertices.len() {
                    return Err(invalid(path, format!("{context} tangent count differs")));
                }
                let set = material.normal_texture.as_ref().map_or(0, |t| t.tex_coord);
                for (v, frame) in vertices.iter_mut().zip(authored) {
                    if frame[3] == 0. {
                        return Err(invalid(
                            path,
                            format!("{context} authored tangent handedness must be +/-1"),
                        ));
                    }
                    if uv_sets & (1 << set) == 0 {
                        continue;
                    }
                    if set == 0 {
                        v.tangent = frame;
                    } else {
                        v.tangent_1 = frame;
                    }
                }
            }
            validate_vertices(path, &context, &vertices)?;
            validate_indices(path, &context, &vertices, &indices)?;
            if flat {
                if model_topology::splits_flat_vertices(&primitive) {
                    vertices = indices.iter().map(|&i| vertices[i as usize]).collect();
                    for (i, index) in indices.iter_mut().enumerate() {
                        *index = u32::try_from(i)
                            .map_err(|_| invalid(path, "flat triangle index overflow"))?;
                    }
                }
                for face in vertices.as_chunks_mut::<3>().0 {
                    let xyz = |i: usize| glam::Vec3::from_array(face[i].position).as_dvec3();
                    let normal = (xyz(1) - xyz(0))
                        .cross(xyz(2) - xyz(0))
                        .try_normalize()
                        .unwrap_or(glam::DVec3::Y)
                        .as_vec3()
                        .to_array();
                    for v in face {
                        v.normal = normal;
                    }
                }
            }
            let name = mesh.name().map(str::to_owned).unwrap_or_else(|| {
                format!("mesh-{}-primitive-{}", mesh.index(), primitive.index())
            });
            primitive_ids.push(meshes.len());
            meshes.push(TexturedMesh {
                uv_sets,
                name,
                vertices,
                indices,
                material,
            });
        }
        primitive_map.insert(mesh.index(), primitive_ids);
    }
    let (rig, clips) = if animated {
        let rig = rig::decode(
            path,
            &selected,
            &document,
            &buffers,
            &primitive_map,
            &mut remaining_payload,
        )?;
        let clips = animation::read_clips(
            path,
            &document,
            &buffers,
            &mut remaining_payload,
            Some(&visited),
        )?;
        (rig, clips)
    } else {
        (rig::Rig::default(), Vec::new())
    };
    // The cooker generates frames after baking. Loose glTF can omit TANGENT
    // even when a normal texture requires it. Remap skin weights at UV seams.
    #[cfg(feature = "model-cook")]
    let mut rig = rig;
    #[cfg(feature = "model-cook")]
    if matches!(mode, ImportMode::Static | ImportMode::Animated) {
        for (primitive, mesh) in meshes.iter_mut().enumerate() {
            let Some(binding) = &mesh.material.normal_texture else {
                continue;
            };
            if mesh.indices.iter().all(|&index| {
                let v = &mesh.vertices[index as usize];
                (if binding.tex_coord == 0 {
                    v.tangent
                } else {
                    v.tangent_1
                })[3]
                    != 0.
            }) {
                continue;
            }
            let weights = rig.influences.get_mut(primitive).and_then(Option::as_mut);
            let stride = size_of::<ModelVertex>()
                + usize::from(weights.is_some()) * size_of::<rig::VertexInfluences>();
            let original = mesh.vertices.len();
            let allocated = original * stride + mesh.indices.len() * size_of::<u32>();
            tangents::generate_with_influences(
                mesh,
                remaining_payload.saturating_add(allocated),
                weights,
            )
            .map_err(|error| invalid(path, format!("{}: {error}", mesh.name)))?;
            model_decode::charge(
                path,
                &mut remaining_payload,
                mesh.vertices.len().saturating_sub(original) * stride,
                "normal-map tangent seams",
            )?;
        }
    }
    let instance_count = selected
        .iter()
        .filter_map(|(node, _)| node.mesh())
        .try_fold(0usize, |n, mesh| {
            n.checked_add(primitive_map[&mesh.index()].len())
        });
    if instance_count.is_none_or(|n| n > graph::MAX_MODEL_INSTANCES) {
        return Err(invalid(
            path,
            format!("instance count exceeds {}", graph::MAX_MODEL_INSTANCES),
        ));
    }
    let nodes = selected
        .into_iter()
        .map(|(node, parent)| ModelNode {
            source_index: node.index(),
            name: node.name().map(str::to_owned),
            parent,
            local: node.transform().matrix(),
            primitives: node
                .mesh()
                .map_or_else(Vec::new, |m| primitive_map[&m.index()].clone()),
        })
        .collect();
    let graph = ModelGraph::new(nodes, meshes.len()).map_err(|e| invalid(path, e.to_string()))?;

    if meshes.is_empty() {
        return Err(invalid(path, "the asset contains no triangle primitives"));
    }
    Ok(rig::AnimatedModel {
        geometry: StaticModel {
            meshes,
            graph,
            collision: Vec::new(),
        },
        rig,
        clips,
    })
}

fn validate_vertices(
    path: &Path,
    context: &str,
    vertices: &[ModelVertex],
) -> Result<(), AssetError> {
    if vertices.is_empty() {
        return Err(invalid(path, format!("{context} has no vertices")));
    }
    for (index, vertex) in vertices.iter().enumerate() {
        if !vertex.color.iter().all(|c| (0.0..=1.0).contains(c)) {
            return Err(invalid(
                path,
                format!("{context} vertex {index} COLOR_0 outside [0, 1]"),
            ));
        }
        let finite = vertex
            .position
            .iter()
            .chain(vertex.normal.iter())
            .chain(vertex.tex_coord.iter())
            .chain(vertex.tex_coord_1.iter())
            .all(|value| value.is_finite());
        if !finite {
            return Err(invalid(
                path,
                format!("{context} vertex {index} contains a non-finite value"),
            ));
        }
        let normal_length_squared = vertex.normal.iter().map(|value| value * value).sum::<f32>();
        if !tangents::validate(vertex) {
            return Err(invalid(
                path,
                format!("{context} vertex {index} has invalid tangent frame"),
            ));
        }
        if normal_length_squared <= f32::EPSILON {
            return Err(invalid(
                path,
                format!("{context} vertex {index} has a zero-length normal"),
            ));
        }
    }
    Ok(())
}

fn validate_indices(
    path: &Path,
    context: &str,
    vertices: &[ModelVertex],
    indices: &[u32],
) -> Result<(), AssetError> {
    if indices.is_empty() || !indices.len().is_multiple_of(3) {
        return Err(invalid(
            path,
            format!("{context} indices do not form complete triangles"),
        ));
    }
    if let Some(index) = indices
        .iter()
        .find(|index| (**index as usize) >= vertices.len())
    {
        return Err(invalid(
            path,
            format!("{context} index {index} is outside its vertex buffer"),
        ));
    }
    Ok(())
}

fn include_accessor_buffers(
    a: gltf::Accessor<'_>,
    used_buffers: &mut std::collections::HashSet<usize>,
) {
    if let Some(view) = a.view() {
        used_buffers.insert(view.buffer().index());
    }
    if let Some(sparse) = a.sparse() {
        used_buffers.insert(sparse.indices().view().buffer().index());
        used_buffers.insert(sparse.values().view().buffer().index());
    }
}

fn load_selected_buffers(
    path: &Path,
    root: Option<&AssetRoot>,
    snapshot: Option<&cook_cache::CookSnapshot>,
    document: &gltf::Document,
    mut blob: Option<Vec<u8>>,
    used_buffers: &std::collections::HashSet<usize>,
    limit: usize,
) -> Result<Vec<gltf::buffer::Data>, AssetError> {
    let mut remaining_buffers = limit;
    let mut buffers: Vec<_> = document
        .buffers()
        .map(|_| gltf::buffer::Data(Vec::new()))
        .collect();
    for buffer in document
        .buffers()
        .filter(|b| used_buffers.contains(&b.index()))
    {
        if buffer.length() > remaining_buffers {
            return Err(invalid(
                path,
                format!(
                    "selected buffer {} exceeds remaining input limit",
                    buffer.index()
                ),
            ));
        }
        let mut data = match buffer.source() {
            gltf::buffer::Source::Uri(uri) => {
                model_decode::uri(path, root, uri, remaining_buffers, snapshot)?
            }
            gltf::buffer::Source::Bin => blob
                .take()
                .ok_or_else(|| invalid(path, "missing binary buffer"))?,
        };
        if data.len() < buffer.length() {
            return Err(invalid(
                path,
                format!("buffer {} shorter than declared length", buffer.index()),
            ));
        }
        let padded = data
            .len()
            .checked_add(3)
            .map(|n| n & !3)
            .ok_or_else(|| invalid(path, "buffer size overflow"))?;
        model_decode::charge(path, &mut remaining_buffers, padded, "selected buffers")?;
        data.resize(padded, 0);
        buffers[buffer.index()] = gltf::buffer::Data(data);
    }
    // Validate ranges before any image slices, sparse reads or typed reader iterators.
    for view in document
        .views()
        .filter(|v| used_buffers.contains(&v.buffer().index()))
    {
        if view
            .offset()
            .checked_add(view.length())
            .is_none_or(|end| end > view.buffer().length())
        {
            return Err(invalid(
                path,
                format!("buffer view {} exceeds loaded bytes", view.index()),
            ));
        }
    }
    Ok(buffers)
}

fn invalid(path: &Path, details: impl Into<String>) -> AssetError {
    AssetError::Invalid {
        path: path.to_path_buf(),
        details: details.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/models/BoxTextured.glb")
    }

    #[test]
    fn loads_known_textured_glb() {
        let model = load_static_gltf(fixture_path()).expect("known sample should load");

        assert!(!model.meshes.is_empty());
        for mesh in model.meshes {
            validate_vertices(Path::new("test"), "fixture", &mesh.vertices).unwrap();
            validate_indices(Path::new("test"), "fixture", &mesh.vertices, &mesh.indices).unwrap();
            assert_eq!(
                mesh.material
                    .base_color_texture
                    .as_ref()
                    .unwrap()
                    .image
                    .rgba8
                    .len(),
                {
                    let t = &mesh.material.base_color_texture.as_ref().unwrap().image;
                    t.width as usize * t.height as usize * 4
                }
            );
        }
    }

    #[test]
    fn rejects_out_of_bounds_indices() {
        let vertices = [ModelVertex {
            position: [0.0; 3],
            normal: [0.0, 1.0, 0.0],
            tex_coord: [0.0; 2],
            tex_coord_1: [0.0; 2],
            ..Default::default()
        }];

        let error =
            validate_indices(Path::new("test.glb"), "test", &vertices, &[0, 1, 0]).unwrap_err();

        assert!(error.to_string().contains("index 1 is outside"));
    }

    #[test]
    fn rejects_non_finite_vertex_data() {
        let vertices = [ModelVertex {
            position: [f32::NAN, 0.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            tex_coord: [0.0; 2],
            tex_coord_1: [0.0; 2],
            ..Default::default()
        }];

        let error = validate_vertices(Path::new("test.glb"), "test", &vertices).unwrap_err();

        assert!(error.to_string().contains("non-finite"));
    }

    #[test]
    fn missing_file_has_path_context() {
        let path = fixture_path().with_extension("missing.glb");

        let error = load_static_gltf(&path).unwrap_err();

        assert!(error.to_string().contains("BoxTextured.missing.glb"));
    }
}

#[cfg(test)]
mod graph_tests;
#[cfg(test)]
mod model_decode_tests;

/// Checks finite, unit, orthogonal signed frames; zero denotes unavailable.
pub fn validate_tangent_frames(vertex: &ModelVertex) -> bool {
    tangents::validate(vertex)
}

pub use root::{AssetSnapshotLimits, AssetSnapshotStats, PinnedAssetRoot};

/// Some tests keep intermediate products inside the checkout for inspection.
#[cfg(test)]
fn test_artifacts(subdirectory: &str) -> std::path::PathBuf {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../artifacts")
        .join(subdirectory);
    std::fs::create_dir_all(&root).expect("create asset-test evidence directory");
    root.canonicalize()
        .expect("resolve asset-test evidence directory")
}
