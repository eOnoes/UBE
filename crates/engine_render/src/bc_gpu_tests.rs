//! Real worker -> AssetServer -> production upload/cache -> DX12 block and shader readback.
//! No surface, native window, focus or input access.
use super::*;
use engine_assets::{
    AssetKey, AssetPayload, AssetRegistry, AssetRoot, AssetServer, AssetServerConfig, AssetState,
    AssetUploader, CommitBudget, DdsTexture, ResidentAsset, UploadStep,
};
use std::{fs, path::PathBuf, time::Duration};

fn allowance(bytes: usize) -> UploadAllowance {
    UploadAllowance {
        bytes,
        deadline: Instant::now() + Duration::from_secs(2),
    }
}

pub(crate) fn fixture(format: u32) -> Vec<u8> {
    let block: &[u8] = match format {
        80 => &[128, 128, 0, 0, 0, 0, 0, 0],
        83 => &[64, 64, 0, 0, 0, 0, 0, 0, 192, 192, 0, 0, 0, 0, 0, 0],
        // Original engine CLI encoder output, compression/cli-authorized/debug/game-data/bc7.dds.
        99 => &[
            96, 255, 63, 128, 16, 16, 0, 24, 0, 170, 84, 255, 229, 228, 228, 228,
        ],
        _ => unreachable!(),
    };
    let mut out = vec![0; 148];
    out[..4].copy_from_slice(b"DDS ");
    out[84..88].copy_from_slice(b"DX10");
    for (offset, n) in [
        (4, 124u32),
        (12, 8),
        (16, 8),
        (28, 4),
        (76, 32),
        (80, 4),
        (128, format),
        (132, 3),
        (140, 1),
        (144, 1),
    ] {
        out[offset..offset + 4].copy_from_slice(&n.to_le_bytes());
    }
    // 8x8, 4x4, 2x2, 1x1: four blocks, then one per tail level.
    out.extend(block.repeat(7));
    out
}

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "ube-bc-gpu-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&path).unwrap();
        Self(fs::canonicalize(path).unwrap())
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let temp = fs::canonicalize(std::env::temp_dir()).unwrap();
        if self.0.parent() == Some(temp.as_path())
            && self
                .0
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("ube-bc-gpu-")
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

struct Backend<'a> {
    device: &'a Device,
    queue: &'a Queue,
    geometry: &'a GeometryPipeline,
    pool: ResourcePool,
    pending: HashMap<AssetKey, ModelUpload>,
    ready: HashMap<AssetKey, Rc<GpuTexture>>,
}

#[test]
#[ignore = "explicit headless DX12 transactional same-handle reload/readback; no windows"]
fn transactional_reload_preserves_old_pixels_and_atomically_swaps_the_same_handle() {
    use engine_assets::{AssetRequest, ReloadState};
    let watched = std::env::var_os("UBE_WATCH_PROOF").is_some();
    let quota = std::env::var_os("UBE_CACHE_QUOTA_PROOF").is_some();
    assert!(!quota || cfg!(feature = "development-cook"));
    assert!(!watched || cfg!(feature = "development-watch"));
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::DX12;
    let instance = wgpu::Instance::new(desc);
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    eprintln!("RELOAD_GPU_ADAPTER {:?}", adapter.get_info());
    assert!(
        adapter
            .features()
            .contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
    );
    for enabled in [true, false] {
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: if enabled {
                wgpu::Features::TEXTURE_COMPRESSION_BC
            } else {
                wgpu::Features::empty()
            },
            ..Default::default()
        }))
        .unwrap();
        let errors = crate::gpu_failure::GpuFailure::install(&device);
        let geometry =
            GeometryPipeline::new(&device, wgpu::TextureFormat::Rgba8Unorm, 2, 1024 * 1024)
                .unwrap();
        for automatic in [false, true].into_iter().filter(|automatic| {
            (!automatic || cfg!(feature = "development-cook"))
                && (!watched || *automatic)
                && (!quota || *automatic)
        }) {
            let f = Fixture::new();
            let cache_fixture = watched.then(Fixture::new);
            let bytes = fixture(80);
            fs::write(f.0.join("a.dds"), &bytes).unwrap();
            fs::write(f.0.join("b.dds"), &bytes).unwrap();
            let root = AssetRoot::discover(Some(&f.0)).unwrap();
            engine_assets::create_metadata(&root, &[]).unwrap();
            if automatic {
                for name in ["a.dds.meta", "b.dds.meta"] {
                    let p = f.0.join(name);
                    let mut meta: serde_json::Value =
                        serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
                    meta["settings"] =
                        serde_json::json!({"cook":{"format":"bc4","color_space":"linear"}});
                    fs::write(p, serde_json::to_vec(&meta).unwrap()).unwrap();
                }
            }
            let registry = AssetRegistry::scan(&root).unwrap();
            let id = registry.metadata("a.dds").unwrap().unwrap().id;
            let mut server = AssetServer::new(
                root,
                registry,
                AssetServerConfig {
                    development_cook_policy: engine_assets::CookCachePolicy {
                        max_entries: if quota { 1 } else { 4096 },
                        ..Default::default()
                    },
                    cache_bytes: 0,
                    max_decoded_bytes: 4096,
                    development_cook_cache: automatic
                        .then(|| cache_fixture.as_ref().unwrap_or(&f).0.join("cache")),
                    development_watch: watched.then(|| engine_assets::DevelopmentWatchConfig {
                        debounce: Duration::from_millis(40),
                        max_delay: Duration::from_millis(200),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
            )
            .unwrap();
            let a = server.load::<TextureAsset>("a.dds");
            let alias = server.load::<TextureAsset>(AssetRequest::Id {
                id,
                path_hint: "stale.dds".into(),
            });
            assert_eq!(a, alias);
            let b = server.load::<TextureAsset>("b.dds");
            let public_key = a.key();
            let mut backend = Backend {
                device: &device,
                queue: &queue,
                geometry: &geometry,
                pool: Default::default(),
                pending: Default::default(),
                ready: Default::default(),
            };
            let budget = CommitBudget {
                bytes: 16,
                time: Duration::from_millis(100),
            };
            let end = Instant::now() + Duration::from_secs(10);
            while [&a, &b]
                .iter()
                .any(|h| server.state(h) == Some(AssetState::Pending))
            {
                assert!(Instant::now() < end);
                server.commit(budget, &mut backend);
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(server.state(&a), Some(AssetState::Ready));
            assert_eq!(server.state(&b), Some(AssetState::Ready));
            let old_resident = server.resident(&a).unwrap();
            let old_cpu = server.with_ready(&a, |t| t.image.clone()).unwrap();
            let old_gpu = backend.ready[&public_key].clone();
            let old_cpu_weak = Arc::downgrade(&old_cpu);
            let old_gpu_weak = Rc::downgrade(&old_gpu);
            assert_eq!(server.resident(&b), Some(old_resident));
            let mut changed = bytes.clone();
            for block in changed[148..].as_chunks_mut::<8>().0 {
                block[0] = 32;
                block[1] = 32;
            }
            fs::write(f.0.join("a.dds"), &changed).unwrap();
            request_refresh(&mut server, &mut backend, &a, watched);
            let mut writes = 0;
            let mut frames = 0;
            let end = Instant::now() + Duration::from_secs(10);
            while server.reload_state(&a) == Some(ReloadState::Pending) {
                assert!(Instant::now() < end);
                let r = server.commit(budget, &mut backend);
                assert!(r.uploaded_bytes <= 16);
                writes += r.uploaded_bytes;
                frames += 1;
                assert_eq!(server.state(&a), Some(AssetState::Ready));
                if r.reloaded == 0 {
                    assert_eq!(server.resident(&a), Some(old_resident));
                    assert!(
                        server
                            .with_ready(&a, |t| Arc::ptr_eq(&t.image, &old_cpu))
                            .unwrap()
                    );
                }
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(frames > 1);
            assert_eq!(writes, if enabled { 56 } else { 340 });
            assert_eq!(server.reload_state(&a), Some(ReloadState::Applied));
            let current = server.resident(&alias).unwrap();
            assert_ne!(current.token, old_resident.token);
            assert_eq!(a.key(), public_key);
            assert_eq!(server.load::<TextureAsset>("a.dds"), a);
            let cpu = server.with_ready(&a, |t| t.image.clone()).unwrap();
            let gpu = backend
                .ready
                .values()
                .find(|image| image.id == current.token)
                .unwrap()
                .clone();
            assert!(Rc::ptr_eq(&gpu, &backend.ready[&public_key]));
            assert!(!Arc::ptr_eq(&old_cpu, &cpu));
            assert!(!Rc::ptr_eq(&old_gpu, &gpu));
            assert_eq!(server.resident(&b), Some(old_resident));
            if enabled {
                read_blocks(&device, &queue, &old_gpu, &old_cpu);
                read_blocks(&device, &queue, &gpu, &cpu);
            }
            shader_readback(
                &device,
                &queue,
                &old_gpu,
                &old_cpu,
                TextureColorSpace::Linear,
            );
            shader_readback(&device, &queue, &gpu, &cpu, TextureColorSpace::Linear);
            fs::write(f.0.join("a.dds"), b"broken").unwrap();
            request_refresh(&mut server, &mut backend, &a, watched);
            let end = Instant::now() + Duration::from_secs(10);
            while server.reload_state(&a) == Some(ReloadState::Pending) {
                assert!(Instant::now() < end);
                server.commit(budget, &mut backend);
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(matches!(
                server.reload_state(&a),
                Some(ReloadState::Failed(_))
            ));
            assert_eq!(server.resident(&a), Some(current));
            assert_eq!(server.state(&a), Some(AssetState::Ready));
            shader_readback(&device, &queue, &gpu, &cpu, TextureColorSpace::Linear);
            fs::write(f.0.join("a.dds"), &changed).unwrap();
            request_refresh(&mut server, &mut backend, &a, watched);
            let mut reused = 0;
            let mut writes = 0;
            let end = Instant::now() + Duration::from_secs(10);
            while server.reload_state(&a) == Some(ReloadState::Pending) {
                assert!(Instant::now() < end);
                let r = server.commit(budget, &mut backend);
                reused += r.reused_bytes;
                writes += r.uploaded_bytes;
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(server.reload_state(&a), Some(ReloadState::Applied));
            assert_eq!(server.resident(&a), Some(current));
            assert_eq!(writes, 0);
            assert!(reused > 0);
            assert!(
                server
                    .with_ready(&a, |t| Arc::ptr_eq(&t.image, &cpu))
                    .unwrap()
            );
            drop((old_cpu, old_gpu, b));
            server.commit(budget, &mut backend);
            assert!(old_cpu_weak.upgrade().is_none());
            assert!(old_gpu_weak.upgrade().is_none());
            let cpu_weak = Arc::downgrade(&cpu);
            let gpu_weak = Rc::downgrade(&gpu);
            drop((cpu, gpu, a, alias));
            server.commit(budget, &mut backend);
            assert_eq!(server.stats().cpu_bytes, 0);
            assert_eq!(server.stats().gpu_bytes, 0);
            assert_eq!(server.stats().reload_pending, 0);
            assert!(backend.ready.is_empty() && backend.pending.is_empty());
            assert!(cpu_weak.upgrade().is_none() && gpu_weak.upgrade().is_none());
            if quota {
                let stats = server.development_cook_stats();
                assert!(stats.cache_evictions >= 2);
                assert!(stats.cache_objects <= 1);
                eprintln!(
                    "CACHE_QUOTA_GPU_CASE watched={watched} bc={enabled} evictions={} observed_objects={} old_resident_survived_eviction=true window_created=false",
                    stats.cache_evictions, stats.cache_objects
                );
            }
            eprintln!(
                "RELOAD_GPU_CASE bc={enabled} development_cook={automatic} watched={watched} stable_key=true changed_pixels=true failed_reload_preserved=true identical_reuse_bytes={reused} final_cpu=0 final_gpu=0 window_created=false"
            );
        }
        assert!(errors.message().is_none(), "{:?}", errors.message());
    }
    eprintln!(
        "RELOAD_GPU_PASS same_handle=true old_and_new_shader_readback=true window_created=false"
    );
}
fn request_refresh(
    server: &mut AssetServer,
    backend: &mut Backend<'_>,
    handle: &engine_assets::Handle<TextureAsset>,
    watched: bool,
) {
    if !watched {
        server.reload(handle).unwrap();
        return;
    }
    let before = server.development_watch_stats().reloads;
    let end = Instant::now() + Duration::from_secs(10);
    while server.development_watch_stats().reloads == before {
        assert!(
            Instant::now() < end,
            "native watch did not schedule reload: {:?}",
            server.development_watch_error()
        );
        server.commit(
            CommitBudget {
                bytes: 0,
                time: Duration::ZERO,
            },
            backend,
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(
        server.reload_state(handle),
        Some(engine_assets::ReloadState::Pending)
    );
}
impl AssetUploader for Backend<'_> {
    fn transfer_bytes(&mut self, key: AssetKey, payload: &AssetPayload) -> Result<usize, String> {
        let asset = payload.downcast_ref::<TextureAsset>().unwrap();
        let upload = ModelUpload::texture(asset, self.device).map_err(|e| e.to_string())?;
        let bytes = upload.transfer_bytes(None, self.device);
        self.pending.insert(key, upload);
        Ok(bytes)
    }
    fn step(
        &mut self,
        key: AssetKey,
        _: &AssetPayload,
        a: UploadAllowance,
    ) -> Result<UploadStep, String> {
        let upload = self.pending.get_mut(&key).unwrap();
        let p = upload
            .step(
                self.device,
                self.queue,
                self.geometry,
                None,
                &mut self.pool,
                a,
            )
            .map_err(|e| e.to_string())?;
        let gpu_bytes = upload.gpu_bytes;
        let ready = if upload.complete() {
            let image = self.pending.remove(&key).unwrap().finish_texture();
            let resident = ResidentAsset {
                token: image.id,
                gpu_bytes,
            };
            self.ready.insert(key, image);
            Some(resident)
        } else {
            None
        };
        Ok(UploadStep {
            bytes: p.bytes,
            reused_bytes: p.reused,
            pending_gpu_bytes: if ready.is_some() { 0 } else { gpu_bytes },
            ready,
        })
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
        self.discard(current, previous);
        let image = self.ready.remove(&replacement).expect("Ready replacement");
        self.ready.insert(current, image);
        current
    }
    fn discard(&mut self, key: AssetKey, _: Option<ResidentAsset>) {
        self.pending.remove(&key);
        self.ready.remove(&key);
    }
    fn managed_gpu_bytes(&self, _: u64) -> Option<usize> {
        let mut f = Footprint::default();
        for upload in self.pending.values() {
            upload.footprint(&mut f);
        }
        for image in self.ready.values() {
            f.image(image);
        }
        Some(f.stats.logical_gpu_bytes)
    }
}

fn mapped(device: &Device, buffer: &wgpu::Buffer) -> Vec<u8> {
    let (tx, rx) = std::sync::mpsc::channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(Duration::from_secs(10)),
        })
        .unwrap();
    rx.recv_timeout(Duration::from_secs(1)).unwrap().unwrap();
    let bytes = buffer.slice(..).get_mapped_range().unwrap().to_vec();
    buffer.unmap();
    bytes
}

fn read_blocks(device: &Device, queue: &Queue, image: &GpuTexture, source: &TextureData) {
    let c = source.compressed.as_ref().unwrap();
    let block = image.texture.format().block_copy_size(None).unwrap();
    for level in 0..c.level_count() {
        let w = (source.width >> level).max(1).next_multiple_of(4);
        let h = (source.height >> level).max(1).next_multiple_of(4);
        let row = w / 4 * block;
        let stride = row.next_multiple_of(256);
        let buffer = device.create_buffer(&BufferDescriptor {
            label: Some("BC block readback"),
            size: u64::from(stride * (h / 4)),
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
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
                    rows_per_image: Some(h / 4),
                },
            },
            Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([enc.finish()]);
        let actual = mapped(device, &buffer);
        let expected = c.level(level).unwrap();
        for y in 0..(h / 4) as usize {
            assert_eq!(
                &actual[y * stride as usize..][..row as usize],
                &expected[y * row as usize..][..row as usize],
                "BC mip {level}, row {y}"
            );
        }
    }
}

pub(super) fn shader_readback(
    device: &Device,
    queue: &Queue,
    image: &GpuTexture,
    source: &TextureData,
    space: TextureColorSpace,
) {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("BC shader readback"),
        source: wgpu::ShaderSource::Wgsl(
            r#"
@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> result: array<vec4<f32>>;
@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) p:vec3<u32>) {
    let size=textureDimensions(image);
    if p.x < size.x && p.y < size.y {
        result[p.y*size.x+p.x]=textureLoad(image,vec2<i32>(p.xy),0);
    }
}
"#
            .into(),
        ),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("BC shader proof"),
        layout: None,
        module: &shader,
        entry_point: Some("main"),
        compilation_options: Default::default(),
        cache: None,
    });
    for level in 0..=source.mips.len() {
        let expected = source.level(level, space).unwrap();
        let size = u64::from(expected.width) * u64::from(expected.height) * 16;
        let output = device.create_buffer(&BufferDescriptor {
            label: Some("BC shader pixels"),
            size,
            usage: BufferUsages::STORAGE | BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let read = device.create_buffer(&BufferDescriptor {
            label: Some("BC shader map"),
            size,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let view = image.texture.create_view(&wgpu::TextureViewDescriptor {
            base_mip_level: level as u32,
            mip_level_count: Some(1),
            ..Default::default()
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: output.as_entire_binding(),
                },
            ],
        });
        let mut enc = device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(expected.width.div_ceil(8), expected.height.div_ceil(8), 1);
        }
        enc.copy_buffer_to_buffer(&output, 0, &read, 0, size);
        queue.submit([enc.finish()]);
        let actual = mapped(device, &read);
        let pixels: &[f32] = bytemuck::cast_slice(&actual);
        for (index, pixel) in expected.rgba8.as_chunks::<4>().0.iter().enumerate() {
            for channel in 0..4 {
                let byte = if image.compressed
                    && image.texture.format() == wgpu::TextureFormat::Bc4RUnorm
                    && (channel == 1 || channel == 2)
                {
                    0
                } else {
                    pixel[channel]
                };
                let v = f32::from(byte) / 255.;
                let v = if space == TextureColorSpace::Srgb && channel < 3 {
                    if v <= 0.04045 {
                        v / 12.92
                    } else {
                        ((v + 0.055) / 1.055).powf(2.4)
                    }
                } else {
                    v
                };
                assert!(
                    (pixels[index * 4 + channel] - v).abs() <= 0.01,
                    "GPU {:?} mip {level} pixel {index} channel {channel}: {} vs {v}",
                    image.texture.format(),
                    pixels[index * 4 + channel]
                );
            }
        }
    }
}

fn shared_cancel(device: &Device, queue: &Queue, geometry: &GeometryPipeline) {
    let source = Arc::new(
        DdsTexture::parse(&fixture(99), 4096)
            .unwrap()
            .to_rgba8(4096)
            .unwrap(),
    );
    let weak = Arc::downgrade(&source);
    let asset = TextureAsset {
        image: source.clone(),
        color_space: TextureColorSpace::Srgb,
    };
    let mut pool = ResourcePool::default();
    let mut a = ModelUpload::texture(&asset, device).unwrap();
    let first = a
        .step(device, queue, geometry, None, &mut pool, allowance(16))
        .unwrap();
    assert_eq!((first.bytes, first.reused), (16, 0));
    let gpu_weak = Rc::downgrade(&a.images[0]);
    let mut b = ModelUpload::texture(&asset, device).unwrap();
    let next = b
        .step(device, queue, geometry, None, &mut pool, allowance(16))
        .unwrap();
    assert_eq!((next.bytes, next.reused), (16, 16));
    drop(a);
    let mut written = first.bytes + next.bytes;
    while !b.complete() {
        let p = b
            .step(device, queue, geometry, None, &mut pool, allowance(16))
            .unwrap();
        assert!(p.bytes <= 16);
        written += p.bytes;
    }
    assert_eq!(written, 112);
    let image = b.finish_texture();
    let mut reuse = ModelUpload::texture(&asset, device).unwrap();
    let p = reuse
        .step(device, queue, geometry, None, &mut pool, allowance(0))
        .unwrap();
    assert_eq!((p.bytes, p.reused), (0, 112));
    assert!(reuse.complete());
    let duplicate = reuse.finish_texture();
    assert!(Rc::ptr_eq(&image, &duplicate));
    // Same bytes requested under another color space must select RGBA, never reinterpret BC.
    let selected = crate::image_layout::layout(&source, TextureColorSpace::Linear, device);
    assert!(!selected.compressed);
    assert_eq!(selected.bytes, 340);
    drop((image, duplicate, asset, source));
    assert!(weak.upgrade().is_none() && gpu_weak.upgrade().is_none());
}

#[test]
#[ignore = "explicit headless DX12 BC upload, AssetServer and shader proof; no windows"]
fn compressed_upload_server_plans_blocks_sampling_reuse_and_cleanup() {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::DX12;
    let instance = wgpu::Instance::new(desc);
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    eprintln!("BC_GPU_ADAPTER {:?}", adapter.get_info());
    assert!(
        adapter
            .features()
            .contains(wgpu::Features::TEXTURE_COMPRESSION_BC)
    );
    for enabled in [true, false] {
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: if enabled {
                wgpu::Features::TEXTURE_COMPRESSION_BC
            } else {
                wgpu::Features::empty()
            },
            ..Default::default()
        }))
        .unwrap();
        let errors = crate::gpu_failure::GpuFailure::install(&device);
        let geometry =
            GeometryPipeline::new(&device, wgpu::TextureFormat::Rgba8Unorm, 2, 1024 * 1024)
                .unwrap();
        for format in [80, 83, 99] {
            let f = Fixture::new();
            let automatic = std::env::var_os("UBE_DEV_COOK_TEXTURE").map(PathBuf::from);
            let packed = std::env::var_os("UBE_PACK_PROOF").map(PathBuf::from);
            let label = match format {
                80 => "bc4",
                83 => "bc5",
                _ => "bc7",
            };
            let bytes = if automatic.is_some() || packed.is_some() {
                fs::read(
                    PathBuf::from(
                        std::env::var_os("UBE_DEV_COOK_TEXTURE_EXPECTED")
                            .expect("reference DDS folder"),
                    )
                    .join(format!("{label}.dds")),
                )
                .unwrap()
            } else {
                fixture(format)
            };
            let root = AssetRoot::discover(Some(packed.as_ref().unwrap_or(&f.0))).unwrap();
            let a_name = format!("{label}-a.png");
            let b_name = format!("{label}-b.png");
            let (a_path, b_path, registry) = if packed.is_some() {
                (
                    a_name.as_str(),
                    b_name.as_str(),
                    AssetRegistry::scan(&root).unwrap(),
                )
            } else if let Some(input) = &automatic {
                fs::copy(input, f.0.join("a.png")).unwrap();
                fs::copy(input, f.0.join("b.png")).unwrap();
                engine_assets::create_metadata(&root, &[]).unwrap();
                for name in ["a.png.meta", "b.png.meta"] {
                    let path = f.0.join(name);
                    let mut meta: serde_json::Value =
                        serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
                    meta["settings"] = serde_json::json!({"cook":{"format":label,"color_space":if format==99{"srgb"}else{"linear"}}});
                    fs::write(path, serde_json::to_vec(&meta).unwrap()).unwrap();
                }
                ("a.png", "b.png", AssetRegistry::scan(&root).unwrap())
            } else {
                fs::write(f.0.join("a.dds"), &bytes).unwrap();
                fs::write(f.0.join("b.dds"), &bytes).unwrap();
                ("a.dds", "b.dds", AssetRegistry::scan_legacy(&root).unwrap())
            };
            let mut server = AssetServer::new(
                root,
                registry,
                AssetServerConfig {
                    development_cook_cache: automatic.as_ref().map(|_| f.0.join(".cache")),
                    cache_bytes: 0,
                    max_decoded_bytes: 4096,
                    ..Default::default()
                },
            )
            .unwrap();
            let a = server.load::<TextureAsset>(a_path);
            let b = server.load::<TextureAsset>(b_path);
            let mut backend = Backend {
                device: &device,
                queue: &queue,
                geometry: &geometry,
                pool: Default::default(),
                pending: Default::default(),
                ready: Default::default(),
            };
            let mut totals = (0, 0, 0, 0);
            let end = Instant::now() + Duration::from_secs(5);
            while [&a, &b]
                .iter()
                .any(|h| server.state(h) == Some(AssetState::Pending))
            {
                assert!(
                    Instant::now() < end,
                    "{enabled} {format} {:?} {:?}",
                    server.state(&a),
                    server.state(&b)
                );
                let r = server.commit(
                    CommitBudget {
                        bytes: 16,
                        time: Duration::from_millis(100),
                    },
                    &mut backend,
                );
                assert!(r.uploaded_bytes <= 16);
                totals.0 += r.uploaded_bytes;
                totals.1 += r.reused_bytes;
                totals.2 += r.nominal_planned_bytes;
                totals.3 += r.planned_upload_bytes;
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(server.state(&a), Some(AssetState::Ready));
            assert_eq!(server.state(&b), Some(AssetState::Ready));
            let source = server.with_ready(&a, |t| t.image.clone()).unwrap();
            if packed.is_some() {
                assert!(server.stats().pack_mapped_bytes > 0);
                assert_eq!(server.development_cook_stats(), Default::default());
                let expected = engine_assets::DdsTexture::parse(&bytes, 4096)
                    .unwrap()
                    .to_rgba8(4096)
                    .unwrap();
                assert_eq!(source.as_ref(), &expected);
            }
            if automatic.is_some() {
                let stats = server.development_cook_stats();
                assert_eq!(
                    (
                        stats.requests,
                        stats.builds,
                        stats.producers,
                        stats.failures
                    ),
                    (2, 2, 2, 0)
                );
                let expected = engine_assets::DdsTexture::parse(&bytes, 4096)
                    .unwrap()
                    .to_rgba8(4096)
                    .unwrap();
                assert_eq!(source.as_ref(), &expected);
            }
            assert!(
                server
                    .with_ready(&b, |t| Arc::ptr_eq(&source, &t.image))
                    .unwrap()
            );
            assert_ne!(server.decode_thread(&a), Some(std::thread::current().id()));
            let space = if format == 99 {
                TextureColorSpace::Srgb
            } else {
                TextureColorSpace::Linear
            };
            let image = backend.ready[&a.key()].clone();
            assert!(Rc::ptr_eq(&image, &backend.ready[&b.key()]));
            let expected = if enabled {
                if format == 80 { 56 } else { 112 }
            } else {
                340
            };
            assert_eq!(totals, (expected, expected, 680, expected * 2));
            assert_eq!(server.stats().gpu_bytes, expected);
            assert_eq!(image.compressed, enabled);
            assert_eq!(image.texture.mip_level_count(), 4);
            if enabled {
                read_blocks(&device, &queue, &image, &source);
            }
            shader_readback(&device, &queue, &image, &source, space);
            let cpu_weak = Arc::downgrade(&source);
            let gpu_weak = Rc::downgrade(&image);
            drop((source, image, a));
            server.commit(Default::default(), &mut backend);
            assert_eq!(server.stats().gpu_bytes, expected);
            assert!(gpu_weak.upgrade().is_some());
            drop(b);
            server.commit(Default::default(), &mut backend);
            assert_eq!((server.stats().cpu_bytes, server.stats().gpu_bytes), (0, 0));
            assert!(cpu_weak.upgrade().is_none() && gpu_weak.upgrade().is_none());
            eprintln!(
                "BC_GPU_CASE enabled={enabled} dxgi={format} mips=4 nominal=680 planned={} written={} reused={} max_write=16 final_cpu=0 final_gpu=0 development_cook={} packed={}",
                totals.3,
                totals.0,
                totals.1,
                automatic.is_some(),
                packed.is_some()
            );
        }
        if enabled {
            shared_cancel(&device, &queue, &geometry);
        }
        assert!(errors.message().is_none(), "{:?}", errors.message());
    }
    eprintln!(
        "BC_GPU_PASS cases=6 shader_levels=24 block_levels=12 shared_cancel=true zero_write_reuse=true color_mismatch_fallback=true window_created=false"
    );
}
