//! Real incremental graph upload, shared primitive drawing, bake equivalence and edit proof.
use engine_assets::{
    AssetRegistry, AssetRoot, AssetServer, AssetServerConfig, AssetState, CommitBudget, Handle,
    StaticModel,
};
use engine_platform::{EventHandler, LoopControl, PlatformEvent, WindowConfig};
use engine_render::{Camera, RenderItem, Renderer};
use std::{error::Error, path::PathBuf, time::Duration};
struct Probe {
    root: AssetRoot,
    signals: PathBuf,
    renderer: Option<Renderer>,
    server: Option<AssetServer>,
    handle: Option<Handle<StaticModel>>,
    views: Vec<usize>,
    view: usize,
    last_view: Option<usize>,
    partial: usize,
    max_upload: usize,
    error: Option<String>,
    limited: bool,
    warm: usize,
    limit_stage: u8,
}
fn bytes(model: &StaticModel) -> usize {
    model.upload_bytes()
}
impl Probe {
    fn event(&mut self, event: PlatformEvent<'_>) -> Result<LoopControl, Box<dyn Error>> {
        match event {
            PlatformEvent::Resumed(window) => {
                self.renderer = Some(Renderer::with_frame_limits(
                    window.clone(),
                    &[StaticModel::placeholder()],
                    1,
                    Default::default(),
                    if self.limited {
                        engine_render::FrameDrawLimits {
                            // One six-instance graph must fit; 64 repetitions must not.
                            staging_bytes: 2048,
                            uniform_bytes: 4096,
                        }
                    } else {
                        Default::default()
                    },
                )?);
                self.server = Some(AssetServer::new(
                    self.root.clone(),
                    AssetRegistry::scan_legacy(&self.root)?,
                    AssetServerConfig {
                        cache_bytes: 0,
                        ..Default::default()
                    },
                )?);
                eprintln!("GRAPH_BOOTSTRAP");
            }
            PlatformEvent::RedrawRequested => {
                let (Some(renderer), Some(server)) = (&mut self.renderer, &mut self.server) else {
                    return Ok(LoopControl::Continue);
                };
                if self.handle.is_none() && self.signals.join("request.signal").exists() {
                    self.handle = Some(server.load("test/generated/graph.glb"));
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
                if let Some(handle) = &self.handle {
                    if server.state(handle) == Some(AssetState::Pending)
                        && server.stats().gpu_bytes > 0
                    {
                        self.partial += 1;
                    }
                    if let Some(AssetState::Failed(error)) = server.state(handle) {
                        return Err(error.to_string().into());
                    }
                    if self.views.is_empty() && server.state(handle) == Some(AssetState::Ready) {
                        assert_ne!(
                            server.decode_thread(handle),
                            Some(std::thread::current().id())
                        );
                        let (baked, wrong, edited, edited_baked, unique, count, expected) = server
                            .with_ready(handle, |model| -> Result<_, Box<dyn Error>> {
                                let baked = model.baked()?;
                                let mut wrong = baked.clone();
                                for (instance, mesh) in
                                    model.graph.instances().iter().zip(&mut wrong.meshes)
                                {
                                    let source = &model.meshes[instance.primitive];
                                    let m = instance.transform;
                                    for (vertex, original) in
                                        mesh.vertices.iter_mut().zip(&source.vertices)
                                    {
                                        let n = original.normal;
                                        let mut result = [0.; 3];
                                        for axis in 0..3 {
                                            result[axis] = m[0][axis] * n[0]
                                                + m[1][axis] * n[1]
                                                + m[2][axis] * n[2];
                                        }
                                        let length =
                                            result.iter().map(|v| v * v).sum::<f32>().sqrt();
                                        for v in &mut result {
                                            *v /= length;
                                        }
                                        vertex.normal = result;
                                    }
                                }
                                let mut edited = model.clone();
                                let mut local =
                                    edited.graph.nodes()[edited.graph.node_named("Root")?].local;
                                local[3][0] += 0.8;
                                edited.graph.set_named_local("Root", local)?;
                                let edited_baked = edited.baked()?;
                                Ok((
                                    baked,
                                    wrong,
                                    edited,
                                    edited_baked,
                                    model.meshes.len(),
                                    model.graph.instances().len(),
                                    bytes(model),
                                ))
                            })
                            .unwrap()?;
                        assert_eq!(unique, 2);
                        assert_eq!(count, 6);
                        assert!(self.partial > 0);
                        assert_eq!(server.stats().gpu_bytes, expected);
                        let baked_bytes = bytes(&baked);
                        assert!(baked_bytes > expected);
                        assert!(baked_bytes < expected * 3);
                        let original = server.resident(handle).unwrap().token as usize;
                        self.views = vec![
                            original,
                            renderer.add_model(&baked)?,
                            renderer.add_model(&wrong)?,
                            renderer.add_model(&edited)?,
                            renderer.add_model(&edited_baked)?,
                        ];
                        eprintln!(
                            "GRAPH_READY unique={unique} instances={count} gpu={expected} baked={baked_bytes} partial={} max_upload={}",
                            self.partial, self.max_upload
                        );
                    }
                }
                if let Ok(text) = std::fs::read_to_string(self.signals.join("view.txt"))
                    && let Ok(index) = text.trim().parse::<usize>()
                    && index < self.views.len()
                {
                    self.view = index;
                }
                let token = self.views.get(self.view).copied().unwrap_or(0);
                let identity = [
                    [1., 0., 0., 0.],
                    [0., 1., 0., 0.],
                    [0., 0., 1., 0.],
                    [0., 0., 0., 1.],
                ];
                let repeated = self.limited
                    && (!self.signals.join("recover.signal").exists()
                        || self.signals.join("repeat.signal").exists());
                let item = RenderItem {
                    material_override: None,
                    pose: None,
                    model_index: token,
                    transform: identity,
                };
                let items = vec![item; if repeated { 64 } else { 1 }];
                renderer.render(&Camera::new([4., 2., 9.], [0., 0., 0.]), &items, None)?;
                if self.limited && !self.views.is_empty() {
                    self.warm += 1;
                    let stats = renderer.frame_draw_stats();
                    assert!(stats.presented);
                    assert!(
                        stats.retained_staging_bytes <= 2048
                            && stats.retained_uniform_bytes <= 4096
                            && stats.gpu_uniform_bytes <= 4096
                    );
                    assert!(
                        stats.staged_draws <= stats.draw_limit
                            && stats.examined_instances <= stats.draw_limit
                    );
                    assert!(
                        stats.draw_limit >= 6 && stats.draw_limit < 384,
                        "test budget must admit one complete six-instance graph, but not 64"
                    );
                    if self.warm > 10 {
                        assert_eq!(stats.staging_growths, 0);
                        assert_eq!(stats.uniform_growths, 0);
                    }
                    let next = if self.limit_stage == 0 && self.warm == 12 && stats.truncated {
                        Some((1, "LIMITS_READY"))
                    } else if self.limit_stage == 1 && !repeated && !stats.truncated {
                        Some((2, "LIMITS_RECOVERED"))
                    } else if self.limit_stage == 2 && repeated && stats.truncated {
                        Some((3, "LIMITS_REPEATED"))
                    } else {
                        None
                    };
                    if let Some((stage, label)) = next {
                        self.limit_stage = stage;
                        eprintln!(
                            "{label} draws={} limit={} examined={} cpu={} uniform={} gpu={} growths={}/{}",
                            stats.staged_draws,
                            stats.draw_limit,
                            stats.examined_instances,
                            stats.retained_staging_bytes,
                            stats.retained_uniform_bytes,
                            stats.gpu_uniform_bytes,
                            stats.staging_growths,
                            stats.uniform_growths
                        );
                    }
                }
                if !self.views.is_empty() && self.last_view != Some(self.view) {
                    self.last_view = Some(self.view);
                    eprintln!("GRAPH_VIEW {}", self.view);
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
            Ok(control) => control,
            Err(error) => {
                self.error = Some(error.to_string());
                eprintln!("GRAPH_ERROR {error}");
                LoopControl::Exit
            }
        }
    }
}
pub fn run(signals: PathBuf, limited: bool) -> Result<(), Box<dyn Error>> {
    let root = AssetRoot::discover(None)?;
    let mut probe = Probe {
        root,
        signals,
        renderer: None,
        server: None,
        handle: None,
        views: Vec::new(),
        view: 0,
        last_view: None,
        partial: 0,
        max_upload: 0,
        error: None,
        limited,
        warm: 0,
        limit_stage: 0,
    };
    engine_platform::run_event_loop(WindowConfig::new("UBE Model Graph Check"), &mut probe)?;
    if let Some(error) = probe.error {
        return Err(error.to_string().into());
    }
    Ok(())
}
