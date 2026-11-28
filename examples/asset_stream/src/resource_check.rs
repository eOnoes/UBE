//! Real standalone assets, simultaneous shared uploads, cancellation and non-owning bindings.
use engine_assets::{
    AssetRegistry, AssetRoot, AssetServer, AssetServerConfig, AssetState, CommitBudget, Handle,
    MaterialAsset, ModelVertex, StaticModel, TextureAsset, TextureColorSpace,
};
use engine_platform::{EventHandler, LoopControl, PlatformEvent, WindowConfig};
use engine_render::{Camera, MaterialToken, RenderItem, Renderer};
use std::{
    error::Error,
    mem::size_of,
    path::PathBuf,
    sync::{Arc, Weak},
    time::Duration,
};
// The fixture has two four-vertex/six-u32-index quads, shared full RGBA8 mips,
// and two material uniforms. Use the renderer’s accounted upload sizes.
const IMAGE_BYTES: usize =
    4 * (128 * 128 + 64 * 64 + 32 * 32 + 16 * 16 + 8 * 8 + 4 * 4 + 2 * 2 + 1);
const MESH_BYTES: usize = 4 * size_of::<ModelVertex>() + 6 * size_of::<u32>();
const MATERIAL_BYTES: usize = engine_assets::MATERIAL_UNIFORM_BYTES;
const SHARED_BYTES: usize = IMAGE_BYTES + 2 * MESH_BYTES + 2 * MATERIAL_BYTES;
const SURVIVED_BYTES: usize = SHARED_BYTES - MESH_BYTES;
const LINEAR_BYTES: usize = SHARED_BYTES + IMAGE_BYTES;
const TOTAL_WRITTEN_BYTES: usize = LINEAR_BYTES + MATERIAL_BYTES;

pub fn print_layout() {
    println!(
        "{{\"vertex_stride\":{},\"index_stride\":{},\"mesh_bytes\":{},\"image_bytes\":{},\"material_bytes\":{},\"survived\":{},\"shared\":{},\"linear\":{},\"uv\":{},\"written\":{},\"stale\":{},\"one_owner\":{}}}",
        size_of::<ModelVertex>(),
        size_of::<u32>(),
        MESH_BYTES,
        IMAGE_BYTES,
        MATERIAL_BYTES,
        SURVIVED_BYTES,
        SHARED_BYTES,
        LINEAR_BYTES,
        SHARED_BYTES + MATERIAL_BYTES,
        TOTAL_WRITTEN_BYTES,
        SHARED_BYTES - MATERIAL_BYTES,
        SURVIVED_BYTES - MATERIAL_BYTES
    );
}

struct Probe {
    signals: PathBuf,
    renderer: Option<Renderer>,
    server: Option<AssetServer>,
    a: Option<Handle<StaticModel>>,
    b: Option<Handle<StaticModel>>,
    texture: Option<Handle<TextureAsset>>,
    material: Option<Handle<MaterialAsset>>,
    linear: Option<Handle<TextureAsset>>,
    bad: Option<Handle<MaterialAsset>>,
    uv: Option<Handle<MaterialAsset>>,
    binding: Option<MaterialToken>,
    weak_image: Option<Weak<engine_assets::TextureData>>,
    id: u64,
    stage: u8,
    frames: usize,
    written: usize,
    reused: usize,
    error: Option<String>,
}
impl Probe {
    fn ready<T>(server: &AssetServer, handle: &Option<Handle<T>>) -> bool {
        handle
            .as_ref()
            .is_some_and(|h| server.state(h) == Some(AssetState::Ready))
    }
    fn event(&mut self, event: PlatformEvent<'_>) -> Result<LoopControl, Box<dyn Error>> {
        match event {
            PlatformEvent::Resumed(window) => {
                let root = AssetRoot::discover(None)?;
                self.renderer = Some(Renderer::new(
                    window.clone(),
                    &[StaticModel::placeholder()],
                    2,
                )?);
                let mut server = AssetServer::new(
                    root.clone(),
                    AssetRegistry::scan_legacy(&root)?,
                    AssetServerConfig {
                        cache_bytes: 0,
                        ..Default::default()
                    },
                )?;
                self.a = Some(server.load("a.glb"));
                self.b = Some(server.load("b.glb"));
                let texture = server.load::<TextureAsset>("shared.png");
                assert_eq!(texture, server.load::<TextureAsset>("assets/shared.png"));
                self.id = texture.key().server_id();
                self.texture = Some(texture);
                self.material = Some(server.load("green.material.json"));
                self.server = Some(server);
                self.stage = 1;
                eprintln!("RESOURCE_REQUESTED");
            }
            PlatformEvent::RedrawRequested => {
                let (Some(renderer), Some(server)) = (&mut self.renderer, &mut self.server) else {
                    return Ok(LoopControl::Continue);
                };
                let signal = |name: &str| self.signals.join(name).exists();
                if self.stage == 3 && signal("restore.signal") {
                    self.a = Some(server.load("a.glb"));
                    self.stage = 4;
                }
                if self.stage == 5 && signal("linear.signal") {
                    self.linear = Some(server.load("linear.png"));
                    self.stage = 6;
                }
                if self.stage == 7 && signal("drop-linear.signal") {
                    self.linear = None;
                    self.stage = 8;
                }
                if self.stage == 9 && signal("uv.signal") {
                    self.uv = Some(server.load("uv.material.json"));
                    self.stage = 18;
                }
                if self.stage == 19 && signal("drop-uv.signal") {
                    self.uv = None;
                    self.stage = 20;
                }
                if self.stage == 21 && signal("bad.signal") {
                    self.bad = Some(server.load("bad.material.json"));
                    self.stage = 10;
                }
                if self.stage == 11 && signal("drop-resources.signal") {
                    self.texture = None;
                    self.material = None;
                    self.bad = None;
                    self.stage = 12;
                }
                if self.stage == 13 && signal("drop-left.signal") {
                    self.a = None;
                    self.stage = 14;
                }
                if self.stage == 15 && signal("drop-right.signal") {
                    self.b = None;
                    self.stage = 16;
                }
                let report = server.commit(
                    CommitBudget {
                        bytes: 128,
                        time: Duration::from_millis(2),
                    },
                    renderer,
                );
                assert!(report.uploaded_bytes <= 128);
                self.written += report.uploaded_bytes;
                self.reused += report.reused_bytes;
                self.frames += 1;
                let stats = server.stats();
                let gpu = renderer.managed_resource_stats(self.id);
                assert_eq!(stats.gpu_bytes, gpu.logical_gpu_bytes);
                if self.stage == 1
                    && self.frames >= 10
                    && stats.ready == 0
                    && stats.outstanding_jobs == 0
                    && stats.queued_cpu_bytes == 0
                    && gpu.maximum_image_owners >= 3
                {
                    assert_eq!(gpu.images, 1);
                    assert!(self.written > 0 && self.written < 65536);
                    self.a = None;
                    self.stage = 2;
                    eprintln!(
                        "RESOURCE_CANCELLED owners={} written={}",
                        gpu.maximum_image_owners, self.written
                    );
                }
                if self.stage == 2 && stats.ready == 3 && stats.pending == 0 {
                    assert_eq!(stats.gpu_bytes, SURVIVED_BYTES);
                    assert_eq!(self.written, SURVIVED_BYTES);
                    self.stage = 3;
                    eprintln!(
                        "RESOURCE_SURVIVED gpu={} written={}",
                        stats.gpu_bytes, self.written
                    );
                }
                if self.stage == 4
                    && Self::ready(server, &self.a)
                    && stats.ready == 4
                    && stats.pending == 0
                {
                    assert_eq!(stats.gpu_bytes, SHARED_BYTES);
                    assert_eq!(self.written, SHARED_BYTES);
                    assert_eq!((gpu.images, gpu.samplers, gpu.materials), (1, 1, 2));
                    assert!(self.reused > 65536);
                    let texture = server
                        .with_ready(self.texture.as_ref().unwrap(), |t| t.image.clone())
                        .unwrap();
                    self.weak_image = Some(Arc::downgrade(&texture));
                    let a = server
                        .with_ready(self.a.as_ref().unwrap(), |m| m.meshes[0].material.clone())
                        .unwrap();
                    let b = server
                        .with_ready(self.b.as_ref().unwrap(), |m| m.meshes[0].material.clone())
                        .unwrap();
                    assert!(Arc::ptr_eq(&a, &b));
                    assert!(Arc::ptr_eq(
                        &texture,
                        &a.base_color_texture.as_ref().unwrap().image
                    ));
                    server
                        .with_ready(self.material.as_ref().unwrap(), |m| {
                            assert!(Arc::ptr_eq(
                                &texture,
                                &m.material.base_color_texture.as_ref().unwrap().image
                            ))
                        })
                        .unwrap();
                    self.binding = renderer.material_binding(self.material.as_ref().unwrap().key());
                    assert!(self.binding.is_some());
                    self.stage = 5;
                    eprintln!(
                        "RESOURCE_SHARED gpu={} written={} reused={} cpu={}",
                        stats.gpu_bytes, self.written, self.reused, stats.cpu_bytes
                    );
                }
                if self.stage == 6 && Self::ready(server, &self.linear) && stats.ready == 5 {
                    assert_eq!(
                        (gpu.images, gpu.materials, stats.gpu_bytes),
                        (2, 2, LINEAR_BYTES)
                    );
                    assert_eq!(self.written, LINEAR_BYTES);
                    let image = server
                        .with_ready(self.texture.as_ref().unwrap(), |t| t.image.clone())
                        .unwrap();
                    server
                        .with_ready(self.linear.as_ref().unwrap(), |t| {
                            assert_eq!(t.color_space, TextureColorSpace::Linear);
                            assert!(Arc::ptr_eq(&image, &t.image));
                        })
                        .unwrap();
                    self.stage = 7;
                    eprintln!(
                        "RESOURCE_LINEAR gpu={} written={}",
                        stats.gpu_bytes, self.written
                    );
                }
                if self.stage == 8 && stats.ready == 4 {
                    assert_eq!(stats.gpu_bytes, SHARED_BYTES);
                    self.stage = 9;
                    eprintln!("RESOURCE_LINEAR_RELEASED");
                }
                if self.stage == 18 && Self::ready(server, &self.uv) && stats.ready == 5 {
                    assert_eq!(stats.gpu_bytes, SHARED_BYTES + MATERIAL_BYTES);
                    assert_eq!(self.written, TOTAL_WRITTEN_BYTES);
                    let model = server.resident(self.a.as_ref().unwrap()).unwrap().token as usize;
                    let key = self.uv.as_ref().unwrap().key();
                    assert!(
                        renderer
                            .material_binding_for_model(key, model)
                            .unwrap_err()
                            .to_string()
                            .contains("unavailable")
                    );
                    self.binding = renderer.material_binding(key);
                    self.stage = 19;
                    eprintln!("RESOURCE_UV_REJECTED gpu={}", stats.gpu_bytes);
                }
                if self.stage == 20 && stats.ready == 4 {
                    assert_eq!(stats.gpu_bytes, SHARED_BYTES);
                    self.binding = renderer.material_binding(self.material.as_ref().unwrap().key());
                    self.stage = 21;
                    eprintln!("RESOURCE_UV_RESTORED");
                }
                if self.stage == 10
                    && self
                        .bad
                        .as_ref()
                        .is_some_and(|h| matches!(server.state(h), Some(AssetState::Failed(_))))
                {
                    assert_eq!(
                        (stats.ready, stats.failed, stats.gpu_bytes),
                        (4, 1, SHARED_BYTES)
                    );
                    self.stage = 11;
                    eprintln!("RESOURCE_FAILURE_ISOLATED");
                }
                if self.stage == 12 && stats.ready == 2 && stats.failed == 0 {
                    assert_eq!(
                        (gpu.images, gpu.materials, stats.gpu_bytes),
                        (1, 1, SHARED_BYTES - MATERIAL_BYTES)
                    );
                    assert!(self.weak_image.as_ref().unwrap().upgrade().is_some());
                    self.stage = 13;
                    eprintln!("RESOURCE_STALE_BINDING gpu={}", stats.gpu_bytes);
                }
                if self.stage == 14 && stats.ready == 1 {
                    assert_eq!(stats.gpu_bytes, SURVIVED_BYTES - MATERIAL_BYTES);
                    self.stage = 15;
                    eprintln!("RESOURCE_ONE_OWNER gpu={}", stats.gpu_bytes);
                }
                if self.stage == 16 && stats.ready == 0 && stats.pending == 0 {
                    assert_eq!((stats.cpu_bytes, stats.gpu_bytes), (0, 0));
                    assert_eq!((gpu.images, gpu.materials, gpu.samplers), (0, 0, 0));
                    assert!(self.weak_image.as_ref().unwrap().upgrade().is_none());
                    self.stage = 17;
                    eprintln!(
                        "RESOURCE_RELEASED cpu=0 gpu=0 written={} reused={}",
                        self.written, self.reused
                    );
                }
                let mut items = Vec::new();
                for (handle, x, material_override) in
                    [(&self.a, -1., self.binding), (&self.b, 1., None)]
                {
                    if let Some(handle) = handle
                        && let Some(resident) = server.resident(handle)
                    {
                        items.push(RenderItem {
                            material_override,
                            pose: None,
                            model_index: resident.token as usize,
                            transform: [
                                [1., 0., 0., 0.],
                                [0., 1., 0., 0.],
                                [0., 0., 1., 0.],
                                [x, 0., 0., 1.],
                            ],
                        });
                    }
                }
                renderer.render(&Camera::new([0., 0., 5.], [0., 0., 0.]), &items, None)?;
            }
            PlatformEvent::AboutToWait => {
                if let Some(r) = &self.renderer {
                    r.request_redraw();
                }
            }
            PlatformEvent::Resized(size) => {
                if let Some(r) = &mut self.renderer {
                    r.resize(size)?;
                }
            }
            PlatformEvent::CloseRequested => {
                if let (Some(s), Some(r)) = (&mut self.server, &mut self.renderer) {
                    self.a = None;
                    self.b = None;
                    self.texture = None;
                    self.material = None;
                    self.linear = None;
                    self.bad = None;
                    self.uv = None;
                    s.clear(r);
                }
                return Ok(LoopControl::Exit);
            }
            _ => {}
        }
        Ok(LoopControl::Continue)
    }
}
impl EventHandler for Probe {
    fn on_event(&mut self, e: PlatformEvent<'_>) -> LoopControl {
        match self.event(e) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("RESOURCE_ERROR {e}");
                self.error = Some(e.to_string());
                LoopControl::Exit
            }
        }
    }
}
pub fn run(signals: PathBuf) -> Result<(), Box<dyn Error>> {
    let mut p = Probe {
        signals,
        renderer: None,
        server: None,
        a: None,
        b: None,
        texture: None,
        material: None,
        linear: None,
        bad: None,
        uv: None,
        binding: None,
        weak_image: None,
        id: 0,
        stage: 0,
        frames: 0,
        written: 0,
        reused: 0,
        error: None,
    };
    engine_platform::run_event_loop(WindowConfig::new("UBE Shared Resources Check"), &mut p)?;
    if let Some(e) = p.error {
        return Err(e.into());
    }
    Ok(())
}
