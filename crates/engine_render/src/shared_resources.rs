//! Owner-thread GPU cache. Weak entries never retain an otherwise unused resource.
use crate::{
    RenderError,
    model::{self, GpuMaterial, GpuTexture, MaterialToken},
    pipeline::GeometryPipeline,
};
use engine_assets::{MaterialData, SamplerSettings, TextureColorSpace, TextureData};
use std::{
    cell::Cell,
    collections::{HashMap, HashSet},
    num::NonZeroU64,
    rc::{Rc, Weak},
    sync::Arc,
};
use wgpu::{
    BufferDescriptor, BufferUsages, Device, Extent3d, Sampler, TextureDescriptor, TextureDimension,
    TextureUsages, TextureViewDescriptor,
};
const MAX_KEYS: usize = 16_384;
#[derive(Default)]
pub(crate) struct ResourcePool {
    images: HashMap<(usize, TextureColorSpace), Weak<GpuTexture>>,
    materials: HashMap<usize, Weak<GpuMaterial>>,
    tokens: HashMap<MaterialToken, Weak<GpuMaterial>>,
    samplers: HashMap<SamplerSettings, Weak<Sampler>>,
    next: u64,
}
fn room<K: std::hash::Hash + Eq, T>(map: &mut HashMap<K, Weak<T>>) -> Result<(), RenderError> {
    if map.len() >= MAX_KEYS {
        map.retain(|_, v| v.strong_count() > 0);
    }
    if map.len() >= MAX_KEYS {
        return Err(RenderError::Gpu(
            "shared GPU cache key limit exceeded".into(),
        ));
    }
    Ok(())
}
impl ResourcePool {
    #[cfg(feature = "resource-churn")]
    pub(crate) fn diagnostics(&self) -> ([usize; 4], [usize; 4]) {
        (
            [
                self.images.len(),
                self.materials.len(),
                self.tokens.len(),
                self.samplers.len(),
            ],
            [
                self.images.capacity(),
                self.materials.capacity(),
                self.tokens.capacity(),
                self.samplers.capacity(),
            ],
        )
    }
    #[cfg(feature = "resource-churn")]
    pub(crate) fn live_diagnostics(&self) -> [usize; 4] {
        [
            self.images
                .values()
                .filter(|v| v.strong_count() > 0)
                .count(),
            self.materials
                .values()
                .filter(|v| v.strong_count() > 0)
                .count(),
            self.tokens
                .values()
                .filter(|v| v.strong_count() > 0)
                .count(),
            self.samplers
                .values()
                .filter(|v| v.strong_count() > 0)
                .count(),
        ]
    }
    fn id(&mut self) -> Result<NonZeroU64, RenderError> {
        self.next = self
            .next
            .checked_add(1)
            .ok_or_else(|| RenderError::Gpu("GPU resource identity exhausted".into()))?;
        Ok(NonZeroU64::new(self.next).unwrap())
    }
    pub fn image(
        &mut self,
        device: &Device,
        data: &Arc<TextureData>,
        space: TextureColorSpace,
        allocate: bool,
    ) -> Result<Option<Rc<GpuTexture>>, RenderError> {
        let key = (Arc::as_ptr(data) as usize, space);
        if let Some(t) = self
            .images
            .get(&key)
            .and_then(Weak::upgrade)
            .filter(|t| !t.failed.get())
        {
            return Ok(Some(t));
        }
        if !allocate {
            return Ok(None);
        }
        room(&mut self.images)?;
        model::check_texture_size(
            "shared texture",
            data.width,
            data.height,
            device.limits().max_texture_dimension_2d,
        )?;
        let selected = crate::image_layout::layout(data, space, device);
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("Shared image resource"),
            size: Extent3d {
                width: data.width,
                height: data.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1 + data.mips.len() as u32,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: selected.format,
            usage: TextureUsages::TEXTURE_BINDING
                | TextureUsages::COPY_DST
                | TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&TextureViewDescriptor::default());
        let image = Rc::new(GpuTexture {
            compressed: selected.compressed,
            texture,
            view,
            id: self.id()?.get(),
            bytes: selected.bytes,
            uploaded: Cell::new(0),
            ready: Cell::new(false),
            failed: Cell::new(false),
            _cpu: Arc::downgrade(data),
        });
        self.images.insert(key, Rc::downgrade(&image));
        Ok(Some(image))
    }
    pub fn material(
        &mut self,
        device: &Device,
        geometry: &GeometryPipeline,
        data: &Arc<MaterialData>,
        textures: [Rc<GpuTexture>; engine_assets::MATERIAL_TEXTURE_SLOTS],
        allocate: bool,
    ) -> Result<Option<Rc<GpuMaterial>>, RenderError> {
        let key = Arc::as_ptr(data) as usize;
        if let Some(m) = self
            .materials
            .get(&key)
            .and_then(Weak::upgrade)
            .filter(|m| !m.failed.get())
        {
            return Ok(Some(m));
        }
        if !allocate {
            return Ok(None);
        }
        room(&mut self.materials)?;
        room(&mut self.tokens)?;
        let slots = data.gpu_textures();
        let mut samplers = Vec::with_capacity(slots.len());
        for (slot, _) in &slots {
            let sampler = if let Some(s) = self.samplers.get(&slot.sampler).and_then(Weak::upgrade)
            {
                s
            } else {
                room(&mut self.samplers)?;
                let s = Rc::new(model::sampler(device, slot.sampler));
                self.samplers.insert(slot.sampler, Rc::downgrade(&s));
                s
            };
            samplers.push(sampler);
        }
        let samplers: [Rc<Sampler>; engine_assets::MATERIAL_TEXTURE_SLOTS] =
            samplers.try_into().unwrap();
        let uniform = device.create_buffer(&BufferDescriptor {
            label: Some("Shared material resource"),
            size: engine_assets::MATERIAL_UNIFORM_BYTES as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let bind_group = geometry.create_material_bind_group(
            device,
            textures.each_ref().map(|t| &t.view),
            samplers.each_ref().map(Rc::as_ref),
            &uniform,
        );
        let material = Rc::new(GpuMaterial {
            required_uv_sets: data.required_uv_sets(),
            token: MaterialToken(self.id()?),
            bind_group,
            alpha_mode: data.alpha_mode,
            double_sided: data.double_sided,
            _textures: textures,
            _samplers: samplers,
            _uniform: uniform,
            uploaded: Cell::new(0),
            ready: Cell::new(false),
            failed: Cell::new(false),
            _cpu: Arc::downgrade(data),
        });
        self.tokens.insert(material.token, Rc::downgrade(&material));
        self.materials.insert(key, Rc::downgrade(&material));
        Ok(Some(material))
    }
    pub fn binding(&self, token: MaterialToken) -> Option<Rc<GpuMaterial>> {
        self.tokens
            .get(&token)?
            .upgrade()
            .filter(|m| m.ready.get() && !m.failed.get())
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct SharedResourceStats {
    pub images: usize,
    pub materials: usize,
    pub samplers: usize,
    pub logical_gpu_bytes: usize,
    pub maximum_image_owners: usize,
}
#[derive(Default)]
pub(crate) struct Footprint {
    images: HashSet<usize>,
    materials: HashSet<usize>,
    samplers: HashSet<usize>,
    pub stats: SharedResourceStats,
}
impl Footprint {
    pub fn image(&mut self, image: &Rc<GpuTexture>) {
        self.stats.maximum_image_owners =
            self.stats.maximum_image_owners.max(Rc::strong_count(image));
        if self.images.insert(Rc::as_ptr(image) as usize) {
            self.stats.images += 1;
            self.stats.logical_gpu_bytes += image.bytes;
        }
    }
    pub fn material(&mut self, material: &Rc<GpuMaterial>) {
        if self.materials.insert(Rc::as_ptr(material) as usize) {
            self.stats.materials += 1;
            self.stats.logical_gpu_bytes += engine_assets::MATERIAL_UNIFORM_BYTES;
            for t in &material._textures {
                self.image(t)
            }
            for s in &material._samplers {
                if self.samplers.insert(Rc::as_ptr(s) as usize) {
                    self.stats.samplers += 1;
                }
            }
        }
    }
    pub fn geometry(&mut self, primitives: &[model::ModelPrimitive]) {
        for p in primitives {
            self.stats.logical_gpu_bytes +=
                p.mesh.vertex_buffer.size() as usize + p.mesh.index_buffer.size() as usize;
            self.material(&p.material);
        }
    }
}
