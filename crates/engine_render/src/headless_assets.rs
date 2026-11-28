//! Diagnostic host for the exact production GPU owner. No surface/window/input/audio device.
#[cfg(all(test, feature = "stress"))]
#[path = "character_crowd_tests.rs"]
mod character_crowd_tests;
#[cfg(test)]
#[path = "character_gpu_tests.rs"]
mod character_gpu_tests;
#[cfg(test)]
#[path = "color_pipeline_tests.rs"]
mod color_pipeline_tests;
use crate::{
    Camera, FrameDrawLimits, RenderItem,
    gpu_assets::{GpuAssets, GpuUploader},
    gpu_failure::GpuFailure,
    pipeline::GeometryPipeline,
};
#[cfg(feature = "resource-churn")]
use crate::{capture::Target, frame_draws};
use engine_assets::{
    AssetKey, AssetPayload, AssetUploader, ResidentAsset, UploadAllowance, UploadStep,
};
use std::{rc::Rc, time::Duration};
#[cfg(feature = "resource-churn")]
#[derive(Clone, Debug)]
pub struct GpuOwnerStats {
    pub total_models: usize,
    pub pool_live: [usize; 4],
    pub managed_models: usize,
    pub managed_textures: usize,
    pub managed_materials: usize,
    pub uploads: usize,
    pub logical_gpu_bytes: usize,
    pub pool_keys: [usize; 4],
    pub pool_capacities: [usize; 4],
    pub statistics_entries: usize,
}
pub struct HeadlessAssetHost {
    adapter_info: wgpu::AdapterInfo,
    dedicated_video_memory_bytes: Option<u64>,
    format: wgpu::TextureFormat,
    limits: FrameDrawLimits,
    _instance: wgpu::Instance,
    device: wgpu::Device,
    queue: wgpu::Queue,
    geometry: GeometryPipeline,
    supports_msaa4: bool,
    tone_mapper: crate::tone_map::ToneMapper,
    state: GpuAssets,
    fallback: Rc<crate::model::GpuMaterial>,
    #[cfg(feature = "resource-churn")]
    target: Target,
    #[cfg(feature = "resource-churn")]
    frame: frame_draws::FrameDraws,
    scene_frame: crate::capture::SceneFrameBuffer,
    failure: GpuFailure,
}
impl HeadlessAssetHost {
    pub fn set_scene_lighting(&mut self, lighting: &crate::SceneLighting) {
        self.geometry.lighting.upload(&self.queue, lighting);
    }
    /// Upload a character in its bind pose. Submit the returned model index with a RenderItem.
    pub fn add_character(
        &mut self,
        asset: std::sync::Arc<engine_assets::rig::AnimatedModel>,
    ) -> Result<usize, crate::RenderError> {
        self.state
            .add_character(&self.device, &self.queue, &self.geometry, asset)
    }
    /// Create a separately posed actor sharing the original geometry, textures and joint weights.
    pub fn instantiate_character(
        &mut self,
        source: usize,
        pose: &engine_assets::rig::RigPose,
    ) -> Result<usize, crate::RenderError> {
        self.state
            .instantiate_character(&self.device, &self.queue, &self.geometry, source, pose)
    }
    pub fn pose_character(
        &mut self,
        actor: usize,
        pose: &engine_assets::rig::RigPose,
    ) -> Result<(), crate::RenderError> {
        self.state.pose_character(&self.queue, actor, pose)
    }
    pub fn remove_character(&mut self, actor: usize) -> bool {
        self.state.remove_character(actor)
    }

    pub fn new() -> Result<Self, String> {
        Self::with_format(
            wgpu::TextureFormat::Rgba8Unorm,
            Default::default(),
            1024 * 1024,
            Default::default(),
        )
    }
    pub fn new_for_screenshots() -> Result<Self, String> {
        Self::with_format(
            wgpu::TextureFormat::Bgra8UnormSrgb,
            Default::default(),
            1024 * 1024,
            Default::default(),
        )
    }
    pub fn with_frame_limits(limits: FrameDrawLimits) -> Result<Self, String> {
        Self::with_render_settings(limits, Default::default())
    }
    pub fn with_render_settings(
        limits: FrameDrawLimits,
        settings: engine_core::RenderSettings,
    ) -> Result<Self, String> {
        limits.validate().map_err(|e| e.to_string())?;
        Self::with_format(
            wgpu::TextureFormat::Bgra8UnormSrgb,
            limits,
            limits.uniform_bytes,
            settings,
        )
    }
    fn with_format(
        format: wgpu::TextureFormat,
        limits: FrameDrawLimits,
        uniform_bytes: u64,
        settings: engine_core::RenderSettings,
    ) -> Result<Self, String> {
        settings.validate().map_err(|e| e.to_string())?;
        let limits = limits
            .per_view(settings.shadow_map_count())
            .map_err(|e| e.to_string())?;
        let uniform_bytes = uniform_bytes / (1 + settings.shadow_map_count() as u64);
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::DX12;
        let instance = wgpu::Instance::new(desc);
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .map_err(|e| e.to_string())?;
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default()))
            .map_err(|e| e.to_string())?;
        let failure = GpuFailure::install(&device);
        let supports_msaa4 = crate::tone_map::supports_msaa4(&adapter);
        let mode = crate::tone_map::effective_aa(settings.anti_aliasing, supports_msaa4);
        let mut geometry = GeometryPipeline::with_shadows(
            &device,
            crate::tone_map::SCENE_FORMAT,
            4,
            uniform_bytes,
            settings,
            mode.sample_count(),
        )
        .map_err(|e| e.to_string())?;
        geometry.diffuse_bands = settings.diffuse_bands;
        let mut state = GpuAssets::default();
        let source = engine_assets::StaticModel::placeholder();
        let model = crate::model::TexturedModel::from_asset(
            &device,
            &queue,
            &geometry,
            &source,
            &mut state.resources,
        )
        .map_err(|e| e.to_string())?;
        let fallback = model
            .primitives
            .first()
            .ok_or("placeholder model has no primitive")?
            .material
            .clone();
        state.store_model(model).map_err(|e| e.to_string())?;
        let tone_mapper =
            crate::tone_map::ToneMapper::new(&device, format, settings.exposure_ev, mode);
        #[cfg(feature = "resource-churn")]
        let target = Target::with_format(&device, 128, 128, format, &tone_mapper)?;
        let dedicated_video_memory_bytes = crate::dedicated_video_memory(&adapter);
        Ok(Self {
            adapter_info: adapter.get_info(),
            dedicated_video_memory_bytes,
            format,
            limits,
            _instance: instance,
            device,
            queue,
            geometry,
            supports_msaa4,
            tone_mapper,
            state,
            fallback,
            #[cfg(feature = "resource-churn")]
            target,
            #[cfg(feature = "resource-churn")]
            frame: Default::default(),
            failure,
            scene_frame: Default::default(),
        })
    }
    pub fn adapter_name(&self) -> &str {
        &self.adapter_info.name
    }
    /// Dedicated adapter memory reported by DXGI. Integrated adapters can report zero.
    pub fn dedicated_video_memory_bytes(&self) -> Option<u64> {
        self.dedicated_video_memory_bytes
    }
    pub fn anti_aliasing(&self) -> engine_core::AntiAliasing {
        self.tone_mapper.mode
    }
    pub fn set_anti_aliasing(
        &mut self,
        request: engine_core::AntiAliasing,
    ) -> Result<engine_core::AntiAliasing, String> {
        let mode = crate::tone_map::effective_aa(request, self.supports_msaa4);
        if mode != self.tone_mapper.mode {
            let mapper = crate::tone_map::ToneMapper::new(
                &self.device,
                self.format,
                self.geometry.shadow.settings.exposure_ev,
                mode,
            );
            #[cfg(feature = "resource-churn")]
            {
                let (w, h) = self.target.dimensions();
                self.target = Target::with_format(&self.device, w, h, self.format, &mapper)?;
            }
            self.geometry.set_samples(&self.device, mode.sample_count());
            self.tone_mapper = mapper;
            self.scene_frame = Default::default();
        }
        self.geometry.shadow.settings.anti_aliasing = request;
        Ok(mode)
    }
    fn uploader(&mut self) -> GpuUploader<'_> {
        GpuUploader {
            state: &mut self.state,
            device: &self.device,
            queue: &self.queue,
            geometry: &self.geometry,
        }
    }
    pub fn has_upload(&self, key: AssetKey) -> bool {
        self.state.uploads.contains_key(&key)
    }
    pub fn material_binding(&self, key: AssetKey) -> Option<crate::MaterialToken> {
        self.state.managed_materials.get(&key).map(|m| m.token)
    }
    #[cfg(feature = "resource-churn")]
    pub fn stats(&self, server: u64) -> GpuOwnerStats {
        let (pool_keys, pool_capacities) = self.state.resources.diagnostics();
        GpuOwnerStats {
            total_models: self.state.models.len(),
            pool_live: self.state.resources.live_diagnostics(),
            managed_models: self.state.managed.len(),
            managed_textures: self.state.managed_textures.len(),
            managed_materials: self.state.managed_materials.len(),
            uploads: self.state.uploads.len(),
            logical_gpu_bytes: self.state.managed_resource_stats(server).logical_gpu_bytes,
            pool_keys,
            pool_capacities,
            statistics_entries: self.state.resource_stats_cache.borrow().len(),
        }
    }
    #[cfg(feature = "resource-churn")]
    pub fn snapshot(&mut self, items: &[RenderItem<'_>]) -> Result<GpuSnapshot, String> {
        let camera = Camera::new([0., 0., 4.], [0., 0., 0.]).with_settings(
            engine_core::ValidatedCameraConfig::try_from(engine_core::CameraConfig {
                vertical_fov_degrees: 60.,
                ..Default::default()
            })
            .map_err(|e| e.to_string())?,
        );
        let pixels = self.capture(items, &camera, 128, 128, true)?;
        Ok(GpuSnapshot {
            checksum: engine_assets::cook_cache::content_hash(&pixels),
            left: pixels[(64 * 128 + 52) * 4..(64 * 128 + 52) * 4 + 4]
                .try_into()
                .unwrap(),
            right: pixels[(64 * 128 + 76) * 4..(64 * 128 + 76) * 4 + 4]
                .try_into()
                .unwrap(),
        })
    }
    /// Production offscreen pixels, with bounded dimensions; false selects the
    /// individual, uncull reference path used to validate batching and culling.
    #[cfg(feature = "resource-churn")]
    pub fn capture(
        &mut self,
        items: &[RenderItem<'_>],
        camera: &Camera,
        width: u32,
        height: u32,
        batched: bool,
    ) -> Result<Vec<u8>, String> {
        if width == 0
            || height == 0
            || width > 4096
            || height > 4096
            || width.max(height) > self.device.limits().max_texture_dimension_2d
        {
            return Err("native capture dimensions must be 1..4096 and fit the device".into());
        }
        if self.target.dimensions() != (width, height) {
            self.target =
                Target::with_format(&self.device, width, height, self.format, &self.tone_mapper)?;
        }
        let aspect = width as f32 / height as f32;
        let resources = frame_draws::FrameResources {
            models: &self.state.models,
            resources: &self.state.resources,
            fallback: &self.fallback,
        };
        let limit = FrameDrawLimits::default().record_limit(
            self.geometry.object_stride(),
            self.device.limits().max_buffer_size,
        );
        frame_draws::prepare(
            &mut self.frame,
            crate::RenderItems::Plain(items),
            &resources,
            camera,
            aspect,
            limit,
            batched,
        );
        if self.frame.stats.truncated
            || !self
                .geometry
                .ensure_capacity(&self.device, self.frame.draws.len())
            || !self
                .geometry
                .update_camera(&self.queue, camera, aspect, &self.frame.draws)
        {
            return Err("headless frame admission failed".into());
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Native asset scene draw"),
                color_attachments: &[Some(self.target.scene_color.attachment(wgpu::Color::BLACK))],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.target.depth.view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            let (calls, triangles) =
                self.frame
                    .encode(&mut pass, &self.geometry, &resources, batched);
            self.frame.stats.draw_calls = calls;
            self.frame.stats.triangles = triangles;
            self.frame.stats.camera_writes = 1;
            self.frame.stats.instance_upload_bytes =
                self.frame.draws.len() * self.geometry.object_stride() as usize;
        }
        self.target
            .scene_color
            .resolve(&mut encoder, &self.target.view, None);
        self.queue.submit([encoder.finish()]);
        self.wait()?;
        let pixels = self.target.pixels(&self.device, &self.queue)?;
        Ok(pixels)
    }
    #[cfg(feature = "resource-churn")]
    pub fn frame_stats(&self) -> crate::FrameDrawStats {
        self.frame.stats
    }
    pub fn capture_scene(
        &mut self,
        camera: &Camera,
        items: &[RenderItem<'_>],
        width: u32,
        height: u32,
        clear: [f64; 4],
    ) -> Result<crate::CapturedFrame, String> {
        self.capture_scene_with_lines(camera, items, width, height, clear, &[])
    }
    pub fn capture_scene_with_lines(
        &mut self,
        camera: &Camera,
        items: &[RenderItem<'_>],
        width: u32,
        height: u32,
        clear: [f64; 4],
        lines: &[crate::DebugLine],
    ) -> Result<crate::CapturedFrame, String> {
        self.capture_items(
            camera,
            crate::RenderItems::Plain(items),
            width,
            height,
            clear,
            lines,
        )
    }
    pub fn capture_items(
        &mut self,
        camera: &Camera,
        items: crate::RenderItems<'_>,
        width: u32,
        height: u32,
        clear: [f64; 4],
        lines: &[crate::DebugLine],
    ) -> Result<crate::CapturedFrame, String> {
        crate::capture::draw_with_lines(
            crate::capture::Context {
                device: &self.device,
                queue: &self.queue,
                geometry: &mut self.geometry,
                assets: &self.state,
                fallback: &self.fallback,
                failure: &self.failure,
                limits: self.limits,
                format: self.format,
                tone_mapper: &self.tone_mapper,
            },
            crate::capture::Request {
                items,
                camera,
                width,
                height,
                clear,
            },
            lines,
        )
    }
    /// Render offscreen and resolve the same physical-pixel selection as the inspector.
    pub fn pick_item(
        &mut self,
        camera: &Camera,
        items: crate::RenderItems<'_>,
        size: [u32; 2],
        pixel: [u32; 2],
    ) -> Result<Option<usize>, String> {
        self.render_items(camera, items, size[0], size[1], [0., 0., 0., 1.])?;
        crate::picking::pick(
            &self.device,
            &self.queue,
            &self.geometry,
            &crate::frame_draws::FrameResources {
                models: &self.state.models,
                resources: &self.state.resources,
                fallback: &self.fallback,
            },
            &self.scene_frame.draws,
            size,
            pixel,
        )
    }
    pub fn render_items(
        &mut self,
        camera: &Camera,
        items: crate::RenderItems<'_>,
        width: u32,
        height: u32,
        clear: [f64; 4],
    ) -> Result<crate::SceneFrameStats, String> {
        self.scene_frame.render(
            crate::capture::Context {
                device: &self.device,
                queue: &self.queue,
                geometry: &mut self.geometry,
                assets: &self.state,
                fallback: &self.fallback,
                failure: &self.failure,
                limits: self.limits,
                format: self.format,
                tone_mapper: &self.tone_mapper,
            },
            crate::capture::Request {
                items,
                camera,
                width,
                height,
                clear,
            },
        )
    }
    pub fn wait(&self) -> Result<(), String> {
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(15)),
            })
            .map_err(|e| e.to_string())?;
        if let Some(e) = self.failure.message() {
            return Err(e);
        }
        Ok(())
    }
}
impl AssetUploader for HeadlessAssetHost {
    fn transfer_bytes(&mut self, k: AssetKey, p: &AssetPayload) -> Result<usize, String> {
        self.uploader().transfer_bytes(k, p)
    }
    fn step(
        &mut self,
        k: AssetKey,
        p: &AssetPayload,
        a: UploadAllowance,
    ) -> Result<UploadStep, String> {
        self.uploader().step(k, p, a)
    }
    fn discard(&mut self, k: AssetKey, r: Option<ResidentAsset>) {
        self.uploader().discard(k, r)
    }
    fn supports_reuse(&self) -> bool {
        true
    }
    fn promote(&mut self, c: AssetKey, n: AssetKey, p: Option<ResidentAsset>) -> AssetKey {
        self.uploader().promote(c, n, p)
    }
    fn managed_gpu_bytes(&self, s: u64) -> Option<usize> {
        Some(self.state.managed_resource_stats(s).logical_gpu_bytes)
    }
}

#[cfg(feature = "resource-churn")]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuSnapshot {
    pub checksum: String,
    pub left: [u8; 4],
    pub right: [u8; 4],
}
