//! Shared resources advance once globally; each asset credits writes versus already initialized bytes.
#[cfg(test)]
#[path = "bc_gpu_tests.rs"]
pub(crate) mod bc_gpu_tests;
#[cfg(test)]
#[path = "cooked_material_proof.rs"]
mod material_proof;
#[cfg(test)]
#[path = "mip_gpu_tests.rs"]
mod mip_gpu_tests;
#[cfg(test)]
#[path = "cooked_model_proof.rs"]
mod model_proof;
use crate::{
    RenderError,
    mesh::{Mesh, Vertex},
    model::{
        self, GpuMaterial, GpuTexture, MaterialUniform, ModelPrimitive, ModelResourceStats,
        TexturedModel,
    },
    pipeline::GeometryPipeline,
    shared_resources::{Footprint, ResourcePool},
};
use engine_assets::{
    MaterialAsset, MaterialData, StaticModel, TextureAsset, TextureColorSpace, TextureData,
    UploadAllowance,
};
use std::{collections::HashMap, rc::Rc, sync::Arc, time::Instant};
use wgpu::{
    BufferDescriptor, BufferUsages, Device, Extent3d, IndexFormat, Queue, TexelCopyBufferLayout,
    TexelCopyTextureInfo, TextureAspect,
};
const WRITE_CHUNK: usize = 64 * 1024;
#[derive(Clone, Copy)]
pub(crate) enum UploadKind {
    Model,
    Texture,
    Material,
}
#[derive(Default)]
pub(crate) struct Progress {
    pub bytes: usize,
    pub reused: usize,
}
pub(crate) struct ModelUpload {
    pub kind: UploadKind,
    rig: Option<Arc<engine_assets::rig::AnimatedModel>>,
    skin_streams: Vec<Option<wgpu::Buffer>>,
    primitives: Vec<ModelPrimitive>,
    instances: Vec<engine_assets::ModelInstance>,
    layout: u64,
    geometry_total: usize,
    image_data: Vec<(Arc<TextureData>, TextureColorSpace)>,
    image_indices: HashMap<(usize, TextureColorSpace), usize>,
    images: Vec<Rc<GpuTexture>>,
    material_data: Vec<Arc<MaterialData>>,
    material_lookup: HashMap<usize, usize>,
    material_indices: Vec<usize>,
    materials: Vec<Rc<GpuMaterial>>,
    image: usize,
    material: usize,
    primitive: usize,
    mesh_phase: u8,
    offset: usize,
    pub gpu_bytes: usize,
}
impl ModelUpload {
    fn empty(kind: UploadKind) -> Self {
        Self {
            kind,
            rig: None,
            skin_streams: Vec::new(),
            primitives: Vec::new(),
            instances: Vec::new(),
            layout: 0,
            geometry_total: 0,
            image_data: Vec::new(),
            image_indices: HashMap::new(),
            images: Vec::new(),
            material_data: Vec::new(),
            material_lookup: HashMap::new(),
            material_indices: Vec::new(),
            materials: Vec::new(),
            image: 0,
            material: 0,
            primitive: 0,
            mesh_phase: 0,
            offset: 0,
            gpu_bytes: 0,
        }
    }
    fn add_image(
        &mut self,
        image: Arc<TextureData>,
        space: TextureColorSpace,
        device: &Device,
    ) -> Result<(), RenderError> {
        image.validate().map_err(RenderError::Gpu)?;
        model::check_texture_size(
            "asset image",
            image.width,
            image.height,
            device.limits().max_texture_dimension_2d,
        )?;
        if (image.width as usize)
            .checked_mul(image.height as usize)
            .and_then(|n| n.checked_mul(4))
            != Some(image.rgba8.len())
        {
            return Err(RenderError::Gpu("invalid RGBA8 image data length".into()));
        }
        let key = (Arc::as_ptr(&image) as usize, space);
        if !self.image_indices.contains_key(&key) {
            self.image_indices.insert(key, self.image_data.len());
            self.image_data.push((image, space));
        }
        Ok(())
    }
    fn add_material(
        &mut self,
        material: Arc<MaterialData>,
        device: &Device,
    ) -> Result<usize, RenderError> {
        material.validate().map_err(RenderError::Gpu)?;
        let key = Arc::as_ptr(&material) as usize;
        if let Some(&i) = self.material_lookup.get(&key) {
            return Ok(i);
        }
        for (t, space) in material.gpu_textures() {
            self.add_image(t.image, space, device)?;
        }
        let i = self.material_data.len();
        self.material_lookup.insert(key, i);
        self.material_data.push(material);
        Ok(i)
    }
    pub fn new(asset: &StaticModel, device: &Device) -> Result<Self, RenderError> {
        if asset.meshes.is_empty()
            || asset
                .graph
                .instances()
                .iter()
                .any(|i| i.primitive >= asset.meshes.len())
        {
            return Err(RenderError::Gpu(
                "empty model or missing graph primitive".into(),
            ));
        }
        let mut upload = Self::empty(UploadKind::Model);
        upload.geometry_total = asset.meshes.len();
        upload.instances = asset.graph.instances().to_vec();
        upload.layout = asset.graph.layout_id();
        for mesh in &asset.meshes {
            if mesh.uv_sets & !3 != 0
                || (mesh.uv_sets & mesh.material.required_uv_sets())
                    != mesh.material.required_uv_sets()
                || mesh.vertices.is_empty()
                || mesh.indices.is_empty()
                || mesh.indices.len() > u32::MAX as usize
                || mesh
                    .indices
                    .iter()
                    .any(|&i| i as usize >= mesh.vertices.len())
                || mesh.vertices.iter().any(|v| {
                    !engine_assets::validate_tangent_frames(v)
                        || !v.color.iter().all(|c| (0.0..=1.0).contains(c))
                        || v.position
                            .iter()
                            .chain(&v.normal)
                            .chain(&v.tex_coord)
                            .chain(&v.tex_coord_1)
                            .chain(&v.tangent)
                            .chain(&v.tangent_1)
                            .any(|x| !x.is_finite())
                })
            {
                return Err(RenderError::Gpu(format!(
                    "invalid mesh data for {}",
                    mesh.name
                )));
            }
            for size in [
                mesh.vertices.len().checked_mul(size_of::<Vertex>()),
                mesh.indices.len().checked_mul(4),
            ] {
                if size.is_none_or(|n| n as u64 > device.limits().max_buffer_size) {
                    return Err(RenderError::Gpu(format!(
                        "mesh {} buffer exceeds device limits",
                        mesh.name
                    )));
                }
            }
            let material = upload.add_material(mesh.material.clone(), device)?;
            upload.material_indices.push(material);
        }
        Ok(upload)
    }
    pub fn character(
        asset: &Arc<engine_assets::rig::AnimatedModel>,
        device: &Device,
    ) -> Result<Self, RenderError> {
        let mut upload = Self::new(asset.geometry(), device)?;
        for i in 0..upload.geometry_total {
            if let Some(weights) = asset.influences(i)
                && std::mem::size_of_val(weights) as u64 > device.limits().max_buffer_size
            {
                return Err(RenderError::Gpu("skin stream exceeds device limit".into()));
            }
        }
        upload.rig = Some(asset.clone());
        Ok(upload)
    }

    pub fn take_skin(&mut self) -> Result<Option<Rc<crate::skinning::SharedSkin>>, RenderError> {
        self.rig
            .take()
            .map(|rig| {
                crate::skinning::SharedSkin::new(
                    rig,
                    std::mem::take(&mut self.skin_streams),
                    self.gpu_bytes,
                )
            })
            .transpose()
    }

    pub fn texture(asset: &TextureAsset, device: &Device) -> Result<Self, RenderError> {
        let mut upload = Self::empty(UploadKind::Texture);
        upload.add_image(asset.image.clone(), asset.color_space, device)?;
        Ok(upload)
    }
    pub fn material(asset: &MaterialAsset, device: &Device) -> Result<Self, RenderError> {
        let mut upload = Self::empty(UploadKind::Material);
        upload.add_material(asset.material.clone(), device)?;
        Ok(upload)
    }
    pub fn transfer_bytes(&self, asset: Option<&StaticModel>, device: &Device) -> usize {
        let geometry = asset.map_or(0, |m| {
            m.meshes
                .iter()
                .map(|p| p.vertices.len() * size_of::<Vertex>() + p.indices.len() * 4)
                .sum::<usize>()
        });
        geometry
            + self.rig.as_ref().map_or(0, |m| m.weight_bytes())
            + self.material_data.len() * engine_assets::MATERIAL_UNIFORM_BYTES
            + self
                .image_data
                .iter()
                .map(|(image, space)| crate::image_layout::layout(image, *space, device).bytes)
                .sum::<usize>()
    }
    pub fn complete(&self) -> bool {
        self.image == self.image_data.len()
            && self.material == self.material_data.len()
            && self.primitive == self.geometry_total
    }
    pub fn footprint(&self, f: &mut Footprint) {
        for i in &self.images {
            f.image(i)
        }
        for m in &self.materials {
            f.material(m)
        }
        f.geometry(&self.primitives);
        f.stats.logical_gpu_bytes += self
            .skin_streams
            .iter()
            .flatten()
            .map(|b| b.size() as usize)
            .sum::<usize>();
    }
    pub fn finish(self) -> TexturedModel {
        let mut f = Footprint::default();
        f.geometry(&self.primitives);
        let resources = ModelResourceStats {
            images: f.stats.images,
            samplers: f.stats.samplers,
            materials: f.stats.materials,
            primitives: self.primitives.len(),
        };
        TexturedModel {
            character: None,
            primitives: self.primitives,
            instances: self.instances,
            layout: self.layout,
            gpu_bytes: self.gpu_bytes,
            resources,
        }
    }
    pub fn finish_texture(mut self) -> Rc<GpuTexture> {
        self.images.remove(0)
    }
    pub fn finish_material(mut self) -> Rc<GpuMaterial> {
        self.materials.remove(0)
    }
    pub fn step(
        &mut self,
        device: &Device,
        queue: &Queue,
        geometry: &GeometryPipeline,
        asset: Option<&StaticModel>,
        pool: &mut ResourcePool,
        a: UploadAllowance,
    ) -> Result<Progress, RenderError> {
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut result = self.write(device, queue, geometry, asset, pool, a);
        if let Some(error) = pollster::block_on(scope.pop()) {
            result = Err(RenderError::Gpu(error.to_string()));
        }
        for image in &self.images {
            if !image.ready.get() {
                if result.is_err() {
                    image.failed.set(true)
                } else if image.uploaded.get() == image.bytes {
                    image.ready.set(true)
                }
            }
        }
        for material in &self.materials {
            if !material.ready.get() {
                if result.is_err() {
                    material.failed.set(true)
                } else if material.uploaded.get() == engine_assets::MATERIAL_UNIFORM_BYTES {
                    material.ready.set(true)
                }
            }
        }
        result
    }
    fn write(
        &mut self,
        device: &Device,
        queue: &Queue,
        geometry: &GeometryPipeline,
        asset: Option<&StaticModel>,
        pool: &mut ResourcePool,
        a: UploadAllowance,
    ) -> Result<Progress, RenderError> {
        let mut progress = Progress::default();
        while !self.complete() && Instant::now() < a.deadline {
            let available = a.bytes.saturating_sub(progress.bytes).min(WRITE_CHUNK) & !3;
            if self.image < self.image_data.len() {
                let (source, space) = &self.image_data[self.image];
                if self.images.len() == self.image {
                    let Some(image) = pool.image(device, source, *space, available >= 4)? else {
                        break;
                    };
                    self.gpu_bytes += image.bytes;
                    self.images.push(image);
                    continue;
                }
                let image = &self.images[self.image];
                if image.failed.get() {
                    return Err(RenderError::Gpu("shared image upload failed".into()));
                }
                let done = image.uploaded.get();
                if done < self.offset {
                    return Err(RenderError::Gpu(
                        "shared image upload cursor regressed".into(),
                    ));
                }
                progress.reused += done - self.offset;
                self.offset = done;
                if done == image.bytes {
                    self.offset = 0;
                    self.image += 1;
                    continue;
                }
                if available < 4 {
                    break;
                }
                let block_bytes = image.texture.format().block_copy_size(None).unwrap() as usize;
                if available < block_bytes {
                    break;
                }
                let mut local = done;
                let mut level = 0;
                let (w, h, data) = loop {
                    let data = crate::image_layout::level(source, *space, level, image.compressed)
                        .ok_or_else(|| {
                            RenderError::Gpu("image mip cursor exceeds payload".into())
                        })?;
                    if local < data.2.len() {
                        break data;
                    }
                    local -= data.2.len();
                    level += 1;
                };
                let block_extent = if image.compressed { 4 } else { 1 };
                let (width, height, x, y, bytes) = image_region(
                    w,
                    h,
                    local,
                    available.min(data.len() - local),
                    block_extent,
                    block_bytes,
                )?;
                queue.write_texture(
                    TexelCopyTextureInfo {
                        texture: &image.texture,
                        mip_level: level as u32,
                        origin: wgpu::Origin3d { x, y, z: 0 },
                        aspect: TextureAspect::All,
                    },
                    &data[local..local + bytes],
                    TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(width / block_extent * block_bytes as u32),
                        rows_per_image: Some(height / block_extent),
                    },
                    Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                );
                image.uploaded.set(done + bytes);
                self.offset += bytes;
                progress.bytes += bytes;
            } else if self.material < self.material_data.len() {
                let source = &self.material_data[self.material];
                if self.materials.len() == self.material {
                    let slots = source.gpu_textures();
                    let textures = slots.each_ref().map(|(s, space)| {
                        self.images[self.image_indices[&(Arc::as_ptr(&s.image) as usize, *space)]]
                            .clone()
                    });
                    let Some(material) =
                        pool.material(device, geometry, source, textures, available >= 4)?
                    else {
                        break;
                    };
                    self.gpu_bytes += engine_assets::MATERIAL_UNIFORM_BYTES;
                    self.materials.push(material);
                    continue;
                }
                let material = &self.materials[self.material];
                if material.failed.get() {
                    return Err(RenderError::Gpu("shared material upload failed".into()));
                }
                let done = material.uploaded.get();
                if done < self.offset {
                    return Err(RenderError::Gpu(
                        "shared material upload cursor regressed".into(),
                    ));
                }
                progress.reused += done - self.offset;
                self.offset = done;
                if done == engine_assets::MATERIAL_UNIFORM_BYTES {
                    self.offset = 0;
                    self.material += 1;
                    continue;
                }
                if available < 4 {
                    break;
                }
                let uniform = MaterialUniform::from(source.as_ref());
                let data = bytemuck::bytes_of(&uniform);
                let bytes = available.min(data.len() - done);
                queue.write_buffer(&material._uniform, done as u64, &data[done..done + bytes]);
                material.uploaded.set(done + bytes);
                self.offset += bytes;
                progress.bytes += bytes;
            } else {
                if available < 4 {
                    break;
                }
                let weights = self.rig.as_ref().and_then(|r| r.influences(self.primitive));
                let mesh = &asset
                    .ok_or_else(|| {
                        RenderError::Gpu("model upload missing geometry payload".into())
                    })?
                    .meshes[self.primitive];
                if self.primitives.len() == self.primitive {
                    let vb = mesh.vertices.len() * size_of::<Vertex>();
                    let ib = mesh.indices.len() * 4;
                    let vertex_buffer = device.create_buffer(&BufferDescriptor {
                        label: Some("Streaming vertex buffer"),
                        size: vb as u64,
                        usage: BufferUsages::VERTEX
                            | BufferUsages::COPY_DST
                            | BufferUsages::COPY_SRC,
                        mapped_at_creation: false,
                    });
                    let index_buffer = device.create_buffer(&BufferDescriptor {
                        label: Some("Streaming index buffer"),
                        size: ib as u64,
                        usage: BufferUsages::INDEX
                            | BufferUsages::COPY_DST
                            | BufferUsages::COPY_SRC,
                        mapped_at_creation: false,
                    });
                    let bounds = crate::culling::LocalAabb::from_vertices(&mesh.vertices)
                        .ok_or_else(|| RenderError::Gpu("invalid primitive bounds".into()))?;
                    self.primitives.push(ModelPrimitive {
                        uv_sets: mesh.uv_sets,
                        mesh: Mesh {
                            vertex_buffer,
                            index_buffer,
                            index_count: mesh.indices.len() as u32,
                            index_format: IndexFormat::Uint32,
                        },
                        material: self.materials[self.material_indices[self.primitive]].clone(),
                        center: bounds.center().as_vec3().to_array(),
                        bounds,
                    });
                    self.gpu_bytes += vb + ib;
                    if self.rig.is_some() {
                        self.skin_streams.push(weights.map(|w| {
                            let size = std::mem::size_of_val(w);
                            self.gpu_bytes += size;
                            device.create_buffer(&BufferDescriptor {
                                label: Some("Streaming skin weights"),
                                size: size as u64,
                                usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
                                mapped_at_creation: false,
                            })
                        }));
                    }
                    continue;
                }
                let primitive = &self.primitives[self.primitive];
                let length = if self.mesh_phase == 0 {
                    mesh.vertices.len() * size_of::<Vertex>()
                } else if self.mesh_phase == 1 {
                    mesh.indices.len() * 4
                } else {
                    std::mem::size_of_val(weights.expect("skin upload phase"))
                };
                let bytes = available.min(length - self.offset);
                if self.mesh_phase == 0 {
                    let start = self.offset / size_of::<Vertex>();
                    let end = (self.offset + bytes).div_ceil(size_of::<Vertex>());
                    let packed: Vec<_> = mesh.vertices[start..end]
                        .iter()
                        .copied()
                        .map(Vertex::from)
                        .collect();
                    let data: &[u8] = bytemuck::cast_slice(&packed);
                    let first = self.offset % size_of::<Vertex>();
                    queue.write_buffer(
                        &primitive.mesh.vertex_buffer,
                        self.offset as u64,
                        &data[first..first + bytes],
                    );
                } else if self.mesh_phase == 1 {
                    let data: &[u8] = bytemuck::cast_slice(&mesh.indices);
                    queue.write_buffer(
                        &primitive.mesh.index_buffer,
                        self.offset as u64,
                        &data[self.offset..self.offset + bytes],
                    );
                } else {
                    let weights = weights.expect("skin upload phase");
                    let stride = size_of::<engine_assets::rig::VertexInfluences>();
                    let end = (self.offset + bytes).div_ceil(stride);
                    let packed = crate::skinning::pack_weights(&weights[self.offset / stride..end]);
                    let first = self.offset % stride;
                    queue.write_buffer(
                        self.skin_streams[self.primitive].as_ref().unwrap(),
                        self.offset as u64,
                        &packed[first..first + bytes],
                    );
                }
                self.offset += bytes;
                progress.bytes += bytes;
                if self.offset == length {
                    self.offset = 0;
                    self.mesh_phase += 1;
                    if self.mesh_phase == if weights.is_some() { 3 } else { 2 } {
                        self.mesh_phase = 0;
                        self.primitive += 1;
                    }
                }
            }
        }
        Ok(progress)
    }
}
#[cfg(test)]
fn texture_region(
    width: u32,
    height: u32,
    offset: usize,
    budget: usize,
) -> Result<(u32, u32, u32, u32, usize), RenderError> {
    image_region(width, height, offset, budget, 1, 4)
}
fn image_region(
    width: u32,
    height: u32,
    offset: usize,
    budget: usize,
    extent: u32,
    block: usize,
) -> Result<(u32, u32, u32, u32, usize), RenderError> {
    let w = width.div_ceil(extent) as usize;
    let h = height.div_ceil(extent) as usize;
    let pixel = offset / block;
    let x = pixel % w;
    let y = pixel / w;
    let pixels = budget / block;
    if !offset.is_multiple_of(block) || pixels == 0 || y >= h {
        return Err(RenderError::Gpu(
            "invalid incremental image block cursor/budget".into(),
        ));
    }
    let (columns, rows) = if x == 0 && pixels >= w {
        (w, (pixels / w).min(h - y))
    } else {
        (pixels.min(w - x), 1)
    };
    Ok((
        columns as u32 * extent,
        rows as u32 * extent,
        x as u32 * extent,
        y as u32 * extent,
        columns * rows * block,
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compressed_regions_obey_block_budgets_and_include_physical_mip_tails() {
        for block in [8, 16] {
            for (w, h) in [(8u32, 8u32), (4, 4), (2, 2), (1, 1)] {
                let n = w.div_ceil(4) as usize * h.div_ceil(4) as usize * block;
                let mut offset = 0;
                while offset < n {
                    let (cw, ch, x, y, bytes) =
                        image_region(w, h, offset, block, 4, block).unwrap();
                    assert!(
                        cw.is_multiple_of(4)
                            && ch.is_multiple_of(4)
                            && x + cw <= w.next_multiple_of(4)
                            && y + ch <= h.next_multiple_of(4)
                    );
                    assert_eq!(bytes, block);
                    offset += bytes;
                }
                assert_eq!(offset, n);
                assert!(image_region(w, h, 0, block - 1, 4, block).is_err());
            }
        }
    }
    #[test]
    fn odd_texture_widths_and_tiny_aligned_chunks_cover_every_pixel_once() {
        for width in [1, 3, 257] {
            for budget in [4, 12, 100, 4096] {
                let mut offset = 0;
                let length = width as usize * 7 * 4;
                while offset < length {
                    let (w, h, x, y, n) =
                        texture_region(width, 7, offset, budget.min(length - offset)).unwrap();
                    assert!(w > 0 && h > 0 && x + w <= width && y + h <= 7 && n <= budget);
                    offset += n;
                }
                assert_eq!(offset, length);
            }
        }
    }
}
