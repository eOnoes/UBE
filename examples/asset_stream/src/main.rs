mod graph_check;
mod material_check;
mod resource_check;
// Internal native integration consumer.
use engine_assets::{
    AssetRegistry, AssetRoot, AssetServer, AssetServerConfig, AssetState, CommitBudget, Handle,
    StaticModel,
};
use engine_platform::{EventHandler, LoopControl, PlatformEvent, WindowConfig};
use engine_render::{Camera, RenderItem, Renderer};
use std::{error::Error, path::PathBuf, thread, time::Duration};
struct App {
    root: AssetRoot,
    signals: PathBuf,
    mode: String,
    server: Option<AssetServer>,
    renderer: Option<Renderer>,
    handle: Option<Handle<StaticModel>>,
    stage: u8,
    placeholder: usize,
    partial_frames: usize,
    max_upload: usize,
    commit_overruns: usize,
    max_commit_us: u128,
    stale: Option<usize>,
    error: Option<String>,
}
impl App {
    fn event(&mut self, event: PlatformEvent<'_>) -> Result<LoopControl, Box<dyn Error>> {
        match event {
            PlatformEvent::Resumed(window) => {
                let renderer = Renderer::new(window.clone(), &[StaticModel::placeholder()], 2)?;
                self.placeholder = 0;
                let server = AssetServer::new(
                    self.root.clone(),
                    AssetRegistry::scan_legacy(&self.root)?,
                    AssetServerConfig {
                        cache_bytes: 0,
                        ..Default::default()
                    },
                )?;
                self.server = Some(server);
                self.renderer = Some(renderer);
                eprintln!("STREAM_BOOTSTRAP");
            }
            PlatformEvent::RedrawRequested => {
                let (Some(renderer), Some(server)) = (&mut self.renderer, &mut self.server) else {
                    return Ok(LoopControl::Continue);
                };
                if self.stage == 0 && self.signals.join("request.signal").exists() {
                    self.handle = Some(server.load::<StaticModel>(if self.mode == "failed" {
                        "models/does-not-exist.glb"
                    } else {
                        "models/BoxTextured.glb"
                    }));
                    self.stage = 1;
                    eprintln!("STREAM_REQUESTED");
                }
                if self.stage == 2 && self.signals.join("drop.signal").exists() {
                    self.stale = self
                        .handle
                        .as_ref()
                        .and_then(|h| server.resident(h))
                        .map(|r| r.token as usize);
                    self.handle = None;
                    self.stage = 3;
                }
                let report = server.commit(
                    CommitBudget {
                        bytes: 4096,
                        time: Duration::from_millis(2),
                    },
                    renderer,
                );
                assert!(report.uploaded_bytes <= 4096);
                self.max_upload = self.max_upload.max(report.uploaded_bytes);
                self.commit_overruns += usize::from(report.deadline_overrun);
                self.max_commit_us = self.max_commit_us.max(report.elapsed.as_micros());
                if self.stage == 1
                    && self
                        .handle
                        .as_ref()
                        .is_some_and(|h| server.state(h) == Some(AssetState::Pending))
                    && server.stats().gpu_bytes > 0
                {
                    self.partial_frames += 1;
                    if self.mode == "cancel" {
                        eprintln!("STREAM_PARTIAL gpu_bytes={}", server.stats().gpu_bytes);
                        self.handle = None;
                        self.stage = 3;
                    }
                }
                let index = self
                    .handle
                    .as_ref()
                    .and_then(|h| server.resident(h))
                    .map_or(self.placeholder, |r| r.token as usize);
                let identity = [
                    [1.8, 0., 0., 0.],
                    [0., 1.8, 0., 0.],
                    [0., 0., 1.8, 0.],
                    [0., 0., 0., 1.],
                ];
                let mut items = vec![RenderItem {
                    material_override: None,
                    pose: None,
                    model_index: index,
                    transform: identity,
                }];
                // A removed token must neither panic nor draw a newly reused asset.
                if let Some(stale) = self.stale {
                    items.push(RenderItem {
                        material_override: None,
                        pose: None,
                        model_index: stale,
                        transform: identity,
                    });
                }
                renderer.render(&Camera::new([2., 1.5, 5.], [0., 0., 0.]), &items, None)?;
                if self.stage == 1
                    && let Some(handle) = &self.handle
                {
                    match server.state(handle) {
                        Some(AssetState::Ready) => {
                            assert_ne!(server.decode_thread(handle), Some(thread::current().id()));
                            assert!(self.partial_frames > 0);
                            eprintln!(
                                "STREAM_TIMING overruns={} max_commit_us={}",
                                self.commit_overruns, self.max_commit_us
                            );
                            self.stage = 2;
                            eprintln!(
                                "STREAM_READY gpu_bytes={} models={} partial_frames={} max_upload={}",
                                server.stats().gpu_bytes,
                                renderer.model_residency().0,
                                self.partial_frames,
                                self.max_upload
                            );
                        }
                        Some(AssetState::Failed(error)) => {
                            self.stage = 4;
                            eprintln!("STREAM_FAILED {error}");
                        }
                        _ => {}
                    }
                }
                if self.stage == 3 && server.stats().gpu_bytes == 0 {
                    assert_eq!(renderer.model_residency().0, 1);
                    assert_eq!(server.stats().cpu_bytes, 0);
                    self.stage = 4;
                    eprintln!(
                        "STREAM_EMPTY gpu_bytes=0 models=1 cpu_bytes=0 max_upload={}",
                        self.max_upload
                    );
                }
            }
            PlatformEvent::AboutToWait => {
                if let Some(renderer) = &self.renderer {
                    renderer.request_redraw();
                }
            }
            PlatformEvent::Resized(size) => {
                if let Some(renderer) = &mut self.renderer {
                    renderer.resize(size)?;
                }
            }
            PlatformEvent::CloseRequested => {
                if let (Some(server), Some(renderer)) = (&mut self.server, &mut self.renderer) {
                    server.clear(renderer);
                }
                return Ok(LoopControl::Exit);
            }
            _ => {}
        }
        Ok(LoopControl::Continue)
    }
}
impl EventHandler for App {
    fn on_event(&mut self, event: PlatformEvent<'_>) -> LoopControl {
        match self.event(event) {
            Ok(control) => control,
            Err(error) => {
                self.error = Some(error.to_string());
                eprintln!("STREAM_ERROR {error}");
                LoopControl::Exit
            }
        }
    }
}
fn run() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .with_ansi(false)
        .init();
    let mut args = std::env::args().skip(1);
    let mode = args.next().ok_or("expected ready/cancel/failed")?;
    if mode == "resource-layout" {
        if args.next().is_some() {
            return Err("resource-layout takes no arguments".into());
        }
        resource_check::print_layout();
        return Ok(());
    }
    if mode == "resources" {
        return resource_check::run(PathBuf::from(
            args.next().ok_or("expected signal directory")?,
        ));
    }
    if mode == "materials" {
        return material_check::run(PathBuf::from(
            args.next().ok_or("expected signal directory")?,
        ));
    }
    if mode == "graph" || mode == "graph-limits" {
        return graph_check::run(
            PathBuf::from(args.next().ok_or("expected signal directory")?),
            mode == "graph-limits",
        );
    }
    if !["ready", "cancel", "failed"].contains(&mode.as_str()) {
        return Err("unknown stream mode".into());
    }
    let signals = PathBuf::from(args.next().ok_or("expected signal directory")?);
    let root = AssetRoot::discover(None)?;
    let mut app = App {
        root,
        signals,
        mode: mode.clone(),
        server: None,
        renderer: None,
        handle: None,
        stage: 0,
        placeholder: 0,
        partial_frames: 0,
        max_upload: 0,
        commit_overruns: 0,
        max_commit_us: 0,
        stale: None,
        error: None,
    };
    engine_platform::run_event_loop(
        WindowConfig::new(format!("UBE Asset Stream - {mode}")),
        &mut app,
    )?;
    if let Some(error) = app.error {
        return Err(error.into());
    }
    Ok(())
}
fn main() {
    if let Err(error) = run() {
        eprintln!("STREAM_ERROR {error}");
        std::process::exit(1);
    }
}
