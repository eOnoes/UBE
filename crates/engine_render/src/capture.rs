//! Bounded production geometry capture/readback, shared by native and offscreen hosts.
use crate::{
    Camera, FrameDrawLimits, RenderItems, depth, frame_draws, gpu_assets::GpuAssets,
    gpu_failure::GpuFailure, pipeline::GeometryPipeline,
};
use std::{rc::Rc, time::Duration};
pub struct CapturedFrame {
    pub sun_shadow: crate::SunShadowStats,
    pub flashlight_shadow: crate::ShadowStats,
    pub width: u32,
    pub height: u32,
    pub rgba8: Vec<u8>,
    pub srgb: bool,
    pub draw_calls: usize,
    pub triangles: u64,
}
fn validate_dimensions(width: u32, height: u32, limit: u32) -> Result<(), String> {
    if width == 0 || height == 0 || width > 4096 || height > 4096 || width.max(height) > limit {
        return Err("capture dimensions must be1..4096 and fit the device".into());
    }
    Ok(())
}
pub(crate) struct Target {
    texture: wgpu::Texture,
    pub(crate) view: wgpu::TextureView,
    pub(crate) depth: depth::DepthTexture,
    pub(crate) scene_color: crate::tone_map::SceneColor,
    pub(crate) width: u32,
    pub(crate) height: u32,
    bgra: bool,
}
impl Target {
    pub(crate) fn with_format(
        device: &wgpu::Device,
        width: u32,
        height: u32,
        format: wgpu::TextureFormat,
        tone_mapper: &crate::tone_map::ToneMapper,
    ) -> Result<Self, String> {
        validate_dimensions(width, height, device.limits().max_texture_dimension_2d)?;
        if !matches!(
            format,
            wgpu::TextureFormat::Rgba8Unorm
                | wgpu::TextureFormat::Rgba8UnormSrgb
                | wgpu::TextureFormat::Bgra8Unorm
                | wgpu::TextureFormat::Bgra8UnormSrgb
        ) {
            return Err("capture requires RGBA8 or BGRA8".into());
        }

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Scene capture color"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        Ok(Self {
            texture,
            view,
            depth: depth::DepthTexture::new(device, width, height, tone_mapper.mode.sample_count()),
            scene_color: tone_mapper.target(device, width, height),
            width,
            height,
            bgra: matches!(
                format,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
            ),
        })
    }
    #[cfg(feature = "resource-churn")]
    pub(crate) fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }
    pub(crate) fn pixels(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Vec<u8>, String> {
        let stride = (self.width * 4).next_multiple_of(256);
        if u64::from(stride) * u64::from(self.height) > device.limits().max_buffer_size {
            return Err("capture readback exceeds device buffer limit".into());
        }
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Scene capture readback"),
            size: u64::from(stride) * u64::from(self.height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(20)),
            })
            .map_err(|e| e.to_string())?;
        rx.recv_timeout(Duration::from_secs(2))
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let mapped = buffer
            .slice(..)
            .get_mapped_range()
            .map_err(|e| e.to_string())?;
        let mut bytes = Vec::with_capacity((self.width * self.height * 4) as usize);
        for row in mapped.chunks_exact(stride as usize) {
            bytes.extend_from_slice(&row[..self.width as usize * 4]);
        }
        drop(mapped);
        buffer.unmap();
        if self.bgra {
            for pixel in bytes.as_chunks_mut::<4>().0 {
                pixel.swap(0, 2);
            }
        }
        Ok(bytes)
    }
}

pub(crate) struct Context<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub geometry: &'a mut GeometryPipeline,
    pub assets: &'a GpuAssets,
    pub fallback: &'a Rc<crate::model::GpuMaterial>,
    pub failure: &'a GpuFailure,
    pub limits: FrameDrawLimits,
    pub format: wgpu::TextureFormat,
    pub tone_mapper: &'a crate::tone_map::ToneMapper,
}
pub(crate) struct Request<'a> {
    pub items: RenderItems<'a>,
    pub camera: &'a Camera,
    pub width: u32,
    pub height: u32,
    pub clear: [f64; 4],
}
pub(crate) fn draw_with_lines(
    mut context: Context<'_>,
    request: Request<'_>,
    lines: &[crate::DebugLine],
) -> Result<CapturedFrame, String> {
    validate_request(&context, &request, lines)?;
    let target = Target::with_format(
        context.device,
        request.width,
        request.height,
        context.format,
        context.tone_mapper,
    )?;
    let (stats, _) = encode_frame(
        &mut context,
        &request,
        lines,
        &target,
        &mut Default::default(),
    )?;
    let rgba8 = target.pixels(context.device, context.queue)?;
    if let Some(error) = context.failure.message() {
        return Err(error);
    }
    Ok(CapturedFrame {
        sun_shadow: stats.sun_shadow,
        flashlight_shadow: stats.flashlight_shadow,
        width: request.width,
        height: request.height,
        rgba8,
        srgb: context.format.is_srgb(),
        draw_calls: stats.draw_calls,
        triangles: stats.triangles,
    })
}

/// Work submitted for an offscreen game frame, measured through GPU completion.
pub struct SceneFrameStats {
    pub memory: crate::DrawMemory,
    pub draw_calls: usize,
    pub triangles: u64,
    pub visible_skinned_primitives: usize,
    pub sun_shadow: crate::ShadowStats,
    pub flashlight_shadow: crate::ShadowStats,
}

#[cfg(feature = "headless")]
#[derive(Default)]
pub(crate) struct SceneFrameBuffer {
    target: Option<Target>,
    pub(crate) draws: frame_draws::FrameDraws,
}

#[cfg(feature = "headless")]
impl SceneFrameBuffer {
    pub(crate) fn render(
        &mut self,
        mut context: Context<'_>,
        request: Request<'_>,
    ) -> Result<SceneFrameStats, String> {
        validate_request(&context, &request, &[])?;
        if self
            .target
            .as_ref()
            .is_none_or(|t| (t.width, t.height) != (request.width, request.height))
        {
            self.target = Some(Target::with_format(
                context.device,
                request.width,
                request.height,
                context.format,
                context.tone_mapper,
            )?);
        }
        let (stats, submission) = encode_frame(
            &mut context,
            &request,
            &[],
            self.target.as_ref().unwrap(),
            &mut self.draws,
        )?;
        context
            .device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: Some(Duration::from_secs(20)),
            })
            .map_err(|e| e.to_string())?;
        if let Some(error) = context.failure.message() {
            return Err(error);
        }
        Ok(stats)
    }
}

fn validate_request(
    context: &Context<'_>,
    request: &Request<'_>,
    lines: &[crate::DebugLine],
) -> Result<(), String> {
    crate::debug_lines::validate(lines).map_err(|e| e.to_string())?;
    if let Some(error) = context.failure.message() {
        return Err(error);
    }
    if !request
        .clear
        .iter()
        .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
    {
        return Err("invalid capture clear color".into());
    }
    Ok(())
}

fn encode_frame(
    context: &mut Context<'_>,
    request: &Request<'_>,
    lines: &[crate::DebugLine],
    target: &Target,
    frame: &mut frame_draws::FrameDraws,
) -> Result<(SceneFrameStats, wgpu::SubmissionIndex), String> {
    let resources = frame_draws::FrameResources {
        models: &context.assets.models,
        resources: &context.assets.resources,
        fallback: context.fallback,
    };
    let limit = context.limits.record_limit(
        context.geometry.object_stride(),
        context.device.limits().max_buffer_size,
    );
    let aspect = request.width as f32 / request.height as f32;
    frame_draws::prepare(
        frame,
        request.items,
        &resources,
        request.camera,
        aspect,
        limit,
        true,
    );
    if frame.stats.truncated
        || !context
            .geometry
            .ensure_capacity(context.device, frame.draws.len())
        || !context
            .geometry
            .update_camera(context.queue, request.camera, aspect, &frame.draws)
    {
        return Err("capture frame admission failed; partial scenes are not accepted".into());
    }
    let mut encoder = context.device.create_command_encoder(&Default::default());
    let (sun_shadow, flashlight_shadow) = context.geometry.encode_shadows(
        context.device,
        context.queue,
        &mut encoder,
        request.camera,
        aspect,
        request.items,
        &resources,
        limit,
        None,
    );
    if flashlight_shadow.truncated {
        return Err("capture flashlight caster budget exceeded".into());
    }
    if sun_shadow.truncated {
        return Err("capture sun caster budget exceeded".into());
    }
    let debug_vertices =
        crate::debug_lines::upload(context.device, lines).map_err(|e| e.to_string())?;
    let (draw_calls, triangles) = {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Exact tick scene capture"),
            color_attachments: &[Some(target.scene_color.attachment(wgpu::Color {
                r: request.clear[0],
                g: request.clear[1],
                b: request.clear[2],
                a: request.clear[3],
            }))],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &target.depth.view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        let (calls, triangles) = frame.encode(&mut pass, context.geometry, &resources, true);
        if let Some(vertices) = &debug_vertices {
            context
                .geometry
                .encode_debug_lines(&mut pass, vertices, lines.len());
        }
        (calls + usize::from(debug_vertices.is_some()), triangles)
    };
    target.scene_color.resolve(&mut encoder, &target.view, None);
    let submission = context.queue.submit([encoder.finish()]);
    let (color_bytes, depth_bytes) = crate::tone_map::attachment_bytes(
        target.width,
        target.height,
        context.tone_mapper.mode.sample_count(),
    );
    let output_bytes = u64::from(target.width) * u64::from(target.height) * 4;
    Ok((
        SceneFrameStats {
            memory: crate::DrawMemory::measured(
                frame.stats.retained_staging_bytes,
                context.geometry.uniform_cpu_bytes(),
                context.geometry.uniform_gpu_bytes() + color_bytes + depth_bytes + output_bytes,
                sun_shadow,
                flashlight_shadow,
            ),
            sun_shadow,
            flashlight_shadow,
            draw_calls,
            triangles,
            visible_skinned_primitives: frame.stats.visible_skinned_primitives,
        },
        submission,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn capture_dimensions_reject_invalid_or_device_exceeding_requests() {
        for (w, h, limit) in [
            (0, 1, 4096),
            (1, 0, 4096),
            (4097, 1, 8192),
            (u32::MAX, 1, 8192),
            (1024, 1024, 512),
        ] {
            assert!(validate_dimensions(w, h, limit).is_err());
        }
        assert!(validate_dimensions(4096, 4096, 4096).is_ok());
    }
}
