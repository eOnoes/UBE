//! Bounded depth-tested world lines, shared by surface and offscreen rendering.
use crate::FrameDrawLimitError;
use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;
pub const MAX_DEBUG_LINES: usize = 65536;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DebugLine {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub color: [f32; 4],
}
pub(crate) fn validate(lines: &[DebugLine]) -> Result<(), FrameDrawLimitError> {
    if lines.len() > MAX_DEBUG_LINES {
        return Err(FrameDrawLimitError("debug line count exceeds65536"));
    }
    for line in lines {
        if line
            .start
            .iter()
            .chain(line.end.iter())
            .any(|v| !v.is_finite() || v.abs() > 1.0e7)
            || line
                .color
                .iter()
                .any(|v| !v.is_finite() || !(0.0..=1.0).contains(v))
        {
            return Err(FrameDrawLimitError(
                "debug line coordinates/colors outside finite bounds",
            ));
        }
    }
    Ok(())
}
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    point: [f32; 3],
    color: [f32; 4],
}
pub(crate) fn upload(
    device: &wgpu::Device,
    lines: &[DebugLine],
) -> Result<Option<wgpu::Buffer>, FrameDrawLimitError> {
    validate(lines)?;
    if lines.is_empty() {
        return Ok(None);
    }
    let count = lines.len() * 2;
    if count as u64 * size_of::<Vertex>() as u64 > device.limits().max_buffer_size {
        return Err(FrameDrawLimitError(
            "debug line buffer exceeds device limit",
        ));
    }
    let mut vertices = Vec::new();
    vertices
        .try_reserve_exact(count)
        .map_err(|_| FrameDrawLimitError("debug vertex allocation failed"))?;
    for line in lines {
        vertices.push(Vertex {
            point: line.start,
            color: line.color,
        });
        vertices.push(Vertex {
            point: line.end,
            color: line.color,
        });
    }
    Ok(Some(device.create_buffer_init(
        &wgpu::util::BufferInitDescriptor {
            label: Some("Bounded world debug lines"),
            contents: bytemuck::cast_slice(&vertices),
            usage: wgpu::BufferUsages::VERTEX,
        },
    )))
}
pub(crate) struct DebugLinePipeline {
    pipeline: wgpu::RenderPipeline,
}
impl DebugLinePipeline {
    pub(crate) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        camera: &wgpu::BindGroupLayout,
        samples: u32,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("World debug line shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("debug_lines.wgsl").into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("World debug line layout"),
            bind_group_layouts: &[Some(camera)],
            immediate_size: 0,
        });
        const ATTR: [wgpu::VertexAttribute; 2] =
            wgpu::vertex_attr_array![0=>Float32x3,1=>Float32x4];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Depth tested world debug lines"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &ATTR,
                })],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                ..Default::default()
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: crate::depth::DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: samples,
                ..Default::default()
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline }
    }
    pub(crate) fn encode<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        camera: &'a wgpu::BindGroup,
        vertices: &'a wgpu::Buffer,
        count: usize,
    ) {
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.draw(0..(count * 2) as u32, 0..1);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "headless")]
    #[test]
    #[ignore = "explicit production GPU check; no desktop window"]
    fn world_debug_lines_use_real_depth_and_empty_or_rejected_input_preserves_pixels() {
        use crate::{Camera, RenderItem, headless_assets::HeadlessAssetHost};
        let mut host = HeadlessAssetHost::new().unwrap();
        let camera = Camera::new([0., 0., 4.], [0., 0., 0.]);
        let items = [RenderItem {
            material_override: None,
            model_index: 0,
            pose: None,
            transform: glam::Mat4::IDENTITY.to_cols_array_2d(),
        }];
        let clear = [0., 0., 0., 1.];
        let baseline = host
            .capture_scene(&camera, &items, 128, 128, clear)
            .unwrap();
        let empty = host
            .capture_scene_with_lines(&camera, &items, 128, 128, clear, &[])
            .unwrap();
        assert_eq!(baseline.rgba8, empty.rgba8);
        assert_eq!(baseline.draw_calls, empty.draw_calls);
        let line = DebugLine {
            start: [-0.1, 0., -2.],
            end: [0.1, 0., -2.],
            color: [0., 1., 0., 1.],
        };
        let hidden = host
            .capture_scene_with_lines(&camera, &items, 128, 128, clear, &[line])
            .unwrap();
        assert_eq!(
            baseline.rgba8, hidden.rgba8,
            "solid cube must occlude the line"
        );
        let visible = DebugLine {
            start: [-0.1, 0., 1.],
            end: [0.1, 0., 1.],
            ..line
        };
        let front = host
            .capture_scene_with_lines(&camera, &items, 128, 128, clear, &[visible])
            .unwrap();
        let changed = baseline
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .zip(front.rgba8.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a != b)
            .count();
        assert!(changed > 2);
        // The line passes through HDR tone mapping before display.
        for (before, after) in baseline
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .zip(front.rgba8.as_chunks::<4>().0)
        {
            if before != after {
                assert!(after[0] == 0 && after[1] > 128 && after[2] == 0 && after[3] == 255);
            }
        }
        assert_eq!(front.draw_calls, baseline.draw_calls + 1);
        assert_eq!(front.triangles, baseline.triangles);
        let bad = DebugLine {
            start: [f32::NAN, 0., 0.],
            ..line
        };
        assert!(
            host.capture_scene_with_lines(&camera, &items, 128, 128, clear, &[bad])
                .is_err()
        );
        let recovered = host
            .capture_scene(&camera, &items, 128, 128, clear)
            .unwrap();
        assert_eq!(baseline.rgba8, recovered.rgba8);
        host.set_anti_aliasing(engine_core::AntiAliasing::Msaa4)
            .unwrap();
        let capture = |host: &mut crate::HeadlessAssetHost, lines: &[DebugLine]| {
            host.capture_scene_with_lines(&camera, &items, 128, 128, clear, lines)
                .unwrap()
                .rgba8
        };
        let aa_baseline = capture(&mut host, &[]);
        assert!(aa_baseline == capture(&mut host, &[line]));
        assert!(aa_baseline != capture(&mut host, &[visible]));
        if let Some(folder) = std::env::var_os("UBE_NAV_DEBUG_EVIDENCE") {
            let folder = std::path::PathBuf::from(folder);
            std::fs::create_dir_all(&folder).unwrap();
            for (name, frame) in [("baseline", baseline), ("hidden", hidden), ("front", front)] {
                std::fs::write(folder.join(format!("{name}.rgba")), frame.rgba8).unwrap();
            }
            std::fs::write(folder.join("depth.txt"), format!("width=128 height=128 changed_pixels={changed} depth_occlusion=true empty_exact=true rejected_input_recovery=true\n")).unwrap();
        }
    }
    #[test]
    fn debug_line_input_rejects_nonfinite_colors_coordinates_and_excess_work() {
        let line = DebugLine {
            start: [0.; 3],
            end: [1.; 3],
            color: [1.; 4],
        };
        assert!(validate(&[]).is_ok());
        assert!(validate(&[line]).is_ok());
        for v in [f32::NAN, f32::INFINITY, 1.0e8] {
            let mut bad = line;
            bad.end[1] = v;
            assert!(validate(&[bad]).is_err());
        }
        for v in [f32::NAN, -0.1, 1.1] {
            let mut bad = line;
            bad.color[0] = v;
            assert!(validate(&[bad]).is_err());
        }
        assert!(validate(&vec![line; MAX_DEBUG_LINES + 1]).is_err());
    }
}
