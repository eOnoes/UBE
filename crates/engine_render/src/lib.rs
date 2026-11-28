mod capture;
mod debug_lines;
mod tone_map;
pub use capture::{CapturedFrame, SceneFrameStats};
pub use debug_lines::{DebugLine, MAX_DEBUG_LINES};
pub use engine_core::AntiAliasing;
#[cfg(feature = "headless")]
mod headless_assets;
#[cfg(feature = "headless")]
pub use headless_assets::HeadlessAssetHost;
#[cfg(feature = "resource-churn")]
pub use headless_assets::{GpuOwnerStats, GpuSnapshot};
mod gpu_assets;
#[cfg(feature = "stress")]
mod stress;
#[cfg(feature = "stress")]
pub use stress::{StressConfig, run_stress};
mod culling;
mod image_layout;
mod shared_resources;
pub use model::MaterialToken;
pub use shared_resources::SharedResourceStats;
use std::rc::Rc;
mod frame_draws;
mod picking;
mod skinning;
pub use frame_draws::{DrawMemory, FrameDrawLimitError, FrameDrawLimits, FrameDrawStats};
use std::collections::HashMap;
mod camera;
mod lighting;
pub use lighting::{MAX_LOCAL_LIGHTS, SceneLighting};
mod presentation;
use engine_core::{PresentationStatus, RenderSettings, SettingsError};
mod debug_overlay;
mod depth;
pub use pipeline::sun_shadow::ShadowStats;
pub type SunShadowStats = ShadowStats;
mod gpu_failure;
mod mesh;
mod model;
mod upload;
use engine_assets::{
    AssetKey, AssetPayload, AssetUploader, ResidentAsset, UploadAllowance, UploadStep,
};
mod pipeline;
mod render_profile;
pub use render_profile::GpuPassSample;

pub use camera::Camera;

use debug_overlay::DebugOverlay;
use depth::DepthTexture;
use engine_assets::StaticModel;
use engine_platform::{NativeWindow, WindowSize};
use model::TexturedModel;
use pipeline::GeometryPipeline;
use thiserror::Error;
use tracing::{info, warn};
use wgpu::{
    Backends, Color, CommandEncoderDescriptor, CurrentSurfaceTexture, Device, DeviceDescriptor,
    Instance, InstanceDescriptor, LoadOp, Operations, PowerPreference, Queue,
    RenderPassDepthStencilAttachment, RenderPassDescriptor, RequestAdapterOptions, StoreOp,
    Surface, SurfaceConfiguration, TextureViewDescriptor,
};

/// A failure to initialize or execute the renderer.
#[derive(Debug, Error)]
pub enum RenderError {
    #[error("{0}")]
    FrameDrawLimits(#[from] FrameDrawLimitError),
    #[error("{0}")]
    Settings(#[from] SettingsError),
    #[error("surface size {width}x{height} exceeds device limit {limit}")]
    SurfaceSize { width: u32, height: u32, limit: u32 },
    #[error("failed to create the graphics surface: {0}")]
    SurfaceCreation(String),
    #[error("failed to select a DirectX 12 adapter: {0}")]
    Adapter(String),
    #[error("failed to create the graphics device: {0}")]
    Device(String),
    #[error("the selected adapter cannot present to the application window")]
    UnsupportedSurface,
    #[error("surface acquisition failed validation")]
    SurfaceValidation,
    #[error("scene selection unavailable: {0}")]
    Selection(String),
    #[error("GPU operation failed: {0}")]
    Gpu(String),
    #[error("TextureTooLarge: mesh {mesh} texture {width}x{height} exceeds device limit {limit}")]
    TextureTooLarge {
        mesh: String,
        width: u32,
        height: u32,
        limit: u32,
    },
}

/// Read the device actually selected for rendering, including on multi-GPU PCs.
#[cfg(windows)]
fn dedicated_video_memory(adapter: &wgpu::Adapter) -> Option<u64> {
    // SAFETY: the HAL guard keeps the adapter alive for this read-only query.
    unsafe {
        adapter
            .as_hal::<wgpu::hal::api::Dx12>()
            .and_then(|native| native.as_raw().GetDesc1().ok())
            .map(|desc| desc.DedicatedVideoMemory as u64)
    }
}

#[cfg(not(windows))]
fn dedicated_video_memory(_adapter: &wgpu::Adapter) -> Option<u64> {
    None
}

fn validate_surface_size(size: WindowSize, limit: u32) -> Result<(), RenderError> {
    if size.width > limit || size.height > limit {
        return Err(RenderError::SurfaceSize {
            width: size.width,
            height: size.height,
            limit,
        });
    }
    Ok(())
}

/// Owns the GPU device, presentation surface, model resources, and frame execution.
pub struct Renderer {
    _instance: Instance,
    window: NativeWindow,
    surface: Surface<'static>,
    device: Device,
    queue: Queue,
    config: SurfaceConfiguration,
    settings: RenderSettings,
    presentation: PresentationStatus,
    present_modes: Vec<wgpu::PresentMode>,
    minimized: bool,
    depth: DepthTexture,
    scene_color: tone_map::SceneColor,
    supports_msaa4: bool,
    tone_mapper: tone_map::ToneMapper,
    geometry: GeometryPipeline,
    gpu_assets: gpu_assets::GpuAssets,
    fallback_material: Rc<model::GpuMaterial>,
    debug_overlay: DebugOverlay,
    gpu_profiler: Option<render_profile::NativeGpuProfiler>,
    capacity_warning: bool,
    frame_limits: FrameDrawLimits,
    frame_draws: frame_draws::FrameDraws,
    gpu_failure: gpu_failure::GpuFailure,
}

/// One scene model instance drawn at an extracted world transform.
#[derive(Clone, Copy, Debug)]
pub struct RenderItem<'a> {
    pub material_override: Option<MaterialToken>,
    pub model_index: usize,
    pub pose: Option<&'a engine_assets::ResolvedModelPose>,
    pub transform: [[f32; 4]; 4],
}

/// One view's instances, optionally paired with their pixel coverage (0..=1).
/// Coverage affects only this draw. Materials and shared model resources stay reusable.
#[derive(Clone, Copy)]
pub enum RenderItems<'a> {
    Plain(&'a [RenderItem<'a>]),
    WithCoverage(&'a [(RenderItem<'a>, f32)]),
}

impl<'a> RenderItems<'a> {
    fn visible(self) -> impl Iterator<Item = (usize, &'a RenderItem<'a>, f32)> {
        let (plain, covered): (&[_], &[_]) = match self {
            Self::Plain(items) => (items, &[]),
            Self::WithCoverage(items) => (&[], items),
        };
        plain
            .iter()
            .enumerate()
            .map(|(index, item)| (index, item, 1.))
            .chain(
                covered
                    .iter()
                    .enumerate()
                    .filter_map(|(index, (item, coverage))| {
                        (coverage.is_finite() && *coverage > 0.).then_some((
                            index,
                            item,
                            coverage.min(1.),
                        ))
                    }),
            )
    }
}

impl Renderer {
    pub fn set_scene_lighting(&mut self, lighting: &SceneLighting) {
        self.geometry.lighting.upload(&self.queue, lighting);
    }
    /// Upload a character in its bind pose. Submit the returned model index with a RenderItem.
    pub fn add_character(
        &mut self,
        asset: std::sync::Arc<engine_assets::rig::AnimatedModel>,
    ) -> Result<usize, crate::RenderError> {
        self.gpu_assets
            .add_character(&self.device, &self.queue, &self.geometry, asset)
    }
    /// Create a separately posed actor sharing the original geometry, textures and joint weights.
    pub fn instantiate_character(
        &mut self,
        source: usize,
        pose: &engine_assets::rig::RigPose,
    ) -> Result<usize, crate::RenderError> {
        self.gpu_assets.instantiate_character(
            &self.device,
            &self.queue,
            &self.geometry,
            source,
            pose,
        )
    }
    pub fn pose_character(
        &mut self,
        actor: usize,
        pose: &engine_assets::rig::RigPose,
    ) -> Result<(), crate::RenderError> {
        self.gpu_assets.pose_character(&self.queue, actor, pose)
    }
    pub fn remove_character(&mut self, actor: usize) -> bool {
        self.gpu_assets.remove_character(actor)
    }

    /// Geometry-only authoritative scene readback, using this renderer's resources.
    /// Blocking diagnostic operation; never acquires/presents a surface frame.
    pub fn capture_scene(
        &mut self,
        camera: &Camera,
        items: &[RenderItem<'_>],
        width: u32,
        height: u32,
    ) -> Result<CapturedFrame, RenderError> {
        self.capture_scene_with_lines(camera, items, width, height, &[])
    }
    pub fn capture_scene_with_lines(
        &mut self,
        camera: &Camera,
        items: &[RenderItem<'_>],
        width: u32,
        height: u32,
        lines: &[DebugLine],
    ) -> Result<CapturedFrame, RenderError> {
        self.capture_items(
            camera,
            crate::RenderItems::Plain(items),
            width,
            height,
            lines,
        )
    }
    pub fn capture_items(
        &mut self,
        camera: &Camera,
        items: crate::RenderItems<'_>,
        width: u32,
        height: u32,
        lines: &[DebugLine],
    ) -> Result<CapturedFrame, RenderError> {
        capture::draw_with_lines(
            capture::Context {
                device: &self.device,
                queue: &self.queue,
                geometry: &mut self.geometry,
                assets: &self.gpu_assets,
                fallback: &self.fallback_material,
                failure: &self.gpu_failure,
                limits: self.frame_limits,
                format: self.config.format,
                tone_mapper: &self.tone_mapper,
            },
            capture::Request {
                items,
                camera,
                width,
                height,
                clear: self.settings.clear_color,
            },
            lines,
        )
        .map_err(RenderError::Gpu)
    }
    /// Initializes DirectX 12 rendering and uploads already loaded models.
    pub fn new(
        window: NativeWindow,
        assets: &[StaticModel],
        object_capacity: usize,
    ) -> Result<Self, RenderError> {
        Self::with_settings(window, assets, object_capacity, RenderSettings::default())
    }
    /// Resolve the request against this surface. Invoke the returned change after
    /// persisting the player's choice, or drop it to leave the live renderer alone.
    pub fn prepare_present_preference(
        &mut self,
        requested: engine_core::PresentPreference,
    ) -> Result<impl FnOnce() + '_, RenderError> {
        let (native, status) = presentation::select(requested, &self.present_modes)?;
        Ok(move || {
            if self.config.present_mode != native {
                self.config.present_mode = native;
                if !self.minimized {
                    self.surface.configure(&self.device, &self.config);
                }
            }
            self.settings.present_mode = requested;
            self.presentation = status;
            tracing::info!(requested_present=?requested, actual_present=?status.actual, presentation_fallback=status.fallback, "presentation preference applied");
        })
    }
    pub fn presentation_status(&self) -> PresentationStatus {
        self.presentation
    }
    pub fn with_settings(
        window: NativeWindow,
        assets: &[StaticModel],
        object_capacity: usize,
        settings: RenderSettings,
    ) -> Result<Self, RenderError> {
        Self::with_frame_limits(
            window,
            assets,
            object_capacity,
            settings,
            FrameDrawLimits::default(),
        )
    }
    pub fn with_frame_limits(
        window: NativeWindow,
        assets: &[StaticModel],
        object_capacity: usize,
        settings: RenderSettings,
        limits: FrameDrawLimits,
    ) -> Result<Self, RenderError> {
        let limits = limits.per_view(settings.shadow_map_count())?;
        settings.validate()?;
        let mut descriptor = InstanceDescriptor::new_without_display_handle();
        descriptor.backends = Backends::DX12;
        // The packaged playtest uses a real wgpu instance with no graphics backend.
        // Only the child process that exercises unavailable graphics opts in.
        #[cfg(feature = "headless")]
        if std::env::var_os("UBE_PLAYTEST_DISABLE_DX12").as_deref()
            == Some(std::ffi::OsStr::new("1"))
        {
            descriptor.backends = Backends::empty();
        }
        let instance = Instance::new(descriptor);
        let surface = match instance.create_surface(window.clone()) {
            Ok(surface) => surface,
            Err(surface_error) => {
                // A missing backend also fails surface creation. Distinguish a PC
                // without an adapter from a driver unable to present this window.
                if let Err(adapter_error) =
                    pollster::block_on(instance.request_adapter(&RequestAdapterOptions::default()))
                {
                    return Err(RenderError::Adapter(format!(
                        "{adapter_error}; window surface: {surface_error}"
                    )));
                }
                return Err(RenderError::SurfaceCreation(surface_error.to_string()));
            }
        };

        let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
            power_preference: PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
            ..Default::default()
        }))
        .map_err(|error| RenderError::Adapter(error.to_string()))?;

        let adapter_info = adapter.get_info();
        let (device, queue) = pollster::block_on(adapter.request_device(&DeviceDescriptor {
            label: Some("Engine Device"),
            required_features: adapter.features()
                & (wgpu::Features::TEXTURE_COMPRESSION_BC | wgpu::Features::TIMESTAMP_QUERY),
            ..Default::default()
        }))
        .map_err(|error| RenderError::Device(error.to_string()))?;

        // Keep portable default device limits; larger limits require a future explicit policy.
        let gpu_failure = gpu_failure::GpuFailure::install(&device);
        let size = window.size();
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .ok_or(RenderError::UnsupportedSurface)?;
        validate_surface_size(size, device.limits().max_texture_dimension_2d)?;
        let capabilities = surface.get_capabilities(&adapter);
        let present_modes = capabilities.present_modes;
        let (native_mode, presentation) =
            presentation::select(settings.present_mode, &present_modes)?;
        config.format = capabilities
            .formats
            .into_iter()
            .find(wgpu::TextureFormat::is_srgb)
            .ok_or(RenderError::UnsupportedSurface)?;
        config.present_mode = native_mode;
        config.desired_maximum_frame_latency = 2;
        surface.configure(&device, &config);

        let supports_msaa4 = crate::tone_map::supports_msaa4(&adapter);
        let mode = crate::tone_map::effective_aa(settings.anti_aliasing, supports_msaa4);
        let depth = DepthTexture::new(&device, config.width, config.height, mode.sample_count());
        let mut geometry = GeometryPipeline::with_shadows(
            &device,
            tone_map::SCENE_FORMAT,
            object_capacity,
            limits.uniform_bytes,
            settings,
            mode.sample_count(),
        )?;
        geometry.diffuse_bands = settings.diffuse_bands;
        let tone_mapper =
            tone_map::ToneMapper::new(&device, config.format, settings.exposure_ev, mode);
        let scene_color = tone_mapper.target(&device, config.width, config.height);
        let debug_overlay = DebugOverlay::new(&device, config.format);
        let mut resources = shared_resources::ResourcePool::default();
        let fallback_asset = engine_assets::MaterialAsset {
            material: StaticModel::placeholder().meshes[0].material.clone(),
        };
        let mut fallback = upload::ModelUpload::material(&fallback_asset, &device)?;
        while !fallback.complete() {
            fallback.step(
                &device,
                &queue,
                &geometry,
                None,
                &mut resources,
                UploadAllowance {
                    bytes: usize::MAX,
                    deadline: std::time::Instant::now() + std::time::Duration::from_secs(3600),
                },
            )?;
        }
        let fallback_material = fallback.finish_material();
        let loaded_models = assets
            .iter()
            .map(|asset| {
                TexturedModel::from_asset(&device, &queue, &geometry, asset, &mut resources)
            })
            .collect::<Result<Vec<_>, _>>()?;

        let next_model = loaded_models.len();
        let models: HashMap<_, _> = loaded_models.into_iter().enumerate().collect();
        info!(
            adapter = %adapter_info.name,
            backend = ?adapter_info.backend,
            format = ?config.format,
            width = config.width,
            height = config.height,
            models = models.len(),
            primitives = models.values().map(|model| model.primitives.len()).sum::<usize>(),
            object_capacity,
            requested_present=?presentation.requested,actual_present=?presentation.actual,
            presentation_fallback=presentation.fallback,clear_color=?settings.clear_color,
            dedicated_video_memory_bytes = dedicated_video_memory(&adapter),
            active_aa = ?mode,
            "renderer initialized"
        );

        Ok(Self {
            _instance: instance,
            window,
            surface,
            device,
            queue,
            config,
            settings,
            presentation,
            present_modes,
            minimized: size.is_empty(),
            depth,
            scene_color,
            supports_msaa4,
            tone_mapper,
            geometry,
            gpu_assets: gpu_assets::GpuAssets {
                models,
                next_model,
                resources,
                ..Default::default()
            },
            fallback_material,
            debug_overlay,
            gpu_profiler: None,
            capacity_warning: false,
            frame_limits: limits,
            frame_draws: Default::default(),
            gpu_failure,
        })
    }

    pub fn frame_draw_stats(&self) -> FrameDrawStats {
        self.frame_draws.stats
    }

    /// Uploads one validated model requested after startup.
    pub fn add_model(&mut self, asset: &StaticModel) -> Result<usize, RenderError> {
        self.gpu_assets.resource_stats_cache.get_mut().clear();
        let model = TexturedModel::from_asset(
            &self.device,
            &self.queue,
            &self.geometry,
            asset,
            &mut self.gpu_assets.resources,
        )?;
        self.store_model(model)
    }

    fn store_model(&mut self, model: TexturedModel) -> Result<usize, RenderError> {
        self.gpu_assets.store_model(model)
    }
    /// Logical requested resource bytes; driver/heap overhead and in-flight copies are not measured.
    pub fn model_residency(&self) -> (usize, usize) {
        (
            self.gpu_assets.models.len(),
            self.gpu_assets
                .models
                .values()
                .map(|m| m.gpu_bytes)
                .sum::<usize>()
                + self
                    .gpu_assets
                    .uploads
                    .values()
                    .map(|m| m.gpu_bytes)
                    .sum::<usize>(),
        )
    }
    /// Updates the presentation surface after a native window resize.
    pub fn aspect_ratio(&self) -> f32 {
        self.config.width as f32 / self.config.height.max(1) as f32
    }
    pub fn resize(&mut self, size: WindowSize) -> Result<(), RenderError> {
        self.frame_draws.stats.presented = false;
        self.minimized = size.is_empty();
        if self.minimized {
            return Ok(());
        }

        validate_surface_size(size, self.device.limits().max_texture_dimension_2d)?;
        self.config.width = size.width;
        self.config.height = size.height;
        self.reconfigure();
        tracing::debug!(width = size.width, height = size.height, "surface resized");
        Ok(())
    }

    /// Requests the next native redraw.
    pub fn request_redraw(&self) {
        if !self.minimized {
            self.window.request_redraw();
        }
    }

    /// Renders model instances and an optional owned debug overlay, then presents the frame.
    pub fn render(
        &mut self,
        camera: &Camera,
        items: &[RenderItem],
        debug_output: Option<(egui::Context, egui::FullOutput)>,
    ) -> Result<(), RenderError> {
        self.render_with_lines(camera, items, &[], debug_output)
    }
    pub fn render_with_lines(
        &mut self,
        camera: &Camera,
        items: &[RenderItem],
        lines: &[DebugLine],
        debug_output: Option<(egui::Context, egui::FullOutput)>,
    ) -> Result<(), RenderError> {
        self.render_items(camera, RenderItems::Plain(items), lines, debug_output)
    }
    /// Present the scene and resolve the source item under one physical pixel.
    /// Sky and uncovered pixels return None. Selection samples the pixel center.
    pub fn render_and_pick(
        &mut self,
        camera: &Camera,
        items: RenderItems<'_>,
        lines: &[DebugLine],
        debug_output: Option<(egui::Context, egui::FullOutput)>,
        pixel: [u32; 2],
    ) -> Result<Option<usize>, RenderError> {
        self.render_items(camera, items, lines, debug_output)?;
        if !self.frame_draws.stats.presented {
            return Err(RenderError::Selection("frame was not presented".into()));
        }
        picking::pick(
            &self.device,
            &self.queue,
            &self.geometry,
            &frame_draws::FrameResources {
                models: &self.gpu_assets.models,
                resources: &self.gpu_assets.resources,
                fallback: &self.fallback_material,
            },
            &self.frame_draws,
            [self.config.width, self.config.height],
            pixel,
        )
        .map_err(RenderError::Selection)
    }
    pub fn render_items(
        &mut self,
        camera: &Camera,
        items: RenderItems<'_>,
        lines: &[DebugLine],
        debug_output: Option<(egui::Context, egui::FullOutput)>,
    ) -> Result<(), RenderError> {
        debug_lines::validate(lines)?;
        self.frame_draws.draws.clear();
        let (color_bytes, depth_bytes) = tone_map::attachment_bytes(
            self.config.width,
            self.config.height,
            self.tone_mapper.mode.sample_count(),
        );
        self.frame_draws.stats = FrameDrawStats {
            draw_limit: self.frame_limits.record_limit(
                self.geometry.object_stride(),
                self.device.limits().max_buffer_size,
            ),
            retained_staging_bytes: self.frame_draws.draws.capacity()
                * size_of::<frame_draws::Draw>(),
            retained_uniform_bytes: self.geometry.uniform_cpu_bytes(),
            gpu_uniform_bytes: self.geometry.uniform_gpu_bytes(),
            ..Default::default()
        };
        let mut debug_output = debug_output;
        if let Some((_, output)) = &mut debug_output {
            self.debug_overlay.upload_textures(
                &self.device,
                &self.queue,
                &mut output.textures_delta,
            );
        }
        let result = self.render_surface(camera, items, lines, debug_output.as_mut());
        // Draw collection resets its per-frame statistics when a surface is acquired.
        self.frame_draws.stats.gpu_attachment_bytes = color_bytes + depth_bytes;
        if let Some((_, output)) = &mut debug_output {
            self.debug_overlay.free_textures(&mut output.textures_delta);
            debug_assert!(output.textures_delta.is_empty());
        }
        result
    }

    fn render_surface(
        &mut self,
        camera: &Camera,
        items: RenderItems<'_>,
        lines: &[DebugLine],
        debug_output: Option<&mut (egui::Context, egui::FullOutput)>,
    ) -> Result<(), RenderError> {
        if let Some(error) = self.gpu_failure.message() {
            return Err(RenderError::Gpu(error));
        }
        if self.minimized {
            return Ok(());
        }

        let (output, reconfigure_after_present) = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(output) => (output, false),
            CurrentSurfaceTexture::Suboptimal(output) => (output, true),
            CurrentSurfaceTexture::Lost | CurrentSurfaceTexture::Outdated => {
                self.reconfigure();
                return Ok(());
            }
            CurrentSurfaceTexture::Timeout => {
                warn!("surface acquisition timed out; skipping frame");
                return Ok(());
            }
            CurrentSurfaceTexture::Occluded => return Ok(()),
            CurrentSurfaceTexture::Validation => {
                return Err(RenderError::SurfaceValidation);
            }
        };

        let limit = self.frame_limits.record_limit(
            self.geometry.object_stride(),
            self.device.limits().max_buffer_size,
        );
        let aspect_ratio = self.config.width as f32 / self.config.height as f32;
        frame_draws::prepare(
            &mut self.frame_draws,
            items,
            &frame_draws::FrameResources {
                models: &self.gpu_assets.models,
                resources: &self.gpu_assets.resources,
                fallback: &self.fallback_material,
            },
            camera,
            aspect_ratio,
            limit,
            true,
        );
        if !self
            .geometry
            .ensure_capacity(&self.device, self.frame_draws.draws.len())
        {
            self.frame_draws.draws.truncate(self.geometry.capacity());
            self.frame_draws.stats.truncated = true;
        }
        let camera_updated =
            self.geometry
                .update_camera(&self.queue, camera, aspect_ratio, &self.frame_draws.draws);
        if !camera_updated {
            self.frame_draws.draws.clear();
            self.frame_draws.stats.allocation_failed = true;
            self.frame_draws.stats.truncated = true;
        }
        let stats = &mut self.frame_draws.stats;
        stats.staged_draws = self.frame_draws.draws.len();
        stats.retained_uniform_bytes = self.geometry.uniform_cpu_bytes();
        stats.gpu_uniform_bytes = self.geometry.uniform_gpu_bytes();
        stats.uniform_growths = self.geometry.uniform_growths();
        stats.camera_writes = usize::from(camera_updated);
        stats.instance_upload_bytes = stats.staged_draws * self.geometry.object_stride() as usize;
        if stats.truncated && !self.capacity_warning {
            warn!(
                draw_limit = limit,
                staged = stats.staged_draws,
                staging_budget = self.frame_limits.staging_bytes,
                uniform_budget = self.frame_limits.uniform_bytes,
                allocation_failed = stats.allocation_failed,
                "frame draw staging limited; excess graph instances skipped"
            );
        }
        self.capacity_warning = stats.truncated;

        let view = output
            .texture
            .create_view(&TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("Frame Encoder"),
            });
        let debug_vertices = if camera_updated {
            debug_lines::upload(&self.device, lines)?
        } else {
            None
        };

        let mut timestamps = self
            .gpu_profiler
            .as_mut()
            .and_then(|p| p.begin(&self.device, &self.queue));
        (
            self.frame_draws.stats.sun_shadow,
            self.frame_draws.stats.flashlight_shadow,
        ) = self.geometry.encode_shadows(
            &self.device,
            &self.queue,
            &mut encoder,
            camera,
            aspect_ratio,
            items,
            &frame_draws::FrameResources {
                models: &self.gpu_assets.models,
                resources: &self.gpu_assets.resources,
                fallback: &self.fallback_material,
            },
            limit,
            timestamps.as_deref_mut(),
        );

        {
            #[cfg(feature = "profiling")]
            let _color = tracing::trace_span!(target: "ube::frame", "color_pass").entered();
            let mut render_pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("Geometry Pass"),
                color_attachments: &[Some(self.scene_color.attachment(Color {
                    r: self.settings.clear_color[0],
                    g: self.settings.clear_color[1],
                    b: self.settings.clear_color[2],
                    a: self.settings.clear_color[3],
                }))],
                depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                    view: &self.depth.view,
                    depth_ops: Some(Operations {
                        load: LoadOp::Clear(1.0),
                        store: StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: timestamps
                    .as_deref_mut()
                    .map(|t| t.writes(render_profile::COLOR)),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let (calls, triangles) = self.frame_draws.encode(
                &mut render_pass,
                &self.geometry,
                &frame_draws::FrameResources {
                    models: &self.gpu_assets.models,
                    resources: &self.gpu_assets.resources,
                    fallback: &self.fallback_material,
                },
                true,
            );
            if let Some(vertices) = &debug_vertices {
                self.geometry
                    .encode_debug_lines(&mut render_pass, vertices, lines.len());
            }
            self.frame_draws.stats.draw_calls = calls + usize::from(debug_vertices.is_some());
            self.frame_draws.stats.triangles = triangles;
        }

        self.scene_color.resolve(
            &mut encoder,
            &view,
            timestamps
                .as_deref_mut()
                .map(|t| t.writes(render_profile::TONE_MAP)),
        );
        let mut commands = if let Some((context, debug_output)) = debug_output {
            self.debug_overlay.paint(
                &self.device,
                &self.queue,
                &mut encoder,
                &view,
                (context, debug_output),
                [self.config.width, self.config.height],
                timestamps
                    .as_deref_mut()
                    .map(|t| t.writes(render_profile::OVERLAY)),
            )
        } else {
            Vec::new()
        };
        if let Some(t) = timestamps {
            t.resolve_frame(&mut encoder);
        }
        commands.push(encoder.finish());
        self.queue.submit(commands);
        if let Some(p) = &mut self.gpu_profiler {
            p.submitted();
        }
        {
            #[cfg(feature = "profiling")]
            let _present = tracing::trace_span!(target: "ube::frame", "present").entered();
            self.queue.present(output);
        }
        self.frame_draws.stats.presented = true;
        if reconfigure_after_present {
            self.reconfigure();
        }
        Ok(())
    }

    pub fn set_gpu_profiling(&mut self, enabled: bool) {
        if enabled {
            if self.gpu_profiler.is_none() {
                self.gpu_profiler = render_profile::NativeGpuProfiler::new(&self.device);
            }
        } else {
            self.gpu_profiler = None;
        }
    }

    pub fn gpu_pass_sample(&self) -> Option<GpuPassSample> {
        self.gpu_profiler
            .as_ref()
            .and_then(|profile| profile.latest)
    }

    /// Whether the adapter can resolve four samples for the game's HDR targets.
    pub fn supports_msaa4(&self) -> bool {
        self.supports_msaa4
    }

    pub fn anti_aliasing(&self) -> engine_core::AntiAliasing {
        self.tone_mapper.mode
    }
    pub fn set_anti_aliasing(
        &mut self,
        request: engine_core::AntiAliasing,
    ) -> engine_core::AntiAliasing {
        let mode = crate::tone_map::effective_aa(request, self.supports_msaa4);
        self.settings.anti_aliasing = request;
        self.geometry.shadow.settings.anti_aliasing = request;
        if mode != self.tone_mapper.mode {
            self.geometry.set_samples(&self.device, mode.sample_count());
            self.tone_mapper = tone_map::ToneMapper::new(
                &self.device,
                self.config.format,
                self.settings.exposure_ev,
                mode,
            );
            self.rebuild_targets();
        }
        mode
    }
    fn reconfigure(&mut self) {
        self.surface.configure(&self.device, &self.config);
        self.rebuild_targets();
    }
    fn rebuild_targets(&mut self) {
        self.depth = DepthTexture::new(
            &self.device,
            self.config.width,
            self.config.height,
            self.tone_mapper.mode.sample_count(),
        );
        self.scene_color =
            self.tone_mapper
                .target(&self.device, self.config.width, self.config.height);
    }
}

impl AssetUploader for Renderer {
    fn transfer_bytes(&mut self, key: AssetKey, payload: &AssetPayload) -> Result<usize, String> {
        self.upload_context().transfer_bytes(key, payload)
    }
    fn step(
        &mut self,
        key: AssetKey,
        payload: &AssetPayload,
        allowance: UploadAllowance,
    ) -> Result<UploadStep, String> {
        self.upload_context().step(key, payload, allowance)
    }
    fn discard(&mut self, key: AssetKey, resident: Option<ResidentAsset>) {
        self.upload_context().discard(key, resident)
    }
    fn supports_reuse(&self) -> bool {
        true
    }
    fn promote(
        &mut self,
        current: AssetKey,
        replacement: AssetKey,
        previous: Option<ResidentAsset>,
    ) -> AssetKey {
        self.upload_context()
            .promote(current, replacement, previous)
    }
    fn managed_gpu_bytes(&self, server_id: u64) -> Option<usize> {
        Some(
            self.gpu_assets
                .managed_resource_stats(server_id)
                .logical_gpu_bytes,
        )
    }
}
impl Renderer {
    fn upload_context(&mut self) -> gpu_assets::GpuUploader<'_> {
        gpu_assets::GpuUploader {
            state: &mut self.gpu_assets,
            device: &self.device,
            queue: &self.queue,
            geometry: &self.geometry,
        }
    }
}

impl Renderer {
    /// Always-resident checker binding for a pending or rejected surface override.
    pub fn placeholder_material(&self) -> MaterialToken {
        self.fallback_material.token
    }
    /// Non-owning binding; retain the material's strong handle for a guaranteed lifetime.
    pub fn material_binding(&self, key: AssetKey) -> Option<MaterialToken> {
        self.gpu_assets.managed_materials.get(&key).map(|m| m.token)
    }
    pub fn material_binding_for_model(
        &self,
        key: AssetKey,
        model_index: usize,
    ) -> Result<MaterialToken, RenderError> {
        let material = self
            .gpu_assets
            .managed_materials
            .get(&key)
            .ok_or_else(|| RenderError::Gpu("material is not Ready".into()))?;
        let model = self
            .gpu_assets
            .models
            .get(&model_index)
            .ok_or_else(|| RenderError::Gpu("model is not resident".into()))?;
        if model
            .primitives
            .iter()
            .any(|p| p.uv_sets & material.required_uv_sets != material.required_uv_sets)
        {
            return Err(RenderError::Gpu(
                "material requires unavailable model UV sets".into(),
            ));
        }
        Ok(material.token)
    }
    pub fn managed_resource_stats(&self, server_id: u64) -> SharedResourceStats {
        self.gpu_assets.managed_resource_stats(server_id)
    }
}

pub use model::ModelResourceStats;
impl Renderer {
    pub fn model_resource_stats(&self, index: usize) -> Option<ModelResourceStats> {
        self.gpu_assets.models.get(&index).map(|m| m.resources)
    }
}

#[cfg(test)]
mod surface_size_tests {
    use super::*;
    #[test]
    fn oversized_surface_is_rejected_before_texture_allocation() {
        assert!(
            validate_surface_size(
                WindowSize {
                    width: 8192,
                    height: 8192
                },
                8192
            )
            .is_ok()
        );
        assert!(matches!(
            validate_surface_size(
                WindowSize {
                    width: 8193,
                    height: 600
                },
                8192
            ),
            Err(RenderError::SurfaceSize { .. })
        ));
        assert!(
            validate_surface_size(
                WindowSize {
                    width: 0,
                    height: 0
                },
                8192
            )
            .is_ok()
        );
    }
}

#[cfg(all(test, feature = "resource-churn"))]
mod prefab_asset_proof;

#[cfg(all(test, feature = "resource-churn"))]
mod scoped_asset_proof;
