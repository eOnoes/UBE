//! Bounded owner requests, immutable IO jobs and staged whole-session publication.
use crate::{
    asset_runtime::{RuntimeAssets, SavedAssets},
    save_format::{GameIdentity, GameSaveCodec},
    save_runtime::{GameSaveFactory, PreparedGameSession, SaveSnapshot},
    save_store::{RecoverySource, SlotName, StoredRecord},
};
use std::{
    collections::VecDeque,
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
const MAX_QUEUED: usize = 4;
const MAX_OUTSTANDING: usize = 16;

#[derive(Clone, Debug)]
pub enum SaveOutcome {
    Saved {
        generation: u64,
        completed_tick: u64,
        warnings: Vec<String>,
    },
    Loaded {
        generation: u64,
        completed_tick: u64,
        source: RecoverySource,
        issues: Vec<String>,
    },
}
#[derive(Clone, Debug)]
pub struct SaveEvent {
    pub request_id: u64,
    pub slot: SlotName,
    pub result: Result<SaveOutcome, String>,
}
#[derive(Clone, Copy, Debug)]
enum Kind {
    Save,
    Load,
}
#[derive(Clone, Debug)]
struct Request {
    id: u64,
    slot: SlotName,
    kind: Kind,
}
#[derive(Default, Debug)]
struct Inbox {
    attached: bool,
    closed: bool,
    next: u64,
    outstanding: usize,
    queue: VecDeque<Request>,
    events: VecDeque<SaveEvent>,
}
/// Transient control only; never serialized. Poll events to release bounded
/// outstanding capacity. A stopped runtime permanently closes its handle.
#[derive(Clone, Default, Debug)]
pub struct SaveHandle(Arc<Mutex<Inbox>>);
impl SaveHandle {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn save(&self, slot: &str) -> Result<u64, String> {
        self.request(slot, Kind::Save)
    }
    pub fn load(&self, slot: &str) -> Result<u64, String> {
        self.request(slot, Kind::Load)
    }
    fn request(&self, slot: &str, kind: Kind) -> Result<u64, String> {
        let slot = SlotName::new(slot)?;
        let mut inbox = self.0.lock().map_err(|_| "save control unavailable")?;
        if !inbox.attached || inbox.closed {
            return Err("save runtime is not available".into());
        }
        if inbox.queue.len() >= MAX_QUEUED || inbox.outstanding >= MAX_OUTSTANDING {
            return Err("save request/event capacity reached; poll completed events".into());
        }
        let id = inbox
            .next
            .checked_add(1)
            .ok_or("save request identity exhausted")?;
        inbox.next = id;
        inbox.outstanding += 1;
        inbox.queue.push_back(Request { id, slot, kind });
        Ok(id)
    }
    pub fn poll(&self) -> Result<Vec<SaveEvent>, String> {
        let mut inbox = self.0.lock().map_err(|_| "save control unavailable")?;
        let events: Vec<_> = inbox.events.drain(..).collect();
        inbox.outstanding -= events.len();
        Ok(events)
    }
    fn attach(&self) -> Result<(), String> {
        let mut inbox = self.0.lock().map_err(|_| "save control unavailable")?;
        if inbox.attached || inbox.closed {
            return Err("save handle is already attached or closed".into());
        }
        inbox.attached = true;
        Ok(())
    }
    fn next(&self) -> Option<Request> {
        self.0.lock().ok()?.queue.pop_front()
    }
    fn finish(&self, request: Request, result: Result<SaveOutcome, String>) {
        if let Ok(mut inbox) = self.0.lock() {
            inbox.events.push_back(SaveEvent {
                request_id: request.id,
                slot: request.slot,
                result,
            });
        }
    }
}
pub(crate) struct SaveOptions {
    pub handle: SaveHandle,
    pub version: String,
}
enum WorkerResult {
    Saved(crate::save_store::SaveReceipt, u64),
    Loaded(
        crate::save_store::RecoverySet,
        Arc<engine_assets::AssetRegistry>,
    ),
}
struct Job {
    request: Request,
    thread: JoinHandle<()>,
    receiver: mpsc::Receiver<Result<WorkerResult, String>>,
}
struct Attempt {
    snapshot: Option<SaveSnapshot>,
    prepared: Option<PreparedGameSession>,
    assets: SavedAssets,
    generation: u64,
    source: RecoverySource,
}
struct Loading {
    request: Request,
    remaining: VecDeque<StoredRecord>,
    registry: Arc<engine_assets::AssetRegistry>,
    issues: Vec<String>,
    attempt: Option<Attempt>,
    deadline: Instant,
}
pub(crate) struct Publication {
    request: Request,
    pub prepared: PreparedGameSession,
    assets: SavedAssets,
    generation: u64,
    source: RecoverySource,
    issues: Vec<String>,
}
pub(crate) struct CaptureBoundary<'a> {
    pub scene: &'a crate::Scene,
    pub camera: &'a crate::CameraController,
    pub physics: &'a engine_physics::PhysicsWorld,
    pub plugin: Option<&'a dyn crate::GamePlugin>,
    pub seed: u64,
    pub tick: u64,
    pub playtest: bool,
    pub reload_pending: bool,
}
pub(crate) struct ActiveSession<'a> {
    pub simulation: &'a mut crate::Simulation,
    pub physics: &'a mut engine_physics::PhysicsWorld,
    pub camera: &'a mut crate::CameraController,
    pub plugin: &'a mut Option<Box<dyn crate::GamePlugin>>,
    pub seed: &'a mut u64,
}
pub(crate) struct SaveCoordinator {
    handle: SaveHandle,
    version: String,
    identity: GameIdentity,
    root: PathBuf,
    asset_root: engine_assets::AssetRoot,
    components: Arc<crate::ComponentRegistry>,
    factory: Option<std::rc::Rc<dyn GameSaveFactory>>,
    backend_factory: Arc<dyn crate::save_backend::SaveBackendFactory>,
    job: Option<Job>,
    loading: Option<Loading>,
    publishing: bool,
}
impl SaveCoordinator {
    pub(crate) fn from_config(
        config: &mut crate::AppConfig,
        asset_root: engine_assets::AssetRoot,
    ) -> Result<Option<Self>, String> {
        config
            .validate_save_configuration()
            .map_err(|e| format!("{e:?}"))?;
        let Some(options) = config.take_save_options() else {
            return Ok(None);
        };
        let identity = config
            .game_identity()
            .cloned()
            .ok_or("save control requires a game identity")?;
        GameSaveCodec::new(identity.clone()).encode(1, &options.version, 0, 0, b"")?;
        let root = config
            .initialize_user_data()
            .map_err(|e| e.to_string())?
            .ok_or("save data root missing")?
            .saves()
            .to_path_buf();
        let components = config.component_registry().clone();
        let factory = config.take_save_factory().map(std::rc::Rc::from);
        let backend_factory = config.take_save_backend_factory();
        options.handle.attach()?;
        Ok(Some(Self {
            handle: options.handle,
            version: options.version,
            identity,
            root,
            asset_root,
            components,
            factory,
            backend_factory,
            job: None,
            loading: None,
            publishing: false,
        }))
    }
    /// A controlled replay uses the game's restore factory and schema, and a
    /// separate native store and request channel for this one round trip.
    #[cfg(feature = "playtest-headless")]
    pub(crate) fn checkpoint_store(&self, root: PathBuf) -> Result<(Self, SaveHandle), String> {
        std::fs::create_dir(&root)
            .map_err(|e| format!("create checkpoint {}: {e}", root.display()))?;
        let handle = SaveHandle::new();
        handle.attach()?;
        Ok((
            Self {
                handle: handle.clone(),
                version: self.version.clone(),
                identity: self.identity.clone(),
                root,
                asset_root: self.asset_root.clone(),
                components: self.components.clone(),
                factory: self.factory.clone(),
                backend_factory: Arc::new(crate::save_backend::NativeSaveBackendFactory),
                job: None,
                loading: None,
                publishing: false,
            },
            handle,
        ))
    }
    pub(crate) fn busy(&self) -> bool {
        self.job.is_some() || self.loading.is_some() || self.publishing
    }
    pub(crate) fn loading(&self) -> bool {
        self.loading.is_some()
            || self.publishing
            || self
                .job
                .as_ref()
                .is_some_and(|j| matches!(j.request.kind, Kind::Load))
    }
    /// Invoked only after a completed gameplay/scene/feedback/collision boundary.
    pub(crate) fn boundary(&mut self, boundary: CaptureBoundary<'_>) {
        let CaptureBoundary {
            scene,
            camera,
            physics,
            plugin,
            seed,
            tick,
            playtest,
            reload_pending,
        } = boundary;
        if self.busy() {
            return;
        }
        let Some(request) = self.handle.next() else {
            return;
        };
        if playtest {
            self.handle.finish(
                request,
                Err("save/load is unavailable during a recorded playtest".into()),
            );
            return;
        }
        if matches!(request.kind, Kind::Load) && reload_pending {
            self.handle
                .finish(request, Err("developer scene reload is pending".into()));
            return;
        }
        let prepared = (|| {
            let snapshot = match request.kind {
                Kind::Save => Some(
                    SaveSnapshot::capture(
                        scene,
                        camera
                            .session_state(physics, seed, tick)
                            .map_err(|e| e.to_string())?,
                        plugin,
                    )
                    .map_err(|e| e.to_string())?,
                ),
                Kind::Load => None,
            };
            let root = self.root.clone();
            let backend_factory = self.backend_factory.clone();
            let identity = self.identity.clone();
            let version = self.version.clone();
            let asset_root = self.asset_root.clone();
            let slot = request.slot.clone();
            let (sender, receiver) = mpsc::channel();
            let thread = thread::Builder::new()
                .name("ube-save-io".into())
                .spawn(move || {
                    let result = (|| {
                        let codec = GameSaveCodec::new(identity);
                        let store = backend_factory.open(&root, codec.clone())?;
                        if let Some(snapshot) = snapshot {
                            let tick = snapshot.session().completed_tick;
                            let time = u64::try_from(
                                SystemTime::now()
                                    .duration_since(UNIX_EPOCH)
                                    .map_err(|e| e.to_string())?
                                    .as_millis(),
                            )
                            .map_err(|e| e.to_string())?;
                            let receipt = store
                                .commit(&slot, &mut |n| {
                                    snapshot
                                        .encode_record(&codec, n, &version, time)
                                        .map_err(|e| e.to_string())
                                })
                                .map_err(|e| e.to_string())?;
                            Ok(WorkerResult::Saved(receipt, tick))
                        } else {
                            let recovery = store.recover(&slot).map_err(|e| format!("{e:?}"))?;
                            let registry = engine_assets::AssetRegistry::scan_legacy(&asset_root)
                                .map_err(|e| e.to_string())?;
                            Ok(WorkerResult::Loaded(recovery, Arc::new(registry)))
                        }
                    })();
                    let _ = sender.send(result);
                })
                .map_err(|e| e.to_string())?;
            Ok::<_, String>((thread, receiver))
        })();
        match prepared {
            Ok((thread, receiver)) => {
                self.job = Some(Job {
                    request,
                    thread,
                    receiver,
                })
            }
            Err(error) => self.handle.finish(request, Err(error)),
        }
    }
    pub(crate) fn poll(&mut self, assets: &mut RuntimeAssets) -> Option<Publication> {
        if self.job.as_ref().is_some_and(|j| j.thread.is_finished()) {
            let job = self.job.take().unwrap();
            let result = if job.thread.join().is_err() {
                Err("save IO worker panicked".into())
            } else {
                job.receiver
                    .try_recv()
                    .map_err(|e| e.to_string())
                    .and_then(|r| r)
            };
            match result {
                Ok(WorkerResult::Saved(receipt, tick)) => self.handle.finish(
                    job.request,
                    Ok(SaveOutcome::Saved {
                        generation: receipt.generation,
                        completed_tick: tick,
                        warnings: receipt.cleanup_warnings,
                    }),
                ),
                Ok(WorkerResult::Loaded(recovery, registry)) => {
                    self.loading = Some(Loading {
                        request: job.request,
                        remaining: recovery.candidates.into(),
                        registry,
                        issues: recovery
                            .issues
                            .into_iter()
                            .map(|i| format!("{:?}: {}", i.source, i.reason))
                            .collect(),
                        attempt: None,
                        deadline: Instant::now() + Duration::from_secs(120),
                    })
                }
                Err(error) => self.handle.finish(job.request, Err(error)),
            }
        }
        let mut loading = self.loading.take()?;
        if Instant::now() >= loading.deadline {
            self.handle.finish(
                loading.request,
                Err("saved resource preparation timed out".into()),
            );
            return None;
        }
        loop {
            if loading.attempt.is_none() {
                let Some(record) = loading.remaining.pop_front() else {
                    self.handle.finish(
                        loading.request,
                        Err(format!(
                            "no usable saved generation: {}",
                            loading.issues.join("; ")
                        )),
                    );
                    return None;
                };
                let next = (|| {
                    let (_, snapshot) = SaveSnapshot::decode_record(
                        &GameSaveCodec::new(self.identity.clone()),
                        &record.bytes,
                    )
                    .map_err(|e| e.to_string())?;
                    let resources =
                        assets.begin_saved_assets(snapshot.scene(), loading.registry.clone())?;
                    Ok::<_, String>(Attempt {
                        snapshot: Some(snapshot),
                        prepared: None,
                        assets: resources,
                        generation: record.info.generation,
                        source: record.source,
                    })
                })();
                match next {
                    Ok(a) => loading.attempt = Some(a),
                    Err(e) => {
                        loading.issues.push(format!(
                            "{:?}/{}: {e}",
                            record.source, record.info.generation
                        ));
                        continue;
                    }
                }
            }
            let attempt = loading.attempt.as_mut().unwrap();
            let result = (|| {
                if attempt.prepared.is_none() {
                    let Some(blueprints) = assets.saved_blueprints(&attempt.assets)? else {
                        return Ok(false);
                    };
                    let snapshot = attempt.snapshot.take().unwrap();
                    let scene = crate::Scene::from_document_with_prefab_blueprints(
                        snapshot.scene(),
                        self.components.clone(),
                        &blueprints,
                    )
                    .map_err(|e| e.to_string())?;
                    let mut ready = snapshot
                        .prepare_resolved(scene, self.factory.as_deref())
                        .map_err(|e| e.to_string())?;
                    assets.bind_saved_assets(&mut attempt.assets, ready.simulation.scene_mut())?;
                    attempt.prepared = Some(ready);
                }
                let ready = assets.saved_assets_ready(
                    &mut attempt.assets,
                    attempt.prepared.as_mut().unwrap().simulation.scene_mut(),
                )?;
                if ready {
                    attempt
                        .prepared
                        .as_mut()
                        .unwrap()
                        .resolve_mesh_physics()
                        .map_err(|e| e.to_string())?;
                }
                Ok(ready)
            })();
            match result {
                Ok(false) => {
                    self.loading = Some(loading);
                    return None;
                }
                Ok(true) => {
                    let attempt = loading.attempt.take().unwrap();
                    self.publishing = true;
                    return Some(Publication {
                        request: loading.request,
                        prepared: attempt.prepared.unwrap(),
                        assets: attempt.assets,
                        generation: attempt.generation,
                        source: attempt.source,
                        issues: loading.issues,
                    });
                }
                Err(error) => {
                    if attempt.assets.invalidated() {
                        self.handle.finish(loading.request, Err(error));
                        return None;
                    }
                    loading.issues.push(format!(
                        "{:?}/{}: {error}",
                        attempt.source, attempt.generation
                    ));
                    loading.attempt = None;
                }
            }
        }
    }
    pub(crate) fn publish(
        &mut self,
        publication: Publication,
        assets: &mut RuntimeAssets,
        active: ActiveSession<'_>,
    ) -> bool {
        let (request, result) = publication.publish(assets, active);
        let published = result.is_ok();
        self.publishing = false;
        self.handle.finish(request, result);
        published
    }
    pub(crate) fn reject_publication(&mut self, publication: Publication, error: String) {
        self.publishing = false;
        self.handle.finish(publication.request, Err(error));
    }
}
impl Publication {
    fn publish(
        self,
        assets: &mut RuntimeAssets,
        active: ActiveSession<'_>,
    ) -> (Request, Result<SaveOutcome, String>) {
        let ActiveSession {
            simulation,
            physics,
            camera,
            plugin,
            seed,
        } = active;
        let tick = self.prepared.simulation.completed_tick();
        if let Err(error) = assets.publish_saved_assets(self.assets) {
            return (self.request, Err(error));
        }
        let old = (
            std::mem::replace(simulation, self.prepared.simulation),
            std::mem::replace(physics, self.prepared.physics),
            std::mem::replace(camera, self.prepared.camera),
            std::mem::replace(plugin, self.prepared.plugin),
        );
        *seed = self.prepared.seed;
        drop(old);
        (
            self.request,
            Ok(SaveOutcome::Loaded {
                generation: self.generation,
                completed_tick: tick,
                source: self.source,
                issues: self.issues,
            }),
        )
    }
}
impl Drop for SaveCoordinator {
    fn drop(&mut self) {
        if let Ok(mut inbox) = self.handle.0.lock() {
            inbox.attached = false;
            inbox.closed = true;
            while let Some(r) = inbox.queue.pop_front() {
                inbox.events.push_back(SaveEvent {
                    request_id: r.id,
                    slot: r.slot,
                    result: Err("runtime stopped before request".into()),
                });
            }
        }
        if let Some(job) = self.job.take() {
            let result = job
                .thread
                .join()
                .map_err(|_| "save IO worker panicked".into())
                .and_then(|()| job.receiver.try_recv().map_err(|e| e.to_string()))
                .and_then(|r| r);
            let result = match result {
                Ok(WorkerResult::Saved(r, t)) => Ok(SaveOutcome::Saved {
                    generation: r.generation,
                    completed_tick: t,
                    warnings: r.cleanup_warnings,
                }),
                Ok(WorkerResult::Loaded(..)) => {
                    Err("runtime stopped before load publication".into())
                }
                Err(e) => Err(e),
            };
            self.handle.finish(job.request, result);
        }
        if let Some(loading) = self.loading.take() {
            self.handle.finish(
                loading.request,
                Err("runtime stopped before load publication".into()),
            );
        }
    }
}
#[cfg(test)]
mod tests;
