use bytemuck::{Pod, Zeroable};
use wgpu::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindGroupLayoutDescriptor,
    BindGroupLayoutEntry, BindingResource, BindingType, BlendState, Buffer, BufferBindingType,
    BufferDescriptor, BufferSize, BufferUsages, ColorTargetState, ColorWrites, CompareFunction,
    DepthBiasState, DepthStencilState, Device, FragmentState, MultisampleState,
    PipelineCompilationOptions, PipelineLayoutDescriptor, PrimitiveState, Queue, RenderPipeline,
    RenderPipelineDescriptor, Sampler, SamplerBindingType, ShaderModuleDescriptor, ShaderSource,
    ShaderStages, StencilState, TextureFormat, TextureSampleType, TextureView,
    TextureViewDimension, VertexBufferLayout, VertexState, VertexStepMode,
};

#[path = "sun_shadow.rs"]
pub(crate) mod sun_shadow;
use crate::camera::Camera;
use crate::depth::DEPTH_FORMAT;
use crate::mesh::Vertex;

const VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 4 => Float32x4, 5 => Float32x4, 3 => Float32x4];

const SKIN_ATTRIBUTES: [wgpu::VertexAttribute; 2] =
    wgpu::vertex_attr_array![14=>Uint16x4,15=>Float32x4];
const INSTANCE_ATTRIBUTES: [wgpu::VertexAttribute; 8] = wgpu::vertex_attr_array![6=>Float32x4,7=>Float32x4,8=>Float32x4,9=>Float32x4,10=>Float32x4,11=>Float32x4,12=>Float32x4,13=>Float32x4];
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CameraUniform {
    view_projection: [[f32; 4]; 4],
    eye: [f32; 3],
    diffuse_bands: u32,
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct InstanceData {
    model: [[f32; 4]; 4],
    normal: [[f32; 4]; 4],
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub(crate) enum PipelinePass {
    Color,
    Shadow,
    Pick,
}

/// GPU pipeline and bind-group layouts for textured indexed geometry.
pub struct GeometryPipeline {
    pub(crate) diffuse_bands: u8,
    pub(crate) shadow: sun_shadow::ShadowMaps,
    pub(crate) lighting: crate::lighting::LightingBuffers,
    pick: [std::cell::OnceCell<[RenderPipeline; 4]>; 2],
    camera_layout: BindGroupLayout,
    format: TextureFormat,
    skin: std::cell::OnceCell<(BindGroupLayout, [RenderPipeline; 8])>,
    debug_lines: crate::debug_lines::DebugLinePipeline,
    sky: Option<RenderPipeline>,
    samples: u32,
    pipelines: [RenderPipeline; 8],
    camera_buffer: Buffer,
    camera_bind_group: BindGroup,
    material_bind_group_layout: BindGroupLayout,
    object_stride: u64,
    object_capacity: usize,
    uniform_limit: u64,
    uniform_bytes: Vec<InstanceData>,
    instance_buffer: Buffer,
    uniform_growths: usize,
}

impl GeometryPipeline {
    #[cfg(test)]
    pub fn new(
        device: &Device,
        surface_format: TextureFormat,
        object_capacity: usize,
        uniform_limit: u64,
    ) -> Result<Self, crate::RenderError> {
        Self::with_shadows(
            device,
            surface_format,
            object_capacity,
            uniform_limit,
            Default::default(),
            1,
        )
    }
    pub fn with_shadows(
        device: &Device,
        surface_format: TextureFormat,
        object_capacity: usize,
        uniform_limit: u64,
        settings: engine_core::RenderSettings,
        samples: u32,
    ) -> Result<Self, crate::RenderError> {
        let uniform_size = size_of::<CameraUniform>() as u64;
        let object_stride = size_of::<InstanceData>() as u64;
        let uniform_limit = uniform_limit
            .saturating_sub(if settings.shadow_map_count() > 0 {
                let layers = settings.shadow_map_count() as u64;
                (uniform_size + sun_shadow::UNIFORM_BYTES + 64 * layers).div_ceil(1 + layers)
            } else {
                uniform_size
            })
            .min(device.limits().max_buffer_size)
            .min(u64::from(u32::MAX));
        if uniform_limit < object_stride || device.limits().max_vertex_attributes < 14 {
            return Err(crate::RenderError::FrameDrawLimits(
                crate::FrameDrawLimitError(
                    "frame budget/device must fit camera and instance data with 14 attributes",
                ),
            ));
        }
        let object_capacity = grown_capacity(
            0,
            object_capacity
                .max(1)
                .min((uniform_limit / object_stride) as usize),
            object_stride,
            uniform_limit,
        )
        .unwrap_or(1);
        let camera_buffer = device.create_buffer(&BufferDescriptor {
            label: Some("Per-frame Camera Uniform"),
            size: uniform_size,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let instance_buffer = device.create_buffer(&BufferDescriptor {
            label: Some("Frame Instance Vertex Buffer"),
            size: object_stride * object_capacity as u64,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let lighting = crate::lighting::LightingBuffers::new(device);
        let shadow = sun_shadow::ShadowMaps::new(device, settings);
        let light_entry = |binding, ty| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::FRAGMENT,
            ty: BindingType::Buffer {
                ty,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let camera_bind_group_layout =
            device.create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some("Camera Bind Group Layout"),
                entries: &[
                    BindGroupLayoutEntry {
                        binding: 0,
                        visibility: ShaderStages::VERTEX_FRAGMENT,
                        ty: BindingType::Buffer {
                            ty: BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: BufferSize::new(uniform_size),
                        },
                        count: None,
                    },
                    light_entry(1, BufferBindingType::Uniform),
                    light_entry(2, BufferBindingType::Storage { read_only: true }),
                    light_entry(3, BufferBindingType::Uniform),
                    BindGroupLayoutEntry {
                        binding: 7,
                        visibility: ShaderStages::FRAGMENT,
                        ty: BindingType::Texture {
                            sample_type: TextureSampleType::Depth,
                            view_dimension: TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    BindGroupLayoutEntry {
                        binding: 4,
                        visibility: ShaderStages::FRAGMENT,
                        ty: BindingType::Texture {
                            sample_type: TextureSampleType::Depth,
                            view_dimension: TextureViewDimension::D2Array,
                            multisampled: false,
                        },
                        count: None,
                    },
                    BindGroupLayoutEntry {
                        binding: 5,
                        visibility: ShaderStages::FRAGMENT,
                        ty: BindingType::Sampler(SamplerBindingType::Comparison),
                        count: None,
                    },
                ],
            });
        let camera_bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("Camera Bind Group"),
            layout: &camera_bind_group_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &camera_buffer,
                        offset: 0,
                        size: BufferSize::new(uniform_size),
                    }),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: lighting.globals.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: lighting.locals.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: shadow.uniform.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: BindingResource::TextureView(&shadow.map),
                },
                BindGroupEntry {
                    binding: 7,
                    resource: BindingResource::TextureView(&shadow.flashlight_map),
                },
                BindGroupEntry {
                    binding: 5,
                    resource: BindingResource::Sampler(&shadow.sampler),
                },
            ],
        });
        let material_entries =
            std::array::from_fn::<_, { engine_assets::MATERIAL_TEXTURE_SLOTS * 2 + 1 }, _>(|i| {
                let uniform = i == engine_assets::MATERIAL_TEXTURE_SLOTS * 2;
                let ty = if uniform {
                    BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: BufferSize::new(
                            engine_assets::MATERIAL_UNIFORM_BYTES as u64,
                        ),
                    }
                } else if i.is_multiple_of(2) {
                    BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    }
                } else {
                    BindingType::Sampler(SamplerBindingType::Filtering)
                };
                BindGroupLayoutEntry {
                    binding: i as u32,
                    ty,
                    visibility: if uniform {
                        ShaderStages::VERTEX_FRAGMENT
                    } else {
                        ShaderStages::FRAGMENT
                    },
                    count: None,
                }
            });
        let material_bind_group_layout =
            device.create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some("Material Bind Group Layout"),
                entries: &material_entries,
            });
        let pipelines = Self::make_pipelines(
            device,
            surface_format,
            &camera_bind_group_layout,
            &material_bind_group_layout,
            None,
            PipelinePass::Color,
            samples,
        );
        let debug_lines = crate::debug_lines::DebugLinePipeline::new(
            device,
            surface_format,
            &camera_bind_group_layout,
            samples,
        );
        let sky = settings.gradient_sky.then(|| {
            Self::sky_pipeline(device, surface_format, &camera_bind_group_layout, samples)
        });
        Ok(Self {
            samples,
            sky,
            diffuse_bands: 0,
            shadow,
            lighting,
            camera_layout: camera_bind_group_layout,
            format: surface_format,
            skin: Default::default(),
            pick: Default::default(),
            debug_lines,
            pipelines,
            camera_buffer,
            camera_bind_group,
            material_bind_group_layout,
            object_stride,
            object_capacity,
            uniform_limit,
            uniform_bytes: Vec::new(),
            instance_buffer,
            uniform_growths: 0,
        })
    }

    pub(crate) fn set_samples(&mut self, device: &Device, samples: u32) {
        if self.samples == samples {
            return;
        }
        self.pipelines = Self::make_pipelines(
            device,
            self.format,
            &self.camera_layout,
            &self.material_bind_group_layout,
            None,
            PipelinePass::Color,
            samples,
        );
        if let Some((layout, pipelines)) = self.skin.get_mut() {
            *pipelines = Self::make_pipelines(
                device,
                self.format,
                &self.camera_layout,
                &self.material_bind_group_layout,
                Some(layout),
                PipelinePass::Color,
                samples,
            );
        }
        self.debug_lines = crate::debug_lines::DebugLinePipeline::new(
            device,
            self.format,
            &self.camera_layout,
            samples,
        );
        if self.sky.is_some() {
            self.sky = Some(Self::sky_pipeline(
                device,
                self.format,
                &self.camera_layout,
                samples,
            ));
        }
        self.samples = samples;
    }

    fn sky_pipeline(
        device: &Device,
        format: TextureFormat,
        camera: &BindGroupLayout,
        samples: u32,
    ) -> RenderPipeline {
        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("Sky camera and lighting"),
            bind_group_layouts: &[Some(camera)],
            immediate_size: 0,
        });
        device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("Gradient sky and sun disc"),
            layout: Some(&layout),
            vertex: VertexState {
                module: &shader,
                entry_point: Some("vs_sky"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("fs_sky"),
                targets: &[Some(format.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: Some(DepthStencilState {
                format: crate::depth::DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(CompareFunction::Always),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: MultisampleState {
                count: samples,
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })
    }
    pub(crate) fn draw_sky(&self, pass: &mut wgpu::RenderPass<'_>) -> bool {
        let Some(sky) = &self.sky else {
            return false;
        };
        pass.set_pipeline(sky);
        pass.set_bind_group(0, &self.camera_bind_group, &[]);
        pass.draw(0..3, 0..1);
        true
    }

    fn make_pipelines<const N: usize>(
        device: &Device,
        surface_format: TextureFormat,
        camera: &BindGroupLayout,
        material: &BindGroupLayout,
        skin: Option<&BindGroupLayout>,
        kind: PipelinePass,
        samples: u32,
    ) -> [RenderPipeline; N] {
        let depth_only = kind == PipelinePass::Shadow;
        let mut layouts = vec![Some(camera), Some(material)];
        if let Some(layout) = skin {
            layouts.push(Some(layout));
        }
        let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("Geometry Pipeline Layout"),
            bind_group_layouts: &layouts,
            immediate_size: 0,
        });
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("Geometry Shader"),
            source: ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let mut buffers = vec![
            Some(VertexBufferLayout {
                array_stride: size_of::<Vertex>() as u64,
                step_mode: VertexStepMode::Vertex,
                attributes: &VERTEX_ATTRIBUTES,
            }),
            Some(VertexBufferLayout {
                array_stride: size_of::<InstanceData>() as u64,
                step_mode: VertexStepMode::Instance,
                attributes: &INSTANCE_ATTRIBUTES,
            }),
        ];
        if skin.is_some() {
            buffers.push(Some(VertexBufferLayout {
                array_stride: 24,
                step_mode: VertexStepMode::Vertex,
                attributes: &SKIN_ATTRIBUTES,
            }));
        }
        let create_pipeline = |front_face, double_sided: bool, blend: bool| {
            let color_targets = [Some(ColorTargetState {
                format: surface_format,
                blend: (kind != PipelinePass::Pick).then_some(if blend {
                    BlendState::ALPHA_BLENDING
                } else {
                    BlendState::REPLACE
                }),
                write_mask: ColorWrites::ALL,
            })];
            device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some("Geometry Pipeline"),
                layout: Some(&pipeline_layout),
                vertex: VertexState {
                    module: &shader,
                    entry_point: Some(match (depth_only, skin.is_some()) {
                        (true, true) => "vs_shadow_skin",
                        (true, false) => "vs_shadow",
                        (false, true) => "vs_skin",
                        (false, false) => "vs_main",
                    }),
                    compilation_options: PipelineCompilationOptions::default(),
                    buffers: &buffers,
                },
                primitive: PrimitiveState {
                    cull_mode: if double_sided {
                        None
                    } else {
                        Some(wgpu::Face::Back)
                    },
                    front_face,
                    ..Default::default()
                },
                depth_stencil: Some(DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(!blend),
                    depth_compare: Some(CompareFunction::Less),
                    stencil: StencilState::default(),
                    bias: DepthBiasState::default(),
                }),
                multisample: MultisampleState {
                    count: samples,
                    ..Default::default()
                },
                fragment: Some(FragmentState {
                    module: &shader,
                    entry_point: Some(if depth_only {
                        "fs_shadow"
                    } else if kind == PipelinePass::Pick {
                        "fs_pick"
                    } else if samples == 4 {
                        "fs_msaa4"
                    } else {
                        "fs_main"
                    }),
                    compilation_options: PipelineCompilationOptions::default(),
                    targets: if depth_only { &[] } else { &color_targets },
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        std::array::from_fn(|i| {
            create_pipeline(
                if i & 1 != 0 {
                    wgpu::FrontFace::Cw
                } else {
                    wgpu::FrontFace::Ccw
                },
                i & 2 != 0,
                i & 4 != 0,
            )
        })
    }
    pub(crate) fn skin_layout(
        &self,
        device: &Device,
    ) -> Result<&BindGroupLayout, crate::RenderError> {
        if device.limits().max_vertex_attributes < 16
            || device.limits().max_bind_groups < 3
            || device.limits().max_uniform_buffer_binding_size < crate::skinning::PALETTE_BYTES
        {
            return Err(crate::RenderError::Gpu(
                "device cannot bind a 128-joint skin".into(),
            ));
        }
        Ok(&self
            .skin
            .get_or_init(|| {
                let layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
                    label: Some("Character joint palette layout"),
                    entries: &[BindGroupLayoutEntry {
                        binding: 0,
                        visibility: ShaderStages::VERTEX,
                        ty: BindingType::Buffer {
                            ty: BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: BufferSize::new(crate::skinning::PALETTE_BYTES),
                        },
                        count: None,
                    }],
                });
                let pipelines = Self::make_pipelines(
                    device,
                    self.format,
                    &self.camera_layout,
                    &self.material_bind_group_layout,
                    Some(&layout),
                    PipelinePass::Color,
                    self.samples,
                );
                (layout, pipelines)
            })
            .0)
    }
    pub(crate) fn pick_pipeline(
        &self,
        device: &Device,
        flags: u8,
        skinned: bool,
    ) -> &RenderPipeline {
        &self.pick[usize::from(skinned)].get_or_init(|| {
            Self::make_pipelines(
                device,
                TextureFormat::R32Uint,
                &self.camera_layout,
                &self.material_bind_group_layout,
                skinned.then(|| &self.skin.get().expect("resident character skin").0),
                PipelinePass::Pick,
                1,
            )
        })[usize::from(flags & 3)]
    }
    pub(crate) fn skin_pipeline(&self, flags: u8) -> &RenderPipeline {
        &self.skin.get().expect("uploaded skin pipeline").1[usize::from(flags & 7)]
    }
    pub fn object_stride(&self) -> u64 {
        self.object_stride
    }
    pub fn uniform_cpu_bytes(&self) -> usize {
        self.uniform_bytes.capacity() * size_of::<InstanceData>() + size_of::<CameraUniform>()
    }
    pub fn uniform_gpu_bytes(&self) -> u64 {
        self.object_stride * self.object_capacity as u64 + size_of::<CameraUniform>() as u64
    }
    pub fn uniform_growths(&self) -> usize {
        self.uniform_growths
    }
    pub fn capacity(&self) -> usize {
        self.object_capacity
    }

    pub fn ensure_capacity(&mut self, device: &Device, needed: usize) -> bool {
        if needed <= self.object_capacity {
            return true;
        }
        let Some(capacity) = grown_capacity(
            self.object_capacity,
            needed,
            self.object_stride,
            self.uniform_limit,
        ) else {
            return false;
        };
        self.instance_buffer = device.create_buffer(&BufferDescriptor {
            label: Some("Frame Instance Vertex Buffer"),
            size: self.object_stride * capacity as u64,
            usage: BufferUsages::VERTEX | BufferUsages::COPY_DST | BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        self.object_capacity = capacity;
        true
    }

    pub fn create_material_bind_group(
        &self,
        device: &Device,
        textures: [&TextureView; engine_assets::MATERIAL_TEXTURE_SLOTS],
        samplers: [&Sampler; engine_assets::MATERIAL_TEXTURE_SLOTS],
        uniform: &Buffer,
    ) -> BindGroup {
        let entries =
            std::array::from_fn::<_, { engine_assets::MATERIAL_TEXTURE_SLOTS * 2 + 1 }, _>(|i| {
                let resource = if i == textures.len() * 2 {
                    uniform.as_entire_binding()
                } else if i.is_multiple_of(2) {
                    BindingResource::TextureView(textures[i / 2])
                } else {
                    BindingResource::Sampler(samplers[i / 2])
                };
                BindGroupEntry {
                    binding: i as u32,
                    resource,
                }
            });
        device.create_bind_group(&BindGroupDescriptor {
            label: Some("glTF Material Bind Group"),
            layout: &self.material_bind_group_layout,
            entries: &entries,
        })
    }

    #[cfg_attr(
        feature = "profiling",
        tracing::instrument(level = "trace", target = "ube::frame", name = "upload", skip_all)
    )]
    pub fn update_camera(
        &mut self,
        queue: &Queue,
        camera: &Camera,
        aspect_ratio: f32,
        draws: &[crate::frame_draws::Draw],
    ) -> bool {
        self.uniform_growths = 0;
        if draws.len() > self.object_capacity
            || draws.len() as u64 * self.object_stride > self.uniform_limit
        {
            return false;
        }
        self.uniform_bytes.clear();
        if self.uniform_bytes.capacity() < draws.len() {
            if self.uniform_bytes.try_reserve_exact(draws.len()).is_err() {
                return false;
            }
            self.uniform_growths = 1;
        }
        self.uniform_bytes
            .extend(draws.iter().map(|d| InstanceData {
                model: d.transform,
                normal: d.normal,
            }));
        queue.write_buffer(
            &self.camera_buffer,
            0,
            bytemuck::bytes_of(&CameraUniform {
                view_projection: camera.view_projection(aspect_ratio),
                eye: camera.position(),
                diffuse_bands: self.diffuse_bands.into(),
            }),
        );
        if !self.uniform_bytes.is_empty() {
            queue.write_buffer(
                &self.instance_buffer,
                0,
                bytemuck::cast_slice(&self.uniform_bytes),
            );
        }
        true
    }
    pub fn instance_buffer(&self) -> &Buffer {
        &self.instance_buffer
    }

    pub fn pipeline(&self, mirrored: bool, double_sided: bool, blend: bool) -> &RenderPipeline {
        &self.pipelines
            [usize::from(mirrored) + 2 * usize::from(double_sided) + 4 * usize::from(blend)]
    }

    pub fn camera_bind_group(&self) -> &BindGroup {
        &self.camera_bind_group
    }
    pub(crate) fn encode_debug_lines<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        vertices: &'a Buffer,
        count: usize,
    ) {
        self.debug_lines
            .encode(pass, &self.camera_bind_group, vertices, count);
    }
}

fn grown_capacity(current: usize, needed: usize, stride: u64, max_bytes: u64) -> Option<usize> {
    if stride == 0 {
        return None;
    }
    let maximum = max_bytes.min(u64::from(u32::MAX)) / stride;
    let needed = needed.max(1);
    if u64::try_from(needed).ok()? > maximum {
        return None;
    }
    let desired = needed.max(current.checked_mul(2)?);
    Some(desired.min(usize::try_from(maximum).ok()?))
}

#[cfg(test)]
mod capacity_tests {
    use super::*;
    #[test]
    fn growth_is_checked_against_gpu_and_offset_limits() {
        assert_eq!(grown_capacity(1, 3, 256, 4096), Some(3));
        assert_eq!(grown_capacity(4, 5, 256, 4096), Some(8));
        assert_eq!(grown_capacity(4, 20, 256, 4096), None);
        assert_eq!(grown_capacity(0, 1, 256, 4096), Some(1));
        assert_eq!(grown_capacity(usize::MAX, 1, 256, u64::MAX), None);
        assert_eq!(grown_capacity(0, u32::MAX as usize, 256, u64::MAX), None);
        assert_eq!(grown_capacity(0, 2, u64::MAX, u64::MAX), None);
        assert_eq!(grown_capacity(0, 1, 0, 4096), None);
        assert_eq!(grown_capacity(8, 9, 256, 2560), Some(10));
    }
}
