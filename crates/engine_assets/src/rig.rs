//! Skins retain glTF joint order. A palette maps bind-space vertices directly
//! into model space, including any non-joint parents of an animated joint.
use crate::{
    AssetError, AssetRoot, ModelGraphError, StaticModel,
    animation::{AnimationClip, TransformSample},
    checked_model_matrix, invalid, model_decode,
};
use engine_core::ModelNodeSelector;
use glam::{Mat4, Quat, Vec3};
use gltf::{
    Semantic,
    accessor::{DataType, Dimensions},
};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};
pub mod codec;
pub mod playback;

pub const MAX_SKIN_JOINTS: usize = 128;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VertexInfluences {
    pub joints: [u16; 4],
    pub weights: [f32; 4],
}

#[derive(Debug)]
pub struct Skin {
    pub name: Option<String>,
    /// Indices into the selected model graph, in skin palette order.
    pub joints: Vec<usize>,
    pub inverse_bind: Vec<Mat4>,
}

#[derive(Clone, Copy, Debug)]
struct LocalTrs {
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
}

#[derive(Debug, Default)]
pub(super) struct Rig {
    skins: Vec<Skin>,
    node_skins: Vec<Option<usize>>,
    pub(super) influences: Vec<Option<Vec<VertexInfluences>>>,
    rest: Vec<Option<LocalTrs>>,
}

#[derive(Debug)]
pub struct AnimatedModel {
    pub(super) geometry: StaticModel,
    pub(super) rig: Rig,
    pub(super) clips: Vec<AnimationClip>,
}

/// Per-instance sample. Sharing the model leaves each instance's pose independent.
pub struct RigPose {
    layout: u64,
    worlds: Vec<Mat4>,
}

pub fn load_animated_gltf(
    root: &AssetRoot,
    file: impl AsRef<Path>,
) -> Result<AnimatedModel, AssetError> {
    load_animated_gltf_limited(root, file.as_ref(), model_decode::DEFAULT_MODEL_BYTES)
}

pub(crate) fn load_animated_gltf_limited(
    root: &AssetRoot,
    file: &Path,
    limit: usize,
) -> Result<AnimatedModel, AssetError> {
    if root.is_packed()
        || file
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("ubem"))
    {
        let name = root.virtual_path(file)?;
        if root.is_packed()
            && root
                .resource_kind(name.as_str())?
                .is_some_and(|k| k != crate::pack::PackKind::Model)
        {
            return Err(invalid(file, "packed asset is not a model"));
        }
        let bytes = root.read_view(name.as_str(), limit as u64)?;
        return crate::model_codec::decode_model(&bytes, limit)
            .and_then(crate::model_codec::CookedModel::into_animated)
            .map_err(|e| invalid(file, e));
    }
    let path = root.resolve(file)?;
    crate::load_model_input(&path, Some(root), limit, None, crate::ImportMode::Animated)
}

/// Decode a captured source and its dependencies, even after the source files change.
pub fn load_animated_gltf_snapshot(
    snapshot: &crate::cook_cache::CookSnapshot,
    limit: usize,
) -> Result<AnimatedModel, AssetError> {
    crate::load_model_input(
        Path::new(&snapshot.recipe().source),
        None,
        limit,
        Some(snapshot),
        crate::ImportMode::Animated,
    )
}

impl AnimatedModel {
    pub fn weight_bytes(&self) -> usize {
        self.rig
            .influences
            .iter()
            .flatten()
            .map(|w| w.len() * size_of::<VertexInfluences>())
            .sum()
    }

    pub fn retained_bytes(&self) -> usize {
        let r = &self.rig;
        self.geometry.retained_bytes() + size_of::<Self>() - size_of::<StaticModel>()
            + r.rest.capacity() * size_of::<Option<LocalTrs>>()
            + r.node_skins.capacity() * size_of::<Option<usize>>()
            + r.influences.capacity() * size_of::<Option<Vec<VertexInfluences>>>()
            + r.influences
                .iter()
                .flatten()
                .map(|w| w.capacity() * size_of::<VertexInfluences>())
                .sum::<usize>()
            + r.skins.capacity() * size_of::<Skin>()
            + r.skins
                .iter()
                .map(|s| {
                    s.name.as_ref().map_or(0, String::capacity)
                        + s.joints.capacity() * size_of::<usize>()
                        + s.inverse_bind.capacity() * size_of::<Mat4>()
                })
                .sum::<usize>()
            + self.clips.capacity() * size_of::<AnimationClip>()
            + self
                .clips
                .iter()
                .map(AnimationClip::heap_bytes)
                .sum::<usize>()
    }
    pub fn geometry(&self) -> &StaticModel {
        &self.geometry
    }
    pub fn clips(&self) -> &[AnimationClip] {
        &self.clips
    }
    pub fn skin_index(&self, node: usize) -> Option<usize> {
        self.rig.node_skins.get(node).copied().flatten()
    }
    pub fn skin(&self, node: usize) -> Option<&Skin> {
        self.rig.skins.get((*self.rig.node_skins.get(node)?)?)
    }
    pub fn influences(&self, primitive: usize) -> Option<&[VertexInfluences]> {
        self.rig.influences.get(primitive)?.as_deref()
    }
    /// Sample one clip at a time in seconds, or use the authored bind pose.
    pub fn sample_pose(
        &self,
        clip: Option<usize>,
        seconds: f32,
    ) -> Result<RigPose, ModelGraphError> {
        self.compose_pose(&self.sample_locals(clip, seconds)?)
    }
    fn sample_locals(
        &self,
        clip: Option<usize>,
        seconds: f32,
    ) -> Result<Vec<Option<LocalTrs>>, ModelGraphError> {
        if !seconds.is_finite() {
            return Err(ModelGraphError("non-finite pose time".into()));
        }
        let graph = &self.geometry.graph;
        let mut locals = self.rig.rest.clone();
        if let Some(id) = clip {
            let clip = self
                .clips
                .get(id)
                .ok_or_else(|| ModelGraphError("unknown clip".into()))?;
            for channel in &clip.channels {
                let node = graph
                    .node_selected(&ModelNodeSelector::SourceIndex(channel.node_index() as u32))?;
                let local = locals[node].as_mut().ok_or_else(|| {
                    ModelGraphError("animation target has a matrix transform".into())
                })?;
                match channel
                    .sample(seconds)
                    .map_err(|e| ModelGraphError(e.into()))?
                {
                    TransformSample::Translation(v) => local.translation = Vec3::from_array(v),
                    TransformSample::Rotation(v) => local.rotation = Quat::from_array(v),
                    TransformSample::Scale(v) => local.scale = Vec3::from_array(v),
                }
            }
        }
        Ok(locals)
    }
    fn compose_pose(&self, locals: &[Option<LocalTrs>]) -> Result<RigPose, ModelGraphError> {
        let graph = &self.geometry.graph;
        let mut worlds = Vec::with_capacity(locals.len());
        for (node, local) in graph.nodes().iter().zip(locals) {
            let local = match local {
                Some(t) => {
                    Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.translation)
                }
                None => Mat4::from_cols_array_2d(&node.local),
            };
            let world = node.parent.map_or(local, |i| worlds[i] * local);
            if !world.is_finite() {
                return Err(ModelGraphError(
                    "non-finite animated world transform".into(),
                ));
            }
            worlds.push(world);
        }
        Ok(RigPose {
            layout: graph.layout_id(),
            worlds,
        })
    }

    /// The shader applies the entity transform after this palette. It must
    /// omit the skinned mesh node's transform, as required by glTF.
    pub fn joint_palette(&self, pose: &RigPose, node: usize) -> Result<Vec<Mat4>, ModelGraphError> {
        let mut result = Vec::with_capacity(self.skin(node).map_or(0, |skin| skin.joints.len()));
        self.visit_joint_palette(pose, node, |matrix| result.push(matrix))?;
        Ok(result)
    }

    /// Write joint matrices in authored skin order into caller-managed staging.
    /// Use the output after the full palette passes validation.
    pub fn visit_joint_palette(
        &self,
        pose: &RigPose,
        node: usize,
        mut write: impl FnMut(Mat4),
    ) -> Result<(), ModelGraphError> {
        if pose.layout != self.geometry.graph.layout_id() {
            return Err(ModelGraphError("pose belongs to a different model".into()));
        }
        let skin = self
            .skin(node)
            .ok_or_else(|| ModelGraphError("node has no skin".into()))?;
        for (&joint, bind) in skin.joints.iter().zip(&skin.inverse_bind) {
            let matrix = pose.worlds[joint] * *bind;
            if !matrix.is_finite() {
                return Err(ModelGraphError("non-finite joint palette".into()));
            }
            write(matrix);
        }
        Ok(())
    }
}

impl RigPose {
    pub fn layout_id(&self) -> u64 {
        self.layout
    }
    pub fn node_world(&self, node: usize) -> Option<Mat4> {
        self.worlds.get(node).copied()
    }
}

type Selected<'a> = [(gltf::Node<'a>, Option<usize>)];

pub(super) fn decode(
    path: &Path,
    selected: &Selected<'_>,
    doc: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    primitives: &HashMap<usize, Vec<usize>>,
    remaining: &mut usize,
) -> Result<Rig, AssetError> {
    let node_bytes = selected
        .len()
        .checked_mul(size_of::<Option<LocalTrs>>() + size_of::<Option<usize>>())
        .ok_or_else(|| invalid(path, "rig node size overflow"))?;
    model_decode::charge(path, remaining, node_bytes, "rig nodes")?;
    let indices: HashMap<_, _> = selected
        .iter()
        .enumerate()
        .map(|(i, (node, _))| (node.index(), i))
        .collect();
    // The importer supplies depth-first, parent-before-child order. Contiguous
    // subtree intervals keep ancestor validation linear even for deep armatures.
    let mut roots = Vec::with_capacity(selected.len());
    let mut ends: Vec<_> = (1..=selected.len()).collect();
    for (i, (_, parent)) in selected.iter().enumerate() {
        roots.push(parent.map_or(i, |p| roots[p]));
    }
    for (i, (_, parent)) in selected.iter().enumerate().rev() {
        if let Some(p) = parent {
            ends[*p] = ends[*p].max(ends[i]);
        }
    }
    let selected_node = |n: gltf::Node<'_>| {
        indices
            .get(&n.index())
            .copied()
            .ok_or_else(|| invalid(path, "skin joint or skeleton outside the selected scene"))
    };
    let mut rig = Rig::default();
    let mut skin_slots = HashMap::new();
    let mut mesh_limits: HashMap<usize, usize> = HashMap::new();
    for (node, _) in selected {
        let rest = match node.transform() {
            gltf::scene::Transform::Matrix { .. } => None,
            gltf::scene::Transform::Decomposed {
                translation,
                rotation,
                scale,
            } => {
                let rotation = Quat::from_array(rotation);
                if !rotation.is_finite() || (rotation.length() - 1.).abs() > 0.001 {
                    return Err(invalid(path, "rig node requires a unit quaternion"));
                }
                Some(LocalTrs {
                    translation: translation.into(),
                    rotation: rotation.normalize(),
                    scale: scale.into(),
                })
            }
        };
        rig.rest.push(rest);
        let Some(source) = node.skin() else {
            rig.node_skins.push(None);
            continue;
        };
        let mesh = node
            .mesh()
            .ok_or_else(|| invalid(path, "skinned node has no mesh"))?;
        let slot = if let Some(&slot) = skin_slots.get(&source.index()) {
            slot
        } else {
            let count = source.joints().len();
            if !(1..=MAX_SKIN_JOINTS).contains(&count) {
                return Err(invalid(path, "skin must have between 1 and 128 joints"));
            }
            model_decode::charge(
                path,
                remaining,
                count * (size_of::<Mat4>() + size_of::<usize>()),
                "skin joints",
            )?;
            let joints: Vec<_> = source
                .joints()
                .map(selected_node)
                .collect::<Result<_, _>>()?;
            let common = roots[joints[0]];
            let skeleton = source.skeleton().map(selected_node).transpose()?;
            let mut unique = HashSet::new();
            for &j in &joints {
                if !unique.insert(j)
                    || roots[j] != common
                    || skeleton.is_some_and(|p| j < p || j >= ends[p])
                {
                    return Err(invalid(path, "invalid skin joint hierarchy"));
                }
            }
            let inverse_bind = if let Some(a) = source.inverse_bind_matrices() {
                if a.dimensions() != Dimensions::Mat4
                    || a.data_type() != DataType::F32
                    || a.normalized()
                    || a.count() < count
                {
                    return Err(invalid(path, "invalid inverse bind matrix accessor"));
                }
                model_decode::accessor(path, a.clone())?;
                model_decode::sparse_indices(path, a, buffers)?;
                let reader = source.reader(|b| Some(&buffers[b.index()]));
                let matrices = reader
                    .read_inverse_bind_matrices()
                    .ok_or_else(|| invalid(path, "missing inverse bind matrices"))?;
                let data = matrices
                    .take(count)
                    .map(|m| checked_model_matrix(m).map_err(|e| invalid(path, e.to_string())))
                    .collect::<Result<Vec<_>, _>>()?;
                if data.len() != count {
                    return Err(invalid(path, "short inverse bind matrix array"));
                }
                data
            } else {
                vec![Mat4::IDENTITY; count]
            };
            let slot = rig.skins.len();
            skin_slots.insert(source.index(), slot);
            rig.skins.push(Skin {
                name: source.name().map(str::to_owned),
                joints,
                inverse_bind,
            });
            slot
        };
        rig.node_skins.push(Some(slot));
        let count = rig.skins[slot].joints.len();
        mesh_limits
            .entry(mesh.index())
            .and_modify(|n| *n = (*n).min(count))
            .or_insert(count);
    }
    rig.influences
        .resize_with(primitives.values().map(Vec::len).sum(), || None);
    for mesh in doc.meshes() {
        if let Some(&limit) = mesh_limits.get(&mesh.index()) {
            for primitive in mesh.primitives() {
                let id = primitives[&mesh.index()][primitive.index()];
                rig.influences[id] = Some(read_influences(
                    path, &primitive, buffers, limit, remaining,
                )?);
            }
        }
    }
    Ok(rig)
}

fn read_influences(
    path: &Path,
    p: &gltf::Primitive<'_>,
    buffers: &[gltf::buffer::Data],
    joint_count: usize,
    remaining: &mut usize,
) -> Result<Vec<VertexInfluences>, AssetError> {
    if p.attributes()
        .any(|(s, _)| matches!(s,Semantic::Joints(n)|Semantic::Weights(n) if n!=0))
    {
        return Err(invalid(
            path,
            "more than four skin influences per vertex are unsupported",
        ));
    }
    let ja = p
        .get(&Semantic::Joints(0))
        .ok_or_else(|| invalid(path, "skinned primitive missing JOINTS_0"))?;
    let wa = p
        .get(&Semantic::Weights(0))
        .ok_or_else(|| invalid(path, "skinned primitive missing WEIGHTS_0"))?;
    let vertices = p
        .get(&Semantic::Positions)
        .ok_or_else(|| invalid(path, "skinned primitive missing POSITION"))?
        .count();
    if ja.count() != vertices
        || wa.count() != vertices
        || ja.dimensions() != Dimensions::Vec4
        || wa.dimensions() != Dimensions::Vec4
        || !matches!(ja.data_type(), DataType::U8 | DataType::U16)
        || ja.normalized()
        || !matches!(
            (wa.data_type(), wa.normalized()),
            (DataType::F32, false) | (DataType::U8 | DataType::U16, true)
        )
    {
        return Err(invalid(
            path,
            "skin attribute counts or formats are invalid",
        ));
    }
    model_decode::charge(
        path,
        remaining,
        vertices
            .checked_mul(size_of::<VertexInfluences>())
            .ok_or_else(|| invalid(path, "skin weight size overflow"))?,
        "skin weights",
    )?;
    let reader = p.reader(|b| Some(&buffers[b.index()]));
    let joints = reader
        .read_joints(0)
        .ok_or_else(|| invalid(path, "unreadable joint indices"))?
        .into_u16();
    let weights = reader
        .read_weights(0)
        .ok_or_else(|| invalid(path, "unreadable skin weights"))?
        .into_f32();
    let mut result = Vec::with_capacity(vertices);
    for (joints, mut weights) in joints.zip(weights) {
        let sum: f32 = weights.iter().sum();
        validate_weights(&joints, &weights, joint_count).map_err(|e| invalid(path, e))?;
        for weight in &mut weights {
            *weight /= sum;
        }
        result.push(VertexInfluences { joints, weights });
    }
    if result.len() != vertices {
        return Err(invalid(path, "truncated skin influences"));
    }
    if crate::model_topology::splits_flat_vertices(p) {
        let count = crate::model_topology::corner_count(
            path,
            p.mode(),
            p.indices().map_or(vertices, |a| a.count()),
        )?;
        let bytes = count
            .checked_mul(size_of::<VertexInfluences>())
            .ok_or_else(|| invalid(path, "flat skin weight size overflow"))?;
        model_decode::charge(path, remaining, bytes, "flat skin weights")?;
        return crate::model_topology::read_corners(path, p, buffers, vertices, |i| {
            result
                .get(i as usize)
                .copied()
                .ok_or_else(|| invalid(path, "invalid skin corner index"))
        });
    }
    Ok(result)
}

fn validate_weights(
    joints: &[u16; 4],
    weights: &[f32; 4],
    joint_count: usize,
) -> Result<(), String> {
    let sum: f32 = weights.iter().sum();
    if joints.iter().any(|&j| usize::from(j) >= joint_count)
        || weights.iter().any(|w| !w.is_finite() || *w < 0.)
        || (sum - 1.).abs() > 0.001
    {
        return Err("invalid joint index or non-normalized skin weights".into());
    }
    for i in 0..4 {
        if weights[i] > 0. && (0..i).any(|j| weights[j] > 0. && joints[i] == joints[j]) {
            return Err("duplicate weighted joint on vertex".into());
        }
    }
    Ok(())
}
