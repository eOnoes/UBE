//! Standalone material export -> production worker/upload -> shader/uniform readback; no windows.
use super::*;
use engine_assets::{
    AssetKey, AssetPayload, AssetRegistry, AssetRoot, AssetServer, AssetServerConfig, AssetState,
    AssetUploader, CommitBudget, ResidentAsset, UploadStep,
};
use std::{path::PathBuf, time::Duration};
struct Backend<'a> {
    device: &'a Device,
    queue: &'a Queue,
    geometry: &'a GeometryPipeline,
    pool: ResourcePool,
    pending: Option<ModelUpload>,
    ready: Option<Rc<GpuMaterial>>,
}
impl AssetUploader for Backend<'_> {
    fn transfer_bytes(&mut self, _: AssetKey, p: &AssetPayload) -> Result<usize, String> {
        let a = p.downcast_ref::<MaterialAsset>().unwrap();
        let u = ModelUpload::material(a, self.device).map_err(|e| e.to_string())?;
        let n = u.transfer_bytes(None, self.device);
        self.pending = Some(u);
        Ok(n)
    }
    fn supports_reuse(&self) -> bool {
        true
    }
    fn step(
        &mut self,
        _: AssetKey,
        _: &AssetPayload,
        a: UploadAllowance,
    ) -> Result<UploadStep, String> {
        let u = self.pending.as_mut().unwrap();
        let p = u
            .step(
                self.device,
                self.queue,
                self.geometry,
                None,
                &mut self.pool,
                a,
            )
            .map_err(|e| e.to_string())?;
        let n = u.gpu_bytes;
        let ready = if u.complete() {
            self.ready = Some(self.pending.take().unwrap().finish_material());
            Some(ResidentAsset {
                token: 1,
                gpu_bytes: n,
            })
        } else {
            None
        };
        Ok(UploadStep {
            bytes: p.bytes,
            reused_bytes: p.reused,
            pending_gpu_bytes: if ready.is_some() { 0 } else { n },
            ready,
        })
    }
    fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {
        self.pending = None;
        self.ready = None;
    }
    fn managed_gpu_bytes(&self, _: u64) -> Option<usize> {
        let mut f = Footprint::default();
        if let Some(p) = &self.pending {
            p.footprint(&mut f);
        }
        if let Some(m) = &self.ready {
            f.material(m);
        }
        Some(f.stats.logical_gpu_bytes)
    }
}
fn uniform(device: &Device, queue: &Queue, source: &wgpu::Buffer) -> Vec<u8> {
    let out = device.create_buffer(&BufferDescriptor {
        label: Some("Cooked material uniform readback"),
        size: source.size(),
        usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    enc.copy_buffer_to_buffer(source, 0, &out, 0, source.size());
    queue.submit([enc.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    out.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(Duration::from_secs(10)),
        })
        .unwrap();
    rx.recv_timeout(Duration::from_secs(1)).unwrap().unwrap();
    let bytes = out.slice(..).get_mapped_range().unwrap().to_vec();
    out.unmap();
    bytes
}
#[test]
#[ignore = "explicit standalone material worker/DX12 shader proof; requires UBE_MATERIAL_PROOF; no windows"]
fn cooked_material_worker_upload_shader_uniform_and_cleanup() {
    let path = PathBuf::from(
        std::env::var_os("UBE_MATERIAL_PROOF").expect("set an exported .ubemat proof input"),
    );
    let expected_root = AssetRoot::discover(path.parent()).unwrap();
    let source = std::env::var_os("UBE_DEV_COOK_SOURCE").map(PathBuf::from);
    let cache = std::env::var_os("UBE_DEV_COOK_CACHE").map(PathBuf::from);
    assert_eq!(source.is_some(), cache.is_some());
    let packed = std::env::var_os("UBE_PACK_PROOF").map(PathBuf::from);
    let virtual_input = std::env::var_os("UBE_PACK_VIRTUAL_PATH").map(PathBuf::from);
    let input = virtual_input.as_ref().or(source.as_ref()).unwrap_or(&path);
    let root = if let Some(pack) = &packed {
        AssetRoot::discover(Some(pack)).unwrap()
    } else {
        AssetRoot::discover(input.parent()).unwrap()
    };
    let request = if packed.is_some() {
        input.to_str().unwrap()
    } else {
        input.file_name().unwrap().to_str().unwrap()
    };
    let registry = AssetRegistry::scan(&root).unwrap();
    let source_id = registry.metadata(request).unwrap().map(|m| m.id);
    let bytes = expected_root
        .read_limited(path.file_name().unwrap(), 512 * 1024 * 1024)
        .unwrap();
    let expected =
        engine_assets::material_codec::decode_material(&bytes, 512 * 1024 * 1024).unwrap();
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::DX12;
    let instance = wgpu::Instance::new(desc);
    let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
    let errors = crate::gpu_failure::GpuFailure::install(&device);
    let geometry =
        GeometryPipeline::new(&device, wgpu::TextureFormat::Rgba8Unorm, 2, 1024 * 1024).unwrap();
    let mut b = Backend {
        device: &device,
        queue: &queue,
        geometry: &geometry,
        pool: Default::default(),
        pending: None,
        ready: None,
    };
    let mut server = AssetServer::new(
        root,
        registry,
        AssetServerConfig {
            development_cook_cache: cache.clone(),
            cache_bytes: 0,
            ..Default::default()
        },
    )
    .unwrap();
    let h = server.load::<MaterialAsset>(request);
    if source.is_some() || packed.is_some() {
        let alias = server.load::<MaterialAsset>(engine_assets::AssetRequest::Id {
            id: source_id.unwrap(),
            path_hint: "stale-source".into(),
        });
        assert_eq!(h, alias);
        drop(alias);
    }
    if packed.is_some() {
        assert!(server.stats().pack_mapped_bytes > 0);
        assert_eq!(server.development_cook_stats(), Default::default());
    }
    let end = Instant::now() + Duration::from_secs(10);
    let mut written = 0;
    while server.state(&h) == Some(AssetState::Pending) {
        assert!(Instant::now() < end);
        let r = server.commit(
            CommitBudget {
                bytes: 64,
                time: Duration::from_millis(100),
            },
            &mut b,
        );
        assert!(r.uploaded_bytes <= 64);
        written += r.uploaded_bytes;
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(server.state(&h), Some(AssetState::Ready));
    assert_ne!(server.decode_thread(&h), Some(std::thread::current().id()));
    if source.is_some() {
        let stats = server.development_cook_stats();
        assert_eq!((stats.requests, stats.failures), (1, 0));
        if std::env::var_os("UBE_DEV_EXPECT_HIT").is_some() {
            assert_eq!((stats.hits, stats.producers), (1, 0));
        } else {
            assert_eq!((stats.builds, stats.producers), (1, 1));
        }
    }
    let gpu = b.ready.as_ref().unwrap();
    assert!(Rc::ptr_eq(&gpu._textures[0], &gpu._textures[1]));
    let expected_uniform = MaterialUniform::from(expected.as_ref());
    assert_eq!(
        uniform(&device, &queue, &gpu._uniform),
        bytemuck::bytes_of(&expected_uniform)
    );
    for (texture, (source, space)) in gpu._textures.iter().zip(expected.gpu_textures()) {
        super::bc_gpu_tests::shader_readback(&device, &queue, texture, &source.image, space);
    }
    assert_eq!(written, engine_assets::material_upload_bytes(&expected));
    assert_eq!(server.stats().gpu_bytes, written);
    let gpu_weak = Rc::downgrade(gpu);
    let cpu_weak = server
        .with_ready(&h, |m| Arc::downgrade(&m.material))
        .unwrap();
    drop(h);
    server.commit(Default::default(), &mut b);
    assert_eq!((server.stats().cpu_bytes, server.stats().gpu_bytes), (0, 0));
    assert!(gpu_weak.upgrade().is_none() && cpu_weak.upgrade().is_none());
    assert!(errors.message().is_none(), "{:?}", errors.message());
    eprintln!(
        "MATERIAL_GPU_PASS input_sha256={} written={} max_write=64 uniform_bytes_exact=true shared_image=true shader_mips=true worker=true final_cpu=0 final_gpu=0 window_created=false development_cook={} packed={}",
        engine_assets::cook_cache::content_hash(&bytes),
        written,
        source.is_some(),
        packed.is_some()
    );
}
