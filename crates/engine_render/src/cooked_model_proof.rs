//! Explicit production-worker/codec/upload geometry readback. No window or input access.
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
    ready: Option<TexturedModel>,
}
impl AssetUploader for Backend<'_> {
    fn transfer_bytes(&mut self, _: AssetKey, p: &AssetPayload) -> Result<usize, String> {
        let m = p.downcast_ref::<StaticModel>().unwrap();
        let u = ModelUpload::new(m, self.device).map_err(|e| e.to_string())?;
        let n = u.transfer_bytes(Some(m), self.device);
        self.pending = Some(u);
        Ok(n)
    }
    fn supports_reuse(&self) -> bool {
        true
    }
    fn step(
        &mut self,
        _: AssetKey,
        p: &AssetPayload,
        a: UploadAllowance,
    ) -> Result<UploadStep, String> {
        let u = self.pending.as_mut().unwrap();
        let progress = u
            .step(
                self.device,
                self.queue,
                self.geometry,
                p.downcast_ref::<StaticModel>(),
                &mut self.pool,
                a,
            )
            .map_err(|e| e.to_string())?;
        let bytes = u.gpu_bytes;
        let ready = if u.complete() {
            self.ready = Some(self.pending.take().unwrap().finish());
            Some(ResidentAsset {
                token: 1,
                gpu_bytes: bytes,
            })
        } else {
            None
        };
        Ok(UploadStep {
            bytes: progress.bytes,
            reused_bytes: progress.reused,
            pending_gpu_bytes: if ready.is_some() { 0 } else { bytes },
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
            f.geometry(&m.primitives);
        }
        Some(f.stats.logical_gpu_bytes)
    }
}
fn read(device: &Device, queue: &Queue, source: &wgpu::Buffer) -> Vec<u8> {
    let output = device.create_buffer(&BufferDescriptor {
        label: Some("Cooked mesh readback"),
        size: source.size(),
        usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut enc = device.create_command_encoder(&Default::default());
    enc.copy_buffer_to_buffer(source, 0, &output, 0, source.size());
    queue.submit([enc.finish()]);
    let (tx, rx) = std::sync::mpsc::channel();
    output.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = tx.send(r);
    });
    device
        .poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: Some(Duration::from_secs(10)),
        })
        .unwrap();
    rx.recv_timeout(Duration::from_secs(1)).unwrap().unwrap();
    let bytes = output.slice(..).get_mapped_range().unwrap().to_vec();
    output.unmap();
    bytes
}
#[test]
#[ignore = "explicit cooked-model worker/DX12 readback; requires UBE_MODEL_PROOF; no windows"]
fn cooked_model_worker_upload_geometry_and_cleanup() {
    let path = PathBuf::from(
        std::env::var_os("UBE_MODEL_PROOF").expect("set an exported .ubem proof input"),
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
    let expected = engine_assets::model_codec::decode_model(&bytes, 512 * 1024 * 1024).unwrap();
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
    let h = server.load::<StaticModel>(request);
    if source.is_some() || packed.is_some() {
        let alias = server.load::<StaticModel>(engine_assets::AssetRequest::Id {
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
                bytes: 65536,
                time: Duration::from_millis(100),
            },
            &mut b,
        );
        assert!(r.uploaded_bytes <= 65536);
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
    let m = b.ready.as_ref().unwrap();
    let collision_primitives = server
        .with_ready(&h, |model| {
            assert_eq!(model.collision, expected.model.collision);
            for i in 0..model.collision.len() {
                model.collision_mesh(i).unwrap();
            }
            model.collision.len()
        })
        .unwrap();
    let vertex_stride = size_of::<crate::mesh::Vertex>();
    eprintln!(
        "MODEL_COLLISION_GPU primitives={collision_primitives} vertex_stride={vertex_stride} window_created=false"
    );
    eprintln!(
        "MODEL_TANGENT_GPU uv0={} uv1={} vertex_stride={vertex_stride} window_created=false",
        expected
            .model
            .meshes
            .iter()
            .flat_map(|m| &m.vertices)
            .filter(|v| v.tangent[3] != 0.)
            .count(),
        expected
            .model
            .meshes
            .iter()
            .flat_map(|m| &m.vertices)
            .filter(|v| v.tangent_1[3] != 0.)
            .count()
    );
    assert_eq!(m.instances, expected.model.graph.instances());
    assert_eq!(m.primitives.len(), expected.model.meshes.len());
    for (gpu, cpu) in m.primitives.iter().zip(&expected.model.meshes) {
        let vertices = cpu
            .vertices
            .iter()
            .copied()
            .map(Vertex::from)
            .collect::<Vec<_>>();
        assert_eq!(
            read(&device, &queue, &gpu.mesh.vertex_buffer),
            bytemuck::cast_slice::<_, u8>(&vertices)
        );
        assert_eq!(
            read(&device, &queue, &gpu.mesh.index_buffer),
            bytemuck::cast_slice::<_, u8>(&cpu.indices)
        );
    }
    assert_eq!(written, expected.model.upload_bytes());
    assert_eq!(server.stats().gpu_bytes, written);
    let gpu_weak = Rc::downgrade(&m.primitives[0].material);
    let cpu_weak = server
        .with_ready(&h, |m| Arc::downgrade(&m.meshes[0].material))
        .unwrap();
    drop(h);
    server.commit(Default::default(), &mut b);
    assert_eq!((server.stats().cpu_bytes, server.stats().gpu_bytes), (0, 0));
    assert!(cpu_weak.upgrade().is_none() && gpu_weak.upgrade().is_none());
    assert!(errors.message().is_none(), "{:?}", errors.message());
    eprintln!(
        "MODEL_GPU_PASS input_sha256={} primitives={} written={} max_write=65536 geometry_bytes_exact=true worker=true final_cpu=0 final_gpu=0 window_created=false development_cook={} packed={}",
        engine_assets::cook_cache::content_hash(&bytes),
        expected.model.meshes.len(),
        written,
        source.is_some(),
        packed.is_some()
    );
}
