use wgpu::util::DeviceExt;

pub(crate) const SCENE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

use engine_core::AntiAliasing;

pub(crate) fn supports_msaa4(adapter: &wgpu::Adapter) -> bool {
    let hdr = adapter.get_texture_format_features(SCENE_FORMAT);
    let depth = adapter.get_texture_format_features(crate::depth::DEPTH_FORMAT);
    hdr.allowed_usages
        .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
        && depth
            .allowed_usages
            .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
        && hdr.flags.contains(
            wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4
                | wgpu::TextureFormatFeatureFlags::MULTISAMPLE_RESOLVE,
        )
        && depth
            .flags
            .contains(wgpu::TextureFormatFeatureFlags::MULTISAMPLE_X4)
}
pub(crate) fn effective_aa(request: AntiAliasing, supports_msaa4: bool) -> AntiAliasing {
    if request == AntiAliasing::Msaa4 && !supports_msaa4 {
        AntiAliasing::Fxaa
    } else {
        request
    }
}

pub(crate) struct ToneMapper {
    pub mode: AntiAliasing,
    pipeline: wgpu::RenderPipeline,
    exposure: wgpu::Buffer,
}

impl ToneMapper {
    pub(crate) fn new(
        device: &wgpu::Device,
        output: wgpu::TextureFormat,
        exposure_ev: f32,
        mode: AntiAliasing,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("tone_map.wgsl"));
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Scene exposure and filmic tone map"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(if mode == AntiAliasing::Fxaa {
                    "fxaa"
                } else {
                    "fragment"
                }),
                compilation_options: Default::default(),
                targets: &[Some(output.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let exposure = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Manual scene exposure"),
            contents: bytemuck::cast_slice(&[exposure_ev.exp2(), 0., 0., 0.]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        Self {
            pipeline,
            exposure,
            mode,
        }
    }

    pub(crate) fn target(&self, device: &wgpu::Device, width: u32, height: u32) -> SceneColor {
        let descriptor = wgpu::TextureDescriptor {
            label: Some("Linear HDR scene color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: SCENE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        };
        let view = device
            .create_texture(&descriptor)
            .create_view(&Default::default());
        let multisampled = (self.mode == AntiAliasing::Msaa4).then(|| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("Four-sample HDR scene color"),
                    sample_count: 4,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    ..descriptor
                })
                .create_view(&Default::default())
        });
        let entries = [
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: self.exposure.as_entire_binding(),
            },
        ];
        let inputs = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("HDR scene and exposure"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &entries,
        });
        SceneColor {
            multisampled,
            view,
            inputs,
            pipeline: self.pipeline.clone(),
        }
    }
}

// All callers use validated render-target dimensions and the active sample count.
pub(crate) fn attachment_bytes(width: u32, height: u32, samples: u32) -> (u64, u64) {
    let pixels = u64::from(width) * u64::from(height);
    let samples = u64::from(samples);
    let hdr_samples = if samples == 1 { 1 } else { samples + 1 };
    (pixels * 8 * hdr_samples, pixels * 4 * samples)
}

pub(crate) struct SceneColor {
    view: wgpu::TextureView,
    multisampled: Option<wgpu::TextureView>,
    inputs: wgpu::BindGroup,
    pipeline: wgpu::RenderPipeline,
}
impl SceneColor {
    pub(crate) fn attachment(&self, clear: wgpu::Color) -> wgpu::RenderPassColorAttachment<'_> {
        wgpu::RenderPassColorAttachment {
            view: self.multisampled.as_ref().unwrap_or(&self.view),
            resolve_target: self.multisampled.as_ref().map(|_| &self.view),
            depth_slice: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(clear),
                store: if self.multisampled.is_some() {
                    wgpu::StoreOp::Discard
                } else {
                    wgpu::StoreOp::Store
                },
            },
        }
    }
    #[cfg_attr(
        feature = "profiling",
        tracing::instrument(level = "trace", target = "ube::frame", name = "tone_map", skip_all)
    )]
    pub(crate) fn resolve(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        output: &wgpu::TextureView,
        timestamp_writes: Option<wgpu::RenderPassTimestampWrites<'_>>,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Resolve HDR scene to display"),
            timestamp_writes,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.inputs, &[]);
        pass.draw(0..3, 0..1);
    }
}
