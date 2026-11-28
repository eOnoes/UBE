//! Worker decoding and owner-thread resource lifetime; no graphics API is accessible here.
mod read_snapshot;
mod reload;
mod scope;
pub use read_snapshot::AssetReadSnapshot;
pub use scope::{AssetScope, AssetScopeMonitor};
#[cfg(test)]
#[path = "upload_plan_tests.rs"]
mod upload_plan_tests;
#[cfg(feature = "development-watch")]
mod watch;
use crate::{
    AssetId, AssetRegistry, AssetRoot, StaticModel, VirtualAssetPath,
    load_static_gltf_from_root_limited,
};
use std::{
    any::{Any, TypeId, type_name},
    cell::{Cell, RefCell},
    collections::{HashMap, VecDeque},
    fmt,
    marker::PhantomData,
    rc::Rc,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
    },
    thread::{self, JoinHandle, ThreadId},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct AssetKey {
    server: u64,
    serial: u64,
}
#[derive(Debug)]
struct Lease(AssetKey);
/// Clone retains an asset. Handles contain neither CPU data nor backend resources.
pub struct Handle<T> {
    lease: Arc<Lease>,
    marker: PhantomData<fn() -> T>,
}
pub struct WeakHandle<T> {
    lease: Weak<Lease>,
    key: AssetKey,
    marker: PhantomData<fn() -> T>,
}
impl AssetKey {
    pub fn server_id(self) -> u64 {
        self.server
    }
}
impl<T> Handle<T> {
    pub fn key(&self) -> AssetKey {
        self.lease.0
    }
    pub fn downgrade(&self) -> WeakHandle<T> {
        WeakHandle {
            lease: Arc::downgrade(&self.lease),
            key: self.key(),
            marker: PhantomData,
        }
    }
    pub fn strong_count(&self) -> usize {
        Arc::strong_count(&self.lease)
    }
}
impl<T> Clone for Handle<T> {
    fn clone(&self) -> Self {
        Self {
            lease: self.lease.clone(),
            marker: PhantomData,
        }
    }
}
impl<T> fmt::Debug for Handle<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Handle").field(&self.key()).finish()
    }
}
impl<T> PartialEq for Handle<T> {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}
impl<T> Eq for Handle<T> {}
impl<T> std::hash::Hash for Handle<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.key().hash(state);
    }
}
impl<T> WeakHandle<T> {
    pub fn key(&self) -> AssetKey {
        self.key
    }
    /// Like std::sync::Weak: upgrades only while at least one strong lease exists.
    pub fn upgrade(&self) -> Option<Handle<T>> {
        self.lease.upgrade().map(|lease| Handle {
            lease,
            marker: PhantomData,
        })
    }
}
impl<T> Clone for WeakHandle<T> {
    fn clone(&self) -> Self {
        Self {
            lease: self.lease.clone(),
            key: self.key,
            marker: PhantomData,
        }
    }
}
impl<T> fmt::Debug for WeakHandle<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("WeakHandle").field(&self.key).finish()
    }
}
#[derive(Clone, Debug)]
pub enum AssetRequest {
    Path(String),
    Id { id: AssetId, path_hint: String },
}
impl From<&str> for AssetRequest {
    fn from(path: &str) -> Self {
        Self::Path(path.into())
    }
}
impl From<String> for AssetRequest {
    fn from(path: String) -> Self {
        Self::Path(path)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AssetState {
    Pending,
    Ready,
    Failed(Arc<str>),
}
/// Reload status is separate from the usable asset's state. Failed replacements
/// never turn a working Ready handle into a failed asset.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub enum ReloadState {
    #[default]
    Idle,
    Pending,
    Applied,
    Failed(Arc<str>),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResidentAsset {
    pub token: u64,
    pub gpu_bytes: usize,
}
/// Unique shared allocation identity. The payload must retain this Arc while accounted.
#[derive(Clone, Copy, Debug)]
pub struct SharedCpuAllocation {
    ty: TypeId,
    pointer: usize,
    pub bytes: usize,
}
impl SharedCpuAllocation {
    pub fn of_arc<T: 'static>(value: &Arc<T>, bytes: usize) -> Self {
        Self {
            ty: TypeId::of::<T>(),
            pointer: Arc::as_ptr(value) as usize,
            bytes,
        }
    }
    pub(crate) fn image(value: &Arc<crate::TextureData>) -> Self {
        Self::of_arc(value, value.retained_bytes() + 2 * size_of::<usize>())
    }
    pub(crate) fn material(value: &Arc<crate::MaterialData>) -> Vec<Self> {
        let mut result = vec![Self::of_arc(
            value,
            size_of::<crate::MaterialData>() + 2 * size_of::<usize>(),
        )];
        let mut seen = std::collections::HashSet::new();
        for t in value.textures() {
            if seen.insert(Arc::as_ptr(&t.image)) {
                result.push(Self::image(&t.image));
            }
        }
        result
    }
}
pub struct Decoded<T> {
    pub value: T,
    pub cpu_bytes: usize,
    pub upload_bytes: usize,
    shared_cpu: Vec<SharedCpuAllocation>,
}
/// Byte accounting is supplied by the decoder, including retained heap buffers.
impl<T> Decoded<T> {
    pub fn new(value: T, cpu_bytes: usize, upload_bytes: usize) -> Self {
        Self {
            value,
            cpu_bytes,
            upload_bytes,
            shared_cpu: Vec::new(),
        }
    }
    pub fn with_shared_cpu(mut self, allocations: Vec<SharedCpuAllocation>) -> Self {
        self.shared_cpu = allocations;
        self
    }
}
pub struct AssetPayload {
    revision: u64,
    shared_cpu: Vec<SharedCpuAllocation>,
    value: Box<dyn Any + Send + Sync>,
    pub cpu_bytes: usize,
    pub upload_bytes: usize,
}
impl AssetPayload {
    pub fn downcast_ref<T: Send + Sync + 'static>(&self) -> Option<&T> {
        self.value.downcast_ref()
    }
}

fn model_allocations(model: &StaticModel) -> Vec<SharedCpuAllocation> {
    let mut seen = std::collections::HashSet::new();
    model
        .meshes
        .iter()
        .flat_map(|mesh| SharedCpuAllocation::material(&mesh.material))
        .filter(|a| seen.insert((a.ty, a.pointer)))
        .collect()
}
#[derive(Clone)]
pub struct LoadContext {
    pub root: AssetRoot,
    pub path: VirtualAssetPath,
    pub metadata: Option<crate::AssetMetadata>,
    cancelled: Arc<AtomicBool>,
    pub(crate) registry: Arc<AssetRegistry>,
    pub(crate) development_cook: Option<Arc<crate::runtime_cook::RuntimeCook>>,
    dependencies: DependencyTracker,
}
#[derive(Clone, Default)]
struct DependencyTracker {
    #[cfg(feature = "development-watch")]
    paths: Arc<Mutex<std::collections::BTreeSet<String>>>,
}
impl DependencyTracker {
    fn snapshot(&self) -> Vec<String> {
        #[cfg(feature = "development-watch")]
        {
            self.paths
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .cloned()
                .collect()
        }
        #[cfg(not(feature = "development-watch"))]
        {
            Vec::new()
        }
    }
}
impl LoadContext {
    /// Track a root-relative dependency even if a following read fails. Custom
    /// loaders should also track metadata consulted during identity resolution.
    /// Tracking is bounded when development-watch is enabled.
    pub fn track_dependency(&self, path: &str) -> Result<(), String> {
        let canonical = self.root.virtual_path(path).map_err(|e| e.to_string())?;
        let path = canonical.as_str();
        if self.is_cancelled() {
            return Err(format!("asset load cancelled: {path}"));
        }
        #[cfg(feature = "development-watch")]
        {
            let mut paths = self
                .dependencies
                .paths
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if !paths.contains(path) {
                let bytes = paths
                    .iter()
                    .map(String::len)
                    .sum::<usize>()
                    .saturating_add(path.len());
                if paths.len() >= 4096 || bytes > 1024 * 1024 {
                    return Err("watch dependency paths exceed tracking limit".into());
                }
                paths.insert(path.into());
            }
        }
        Ok(())
    }
    /// Bounded, cancellation-aware root read with dependency tracking. This uses
    /// the same loose/captured/packed read view as other asset decoders.
    pub fn read_dependency(&self, path: &str, limit: u64) -> Result<crate::AssetBytes, String> {
        self.track_dependency(path)?;
        let bytes = self
            .root
            .read_view(path, limit)
            .map_err(|e| e.to_string())?;
        if self.is_cancelled() {
            return Err("asset load cancelled".into());
        }
        Ok(bytes)
    }
    #[cfg(feature = "asset-check")]
    pub(crate) fn for_check(
        root: AssetRoot,
        registry: Arc<AssetRegistry>,
        path: &str,
    ) -> Result<Self, String> {
        let metadata = registry.metadata(path).map_err(|e| e.to_string())?.cloned();
        Ok(Self {
            path: root.virtual_path(path).map_err(|e| e.to_string())?,
            root,
            metadata,
            cancelled: Arc::new(AtomicBool::new(false)),
            registry,
            development_cook: None,
            dependencies: DependencyTracker::default(),
        })
    }
    /// Built-in/custom worker adapters may request captured cooked bytes while retaining
    /// the source path/ID. None means cooking is disabled or this is already a runtime resource.
    pub fn cooked_bytes(
        &self,
        kind: crate::CookAssetKind,
        limit: usize,
    ) -> Result<Option<Vec<u8>>, String> {
        if self.root.is_packed() {
            return Ok(None);
        }
        self.development_cook
            .as_ref()
            .map_or(Ok(None), |cook| cook.prepare(self, kind, limit))
    }
    pub fn resolve(&self, request: impl Into<AssetRequest>) -> Result<VirtualAssetPath, String> {
        let (id, path) = match request.into() {
            AssetRequest::Path(p) => (None, p),
            AssetRequest::Id { id, path_hint } => (Some(id), path_hint),
        };
        self.root.virtual_path(&path).map_err(|e| e.to_string())?;
        self.registry.resolve(id, &path).map_err(|e| e.to_string())
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
    #[cfg(feature = "development-cook")]
    pub(crate) fn track_snapshot(
        &self,
        _snapshot: &crate::cook_cache::CookSnapshot,
    ) -> Result<(), String> {
        #[cfg(feature = "development-watch")]
        {
            let mut paths = self
                .dependencies
                .paths
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let mut bytes = paths.iter().map(String::len).sum::<usize>();
            for input in &_snapshot.recipe().inputs {
                if paths.contains(&input.path) {
                    continue;
                }
                bytes = bytes.saturating_add(input.path.len());
                if paths.len() >= 4096 || bytes > 1024 * 1024 {
                    return Err("watch dependency paths exceed tracking limit".into());
                }
                paths.insert(input.path.clone());
            }
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug)]
pub struct CommitBudget {
    pub bytes: usize,
    pub time: Duration,
}
impl Default for CommitBudget {
    fn default() -> Self {
        Self {
            bytes: 32 * 1024 * 1024,
            time: Duration::from_millis(2),
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct UploadAllowance {
    pub bytes: usize,
    pub deadline: Instant,
}
#[derive(Clone, Copy, Debug)]
pub struct UploadStep {
    pub bytes: usize,
    /// Already initialized shared payload, acknowledged without another queue write.
    pub reused_bytes: usize,
    /// Total backend allocation retained by an unfinished upload, not bytes transferred this step.
    pub pending_gpu_bytes: usize,
    pub ready: Option<ResidentAsset>,
}
/// Called only on the server's owner thread. Implementations must cooperate with the
/// deadline and resumably upload within bytes. Never treat this as preemptive timing.
pub trait AssetUploader {
    /// Fixed before the first step. CPU-only planning; do not allocate GPU resources here.
    /// A changed plan must fit max(retained CPU bytes, nominal upload bytes).
    fn transfer_bytes(&mut self, _key: AssetKey, payload: &AssetPayload) -> Result<usize, String> {
        Ok(payload.upload_bytes)
    }
    fn step(
        &mut self,
        key: AssetKey,
        payload: &AssetPayload,
        allowance: UploadAllowance,
    ) -> Result<UploadStep, String>;
    /// Idempotently release partially constructed uploads (resident None) or ready resources.
    fn discard(&mut self, key: AssetKey, resident: Option<ResidentAsset>);
    /// Publish a fully Ready replacement at the owner-thread boundary and release
    /// the old resource. Return its backend ownership key. Backends with public-key
    /// binding lookups should move the staging resource under current and return
    /// current. The default keeps the separate staging key; resident tokens remain
    /// valid. This cannot fail: all validation/allocation belongs in step.
    fn promote(
        &mut self,
        current: AssetKey,
        replacement: AssetKey,
        previous: Option<ResidentAsset>,
    ) -> AssetKey {
        self.discard(current, previous);
        replacement
    }
    /// Optional authoritative union of logical GPU resources owned by managed assets.
    fn supports_reuse(&self) -> bool {
        false
    }
    fn managed_gpu_bytes(&self, _server_id: u64) -> Option<usize> {
        None
    }
}
#[derive(Clone, Debug)]
pub struct AssetServerConfig {
    pub development_cook_policy: crate::CookCachePolicy,
    /// Optional loose-source watching; requires development-watch and a cook cache.
    pub development_watch: Option<crate::DevelopmentWatchConfig>,
    /// Explicit development cache; requires the development-cook feature. None keeps raw loading.
    pub development_cook_cache: Option<std::path::PathBuf>,
    pub workers: usize,
    pub queue_capacity: usize,
    pub max_pending: usize,
    pub max_decoded_bytes: usize,
    pub cache_bytes: usize,
    pub cache_entries: usize,
}
impl Default for AssetServerConfig {
    fn default() -> Self {
        Self {
            development_cook_policy: Default::default(),
            development_watch: None,
            development_cook_cache: None,
            workers: 2,
            queue_capacity: 4,
            max_pending: 128,
            max_decoded_bytes: 512 * 1024 * 1024,
            cache_bytes: 256 * 1024 * 1024,
            cache_entries: 4096,
        }
    }
}
impl AssetServerConfig {
    pub fn validate(&self) -> Result<(), ServerError> {
        if let Some(watch) = &self.development_watch {
            if !cfg!(feature = "development-watch") || self.development_cook_cache.is_none() {
                return Err(ServerError::Config(
                    "development watching requires the development-watch feature and a cook cache",
                ));
            }
            watch.validate().map_err(ServerError::Config)?;
        }
        if let Some(path) = &self.development_cook_cache {
            self.development_cook_policy
                .validate()
                .map_err(ServerError::Config)?;
            if !cfg!(feature = "development-cook") {
                return Err(ServerError::Config(
                    "development cooking requires the development-cook Cargo feature",
                ));
            }
            if path.as_os_str().is_empty() || path.as_os_str().len() > 4096 {
                return Err(ServerError::Config(
                    "development cook cache path must contain 1..=4096 bytes",
                ));
            }
        }
        if !(2..=4).contains(&self.workers) {
            return Err(ServerError::Config("workers must be in 2..=4"));
        }
        if self.queue_capacity == 0 || self.max_pending == 0 || self.max_decoded_bytes == 0 {
            return Err(ServerError::Config(
                "queue capacity, pending limit and decoded byte limit must be positive",
            ));
        }
        Ok(())
    }
}
#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    #[error("development asset watcher: {0}")]
    Watch(Arc<str>),
    #[error("invalid asset-server configuration: {0}")]
    Config(&'static str),
    #[error("failed to start asset worker: {0}")]
    Thread(#[from] std::io::Error),
}
#[derive(Clone, Copy, Debug, Default)]
pub struct CommitReport {
    /// Plans accepted in this commit; distinct from actual writes and shared-resource reuse.
    pub planned_upload_bytes: usize,
    pub nominal_planned_bytes: usize,
    pub reused_bytes: usize,
    pub uploads: usize,
    pub uploaded_bytes: usize,
    pub completed: usize,
    pub reloaded: usize,
    pub evicted: usize,
    pub elapsed: Duration,
    pub deadline_overrun: bool,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct AssetStats {
    pub watching: crate::DevelopmentWatchStats,
    /// Mapped virtual address/file backing size, separate from decoded CPU residency.
    pub pack_mapped_bytes: u64,
    pub cooking: crate::DevelopmentCookStats,
    pub pending: usize,
    pub ready: usize,
    pub failed: usize,
    /// Current replacement attempts, excluded from public ready/pending/live counts.
    pub reload_pending: usize,
    pub live: usize,
    pub cached: usize,
    pub cpu_bytes: usize,
    pub queued_cpu_bytes: usize,
    pub gpu_bytes: usize,
    pub cached_bytes: usize,
    pub decoding_jobs: usize,
    pub outstanding_jobs: usize,
    pub uploads_this_frame: usize,
    pub uploaded_bytes_this_frame: usize,
    pub reused_bytes_this_frame: usize,
}

type Loader = Arc<dyn Fn(LoadContext) -> Result<AssetPayload, String> + Send + Sync>;
struct Job {
    key: AssetKey,
    context: LoadContext,
    loader: Loader,
}
struct Completion {
    key: AssetKey,
    result: Result<AssetPayload, String>,
    thread: ThreadId,
    dependencies: Vec<String>,
}
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
enum Identity {
    Id(AssetId),
    Path(String),
    Invalid(String),
}
#[derive(Clone, Debug, Eq, PartialEq, Hash)]
struct RequestKey {
    scope: u64,
    ty: TypeId,
    identity: Identity,
}
struct Entry {
    scope: Option<Weak<scope::ScopeState>>,
    dependencies: Vec<String>,
    // Public lease identity stays stable; uploads and backend ownership use this
    // private identity, which changes only on a successful replacement.
    backend_key: AssetKey,
    reload_target: Option<AssetKey>,
    reload_state: ReloadState,
    request: RequestKey,
    path: String,
    kind: &'static str,
    lease: Weak<Lease>,
    cancelled: Arc<AtomicBool>,
    state: AssetState,
    payload: Option<Arc<AssetPayload>>,
    resident: Option<ResidentAsset>,
    uploaded: usize,
    transfer_bytes: Option<usize>,
    gpu_bytes: usize,
    inactive: bool,
    last_used: u64,
    decode_thread: Option<ThreadId>,
}
impl Entry {
    fn cache_cost(&self) -> usize {
        self.payload
            .as_ref()
            .map_or(0, |x| x.cpu_bytes)
            .saturating_add(self.gpu_bytes)
            .saturating_add(256)
            .saturating_add(self.path.len())
            .saturating_add(
                self.dependencies
                    .iter()
                    .map(|p| p.len() + size_of::<String>())
                    .sum::<usize>(),
            )
            .saturating_add(match &self.state {
                AssetState::Failed(e) => e.len(),
                _ => 0,
            })
            .saturating_add(match &self.reload_state {
                ReloadState::Failed(e) => e.len(),
                _ => 0,
            })
    }
}
static NEXT_SERVER: AtomicU64 = AtomicU64::new(1);
static NEXT_PAYLOAD: AtomicU64 = AtomicU64::new(1);
fn next_payload_revision() -> Result<u64, String> {
    let mut current = NEXT_PAYLOAD.load(Ordering::Relaxed);
    loop {
        let next = current
            .checked_add(1)
            .ok_or("asset CPU revision identity exhausted")?;
        match NEXT_PAYLOAD.compare_exchange_weak(
            current,
            next,
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            Ok(_) => return Ok(current),
            Err(actual) => current = actual,
        }
    }
}

/// The Rc marker deliberately prevents sending a server/backend coordinator to workers.
/// Only requests, handles and decoded payloads cross threads.
/// ```compile_fail
/// fn move_server_to_worker(server: engine_assets::AssetServer) {
///     std::thread::spawn(move || drop(server));
/// }
/// ```
pub struct AssetServer {
    #[cfg(feature = "development-watch")]
    watching: watch::WatchState,
    id: u64,
    next: u64,
    next_scope: u64,
    scopes: Vec<Weak<scope::ScopeState>>,
    clock: u64,
    root: AssetRoot,
    registry: Arc<AssetRegistry>,
    config: AssetServerConfig,
    development_cook: Option<Arc<crate::runtime_cook::RuntimeCook>>,
    loaders: HashMap<TypeId, Loader>,
    entries: HashMap<AssetKey, Entry>,
    requests: HashMap<RequestKey, AssetKey>,
    reloads: HashMap<AssetKey, AssetKey>,
    waiting: VecDeque<Job>,
    uploads: VecDeque<AssetKey>,
    jobs: Option<SyncSender<Job>>,
    results: Option<Receiver<Completion>>,
    workers: Vec<JoinHandle<()>>,
    queued_bytes: Arc<AtomicUsize>,
    decoding: Arc<AtomicUsize>,
    outstanding: usize,
    report: CommitReport,
    gpu_bytes_override: Option<usize>,
    cpu_bytes_cache: Cell<Option<usize>>,
    cpu_snapshots: RefCell<Vec<Weak<read_snapshot::ReadPin>>>,
    owner: ThreadId,
    _owner_only: PhantomData<Rc<()>>,
}
impl AssetServer {
    pub fn new(
        root: AssetRoot,
        registry: AssetRegistry,
        config: AssetServerConfig,
    ) -> Result<Self, ServerError> {
        config.validate()?;
        #[cfg(feature = "development-watch")]
        let watching = watch::WatchState::new(&root, &config)?;
        let development_cook = config
            .development_cook_cache
            .as_ref()
            .map(|p| {
                std::path::absolute(p)
                    .map(|p| {
                        Arc::new(crate::runtime_cook::RuntimeCook::new(
                            p,
                            config.development_cook_policy.clone(),
                        ))
                    })
                    .map_err(|_| ServerError::Config("cannot resolve development cache path"))
            })
            .transpose()?;
        let id = NEXT_SERVER
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
            .map_err(|_| ServerError::Config("server identity exhausted"))?;
        let (tx, rx) = mpsc::sync_channel::<Job>(config.queue_capacity);
        let rx = Arc::new(Mutex::new(rx));
        let (done_tx, done_rx) = mpsc::sync_channel::<Completion>(config.queue_capacity);
        let queued_bytes = Arc::new(AtomicUsize::new(0));
        let decoding = Arc::new(AtomicUsize::new(0));
        let mut workers = Vec::new();
        for i in 0..config.workers {
            let rx = rx.clone();
            let done = done_tx.clone();
            let queued = queued_bytes.clone();
            let active = decoding.clone();
            let limit = config.max_decoded_bytes;
            match thread::Builder::new()
                .name(format!("ube-asset-{i}"))
                .spawn(move || {
                    loop {
                        let job = match rx.lock() {
                            Ok(rx) => match rx.recv() {
                                Ok(job) => job,
                                Err(_) => break,
                            },
                            Err(_) => break,
                        };
                        let result = if job.context.is_cancelled() {
                            Err("asset request cancelled".into())
                        } else {
                            active.fetch_add(1, Ordering::Relaxed);
                            let result =
                                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                    (job.loader)(job.context.clone())
                                }))
                                .unwrap_or_else(|_| {
                                    Err("asset decoder panicked; worker recovered".into())
                                });
                            active.fetch_sub(1, Ordering::Relaxed);
                            match result {
                                Ok(payload) if payload.cpu_bytes > limit => Err(format!(
                                    "decoded asset retains {} bytes, exceeding limit {limit}",
                                    payload.cpu_bytes
                                )),
                                Ok(_) if job.context.is_cancelled() => {
                                    Err("asset request cancelled".into())
                                }
                                result => result,
                            }
                        };
                        let bytes = result.as_ref().map_or(0, |p| p.cpu_bytes);
                        queued.fetch_add(bytes, Ordering::Relaxed);
                        if done
                            .send(Completion {
                                key: job.key,
                                result,
                                thread: thread::current().id(),
                                dependencies: job.context.dependencies.snapshot(),
                            })
                            .is_err()
                        {
                            queued.fetch_sub(bytes, Ordering::Relaxed);
                            break;
                        }
                    }
                }) {
                Ok(worker) => workers.push(worker),
                Err(error) => {
                    drop(tx);
                    drop(done_rx);
                    for worker in workers {
                        let _ = worker.join();
                    }
                    return Err(error.into());
                }
            }
        }
        drop(done_tx);
        let mut server = Self {
            #[cfg(feature = "development-watch")]
            watching,
            id,
            next: 0,
            next_scope: 0,
            scopes: Vec::new(),
            clock: 0,
            root,
            registry: Arc::new(registry),
            config,
            development_cook,
            loaders: HashMap::new(),
            entries: HashMap::new(),
            requests: HashMap::new(),
            reloads: HashMap::new(),
            waiting: VecDeque::new(),
            uploads: VecDeque::new(),
            jobs: Some(tx),
            results: Some(done_rx),
            workers,
            queued_bytes,
            decoding,
            outstanding: 0,
            report: CommitReport::default(),
            gpu_bytes_override: None,
            cpu_bytes_cache: Cell::new(None),
            cpu_snapshots: RefCell::new(Vec::new()),
            owner: thread::current().id(),
            _owner_only: PhantomData,
        };
        let shared = Arc::new(crate::shared::SharedAssets::default());
        let model_cache = shared.clone();
        let limit = server.decoded_byte_limit();
        server.register_loader::<StaticModel>(move |context| {
            let mut model =
                if let Some(bytes) = context.cooked_bytes(crate::CookAssetKind::Model, limit)? {
                    crate::model_codec::decode_model(&bytes, limit)?.model
                } else {
                    load_static_gltf_from_root_limited(&context.root, context.path.as_str(), limit)
                        .map_err(|e| describe_error(&e))?
                };
            model_cache.model(&mut model)?;
            let allocations = model_allocations(&model);
            let upload = model.upload_bytes();
            let cpu = model.retained_bytes();
            Ok(Decoded::new(model, cpu, upload).with_shared_cpu(allocations))
        });
        let character_cache = shared.clone();
        server.register_loader::<Arc<crate::rig::AnimatedModel>>(move |context| {
            let mut model =
                if let Some(bytes) = context.cooked_bytes(crate::CookAssetKind::Model, limit)? {
                    crate::model_codec::decode_model(&bytes, limit)?.into_animated()?
                } else {
                    crate::rig::load_animated_gltf_limited(
                        &context.root,
                        std::path::Path::new(context.path.as_str()),
                        limit,
                    )
                    .map_err(|e| describe_error(&e))?
                };
            character_cache.model(&mut model.geometry)?;
            let allocations = model_allocations(&model.geometry);
            let upload = model.geometry.upload_bytes() + model.weight_bytes();
            let cpu = model.retained_bytes()
                + 2 * size_of::<usize>()
                + size_of::<Arc<crate::rig::AnimatedModel>>();
            Ok(Decoded::new(Arc::new(model), cpu, upload).with_shared_cpu(allocations))
        });
        let texture_cache = shared.clone();
        server.register_loader::<crate::TextureAsset>(move |context| {
            crate::resource_assets::texture(context, &texture_cache, limit)
        });
        server.register_loader::<crate::MaterialAsset>(move |context| {
            crate::resource_assets::material(context, &shared, limit)
        });
        Ok(server)
    }
    /// Register once per payload type. Existing requests retain their original decoder.
    pub fn register_loader<T: Send + Sync + 'static>(
        &mut self,
        loader: impl Fn(LoadContext) -> Result<Decoded<T>, String> + Send + Sync + 'static,
    ) {
        self.loaders.insert(
            TypeId::of::<T>(),
            Arc::new(move |context| {
                loader(context).and_then(|d| {
                    if d.shared_cpu.len() > 32_768 {
                        return Err("shared CPU allocation metadata limit exceeded".into());
                    }
                    let mut seen = std::collections::HashSet::new();
                    let mut total = 0usize;
                    for a in &d.shared_cpu {
                        if !seen.insert((a.ty, a.pointer)) {
                            return Err("duplicate shared CPU allocation".into());
                        }
                        total = total
                            .checked_add(a.bytes)
                            .ok_or("shared CPU byte accounting overflow")?;
                    }
                    if total > d.cpu_bytes {
                        return Err("shared CPU bytes exceed payload estimate".into());
                    }
                    Ok(AssetPayload {
                        revision: next_payload_revision()?,
                        shared_cpu: d.shared_cpu,
                        value: Box::new(d.value),
                        cpu_bytes: d.cpu_bytes,
                        upload_bytes: d.upload_bytes,
                    })
                })
            }),
        );
    }
    pub fn decoded_byte_limit(&self) -> usize {
        self.config.max_decoded_bytes
    }
    pub fn set_registry(&mut self, registry: AssetRegistry) {
        self.invalidate_scopes();
        self.registry = Arc::new(registry);
    }
    pub fn load<T: Send + Sync + 'static>(
        &mut self,
        request: impl Into<AssetRequest>,
    ) -> Handle<T> {
        self.load_attempt(request.into(), false, None)
    }
    /// Explicit new attempt for a cached failure. Existing leases retain their old state;
    /// Ready/Pending requests remain shared. Used by transactional manual reload.
    pub fn retry_failed<T: Send + Sync + 'static>(
        &mut self,
        request: impl Into<AssetRequest>,
    ) -> Handle<T> {
        self.load_attempt(request.into(), true, None)
    }
    fn load_attempt<T: Send + Sync + 'static>(
        &mut self,
        request: AssetRequest,
        retry: bool,
        scope: Option<&AssetScope>,
    ) -> Handle<T> {
        let registry = scope.map_or_else(|| self.registry.clone(), |scope| scope.registry.clone());
        let (id, hint) = match request {
            AssetRequest::Path(path) => (None, path),
            AssetRequest::Id { id, path_hint } => (Some(id), path_hint),
        };
        let resolved = self
            .root
            .virtual_path(&hint)
            .map_err(|e| e.to_string())
            .and_then(|_| registry.resolve(id, &hint).map_err(|e| e.to_string()));
        let (identity, path, error) = match resolved {
            Ok(path) => {
                let id = id.filter(|id| registry.path(*id).is_some()).or_else(|| {
                    registry
                        .metadata(path.as_str())
                        .ok()
                        .flatten()
                        .map(|m| m.id)
                });
                (
                    id.map_or_else(|| Identity::Path(path.as_str().into()), Identity::Id),
                    path.as_str().to_owned(),
                    None,
                )
            }
            Err(error) => (
                Identity::Invalid(format!("{id:?}:{hint}")),
                hint,
                Some(error),
            ),
        };
        let request = RequestKey {
            scope: scope.map_or(0, |scope| scope.state.serial),
            ty: TypeId::of::<T>(),
            identity,
        };
        self.clock = self.clock.saturating_add(1);
        if retry
            && self
                .requests
                .get(&request)
                .and_then(|key| self.entries.get(key))
                .is_some_and(|e| matches!(e.state, AssetState::Failed(_)))
        {
            self.requests.remove(&request);
        }
        if let Some(key) = self.requests.get(&request)
            && let Some(entry) = self.entries.get_mut(key)
        {
            entry.last_used = self.clock;
            entry.inactive = false;
            let lease = entry
                .lease
                .upgrade()
                .unwrap_or_else(|| Arc::new(Lease(*key)));
            entry.lease = Arc::downgrade(&lease);
            return Handle {
                lease,
                marker: PhantomData,
            };
        }
        self.next = self
            .next
            .checked_add(1)
            .expect("asset request identity exhausted");
        let key = AssetKey {
            server: self.id,
            serial: self.next,
        };
        let lease = Arc::new(Lease(key));
        let cancelled = Arc::new(AtomicBool::new(false));
        let mut entry = Entry {
            scope: scope.map(|scope| Arc::downgrade(&scope.state)),
            dependencies: Vec::new(),
            backend_key: key,
            reload_target: None,
            reload_state: ReloadState::Idle,
            request: request.clone(),
            path: path.clone(),
            kind: type_name::<T>(),
            lease: Arc::downgrade(&lease),
            cancelled: cancelled.clone(),
            state: AssetState::Pending,
            payload: None,
            resident: None,
            uploaded: 0,
            transfer_bytes: None,
            gpu_bytes: 0,
            inactive: false,
            last_used: self.clock,
            decode_thread: None,
        };
        let pending = self
            .entries
            .values()
            .filter(|e| e.state == AssetState::Pending)
            .count();
        let error = error.or_else(|| {
            (pending >= self.config.max_pending)
                .then(|| "pending asset request limit reached".into())
        });
        match (error, self.loaders.get(&TypeId::of::<T>())) {
            (Some(error), _) => fail(&mut entry, error),
            (None, None) => fail(
                &mut entry,
                format!("no decoder registered for {}", type_name::<T>()),
            ),
            (None, Some(loader)) => {
                let path = VirtualAssetPath::new(&path).expect("resolved path is virtual");
                let metadata = registry.metadata(path.as_str()).ok().flatten().cloned();
                self.waiting.push_back(Job {
                    key,
                    context: LoadContext {
                        root: self.root.clone(),
                        registry: registry.clone(),
                        path,
                        metadata,
                        cancelled,
                        development_cook: self.development_cook.clone(),
                        dependencies: DependencyTracker::default(),
                    },
                    loader: loader.clone(),
                });
            }
        }
        self.requests.insert(request, key);
        self.entries.insert(key, entry);
        self.dispatch();
        Handle {
            lease,
            marker: PhantomData,
        }
    }
    pub fn state<T>(&self, handle: &Handle<T>) -> Option<AssetState> {
        self.entries.get(&handle.key()).map(|e| e.state.clone())
    }
    pub fn resident<T>(&self, handle: &Handle<T>) -> Option<ResidentAsset> {
        self.entries.get(&handle.key()).and_then(|e| e.resident)
    }
    pub fn with_ready<T: Send + Sync + 'static, R>(
        &self,
        handle: &Handle<T>,
        read: impl FnOnce(&T) -> R,
    ) -> Option<R> {
        let e = self.entries.get(&handle.key())?;
        if e.state != AssetState::Ready {
            return None;
        }
        e.payload.as_ref()?.downcast_ref().map(read)
    }
    /// Process-local immutable CPU revision identity, never serialized.
    pub fn ready_revision<T>(&self, handle: &Handle<T>) -> Option<u64> {
        let entry = self.entries.get(&handle.key())?;
        (entry.state == AssetState::Ready)
            .then(|| entry.payload.as_ref().map(|p| p.revision))
            .flatten()
    }
    pub fn decode_thread<T>(&self, handle: &Handle<T>) -> Option<ThreadId> {
        self.entries
            .get(&handle.key())
            .and_then(|e| e.decode_thread)
    }
    pub fn development_cook_stats(&self) -> crate::DevelopmentCookStats {
        self.development_cook
            .as_ref()
            .map_or_else(Default::default, |c| c.stats())
    }
    #[cfg(not(feature = "development-watch"))]
    pub fn development_watch_stats(&self) -> crate::DevelopmentWatchStats {
        Default::default()
    }
    #[cfg(not(feature = "development-watch"))]
    pub fn development_watch_error(&self) -> Option<Arc<str>> {
        None
    }
    pub fn stats(&self) -> AssetStats {
        let mut stats = AssetStats {
            reload_pending: self.reloads.len(),
            watching: self.development_watch_stats(),
            pack_mapped_bytes: self.root.mapped_bytes(),
            cooking: self.development_cook_stats(),
            queued_cpu_bytes: self.queued_bytes.load(Ordering::Relaxed),
            decoding_jobs: self.decoding.load(Ordering::Relaxed),
            outstanding_jobs: self.outstanding,
            uploads_this_frame: self.report.uploads,
            uploaded_bytes_this_frame: self.report.uploaded_bytes,
            reused_bytes_this_frame: self.report.reused_bytes,
            ..Default::default()
        };
        let snapshots = self.read_snapshot_pins();
        let cached_cpu = self.cpu_bytes_cache.get();
        let mut shared = std::collections::HashMap::new();
        let mut payloads = std::collections::HashSet::new();
        for e in self.entries.values() {
            if e.reload_target.is_none() {
                match e.state {
                    AssetState::Pending => stats.pending += 1,
                    AssetState::Ready => stats.ready += 1,
                    AssetState::Failed(_) => stats.failed += 1,
                }
            }
            if cached_cpu.is_none()
                && let Some(p) = &e.payload
                && payloads.insert(Arc::as_ptr(p))
            {
                read_snapshot::account(p, &mut stats.cpu_bytes, &mut shared);
            }
            stats.gpu_bytes = stats.gpu_bytes.saturating_add(e.gpu_bytes);
            // Both versions count toward memory, but only public slots have leases/cache entries.
            if e.reload_target.is_some() {
                continue;
            }
            if e.lease.strong_count() == 0 {
                stats.cached += 1;
                stats.cached_bytes = stats.cached_bytes.saturating_add(e.cache_cost());
            } else {
                stats.live += 1;
            }
        }
        for pin in &snapshots {
            if payloads.insert(Arc::as_ptr(&pin.payload)) {
                read_snapshot::account(&pin.payload, &mut stats.cpu_bytes, &mut shared);
            }
        }
        stats.cpu_bytes = stats
            .cpu_bytes
            .saturating_add(shared.values().sum::<usize>());
        if let Some(bytes) = cached_cpu {
            stats.cpu_bytes = bytes;
        } else {
            self.cpu_bytes_cache.set(Some(stats.cpu_bytes));
        }
        if let Some(bytes) = self.gpu_bytes_override {
            stats.gpu_bytes = bytes;
        }
        stats
    }
    fn dispatch(&mut self) {
        while let Some(job) = self.waiting.pop_front() {
            if job.context.is_cancelled() {
                continue;
            }
            match self.jobs.as_ref().unwrap().try_send(job) {
                Ok(()) => self.outstanding += 1,
                Err(TrySendError::Full(job)) => {
                    self.waiting.push_front(job);
                    break;
                }
                Err(TrySendError::Disconnected(job)) => {
                    if let Some(e) = self.entries.get_mut(&job.key) {
                        fail(e, "asset worker pool disconnected".into());
                    }
                }
            }
        }
    }
    pub fn commit(
        &mut self,
        budget: CommitBudget,
        uploader: &mut impl AssetUploader,
    ) -> CommitReport {
        debug_assert_eq!(self.owner, thread::current().id());
        let start = Instant::now();
        let deadline = start.checked_add(budget.time).unwrap_or(start);
        let mut report = CommitReport::default();
        self.clock = self.clock.saturating_add(1);
        #[cfg(feature = "development-watch")]
        self.poll_watch();
        self.settle_reloads(uploader, &mut report);
        self.evict(uploader, &mut report);
        self.dispatch();
        while Instant::now() < deadline {
            let Ok(completion) = self.results.as_ref().unwrap().try_recv() else {
                break;
            };
            self.outstanding = self.outstanding.saturating_sub(1);
            if let Ok(p) = &completion.result {
                self.queued_bytes.fetch_sub(p.cpu_bytes, Ordering::Relaxed);
            }
            let Some(entry) = self.entries.get_mut(&completion.key) else {
                continue;
            };
            if entry.cancelled.load(Ordering::Acquire) {
                continue;
            }
            entry.decode_thread = Some(completion.thread);
            match completion.result {
                Ok(payload) => {
                    self.cpu_bytes_cache.set(None);
                    entry.dependencies = completion.dependencies;
                    entry.payload = Some(Arc::new(payload));
                    self.uploads.push_back(completion.key);
                }
                Err(error) => fail(entry, error),
            }
        }
        // One step per queued asset per frame, preventing a stalled uploader spinning.
        let count = self.uploads.len();
        for _ in 0..count {
            if Instant::now() >= deadline {
                break;
            }
            let key = self.uploads.pop_front().unwrap();
            let Some(entry) = self.entries.get_mut(&key) else {
                continue;
            };
            let Some(payload) = &entry.payload else {
                continue;
            };
            let remaining = budget.bytes.saturating_sub(report.uploaded_bytes);
            if remaining == 0
                && entry.transfer_bytes.unwrap_or(payload.upload_bytes) > entry.uploaded
                && !uploader.supports_reuse()
            {
                self.uploads.push_front(key);
                break;
            }
            let expected = match entry.transfer_bytes {
                Some(bytes) => bytes,
                None => {
                    let result = uploader.transfer_bytes(entry.backend_key, payload);
                    match result {
                        Ok(bytes) if bytes <= payload.cpu_bytes.max(payload.upload_bytes) => {
                            entry.transfer_bytes = Some(bytes);
                            report.planned_upload_bytes =
                                report.planned_upload_bytes.saturating_add(bytes);
                            report.nominal_planned_bytes = report
                                .nominal_planned_bytes
                                .saturating_add(payload.upload_bytes);
                            bytes
                        }
                        result => {
                            uploader.discard(entry.backend_key, None);
                            self.cpu_bytes_cache.set(None);
                            entry.payload = None;
                            entry.gpu_bytes = 0;
                            fail(
                                entry,
                                match result {
                                    Err(error) => error,
                                    Ok(_) => {
                                        "backend transfer plan exceeds declared payload bounds"
                                            .into()
                                    }
                                },
                            );
                            continue;
                        }
                    }
                }
            };
            let allowance = UploadAllowance {
                bytes: remaining.min(expected.saturating_sub(entry.uploaded)),
                deadline,
            };
            match uploader.step(entry.backend_key, payload, allowance) {
                Ok(step)
                    if step.bytes <= allowance.bytes
                        && (step.reused_bytes == 0 || uploader.supports_reuse())
                        && step.reused_bytes
                            <= expected
                                .saturating_sub(entry.uploaded)
                                .saturating_sub(step.bytes)
                        && (step.ready.is_none()
                            || entry
                                .uploaded
                                .saturating_add(step.bytes)
                                .saturating_add(step.reused_bytes)
                                == expected) =>
                {
                    report.uploads += 1;
                    report.uploaded_bytes += step.bytes;
                    report.reused_bytes += step.reused_bytes;
                    entry.uploaded += step.bytes + step.reused_bytes;
                    entry.gpu_bytes = step.ready.map_or(step.pending_gpu_bytes, |r| r.gpu_bytes);
                    if let Some(resident) = step.ready {
                        entry.resident = Some(resident);
                        entry.state = AssetState::Ready;
                        if entry.reload_target.is_none() {
                            report.completed += 1;
                        }
                    } else {
                        self.uploads.push_back(key);
                    }
                }
                result => {
                    uploader.discard(entry.backend_key, None);
                    self.cpu_bytes_cache.set(None);
                    entry.payload = None;
                    entry.gpu_bytes = 0;
                    let error = match result {
                        Err(error) => error,
                        Ok(_) => "uploader violated byte allowance or acknowledged incomplete data"
                            .into(),
                    };
                    fail(entry, error);
                }
            }
        }
        self.settle_reloads(uploader, &mut report);
        self.evict(uploader, &mut report);
        self.dispatch();
        if self.cpu_bytes_cache.get().is_none() {
            let _ = self.stats();
        }
        self.gpu_bytes_override = uploader.managed_gpu_bytes(self.id);
        report.elapsed = start.elapsed();
        report.deadline_overrun = Instant::now() > deadline;
        self.report = report;
        report
    }
    fn evict(&mut self, uploader: &mut impl AssetUploader, report: &mut CommitReport) {
        let mut inactive = Vec::new();
        let mut bytes = 0usize;
        for (key, e) in &mut self.entries {
            if e.reload_target.is_none() && e.lease.strong_count() == 0 {
                if !e.inactive {
                    e.inactive = true;
                    e.last_used = self.clock;
                }
                bytes = bytes.saturating_add(e.cache_cost());
                // A later scope has a different request identity and cannot reuse this entry.
                let reusable = e
                    .scope
                    .as_ref()
                    .is_none_or(|scope| scope.strong_count() != 0);
                inactive.push((reusable, e.last_used, *key));
            }
        }
        inactive.sort_unstable();
        let mut count = inactive.len();
        for (reusable, _, key) in inactive {
            if reusable && bytes <= self.config.cache_bytes && count <= self.config.cache_entries {
                break;
            }
            if let Some(e) = self.entries.remove(&key) {
                self.cpu_bytes_cache.set(None);
                bytes = bytes.saturating_sub(e.cache_cost());
                count -= 1;
                e.cancelled.store(true, Ordering::Release);
                if self.requests.get(&e.request) == Some(&key) {
                    self.requests.remove(&e.request);
                }
                uploader.discard(e.backend_key, e.resident);
                report.evicted += 1;
            }
        }
        self.waiting.retain(|job| !job.context.is_cancelled());
        self.uploads.retain(|key| self.entries.contains_key(key));
    }
    /// Release backend state explicitly before dropping its owning renderer/device.
    pub fn clear(&mut self, uploader: &mut impl AssetUploader) {
        self.invalidate_scopes();
        self.scopes.clear();
        self.cpu_bytes_cache.set(Some(0));
        for (_, e) in self.entries.drain() {
            e.cancelled.store(true, Ordering::Release);
            uploader.discard(e.backend_key, e.resident);
        }
        self.gpu_bytes_override = uploader.managed_gpu_bytes(self.id);
        self.requests.clear();
        self.reloads.clear();
        #[cfg(feature = "development-watch")]
        self.watching.dirty.clear();
        self.waiting.clear();
        self.uploads.clear();
    }
    /// Cancel/release backend ownership and cooperatively drain dispatched CPU
    /// work before returning counters. No new work or uploads are admitted.
    /// The pool remains reusable; decoder/native IO cannot be force-preempted.
    pub fn clear_and_wait(&mut self, uploader: &mut impl AssetUploader) -> Result<(), String> {
        self.clear(uploader);
        while self.outstanding != 0 {
            let completion = self
                .results
                .as_ref()
                .ok_or("asset completion receiver is closed")?
                .recv()
                .map_err(|_| "asset workers disconnected before canceled jobs drained")?;
            self.outstanding -= 1;
            if let Ok(payload) = &completion.result {
                self.queued_bytes
                    .fetch_sub(payload.cpu_bytes, Ordering::Relaxed);
            }
            // Canceled payloads are dropped rather than installed or uploaded.
        }
        Ok(())
    }
}
impl Drop for AssetServer {
    fn drop(&mut self) {
        #[cfg(feature = "development-watch")]
        self.watching.service.take();
        for e in self.entries.values() {
            e.cancelled.store(true, Ordering::Release);
        }
        self.waiting.clear();
        self.jobs.take();
        self.results.take();
        for worker in self.workers.drain(..) {
            if worker.join().is_err() {
                tracing::error!("asset worker terminated unexpectedly");
            }
        }
    }
}
fn fail(entry: &mut Entry, error: String) {
    tracing::warn!(path=%entry.path,kind=entry.kind,error,"asset request failed");
    entry.state = AssetState::Failed(error.into());
}
fn describe_error(error: &dyn std::error::Error) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(error) = source {
        text.push_str(": ");
        text.push_str(&error.to_string());
        source = error.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Condvar;
    #[derive(Debug)]
    struct Mesh(Vec<u8>);
    #[derive(Debug)]
    struct Texture;
    #[derive(Debug)]
    struct Material;
    #[derive(Debug)]
    struct Sound;
    fn root() -> AssetRoot {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        AssetRoot::select(Some(&p), None, &p, &p).unwrap()
    }
    fn server(config: AssetServerConfig) -> AssetServer {
        AssetServer::new(root(), AssetRegistry::default(), config).unwrap()
    }
    #[derive(Default)]
    struct Uploader {
        progress: HashMap<AssetKey, usize>,
        discarded: Vec<(AssetKey, Option<ResidentAsset>)>,
        threads: Vec<ThreadId>,
        calls: usize,
    }
    impl AssetUploader for Uploader {
        fn step(
            &mut self,
            key: AssetKey,
            p: &AssetPayload,
            a: UploadAllowance,
        ) -> Result<UploadStep, String> {
            assert!(Instant::now() < a.deadline);
            self.calls += 1;
            self.threads.push(thread::current().id());
            let done = self.progress.entry(key).or_default();
            let bytes = a.bytes.min(p.upload_bytes - *done);
            *done += bytes;
            Ok(UploadStep {
                reused_bytes: 0,
                pending_gpu_bytes: p.upload_bytes,
                bytes,
                ready: (*done == p.upload_bytes).then_some(ResidentAsset {
                    token: self.calls as u64,
                    gpu_bytes: p.upload_bytes,
                }),
            })
        }
        fn discard(&mut self, key: AssetKey, resident: Option<ResidentAsset>) {
            self.discarded.push((key, resident));
            self.progress.remove(&key);
        }
    }
    fn finish<T>(s: &mut AssetServer, h: &Handle<T>, u: &mut impl AssetUploader) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while s.state(h) == Some(AssetState::Pending) {
            assert!(Instant::now() < deadline, "asset never completed");
            s.commit(
                CommitBudget {
                    bytes: 1024 * 1024,
                    time: Duration::from_millis(20),
                },
                u,
            );
            thread::sleep(Duration::from_millis(1));
        }
    }
    fn mesh_loader(s: &mut AssetServer) {
        s.register_loader::<Mesh>(|_| Ok(Decoded::new(Mesh(vec![1; 100]), 100, 100)));
    }
    #[test]
    fn blocked_workers_prove_load_is_nonblocking_and_payload_types_are_independent() {
        let mut s = server(Default::default());
        let gate = Arc::new((Mutex::new(false), Condvar::new()));
        let entered = Arc::new(AtomicUsize::new(0));
        let g = gate.clone();
        let seen = entered.clone();
        s.register_loader::<Mesh>(move |_| {
            seen.fetch_add(1, Ordering::SeqCst);
            let (lock, ready) = &*g;
            let guard = lock.lock().unwrap();
            let (guard, _) = ready
                .wait_timeout_while(guard, Duration::from_secs(2), |ready| !*ready)
                .unwrap();
            if !*guard {
                return Err("test gate timed out".into());
            }
            Ok(Decoded::new(Mesh(vec![3; 10]), 10, 10))
        });
        let a = s.load::<Mesh>("same.glb");
        let b = s.load::<Mesh>("assets/same.glb");
        let parallel = s.load::<Mesh>("parallel.glb");
        assert_eq!(a, b);
        assert_eq!(a.strong_count(), 2);
        let mut u = Uploader::default();
        let deadline = Instant::now() + Duration::from_secs(1);
        while entered.load(Ordering::SeqCst) < 2 {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(s.stats().decoding_jobs, 2);
        assert_eq!(s.state(&a), Some(AssetState::Pending));
        assert!(s.with_ready(&a, |_| ()).is_none());
        assert!(s.resident(&a).is_none());
        *gate.0.lock().unwrap() = true;
        gate.1.notify_all();
        finish(&mut s, &a, &mut u);
        finish(&mut s, &parallel, &mut u);
        assert_eq!(s.with_ready(&a, |m| m.0.len()), Some(10));
        assert_ne!(s.decode_thread(&a), Some(thread::current().id()));
        assert!(u.threads.iter().all(|id| *id == thread::current().id()));
        s.register_loader::<Texture>(|_| Ok(Decoded::new(Texture, 1, 0)));
        s.register_loader::<Material>(|_| Ok(Decoded::new(Material, 2, 0)));
        s.register_loader::<Sound>(|_| Ok(Decoded::new(Sound, 3, 0)));
        let t = s.load::<Texture>("same.glb");
        let m = s.load::<Material>("same.glb");
        let sound = s.load::<Sound>("same.glb");
        finish(&mut s, &t, &mut u);
        finish(&mut s, &m, &mut u);
        finish(&mut s, &sound, &mut u);
        assert_ne!(t.key(), a.key());
        assert_ne!(m.key(), sound.key());
    }
    #[test]
    fn byte_budget_resumes_large_upload_and_zero_budget_does_not_upload_it() {
        let mut s = server(Default::default());
        mesh_loader(&mut s);
        let h = s.load::<Mesh>("a.glb");
        let mut u = Uploader::default();
        let deadline = Instant::now() + Duration::from_secs(2);
        while s.stats().cpu_bytes == 0 {
            assert!(Instant::now() < deadline);
            let r = s.commit(
                CommitBudget {
                    bytes: 0,
                    time: Duration::from_millis(10),
                },
                &mut u,
            );
            assert_eq!(r.uploaded_bytes, 0);
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(u.calls, 0);
        for frame in 0..4 {
            let r = s.commit(
                CommitBudget {
                    bytes: 30,
                    time: Duration::from_secs(1),
                },
                &mut u,
            );
            assert!(r.uploaded_bytes <= 30);
            assert_eq!(r.uploaded_bytes, if frame == 3 { 10 } else { 30 });
            assert_eq!(
                s.state(&h),
                Some(if frame == 3 {
                    AssetState::Ready
                } else {
                    AssetState::Pending
                })
            );
        }
        assert_eq!(s.stats().gpu_bytes, 100);
        assert_eq!(s.stats().cpu_bytes, 100);
    }
    #[test]
    fn deadline_stops_new_upload_calls_and_reports_nonpreemptible_backend_overrun() {
        struct Slow(usize);
        impl AssetUploader for Slow {
            fn step(
                &mut self,
                _: AssetKey,
                p: &AssetPayload,
                _: UploadAllowance,
            ) -> Result<UploadStep, String> {
                self.0 += 1;
                thread::sleep(Duration::from_millis(5));
                Ok(UploadStep {
                    reused_bytes: 0,
                    pending_gpu_bytes: 0,
                    bytes: p.upload_bytes,
                    ready: Some(ResidentAsset {
                        token: 1,
                        gpu_bytes: 0,
                    }),
                })
            }
            fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {}
        }
        let mut s = server(Default::default());
        mesh_loader(&mut s);
        let _a = s.load::<Mesh>("a.glb");
        let _b = s.load::<Mesh>("b.glb");
        let mut u = Slow(0);
        let deadline = Instant::now() + Duration::from_secs(2);
        while s.stats().cpu_bytes < 200 {
            assert!(Instant::now() < deadline);
            s.commit(
                CommitBudget {
                    bytes: 0,
                    time: Duration::from_millis(20),
                },
                &mut u,
            );
            thread::sleep(Duration::from_millis(1));
        }
        let r = s.commit(
            CommitBudget {
                bytes: 1000,
                time: Duration::from_millis(1),
            },
            &mut u,
        );
        assert_eq!(u.0, 1);
        assert!(r.deadline_overrun);
        assert_eq!(r.completed, 1);
    }
    #[test]
    fn last_strong_drop_cached_reacquire_and_lru_release_backend_resources() {
        let mut s = server(AssetServerConfig {
            cache_entries: 1,
            ..Default::default()
        });
        mesh_loader(&mut s);
        let mut u = Uploader::default();
        let a = s.load::<Mesh>("a.glb");
        let weak = a.downgrade();
        let b = a.clone();
        finish(&mut s, &a, &mut u);
        let key = a.key();
        drop(a);
        assert!(weak.upgrade().is_some());
        drop(b);
        assert!(weak.upgrade().is_none());
        s.commit(Default::default(), &mut u);
        assert_eq!(s.stats().cached, 1);
        assert!(u.discarded.is_empty());
        let a = s.load::<Mesh>("a.glb");
        assert_eq!(a.key(), key);
        assert_eq!(s.state(&a), Some(AssetState::Ready));
        let b = s.load::<Mesh>("b.glb");
        finish(&mut s, &b, &mut u);
        drop(a);
        s.commit(Default::default(), &mut u);
        drop(b);
        s.commit(Default::default(), &mut u);
        assert_eq!(s.stats().cached, 1);
        assert_eq!(u.discarded.len(), 1);
        assert_eq!(u.discarded[0].0, key);
        assert!(u.discarded[0].1.is_some());
        s.clear(&mut u);
        assert_eq!(s.stats().ready, 0);
        assert_eq!(u.discarded.len(), 2);
    }
    #[test]
    fn explicit_failed_retry_keeps_old_lease_and_does_not_lose_new_mapping_on_old_eviction() {
        let mut s = server(AssetServerConfig {
            cache_bytes: 0,
            ..Default::default()
        });
        let repaired = Arc::new(AtomicBool::new(false));
        let flag = repaired.clone();
        s.register_loader::<Mesh>(move |_| {
            if flag.load(Ordering::Relaxed) {
                Ok(Decoded::new(Mesh(vec![1; 10]), 10, 10))
            } else {
                Err("broken before repair".into())
            }
        });
        let mut u = Uploader::default();
        let old = s.load::<Mesh>("broken.glb");
        finish(&mut s, &old, &mut u);
        assert!(matches!(s.state(&old), Some(AssetState::Failed(_))));
        repaired.store(true, Ordering::Relaxed);
        let new = s.retry_failed::<Mesh>("broken.glb");
        assert_ne!(old.key(), new.key());
        finish(&mut s, &new, &mut u);
        assert_eq!(s.state(&new), Some(AssetState::Ready));
        assert!(matches!(s.state(&old), Some(AssetState::Failed(_))));
        drop(old);
        s.commit(Default::default(), &mut u);
        assert_eq!(new, s.load::<Mesh>("broken.glb"));
    }
    #[test]
    fn failures_are_shared_cached_and_bounded_even_with_zero_payload_bytes() {
        let mut s = server(AssetServerConfig {
            cache_entries: 2,
            ..Default::default()
        });
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        s.register_loader::<Mesh>(move |_| {
            count.fetch_add(1, Ordering::SeqCst);
            Err("intentional corrupt mesh".into())
        });
        let mut u = Uploader::default();
        let a = s.load::<Mesh>("a.glb");
        finish(&mut s, &a, &mut u);
        assert!(matches!(s.state(&a), Some(AssetState::Failed(_))));
        let b = s.load::<Mesh>("a.glb");
        assert_eq!(a, b);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        drop(a);
        drop(b);
        for i in 0..8 {
            let h = s.load::<Mesh>(format!("bad-{i}.glb"));
            finish(&mut s, &h, &mut u);
            drop(h);
            s.commit(Default::default(), &mut u);
            assert!(s.stats().cached <= 2);
        }
        assert_eq!(s.stats().gpu_bytes, 0);
        assert!(s.stats().cached_bytes > 0);
    }
    #[test]
    fn stale_completion_after_eviction_cannot_resurrect_or_overwrite_new_request() {
        let mut s = server(AssetServerConfig {
            cache_bytes: 0,
            ..Default::default()
        });
        mesh_loader(&mut s);
        let a = s.load::<Mesh>("same.glb");
        let old = a.key();
        let weak = a.downgrade();
        drop(a);
        let mut u = Uploader::default();
        s.commit(Default::default(), &mut u);
        let b = s.load::<Mesh>("same.glb");
        assert_ne!(old, b.key());
        finish(&mut s, &b, &mut u);
        assert!(weak.upgrade().is_none());
        assert_eq!(s.stats().ready, 1);
        assert_eq!(s.stats().gpu_bytes, 100);
    }
    #[test]
    fn unknown_types_bad_config_and_uploader_contract_violations_fail_contextually() {
        assert!(
            AssetServer::new(
                root(),
                Default::default(),
                AssetServerConfig {
                    workers: 1,
                    ..Default::default()
                }
            )
            .is_err()
        );
        let mut s = server(Default::default());
        let missing = s.load::<Texture>("a.png");
        assert!(matches!(s.state(&missing), Some(AssetState::Failed(_))));
        mesh_loader(&mut s);
        let h = s.load::<Mesh>("a.glb");
        struct Bad;
        impl AssetUploader for Bad {
            fn step(
                &mut self,
                _: AssetKey,
                _: &AssetPayload,
                a: UploadAllowance,
            ) -> Result<UploadStep, String> {
                Ok(UploadStep {
                    reused_bytes: 0,
                    pending_gpu_bytes: 0,
                    bytes: a.bytes + 1,
                    ready: None,
                })
            }
            fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {}
        }
        finish(&mut s, &h, &mut Bad);
        assert!(matches!(s.state(&h),Some(AssetState::Failed(e)) if e.contains("violated")));
        assert!(s.resident(&h).is_none());
        assert_eq!(s.stats().cpu_bytes, 0);
    }
    #[test]
    fn decoded_retention_limit_and_pending_limit_do_not_block_requesting_thread() {
        let mut s = server(AssetServerConfig {
            max_pending: 1,
            max_decoded_bytes: 50,
            ..Default::default()
        });
        mesh_loader(&mut s);
        let a = s.load::<Mesh>("a.glb");
        let b = s.load::<Mesh>("b.glb");
        assert!(matches!(s.state(&b),Some(AssetState::Failed(e)) if e.contains("pending")));
        let mut u = Uploader::default();
        finish(&mut s, &a, &mut u);
        assert!(matches!(s.state(&a),Some(AssetState::Failed(e)) if e.contains("exceeding")));
        assert_eq!(u.calls, 0);
    }
    #[test]
    fn registered_identity_shares_path_alias_and_real_model_decodes_on_worker() {
        let root = root();
        let registry = AssetRegistry::scan(&root).unwrap();
        let id = registry
            .metadata("models/BoxTextured.glb")
            .unwrap()
            .unwrap()
            .id;
        let mut s = AssetServer::new(root, registry, Default::default()).unwrap();
        let a = s.load::<StaticModel>(AssetRequest::Id {
            id,
            path_hint: "models/obsolete.glb".into(),
        });
        let b = s.load::<StaticModel>("assets/models/BoxTextured.glb");
        assert_eq!(a, b);
        let mut u = Uploader::default();
        finish(&mut s, &a, &mut u);
        assert!(s.with_ready(&a, |m| !m.meshes.is_empty()).unwrap());
        assert_ne!(s.decode_thread(&a), Some(thread::current().id()));
        let mut other = server(Default::default());
        assert!(other.state(&a).is_none());
        other.clear(&mut u);
    }
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    fn server(config: AssetServerConfig) -> AssetServer {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let root = AssetRoot::select(Some(&p), None, &p, &p).unwrap();
        AssetServer::new(root, Default::default(), config).unwrap()
    }
    struct Sink {
        partial: bool,
        discarded: usize,
    }
    #[test]
    fn explicit_clear_waits_for_cancelled_work_and_keeps_the_pool_reusable() {
        let mut s = server(AssetServerConfig {
            cache_bytes: 0,
            cache_entries: 0,
            ..Default::default()
        });
        let gate = Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
        struct Release(Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>);
        impl Drop for Release {
            fn drop(&mut self) {
                *self.0.0.lock().unwrap() = true;
                self.0.1.notify_all();
            }
        }
        let release = Release(gate.clone());
        let (started, ready) = mpsc::sync_channel(1);
        s.register_loader::<u32>(move |context| {
            if context.path.as_str() == "pending" {
                started.send(()).unwrap();
                let mut open = gate.0.lock().unwrap();
                while !*open {
                    open = gate.1.wait(open).unwrap();
                }
            }
            Ok(Decoded::new(7, 4, 0))
        });
        let h = s.load::<u32>("pending");
        let mut sink = Sink {
            partial: false,
            discarded: 0,
        };
        s.commit(Default::default(), &mut sink);
        ready.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(s.stats().outstanding_jobs, 1);
        drop(h);
        let unblock = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            drop(release);
        });
        s.clear_and_wait(&mut sink).unwrap();
        unblock.join().unwrap();
        let stats = s.stats();
        assert_eq!(
            (
                stats.live,
                stats.queued_cpu_bytes,
                stats.outstanding_jobs,
                stats.decoding_jobs
            ),
            (0, 0, 0, 0)
        );
        let h = s.load::<u32>("later");
        let deadline = Instant::now() + Duration::from_secs(3);
        while s.state(&h) == Some(AssetState::Pending) {
            assert!(Instant::now() < deadline);
            s.commit(Default::default(), &mut sink);
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(s.with_ready(&h, |v| *v), Some(7));
        drop(h);
        s.clear_and_wait(&mut sink).unwrap();
        assert_eq!(s.stats().outstanding_jobs, 0);
    }
    impl AssetUploader for Sink {
        fn step(
            &mut self,
            _: AssetKey,
            p: &AssetPayload,
            a: UploadAllowance,
        ) -> Result<UploadStep, String> {
            if self.partial {
                Ok(UploadStep {
                    reused_bytes: 0,
                    bytes: a.bytes.min(1),
                    pending_gpu_bytes: 4096,
                    ready: None,
                })
            } else {
                Ok(UploadStep {
                    reused_bytes: 0,
                    bytes: p.upload_bytes,
                    pending_gpu_bytes: 0,
                    ready: Some(ResidentAsset {
                        token: 1,
                        gpu_bytes: 4096,
                    }),
                })
            }
        }
        fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {
            self.discarded += 1;
        }
    }
    #[test]
    fn partial_gpu_allocation_is_in_counters_and_inactive_cache_budget() {
        let mut s = server(AssetServerConfig {
            cache_bytes: 1024,
            ..Default::default()
        });
        s.register_loader::<u32>(|_| Ok(Decoded::new(5, 4, 10)));
        let h = s.load::<u32>("a");
        let mut sink = Sink {
            partial: true,
            discarded: 0,
        };
        let deadline = Instant::now() + Duration::from_secs(2);
        while s.stats().gpu_bytes == 0 {
            assert!(Instant::now() < deadline);
            s.commit(Default::default(), &mut sink);
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(s.state(&h), Some(AssetState::Pending));
        assert_eq!(s.stats().gpu_bytes, 4096);
        drop(h);
        s.commit(Default::default(), &mut sink);
        assert_eq!(s.stats().gpu_bytes, 0);
        assert_eq!(sink.discarded, 1);
    }
    #[test]
    fn decoder_panic_is_a_failed_asset_and_the_worker_pool_remains_usable() {
        let mut s = server(Default::default());
        s.register_loader::<u32>(|c| {
            if c.path.as_str() == "bad" {
                panic!("intentional test decoder panic");
            }
            Ok(Decoded::new(7, 4, 0))
        });
        let bad = s.load::<u32>("bad");
        let good = s.load::<u32>("good");
        let mut sink = Sink {
            partial: false,
            discarded: 0,
        };
        let deadline = Instant::now() + Duration::from_secs(2);
        while s.state(&bad) == Some(AssetState::Pending)
            || s.state(&good) == Some(AssetState::Pending)
        {
            assert!(Instant::now() < deadline);
            s.commit(Default::default(), &mut sink);
            thread::sleep(Duration::from_millis(1));
        }
        assert!(
            matches!(s.state(&bad),Some(AssetState::Failed(e)) if e.contains("decoder panicked"))
        );
        assert_eq!(s.with_ready(&good, |x| *x), Some(7));
    }
    #[test]
    fn saturated_completion_channel_does_not_deadlock_owner_shutdown() {
        let (done, wait) = mpsc::channel();
        let owner = thread::spawn(move || {
            let mut s = server(AssetServerConfig {
                workers: 4,
                queue_capacity: 1,
                ..Default::default()
            });
            s.register_loader::<u32>(|_| Ok(Decoded::new(1, 100, 0)));
            let handles: Vec<_> = (0..16)
                .map(|i| s.load::<u32>(format!("item-{i}")))
                .collect();
            let mut sink = Sink {
                partial: false,
                discarded: 0,
            };
            let deadline = Instant::now() + Duration::from_secs(2);
            while s.stats().queued_cpu_bytes < 200 {
                assert!(Instant::now() < deadline);
                s.commit(
                    CommitBudget {
                        bytes: 0,
                        time: Duration::ZERO,
                    },
                    &mut sink,
                );
                thread::sleep(Duration::from_millis(1));
            }
            drop(handles);
            drop(s);
            done.send(()).unwrap();
        });
        wait.recv_timeout(Duration::from_secs(5))
            .expect("asset shutdown blocked behind a full result channel");
        owner.join().unwrap();
    }
}

#[cfg(test)]
mod reuse_tests {
    use super::*;
    struct Reuse {
        excess: bool,
    }
    impl AssetUploader for Reuse {
        fn supports_reuse(&self) -> bool {
            true
        }
        fn step(
            &mut self,
            _: AssetKey,
            p: &AssetPayload,
            a: UploadAllowance,
        ) -> Result<UploadStep, String> {
            assert_eq!(a.bytes, 0);
            Ok(UploadStep {
                bytes: 0,
                reused_bytes: p.upload_bytes + usize::from(self.excess),
                pending_gpu_bytes: 0,
                ready: Some(ResidentAsset {
                    token: 1,
                    gpu_bytes: 100,
                }),
            })
        }
        fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {}
    }
    #[test]
    fn zero_transfer_budget_accepts_exact_reuse_but_rejects_over_acknowledgement() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        let root = AssetRoot::select(Some(&path), None, &path, &path).unwrap();
        for excess in [false, true] {
            let mut s =
                AssetServer::new(root.clone(), AssetRegistry::default(), Default::default())
                    .unwrap();
            s.register_loader::<u8>(|_| Ok(Decoded::new(1, 1, 100)));
            let h = s.load::<u8>("virtual.bin");
            let end = Instant::now() + Duration::from_secs(3);
            let mut uploaded = 0;
            let mut reused = 0;
            while s.state(&h) == Some(AssetState::Pending) {
                assert!(Instant::now() < end);
                let r = s.commit(
                    CommitBudget {
                        bytes: 0,
                        time: Duration::from_millis(50),
                    },
                    &mut Reuse { excess },
                );
                uploaded += r.uploaded_bytes;
                reused += r.reused_bytes;
                std::thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(uploaded, 0);
            if excess {
                assert!(matches!(s.state(&h), Some(AssetState::Failed(_))));
            } else {
                assert_eq!(s.state(&h), Some(AssetState::Ready));
                assert_eq!(reused, 100);
            }
        }
    }
}
