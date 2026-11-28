//! Real worker import, resumable material upload, shading views and final cleanup.
use engine_assets::{
    AssetRegistry, AssetRoot, AssetServer, AssetServerConfig, AssetState, CommitBudget, Handle,
    StaticModel,
};
use engine_platform::{EventHandler, LoopControl, PlatformEvent, WindowConfig};
use engine_render::{Camera, RenderItem, Renderer};
use std::{error::Error, path::PathBuf, time::Duration};
const CASES: [&str; 21] = [
    "white",
    "tint",
    "untextured",
    "opaque-alpha",
    "mask",
    "blend",
    "blend-reversed",
    "front",
    "double-back",
    "single-back",
    "dark",
    "emissive",
    "uv0",
    "uv1",
    "repeat",
    "clamp",
    "mirror",
    "nearest",
    "linear",
    "occluded",
    "sharing",
];
struct Probe {
    signals: PathBuf,
    renderer: Option<Renderer>,
    server: Option<AssetServer>,
    handle: Option<Handle<StaticModel>>,
    requested: Option<usize>,
    shown: Option<usize>,
    max_upload: usize,
    partial: usize,
    error: Option<String>,
    released: bool,
}
impl Probe {
    fn event(&mut self, event: PlatformEvent<'_>) -> Result<LoopControl, Box<dyn Error>> {
        match event {
            PlatformEvent::Resumed(window) => {
                let root = AssetRoot::discover(None)?;
                self.renderer = Some(Renderer::new(
                    window.clone(),
                    &[StaticModel::placeholder()],
                    1,
                )?);
                self.server = Some(AssetServer::new(
                    root.clone(),
                    AssetRegistry::scan_legacy(&root)?,
                    AssetServerConfig {
                        cache_bytes: 0,
                        ..Default::default()
                    },
                )?);
                eprintln!("MATERIAL_BOOTSTRAP");
            }
            PlatformEvent::RedrawRequested => {
                let (Some(renderer), Some(server)) = (&mut self.renderer, &mut self.server) else {
                    return Ok(LoopControl::Continue);
                };
                if self.signals.join("drop.signal").exists() {
                    self.handle = None;
                    self.requested = None;
                } else if let Ok(text) = std::fs::read_to_string(self.signals.join("view.txt"))
                    && let Ok(i) = text.trim().parse::<usize>()
                    && i < CASES.len()
                    && self.requested != Some(i)
                {
                    self.handle =
                        Some(server.load(format!("test/generated/materials/{}.glb", CASES[i])));
                    self.requested = Some(i);
                }
                let report = server.commit(
                    CommitBudget {
                        bytes: 128,
                        time: Duration::from_millis(2),
                    },
                    renderer,
                );
                assert!(report.uploaded_bytes <= 128);
                self.max_upload = self.max_upload.max(report.uploaded_bytes);
                if server.stats().pending > 0 && server.stats().gpu_bytes > 0 {
                    self.partial += 1;
                }
                let mut token = 0;
                if let Some(handle) = &self.handle {
                    match server.state(handle) {
                        Some(AssetState::Ready) => {
                            token = server.resident(handle).unwrap().token as usize;
                            if self.shown != self.requested {
                                let expected =
                                    server.with_ready(handle, |m| m.upload_bytes()).unwrap();
                                assert_eq!(server.stats().gpu_bytes, expected);
                                let resources = renderer.model_resource_stats(token).unwrap();
                                if self.requested == Some(20) {
                                    assert_eq!(
                                        (
                                            resources.images,
                                            resources.samplers,
                                            resources.materials,
                                            resources.primitives
                                        ),
                                        (1, 1, 2, 2)
                                    );
                                    assert!(self.partial > 0);
                                }
                            }
                        }
                        Some(AssetState::Failed(e)) => return Err(e.to_string().into()),
                        _ => {}
                    }
                }
                let items = [RenderItem {
                    material_override: None,
                    model_index: token,
                    transform: [
                        [1., 0., 0., 0.],
                        [0., 1., 0., 0.],
                        [0., 0., 1., 0.],
                        [0., 0., 0., 1.],
                    ],
                    pose: None,
                }];
                renderer.render(&Camera::new([0., 0., 5.], [0., 0., 0.]), &items, None)?;
                if token != 0 && self.shown != self.requested {
                    self.shown = self.requested;
                    let r = renderer.model_resource_stats(token).unwrap();
                    eprintln!(
                        "MATERIAL_VIEW {} gpu={} images={} samplers={} materials={} primitives={} max_upload={} partial={}",
                        self.shown.unwrap(),
                        server.stats().gpu_bytes,
                        r.images,
                        r.samplers,
                        r.materials,
                        r.primitives,
                        self.max_upload,
                        self.partial
                    );
                }
                if self.handle.is_none()
                    && self.signals.join("drop.signal").exists()
                    && !self.released
                {
                    assert_eq!((server.stats().cpu_bytes, server.stats().gpu_bytes), (0, 0));
                    self.released = true;
                    eprintln!("MATERIAL_RELEASED cpu=0 gpu=0");
                }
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
                if let (Some(server), Some(renderer)) = (&mut self.server, &mut self.renderer) {
                    self.handle = None;
                    server.clear(renderer);
                }
                return Ok(LoopControl::Exit);
            }
            _ => {}
        }
        Ok(LoopControl::Continue)
    }
}
impl EventHandler for Probe {
    fn on_event(&mut self, event: PlatformEvent<'_>) -> LoopControl {
        match self.event(event) {
            Ok(c) => c,
            Err(e) => {
                eprintln!("MATERIAL_ERROR {e}");
                self.error = Some(e.to_string());
                LoopControl::Exit
            }
        }
    }
}
pub fn run(signals: PathBuf) -> Result<(), Box<dyn Error>> {
    let mut probe = Probe {
        signals,
        renderer: None,
        server: None,
        handle: None,
        requested: None,
        shown: None,
        max_upload: 0,
        partial: 0,
        error: None,
        released: false,
    };
    engine_platform::run_event_loop(WindowConfig::new("UBE Materials Check"), &mut probe)?;
    if let Some(e) = probe.error {
        return Err(e.into());
    }
    Ok(())
}
