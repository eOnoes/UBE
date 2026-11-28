//! Resolve the closest covered triangle at a physical viewport pixel using the
//! same sorted instances, camera uniforms, materials and skin poses as the color pass.
use crate::frame_draws::{FrameDraws, FrameResources, GeometryPass};
use crate::pipeline::GeometryPipeline;

pub(crate) fn pick(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    geometry: &GeometryPipeline,
    resources: &FrameResources<'_>,
    frame: &FrameDraws,
    size: [u32; 2],
    pixel: [u32; 2],
) -> Result<Option<usize>, String> {
    let [width, height] = size;
    let [x, y] = pixel;
    if x >= width || y >= height {
        return Err("pick outside the viewport".into());
    }
    if frame.draws.is_empty() {
        return Ok(None);
    }
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Inspector selection IDs"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R32Uint,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let depth = crate::depth::DepthTexture::new(device, width, height, 1);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("Inspector selection readback"),
        size: 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Inspector pixel selection"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth.view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_scissor_rect(x, y, 1, 1);
        frame.encode_pass(
            &mut pass,
            geometry,
            resources,
            true,
            GeometryPass::Pick(device),
        );
    }
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d { x, y, z: 0 },
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: Default::default(),
        },
        wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    let submission = queue.submit([encoder.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(std::time::Duration::from_secs(5)),
        })
        .map_err(|e| e.to_string())?;
    rx.recv_timeout(std::time::Duration::from_secs(1))
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    let bytes = buffer
        .slice(..)
        .get_mapped_range()
        .map_err(|e| e.to_string())?;
    let id = u32::from_le_bytes(bytes[..4].try_into().expect("one pixel"));
    Ok(id.checked_sub(1).map(|index| index as usize))
}
