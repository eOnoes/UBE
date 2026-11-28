//! Explicit DX12 texture readback. No window, surface, input or desktop access.
use super::*;
use std::time::Duration;

fn allowance(bytes: usize) -> UploadAllowance {
    UploadAllowance {
        bytes,
        deadline: Instant::now() + Duration::from_secs(2),
    }
}

#[test]
#[ignore = "explicit headless DX12 DDS fallback readback; never creates a window"]
fn dds_rgba_fallback_readback_without_bc_device_feature() {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::DX12;
    let instance = wgpu::Instance::new(desc);
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .unwrap();
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
    assert!(
        !device
            .features()
            .contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
    );
    let errors = crate::gpu_failure::GpuFailure::install(&device);
    let geometry =
        GeometryPipeline::new(&device, wgpu::TextureFormat::Rgba8Unorm, 2, 1024 * 1024).unwrap();
    let mut pool = ResourcePool::default();
    for (dxgi, block) in [
        (80u32, vec![128, 128, 0, 0, 0, 0, 0, 0]),
        (
            83,
            vec![64, 64, 0, 0, 0, 0, 0, 0, 192, 192, 0, 0, 0, 0, 0, 0],
        ),
        (99, vec![64, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
    ] {
        let mut bytes = vec![0u8; 148];
        bytes[..4].copy_from_slice(b"DDS ");
        bytes[84..88].copy_from_slice(b"DX10");
        for (offset, value) in [
            (4, 124u32),
            (12, 1),
            (16, 3),
            (28, 1),
            (76, 32),
            (80, 4),
            (128, dxgi),
            (132, 3),
            (140, 1),
            (144, 3),
        ] {
            bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        bytes.extend(block);
        let dds = engine_assets::DdsTexture::parse(&bytes, 4096).unwrap();
        let source = Arc::new(dds.to_rgba8(4096).unwrap());
        let expected = match dxgi {
            80 => [128, 128, 128, 255],
            83 => [64, 192, 0, 255],
            _ => [0, 0, 0, 255],
        };
        assert_eq!(source.rgba8, expected.repeat(3));
        let asset = TextureAsset {
            image: source.clone(),
            color_space: dds.color_space,
        };
        let mut upload = ModelUpload::texture(&asset, &device).unwrap();
        let mut written = 0;
        while !upload.complete() {
            let p = upload
                .step(&device, &queue, &geometry, None, &mut pool, allowance(4))
                .unwrap();
            assert!(p.bytes <= 4);
            written += p.bytes;
        }
        let image = upload.finish_texture();
        assert_eq!(
            (written, image.bytes, image.texture.mip_level_count()),
            (16, 16, 2)
        );
        read_levels(&device, &queue, &image, &source, dds.color_space);
    }
    assert!(errors.message().is_none(), "{:?}", errors.message());
    eprintln!(
        "DDS_RGBA_FALLBACK_GPU_PASS bc_device_feature=false formats=3 levels=2 max_write=4 window_created=false"
    );
}
fn read_levels(
    device: &Device,
    queue: &Queue,
    image: &GpuTexture,
    source: &TextureData,
    space: TextureColorSpace,
) {
    for level in 0..=source.mips.len() {
        let expected = source.level(level, space).unwrap();
        let stride = (expected.width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("Mip proof readback"),
            size: u64::from(stride) * u64::from(expected.height),
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            TexelCopyTextureInfo {
                texture: &image.texture,
                mip_level: level as u32,
                origin: wgpu::Origin3d::ZERO,
                aspect: TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: Some(expected.height),
                },
            },
            Extent3d {
                width: expected.width,
                height: expected.height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = tx.send(result);
            });
        device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(10)),
            })
            .unwrap();
        rx.recv_timeout(Duration::from_secs(1)).unwrap().unwrap();
        let mapped = buffer.slice(..).get_mapped_range().unwrap();
        for row in 0..expected.height as usize {
            let n = expected.width as usize * 4;
            assert_eq!(
                &mapped[row * stride as usize..][..n],
                &expected.rgba8[row * n..][..n],
                "mip {level}, row {row}, {space:?}"
            );
        }
        drop(mapped);
        buffer.unmap();
    }
}

#[test]
#[ignore = "explicit headless DX12 upload/readback; never creates a window"]
fn mip_upload_readback_sharing_cancellation_and_budget() {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::DX12;
    let instance = wgpu::Instance::new(desc);
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .unwrap();
    eprintln!("MIP_GPU_ADAPTER {:?}", adapter.get_info());
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
    let errors = crate::gpu_failure::GpuFailure::install(&device);
    let geometry =
        GeometryPipeline::new(&device, wgpu::TextureFormat::Rgba8Unorm, 2, 1024 * 1024).unwrap();
    let rgba8 = (0..15)
        .flat_map(|i| {
            if i % 2 == 0 {
                [255, 255, 255, 0]
            } else {
                [0, 0, 0, 255]
            }
        })
        .collect();
    let source = Arc::new(
        TextureData {
            compressed: None,
            width: 5,
            height: 3,
            rgba8,
            mips: Vec::new(),
        }
        .generate_mips(1024)
        .unwrap(),
    );
    assert_eq!(source.upload_bytes(), 72);
    assert_ne!(source.mips[0].srgb, source.mips[0].linear);
    let cpu_weak = Arc::downgrade(&source);
    let asset = TextureAsset {
        image: source.clone(),
        color_space: TextureColorSpace::Srgb,
    };
    let mut pool = ResourcePool::default();
    let mut a = ModelUpload::texture(&asset, &device).unwrap();
    let first = a
        .step(&device, &queue, &geometry, None, &mut pool, allowance(4))
        .unwrap();
    assert_eq!(first.bytes, 4);
    let weak = Rc::downgrade(&a.images[0]);
    let mut b = ModelUpload::texture(&asset, &device).unwrap();
    let next = b
        .step(&device, &queue, &geometry, None, &mut pool, allowance(4))
        .unwrap();
    assert_eq!((next.bytes, next.reused), (4, 4));
    drop(a);
    assert!(weak.upgrade().is_some());
    let mut written = first.bytes + next.bytes;
    while !b.complete() {
        let step = b
            .step(&device, &queue, &geometry, None, &mut pool, allowance(4))
            .unwrap();
        assert!(step.bytes <= 4);
        written += step.bytes;
    }
    assert_eq!(written, 72);
    let image = b.finish_texture();
    assert!(image.ready.get());
    assert_eq!(image.texture.mip_level_count(), 3);
    read_levels(&device, &queue, &image, &source, TextureColorSpace::Srgb);
    let mut reuse = ModelUpload::texture(&asset, &device).unwrap();
    let step = reuse
        .step(&device, &queue, &geometry, None, &mut pool, allowance(0))
        .unwrap();
    assert_eq!((step.bytes, step.reused), (0, 72));
    assert!(reuse.complete());
    let duplicate = reuse.finish_texture();
    assert!(Rc::ptr_eq(&image, &duplicate));
    let linear = TextureAsset {
        image: source.clone(),
        color_space: TextureColorSpace::Linear,
    };
    let mut upload = ModelUpload::texture(&linear, &device).unwrap();
    while !upload.complete() {
        let step = upload
            .step(&device, &queue, &geometry, None, &mut pool, allowance(4))
            .unwrap();
        assert!(step.bytes <= 4);
        written += step.bytes;
    }
    let linear_image = upload.finish_texture();
    assert!(!Rc::ptr_eq(&image, &linear_image));
    let linear_weak = Rc::downgrade(&linear_image);
    read_levels(
        &device,
        &queue,
        &linear_image,
        &source,
        TextureColorSpace::Linear,
    );
    let mut footprint = Footprint::default();
    footprint.image(&image);
    footprint.image(&duplicate);
    footprint.image(&linear_image);
    assert_eq!(
        (
            footprint.stats.images,
            footprint.stats.logical_gpu_bytes,
            written
        ),
        (2, 144, 144)
    );
    drop((image, duplicate, linear_image, asset, linear, source));
    assert!(
        weak.upgrade().is_none() && linear_weak.upgrade().is_none() && cpu_weak.upgrade().is_none()
    );
    assert!(errors.message().is_none(), "{:?}", errors.message());
    eprintln!(
        "MIP_GPU_PASS levels=3 formats=2 written=144 max_write=4 reused_without_write=72 final_gpu_owners=0 final_cpu_owner=0 window_created=false"
    );
}
