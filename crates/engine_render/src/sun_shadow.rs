//! Directional and camera-mounted shadow maps sharing one bounded caster path.
use super::{GeometryPipeline, InstanceData};
use crate::{
    Camera, RenderItems,
    culling::Frustum,
    frame_draws::{DrawView, FrameDraws, FrameResources},
};
use bytemuck::{Pod, Zeroable};
use engine_core::SunShadowSettings;
use glam::{Mat4, Vec3, Vec4};
use std::cell::OnceCell;
use wgpu::util::DeviceExt;

const SIZE: u32 = 2048;
const FLASH_SIZE: u32 = 1024;
const FLASH_SLOT: usize = 3;
pub(super) const UNIFORM_BYTES: u64 = size_of::<[Uniform; 4]>() as u64;
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniform {
    clip: [[f32; 4]; 4],
    receiver_end: [f32; 4],
    slope_u: [f32; 4],
    slope_v: [f32; 4],
    // Depth bias, world-space normal bias, sun inverse fade length or spotlight depth factor, enabled.
    params: [f32; 4],
}

fn fitted_views(
    camera: &Camera,
    aspect: f32,
    sun: Vec3,
    settings: SunShadowSettings,
) -> Option<[Uniform; 3]> {
    let near = camera.settings().near_plane;
    let far = settings.distance.min(camera.settings().far_plane);
    let mut views = [Uniform::zeroed(); 3];
    let ends = if settings.cascades {
        [0.15, 0.42, 1.]
    } else {
        [1., 1., 1.]
    };
    let mut start = near;
    let mut previous_end = near;
    for i in 0..settings.map_count() {
        let end = if ends[i] == 1. {
            far
        } else {
            near + (far - near) * ends[i]
        };
        let fade = 0.1 * (end - previous_end);
        views[i] = fitted_slice(camera, aspect, sun, settings, start..end, fade)?;
        start = end - fade;
        previous_end = end;
    }
    Some(views)
}

fn fitted_slice(
    camera: &Camera,
    aspect: f32,
    sun: Vec3,
    settings: SunShadowSettings,
    range: std::ops::Range<f32>,
    fade: f32,
) -> Option<Uniform> {
    let eye = Vec3::from(camera.position());
    let forward = (Vec3::from(camera.target()) - eye).try_normalize()?;
    let toward = sun.try_normalize()?;
    let camera_settings = camera.settings();
    let near = range.start;
    let far = range.end;
    if far <= near || !aspect.is_finite() || aspect <= 0. {
        return None;
    }
    let tan = (camera_settings.vertical_fov_degrees.to_radians() * 0.5).tan();
    let diagonal2 = tan * tan * (1. + aspect * aspect);
    // Fit a rotation-invariant sphere to the frustum slice, then reserve the PCF border.
    let along = (0.5 * (far + near) * (1. + diagonal2)).min(far);
    let radius = ((far - along).powi(2) + far * far * diagonal2).sqrt();
    let extent = radius * SIZE as f32 / (SIZE - 4) as f32;
    let center = eye + along * forward;
    let up = if toward.y.abs() > 0.95 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let right = up.cross(toward).normalize();
    let up = toward.cross(right);
    let step = 2. * extent / SIZE as f32;
    let snap = |axis: Vec3| (axis.dot(center) / step).round() * step;
    let x = right.extend(-snap(right)) / extent;
    let y = up.extend(-snap(up)) / extent;
    // A distant caster can still cast onto a nearby receiver.
    let upstream = settings.distance.min(camera_settings.far_plane);
    let depth = 2. * extent + upstream;
    let z = (-toward).extend(toward.dot(center) + extent + upstream) / depth;
    let clip = Mat4::from_cols(x, y, z, Vec4::W).transpose();
    clip.is_finite().then_some(Uniform {
        clip: clip.to_cols_array_2d(),
        receiver_end: forward.extend(-forward.dot(eye) - far).to_array(),
        slope_u: (right * (2. * extent / depth)).extend(0.).to_array(),
        slope_v: (-up * (2. * extent / depth)).extend(0.).to_array(),
        params: [settings.depth_bias, settings.normal_bias, 1. / fade, 1.],
    })
}
fn flashlight_view(light: crate::lighting::Flashlight) -> Option<Uniform> {
    let eye = light.position;
    let axis = light.forward.try_normalize()?;
    let half_angle = 2. * (light.outer_chord2.sqrt() * 0.5).asin();
    let near = (light.range * 0.01).min(0.04);
    let far = light.range;
    if near <= 0. || far <= near || half_angle <= 0. {
        return None;
    }
    let up = if axis.y.abs() > 0.95 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let right = axis.cross(up).normalize();
    let up = right.cross(axis);
    let clip = glam::camera::rh::proj::directx::perspective(2. * half_angle, 1., near, far)
        * Mat4::from_rows(
            right.extend(-right.dot(eye)),
            up.extend(-up.dot(eye)),
            (-axis).extend(axis.dot(eye)),
            Vec4::W,
        );
    let depth_factor = near * far / (far - near);
    // In perspective depth z = A - B/d. The receiving plane gives 1/d as an
    // affine function of shadow UV, so each filter tap can use its own depth.
    let scale = 2. * half_angle.tan() * depth_factor;
    clip.is_finite().then_some(Uniform {
        clip: clip.to_cols_array_2d(),
        receiver_end: eye.extend(1.).to_array(),
        slope_u: (-right * scale).extend(0.).to_array(),
        slope_v: (up * scale).extend(0.).to_array(),
        params: [0.002, 0.004, depth_factor, 1.],
    })
}

#[derive(Debug, Default, Clone, Copy)]
pub struct ShadowStats {
    /// Shared staging is charged once, to the sun if its maps are allocated.
    pub retained_cpu_bytes: usize,
    pub examined_instances: usize,
    /// Draw submissions in each distance range, nearest first.
    pub cascade_draw_calls: [usize; 3],
    pub culled_instances: usize,
    pub draw_calls: usize,
    pub triangles: u64,
    pub truncated: bool,
    /// Shadow depth layers, view uniforms and caster transform buffers.
    pub gpu_bytes: u64,
}
pub(crate) struct ShadowMaps {
    pub(super) uniform: wgpu::Buffer,
    pub(super) map: wgpu::TextureView,
    pub(super) sampler: wgpu::Sampler,
    pub(super) flashlight_map: wgpu::TextureView,
    pub(crate) settings: engine_core::RenderSettings,
    caster: Option<CasterPass>,
}
struct CasterPass {
    layout: wgpu::BindGroupLayout,
    layers: Vec<Layer>,
    rigid: OnceCell<[wgpu::RenderPipeline; 4]>,
    skinned: OnceCell<[wgpu::RenderPipeline; 4]>,
    instances: Vec<InstanceData>,
    frame: FrameDraws,
}
struct Layer {
    target: wgpu::TextureView,
    group: wgpu::BindGroup,
    clip: wgpu::Buffer,
    buffer: wgpu::Buffer,
}
fn instance_buffer(device: &wgpu::Device, size: u64) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Sun caster transforms"),
        size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::VERTEX,
        mapped_at_creation: false,
    })
}
impl ShadowMaps {
    pub(super) fn new(device: &wgpu::Device, settings: engine_core::RenderSettings) -> Self {
        let sun_count = settings.sun_shadow.map_or(0, SunShadowSettings::map_count);
        let depth_texture = |label, size, layers| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: layers,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: crate::depth::DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        let texture = depth_texture(
            "Sun depth",
            if sun_count > 0 { SIZE } else { 1 },
            sun_count.max(1) as u32,
        );
        let flashlight = settings
            .flashlight_shadow
            .then(|| depth_texture("Flashlight depth", FLASH_SIZE, 1));
        let layer_view = |texture: &wgpu::Texture, index| {
            texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: index as u32,
                array_layer_count: Some(1),
                ..Default::default()
            })
        };
        let flashlight_map = layer_view(flashlight.as_ref().unwrap_or(&texture), 0);
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Near sun view"),
            contents: bytemuck::bytes_of(&[Uniform::zeroed(); 4]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let caster = (settings.shadow_map_count() > 0).then(|| {
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Sun caster view"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 6,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });
            let layers = (0..settings.shadow_map_count())
                .map(|index| {
                    let clip = device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("Sun caster matrix"),
                        size: 64,
                        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    });
                    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Sun caster view"),
                        layout: &layout,
                        entries: &[wgpu::BindGroupEntry {
                            binding: 6,
                            resource: clip.as_entire_binding(),
                        }],
                    });
                    let target = if index < sun_count {
                        layer_view(&texture, index)
                    } else {
                        flashlight_map.clone()
                    };
                    Layer {
                        clip,
                        group,
                        target,
                        buffer: instance_buffer(device, size_of::<InstanceData>() as u64),
                    }
                })
                .collect();
            CasterPass {
                layout,
                layers,
                rigid: OnceCell::new(),
                skinned: OnceCell::new(),
                instances: Vec::new(),
                frame: FrameDraws::default(),
            }
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Sun depth comparison"),
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        Self {
            settings,
            flashlight_map,
            uniform,
            map: texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            }),
            sampler,
            caster,
        }
    }
    pub(crate) fn caster_bindings(&self, index: usize) -> (&wgpu::BindGroup, &wgpu::Buffer) {
        let caster = self.caster.as_ref().expect("active sun caster pass");
        (&caster.layers[index].group, &caster.layers[index].buffer)
    }
    pub(crate) fn pipeline(&self, flags: u8, skinned: bool) -> &wgpu::RenderPipeline {
        let caster = self.caster.as_ref().expect("active sun caster pass");
        let p = if skinned {
            &caster.skinned
        } else {
            &caster.rigid
        };
        &p.get().expect("prepared sun caster pipelines")[usize::from(flags & 3)]
    }
}
impl GeometryPipeline {
    #[allow(clippy::too_many_arguments)]
    #[cfg_attr(
        feature = "profiling",
        tracing::instrument(
            level = "trace",
            target = "ube::frame",
            name = "shadow_passes",
            skip_all
        )
    )]
    pub(crate) fn encode_shadows(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        camera: &Camera,
        aspect: f32,
        items: RenderItems<'_>,
        resources: &FrameResources<'_>,
        limit: usize,
        mut timestamps: Option<&mut crate::render_profile::PassTimestamps>,
    ) -> (ShadowStats, ShadowStats) {
        let mut sun = ShadowStats::default();
        let mut flash = ShadowStats::default();
        let Some(caster) = self.shadow.caster.as_ref() else {
            return (sun, flash);
        };
        let settings = self.shadow.settings;
        let sun_count = settings.sun_shadow.map_or(0, SunShadowSettings::map_count);
        let mut views = [Uniform::zeroed(); 4];
        if let Some(fit) = settings
            .sun_shadow
            .and_then(|s| fitted_views(camera, aspect, self.lighting.sun.get().into(), s))
        {
            views[..3].copy_from_slice(&fit);
        }
        if settings.flashlight_shadow
            && let Some(fit) = self.lighting.flashlight.get().and_then(flashlight_view)
        {
            views[FLASH_SLOT] = fit;
        }
        // Each light owns its depth and transform buffers. Charge the shared view
        // buffer and reusable CPU staging once, even when both lights are active.
        if sun_count > 0 {
            sun.gpu_bytes = UNIFORM_BYTES;
        } else {
            flash.gpu_bytes = UNIFORM_BYTES;
        }
        for (index, layer) in caster.layers.iter().enumerate() {
            if index < sun_count {
                sun.gpu_bytes += u64::from(SIZE).pow(2) * 4 + 64 + layer.buffer.size();
            } else {
                flash.gpu_bytes += u64::from(FLASH_SIZE).pow(2) * 4 + 64 + layer.buffer.size();
            }
        }
        for index in 0..settings.shadow_map_count() {
            let is_flash = index == sun_count;
            let slot = if is_flash { FLASH_SLOT } else { index };
            let view = views[slot];
            let stats = if is_flash { &mut flash } else { &mut sun };
            if view.params[3] == 0. || stats.truncated {
                continue;
            }
            let caster = self.shadow.caster.as_mut().unwrap();
            let layer = &mut caster.layers[index];
            crate::frame_draws::prepare_view(
                &mut caster.frame,
                items,
                resources,
                limit,
                DrawView {
                    frustum: Some(Frustum::new(Mat4::from_cols_array_2d(&view.clip))),
                    depth: None,
                },
            );
            stats.examined_instances += caster.frame.stats.examined_instances;
            stats.culled_instances += caster.frame.stats.culled_instances;
            let count = caster.frame.draws.len();
            caster.instances.clear();
            if caster.frame.stats.truncated
                || count as u64 * self.object_stride > self.uniform_limit
                || caster.instances.try_reserve_exact(count).is_err()
            {
                if is_flash {
                    views[FLASH_SLOT] = Uniform::zeroed();
                } else {
                    views[..3].fill(Uniform::zeroed());
                }
                stats.truncated = true;
                continue;
            }
            if count as u64 * self.object_stride > layer.buffer.size() {
                let capacity = super::grown_capacity(
                    (layer.buffer.size() / self.object_stride) as usize,
                    count,
                    self.object_stride,
                    self.uniform_limit,
                )
                .expect("checked caster buffer capacity");
                stats.gpu_bytes -= layer.buffer.size();
                layer.buffer = instance_buffer(device, capacity as u64 * self.object_stride);
                stats.gpu_bytes += layer.buffer.size();
            }
            caster
                .instances
                .extend(caster.frame.draws.iter().map(|d| InstanceData {
                    model: d.transform,
                    normal: d.normal,
                }));
            if count > 0 {
                queue.write_buffer(&layer.buffer, 0, bytemuck::cast_slice(&caster.instances));
            }
            queue.write_buffer(&layer.clip, 0, bytemuck::bytes_of(&view.clip));
            caster.rigid.get_or_init(|| {
                Self::make_pipelines(
                    device,
                    self.format,
                    &caster.layout,
                    &self.material_bind_group_layout,
                    None,
                    crate::pipeline::PipelinePass::Shadow,
                    1,
                )
            });
            if let Some((layout, _)) = self.skin.get() {
                caster.skinned.get_or_init(|| {
                    Self::make_pipelines(
                        device,
                        self.format,
                        &caster.layout,
                        &self.material_bind_group_layout,
                        Some(layout),
                        crate::pipeline::PipelinePass::Shadow,
                        1,
                    )
                });
            }
            let frame = &self.shadow.caster.as_ref().unwrap().frame;
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(if is_flash {
                    "Flashlight depth"
                } else {
                    "Sun cascade depth"
                }),
                timestamp_writes: timestamps.as_deref_mut().map(|t| t.writes(slot)),
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow.caster.as_ref().unwrap().layers[index].target,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            let (calls, tris) = frame.encode_pass(
                &mut pass,
                self,
                resources,
                true,
                crate::frame_draws::GeometryPass::Shadow(index),
            );
            if !is_flash {
                stats.cascade_draw_calls[index] = calls;
            }
            stats.draw_calls += calls;
            stats.triangles += tris;
        }
        queue.write_buffer(&self.shadow.uniform, 0, bytemuck::bytes_of(&views));
        let caster = self.shadow.caster.as_ref().unwrap();
        let owner = if sun_count > 0 { &mut sun } else { &mut flash };
        owner.retained_cpu_bytes = caster.instances.capacity() * size_of::<InstanceData>()
            + caster.frame.stats.retained_staging_bytes;
        (sun, flash)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flashlight_projects_its_cone_and_corrects_filter_depth_on_a_tilted_wall() {
        let eye = Vec3::new(1., 2., 3.);
        for axis in [Vec3::NEG_Z, Vec3::Y, Vec3::new(0.4, -0.1, -0.8).normalize()] {
            for angle in [0.02_f32, 24., 89.] {
                let half = angle.to_radians();
                let fit = flashlight_view(crate::lighting::Flashlight {
                    position: eye,
                    forward: axis,
                    range: 30.,
                    outer_chord2: (2. * (half * 0.5).sin()).powi(2),
                })
                .unwrap();
                let matrix = Mat4::from_cols_array_2d(&fit.clip);
                let right = axis
                    .cross(if axis.y.abs() > 0.95 {
                        Vec3::Z
                    } else {
                        Vec3::Y
                    })
                    .normalize();
                let up = right.cross(axis);
                let project = |point: Vec3| {
                    let h = matrix * point.extend(1.);
                    h.truncate() / h.w
                };
                let center = eye + 6. * axis;
                let at_center = project(center);
                assert!(at_center.x.abs() < 0.001 && at_center.y.abs() < 0.001);
                assert!((project(center + 6. * half.tan() * right).x - 1.).abs() < 0.001);
                assert!((project(eye + 0.04 * axis).z).abs() < 1e-4);
                assert!((project(eye + 30. * axis).z - 1.).abs() < 1e-5);
                let normal = (axis + 0.5 * right - 0.25 * up).normalize();
                let slope = glam::Vec2::new(
                    normal.dot(Vec4::from(fit.slope_u).truncate()),
                    normal.dot(Vec4::from(fit.slope_v).truncate()),
                ) / normal.dot(center - eye);
                for offset in [glam::Vec2::new(1., -1.), glam::Vec2::new(-1., 1.)] {
                    let uv = offset / FLASH_SIZE as f32;
                    let ray = axis + (right * uv.x - up * uv.y) * (2. * half.tan());
                    let on_plane = eye + ray * (normal.dot(center - eye) / normal.dot(ray));
                    assert!((project(on_plane).z - (at_center.z + slope.dot(uv))).abs() < 1e-6);
                }
            }
        }
    }
    #[test]
    fn near_sun_fit_contains_slice_corners_and_upstream_casters_for_portrait_and_wide_views() {
        let camera = Camera::new([2., 1., 3.], [2., 1., 2.]);
        for aspect in [0.4, 1., 2.4] {
            for direction in [Vec3::Y, Vec3::NEG_Y, Vec3::new(0.8, 0.18, 0.3).normalize()] {
                let settings = SunShadowSettings::default();
                let fit = fitted_views(&camera, aspect, direction, settings).unwrap()[0];
                let m = Mat4::from_cols_array_2d(&fit.clip);
                let fov = camera.settings().vertical_fov_degrees.to_radians();
                for z in [camera.settings().near_plane, settings.distance] {
                    for x in [-1., 1.] {
                        for y in [-1., 1.] {
                            let receiver = Vec3::from(camera.position())
                                + Vec3::new(
                                    x * aspect * (fov / 2.).tan() * z,
                                    y * (fov / 2.).tan() * z,
                                    -z,
                                );
                            let clip = m.transform_point3(receiver);
                            assert!(
                                clip.x.abs() < 1.
                                    && clip.y.abs() < 1.
                                    && (0.0..=1.).contains(&clip.z)
                            );
                            let caster =
                                m.transform_point3(receiver + settings.distance * direction);
                            assert!(
                                (caster.x - clip.x).abs() < 1e-5
                                    && (caster.y - clip.y).abs() < 1e-5
                            );
                            assert!(caster.z >= -1e-5 && caster.z < clip.z);
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn cascades_contain_the_overlap_and_give_near_receivers_finer_texels() {
        let camera = Camera::new([0.; 3], [0., 0., -1.]);
        let settings = SunShadowSettings {
            distance: 96.,
            cascades: true,
            ..Default::default()
        };
        let near = camera.settings().near_plane;
        for aspect in [0.5, 2.] {
            let views = fitted_views(&camera, aspect, Vec3::Z, settings).unwrap();
            let tan = (0.5 * camera.settings().vertical_fov_degrees.to_radians()).tan();
            let mut previous_end = near;
            let mut start = near;
            let mut previous_texel = 0.;
            for (index, view) in views.iter().enumerate() {
                let end = -view.receiver_end[3];
                let clip = Mat4::from_cols_array_2d(&view.clip);
                let texel = 2. / (SIZE as f32 * clip.x_axis.x);
                assert!(texel > previous_texel && end > previous_end);
                for z in [start, end] {
                    for x in [-1., 1.] {
                        for y in [-1., 1.] {
                            let p = clip.transform_point3(Vec3::new(
                                x * z * tan * aspect,
                                y * z * tan,
                                -z,
                            ));
                            assert!(p.x.abs() < 1. && p.y.abs() < 1. && (0.0..=1.).contains(&p.z));
                        }
                    }
                }
                assert!((view.params[2] * (end - previous_end) * 0.1 - 1.).abs() < 1e-5);
                let shifted = Camera::new([0.2 * texel, 0., 0.], [0.2 * texel, 0., -1.]);
                assert_eq!(
                    view.clip,
                    fitted_views(&shifted, aspect, Vec3::Z, settings).unwrap()[index].clip
                );
                start = end - view.params[2].recip();
                previous_end = end;
                previous_texel = texel;
            }
            assert_eq!(previous_end, settings.distance);
        }
    }
    #[test]
    fn near_sun_fit_snaps_lateral_camera_motion_to_texture_pixels() {
        let settings = SunShadowSettings::default();
        let at = |x| {
            Mat4::from_cols_array_2d(
                &fitted_views(
                    &Camera::new([x, 0., 0.], [x, 0., -1.]),
                    1.,
                    Vec3::Z,
                    settings,
                )
                .unwrap()[0]
                    .clip,
            )
        };
        let a = at(0.);
        let texel = 2. / (SIZE as f32 * a.x_axis.x);
        assert_eq!(a.to_cols_array(), at(texel * 0.2).to_cols_array());
        let delta = at(texel * 1.15).w_axis.x - a.w_axis.x;
        assert!((delta * SIZE as f32 / 2. + 1.).abs() < 1e-5);
    }
}
