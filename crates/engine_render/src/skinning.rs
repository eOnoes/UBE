//! The vertex stream is shared across actors. Each actor owns its joint palettes.
use crate::{
    RenderError, culling::LocalAabb, gpu_assets::GpuAssets, model::TexturedModel,
    pipeline::GeometryPipeline,
};
use engine_assets::rig::{AnimatedModel, MAX_SKIN_JOINTS, RigPose};
use glam::{DVec3, Mat4};
use std::{rc::Rc, sync::Arc};
use wgpu::{Buffer, Device, Queue, util::DeviceExt};

pub(crate) const PALETTE_BYTES: u64 = (MAX_SKIN_JOINTS * 64) as u64;

pub(crate) struct SharedSkin {
    asset: Arc<AnimatedModel>,
    streams: Vec<Option<Buffer>>,
    // Exporters can emit identical skins separately for clothing or body meshes.
    skin_palettes: Vec<usize>,
    representatives: Vec<usize>,
    bytes: usize,
}

impl SharedSkin {
    pub(crate) fn new(
        asset: Arc<AnimatedModel>,
        streams: Vec<Option<Buffer>>,
        bytes: usize,
    ) -> Result<Rc<Self>, RenderError> {
        let mut skin_nodes = Vec::new();
        for node in 0..asset.geometry().graph.nodes().len() {
            if let Some(i) = asset.skin_index(node) {
                if skin_nodes.len() <= i {
                    skin_nodes.resize(i + 1, usize::MAX);
                }
                skin_nodes[i] = node;
            }
        }
        if skin_nodes.contains(&usize::MAX) {
            return Err(gpu_error("skin has no mesh node"));
        }
        let mut layouts = std::collections::HashMap::new();
        let mut representatives = Vec::new();
        let mut skin_palettes = Vec::with_capacity(skin_nodes.len());
        for node in skin_nodes {
            let skin = asset
                .skin(node)
                .ok_or_else(|| gpu_error("missing skin layout"))?;
            let binds: Vec<_> = skin
                .inverse_bind
                .iter()
                .map(|matrix| matrix.to_cols_array().map(f32::to_bits))
                .collect();
            // visit_joint_palette depends only on the ordered joints and inverse binds.
            // Exact bits keep differing transforms separate, including hash collisions.
            let palette = layouts
                .entry((skin.joints.as_slice(), binds))
                .or_insert_with(|| {
                    representatives.push(node);
                    representatives.len() - 1
                });
            skin_palettes.push(*palette);
        }
        Ok(Rc::new(Self {
            asset,
            streams,
            skin_palettes,
            representatives,
            bytes,
        }))
    }

    pub(crate) fn weight_bytes(&self) -> usize {
        self.asset.weight_bytes()
    }

    fn palette_index(&self, node: usize) -> Option<usize> {
        self.asset
            .skin_index(node)
            .and_then(|skin| self.skin_palettes.get(skin).copied())
    }
}

pub(crate) fn pack_weights(weights: &[engine_assets::rig::VertexInfluences]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(std::mem::size_of_val(weights));
    for w in weights {
        bytes.extend_from_slice(bytemuck::bytes_of(&w.joints));
        bytes.extend_from_slice(bytemuck::bytes_of(&w.weights));
    }
    bytes
}
struct Palette {
    pending: Vec<[[f32; 4]; 4]>,
    buffer: Buffer,
    binding: wgpu::BindGroup,
}
pub(crate) struct Character {
    #[cfg(all(test, feature = "stress", feature = "headless"))]
    pub(crate) last_palette_bytes: usize,
    shared: Rc<SharedSkin>,
    accounts_for_shared: bool,
    palettes: Vec<Palette>,
    pub bounds: Vec<LocalAabb>,
    pending_bounds: Vec<LocalAabb>,
    pending_transforms: Vec<[[f32; 4]; 4]>,
}
impl Character {
    pub fn palette_index(&self, node: usize) -> Option<usize> {
        self.shared.palette_index(node)
    }
    pub fn binding(&self, index: usize) -> &wgpu::BindGroup {
        &self.palettes[index].binding
    }
    pub fn stream(&self, p: usize) -> &Buffer {
        self.shared.streams[p]
            .as_ref()
            .expect("skinned primitive stream")
    }
}

fn gpu_error(e: impl ToString) -> RenderError {
    RenderError::Gpu(e.to_string())
}

impl GpuAssets {
    pub(crate) fn add_character(
        &mut self,
        device: &Device,
        queue: &Queue,
        geometry: &GeometryPipeline,
        asset: Arc<AnimatedModel>,
    ) -> Result<usize, RenderError> {
        let pose = asset.sample_pose(None, 0.).map_err(gpu_error)?;
        let layout = geometry.skin_layout(device)?;
        let mut model = TexturedModel::from_asset(
            device,
            queue,
            geometry,
            asset.geometry(),
            &mut self.resources,
        )?;
        let mut streams = Vec::with_capacity(model.primitives.len());
        for p in 0..model.primitives.len() {
            let Some(weights) = asset.influences(p) else {
                streams.push(None);
                continue;
            };
            let size = weights
                .len()
                .checked_mul(24)
                .ok_or_else(|| gpu_error("skin vertex size overflow"))?;
            if size as u64 > device.limits().max_buffer_size {
                return Err(gpu_error("skin stream exceeds device limit"));
            }
            let bytes = pack_weights(weights);
            streams.push(Some(device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("Shared character weights"),
                    contents: &bytes,
                    usage: wgpu::BufferUsages::VERTEX,
                },
            )));
            model.gpu_bytes += size;
        }
        let shared = SharedSkin::new(asset, streams, model.gpu_bytes)?;
        install_actor(&mut model, shared, device, queue, layout, &pose)?;
        let actor = model.character.as_mut().unwrap();
        actor.accounts_for_shared = true;
        model.gpu_bytes += actor.shared.bytes;
        self.store_model(model)
    }
    pub(crate) fn instantiate_character(
        &mut self,
        device: &Device,
        queue: &Queue,
        geometry: &GeometryPipeline,
        source: usize,
        pose: &RigPose,
    ) -> Result<usize, RenderError> {
        let original = self
            .models
            .get(&source)
            .ok_or_else(|| gpu_error("unknown character"))?;
        let shared = original
            .character
            .as_ref()
            .map(|actor| &actor.shared)
            .or_else(|| self.character_templates.get(&source).map(|(_, skin)| skin))
            .ok_or_else(|| gpu_error("model has no rig"))?
            .clone();
        let mut model = TexturedModel {
            character: None,
            primitives: original.primitives.clone(),
            instances: original.instances.clone(),
            resources: original.resources,
            gpu_bytes: 0,
            layout: original.layout,
        };
        install_actor(
            &mut model,
            shared,
            device,
            queue,
            geometry.skin_layout(device)?,
            pose,
        )?;
        let owner = self.managed_actors.get(&source).copied().or_else(|| {
            self.character_templates
                .get(&source)
                .map(|(server, _)| (*server, source))
        });
        let actor = self.store_model(model)?;
        if let Some((server, template)) = owner {
            self.managed_actors.insert(actor, (server, template));
            self.resource_stats_cache.get_mut().remove(&server);
        }
        Ok(actor)
    }
    pub(crate) fn pose_character(
        &mut self,
        queue: &Queue,
        actor: usize,
        pose: &RigPose,
    ) -> Result<(), RenderError> {
        let model = self
            .models
            .get_mut(&actor)
            .ok_or_else(|| gpu_error("unknown character"))?;
        apply_pose(model, queue, pose)
    }
    pub(crate) fn remove_character(&mut self, actor: usize) -> bool {
        if self
            .models
            .get(&actor)
            .is_some_and(|m| m.character.is_some())
        {
            let removed = self.models.remove(&actor).unwrap().character.unwrap();
            if let Some((server, _)) = self.managed_actors.remove(&actor) {
                self.resource_stats_cache.get_mut().remove(&server);
            }
            // Count shared geometry exactly once, even if its first actor despawns.
            if removed.accounts_for_shared {
                for m in self.models.values_mut() {
                    if let Some(sibling) = &mut m.character
                        && Rc::ptr_eq(&sibling.shared, &removed.shared)
                    {
                        sibling.accounts_for_shared = true;
                        m.gpu_bytes += removed.shared.bytes;
                        break;
                    }
                }
            }
            true
        } else {
            false
        }
    }
}

fn install_actor(
    model: &mut TexturedModel,
    shared: Rc<SharedSkin>,
    device: &Device,
    queue: &Queue,
    layout: &wgpu::BindGroupLayout,
    pose: &RigPose,
) -> Result<(), RenderError> {
    if pose.layout_id() != model.layout {
        return Err(gpu_error("pose belongs to a different character"));
    }
    let palettes = shared
        .representatives
        .iter()
        .map(|&node| {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("Character joint transforms"),
                size: PALETTE_BYTES,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let binding = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Character pose"),
                layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                }],
            });
            Palette {
                buffer,
                binding,
                pending: Vec::with_capacity(shared.asset.skin(node).unwrap().joints.len()),
            }
        })
        .collect::<Vec<_>>();
    model.gpu_bytes = palettes.len() * PALETTE_BYTES as usize;
    model.character = Some(Character {
        #[cfg(all(test, feature = "stress", feature = "headless"))]
        last_palette_bytes: 0,
        accounts_for_shared: false,
        shared,
        palettes,
        bounds: Vec::with_capacity(model.instances.len()),
        pending_bounds: Vec::with_capacity(model.instances.len()),
        pending_transforms: Vec::with_capacity(model.instances.len()),
    });
    apply_pose(model, queue, pose)
}

fn apply_pose(model: &mut TexturedModel, queue: &Queue, pose: &RigPose) -> Result<(), RenderError> {
    let actor = model
        .character
        .as_mut()
        .ok_or_else(|| gpu_error("model has no rig"))?;
    if pose.layout_id() != model.layout {
        return Err(gpu_error("pose belongs to a different character"));
    }
    let shared = &actor.shared;
    for (palette, &node) in actor.palettes.iter_mut().zip(&shared.representatives) {
        palette.pending.clear();
        shared
            .asset
            .visit_joint_palette(pose, node, |m| palette.pending.push(m.to_cols_array_2d()))
            .map_err(gpu_error)?;
    }
    let bounds = &mut actor.pending_bounds;
    bounds.clear();
    let transforms = &mut actor.pending_transforms;
    transforms.clear();
    for instance in &model.instances {
        let local = model.primitives[instance.primitive].bounds;
        if let Some(id) = shared.palette_index(instance.node) {
            // Normalized nonnegative weights place every deformed vertex inside
            // the union box of the joint-transformed primitive bounds.
            let mut lo = DVec3::splat(f64::INFINITY);
            let mut hi = DVec3::splat(f64::NEG_INFINITY);
            for matrix in &actor.palettes[id].pending {
                let (center, radius) = local.world(Mat4::from_cols_array_2d(matrix));
                lo = lo.min(center - radius);
                hi = hi.max(center + radius);
            }
            let (min, max) = (lo.as_vec3(), hi.as_vec3());
            if !min.is_finite() || !max.is_finite() {
                return Err(gpu_error("skinned bounds overflow"));
            }
            bounds.push(LocalAabb {
                min: min.to_array(),
                max: max.to_array(),
            });
            transforms.push(Mat4::IDENTITY.to_cols_array_2d());
        } else {
            bounds.push(local);
            transforms.push(
                pose.node_world(instance.node)
                    .ok_or_else(|| gpu_error("missing rigid node transform"))?
                    .to_cols_array_2d(),
            );
        }
    }
    // Validate the complete pose before replacing either CPU or GPU state.
    #[cfg(all(test, feature = "stress", feature = "headless"))]
    {
        actor.last_palette_bytes = 0;
    }
    for palette in &actor.palettes {
        let data = bytemuck::cast_slice(&palette.pending);
        queue.write_buffer(&palette.buffer, 0, data);
        #[cfg(all(test, feature = "stress", feature = "headless"))]
        {
            actor.last_palette_bytes += data.len();
        }
    }
    for (instance, &matrix) in model.instances.iter_mut().zip(transforms.iter()) {
        instance.transform = matrix;
    }
    std::mem::swap(&mut actor.bounds, bounds);
    Ok(())
}

#[cfg(test)]
#[test]
fn palette_sharing_requires_matching_joint_order_and_inverse_bind_transforms() {
    use engine_assets::{AssetRoot, rig::load_animated_gltf};
    use serde_json::{Value, json};
    let dir = std::env::temp_dir().join(format!(
        "ube-palette-layouts-{}",
        engine_assets::AssetId::random().unwrap()
    ));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("skins.gltf");
    let root = AssetRoot::discover(Some(&dir)).unwrap();
    let mut doc: Value = serde_json::from_str(include_str!(
        "../../engine_assets/tests/fixtures/two-skins.gltf"
    ))
    .unwrap();
    for (joints, copy_binds, same) in [
        (json!([5, 4]), true, true),
        (json!([4, 5]), true, false),
        (json!([5, 4]), false, false),
    ] {
        doc["skins"][1]["joints"] = joints;
        if copy_binds {
            doc["skins"][1]["inverseBindMatrices"] = doc["skins"][0]["inverseBindMatrices"].clone();
        } else {
            doc["skins"][1]
                .as_object_mut()
                .unwrap()
                .remove("inverseBindMatrices");
        }
        std::fs::write(&path, serde_json::to_vec(&doc).unwrap()).unwrap();
        let model = load_animated_gltf(&root, "skins.gltf").unwrap();
        let a = model.geometry().graph.node_named("Mesh A").unwrap();
        let b = model.geometry().graph.node_named("Mesh B").unwrap();
        let shared = SharedSkin::new(Arc::new(model), Vec::new(), 0).unwrap();
        assert_eq!(
            shared.palette_index(a).unwrap() == shared.palette_index(b).unwrap(),
            same
        );
    }
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir(dir).unwrap();
}
