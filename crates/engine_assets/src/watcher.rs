//! Native notifications are hints. Bounded coalescing and background registry
//! snapshots make lost/ambiguous events request a conservative refresh.
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct DevelopmentWatchConfig {
    pub debounce: Duration,
    pub max_delay: Duration,
    pub max_paths: usize,
    pub max_path_bytes: usize,
}
impl Default for DevelopmentWatchConfig {
    fn default() -> Self {
        Self {
            debounce: Duration::from_millis(100),
            max_delay: Duration::from_secs(1),
            max_paths: 4096,
            max_path_bytes: 1024 * 1024,
        }
    }
}
impl DevelopmentWatchConfig {
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        if self.debounce < Duration::from_millis(10)
            || self.max_delay < self.debounce
            || self.max_delay > Duration::from_secs(10)
            || !(1..=4096).contains(&self.max_paths)
            || !(1..=1024 * 1024).contains(&self.max_path_bytes)
        {
            return Err("invalid watch debounce/delay/path limits");
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct DevelopmentWatchStats {
    pub active: bool,
    pub events: usize,
    pub overflows: usize,
    pub batches: usize,
    pub rescans: usize,
    pub errors: usize,
    pub reloads: usize,
    pub rejected: usize,
    pub pending_targets: usize,
}

#[cfg(feature = "development-watch")]
pub(crate) use native::*;
#[cfg(feature = "development-watch")]
mod native {
    use super::*;
    use crate::{AssetRegistry, AssetRoot};
    use notify::{Event, EventKind, RecursiveMode, Watcher};
    use std::{
        collections::BTreeSet,
        path::{Path, PathBuf},
        sync::{
            Arc, Condvar, Mutex,
            atomic::{AtomicUsize, Ordering},
        },
        thread::{self, JoinHandle},
        time::Instant,
    };

    #[derive(Default)]
    pub(crate) struct Changes {
        pub paths: BTreeSet<String>,
        pub all: bool,
        pub registry: bool,
        rearm: bool,
        bytes: usize,
    }
    impl Changes {
        pub(crate) fn affects(&self, path: &str) -> bool {
            if self.all {
                return true;
            }
            let normalized = if cfg!(windows) {
                std::borrow::Cow::Owned(path.to_ascii_lowercase())
            } else {
                std::borrow::Cow::Borrowed(path)
            };
            let mut prefix: &str = &normalized;
            loop {
                if self.paths.contains(prefix) {
                    return true;
                }
                let Some(end) = prefix.rfind('/') else {
                    return false;
                };
                prefix = &prefix[..end];
            }
        }
        fn add(&mut self, path: String, limits: &DevelopmentWatchConfig) -> bool {
            let path = if cfg!(windows) {
                path.to_ascii_lowercase()
            } else {
                path
            };
            if self.all || self.paths.contains(&path) {
                return false;
            }
            if self.paths.len() >= limits.max_paths
                || self.bytes.saturating_add(path.len()) > limits.max_path_bytes
            {
                self.rescan();
                return true;
            }
            self.bytes += path.len();
            self.paths.insert(path);
            false
        }
        fn rescan(&mut self) {
            self.all = true;
            self.registry = true;
            self.paths.clear();
            self.bytes = 0;
        }
        fn merge(&mut self, other: Self, limits: &DevelopmentWatchConfig) {
            self.registry |= other.registry;
            self.rearm |= other.rearm;
            if other.all {
                self.rescan();
            }
            for path in other.paths {
                self.add(path, limits);
            }
        }
        fn empty(&self) -> bool {
            !self.all && self.paths.is_empty()
        }
    }
    pub(crate) struct WatchUpdate {
        pub changes: Changes,
        pub registry: Option<Result<AssetRegistry, Arc<str>>>,
        pub error: Option<Arc<str>>,
    }
    #[derive(Default)]
    struct Input {
        changes: Changes,
        first: Option<Instant>,
        last: Option<Instant>,
        stop: bool,
        error: Option<Arc<str>>,
    }
    #[derive(Default)]
    struct Counters {
        events: AtomicUsize,
        overflows: AtomicUsize,
        batches: AtomicUsize,
        rescans: AtomicUsize,
        errors: AtomicUsize,
    }
    fn inc(a: &AtomicUsize) {
        let _ = a.try_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
            Some(v.saturating_add(1))
        });
    }
    fn message(error: impl std::fmt::Display) -> Arc<str> {
        error
            .to_string()
            .chars()
            .take(4096)
            .collect::<String>()
            .into()
    }
    struct Shared {
        input: Mutex<Input>,
        wake: Condvar,
        output: Mutex<Option<WatchUpdate>>,
        root: PathBuf,
        cache: PathBuf,
        limits: DevelopmentWatchConfig,
        counts: Counters,
    }
    impl Shared {
        fn accept(&self, event: notify::Result<Event>) {
            let mut input = self.input.lock().unwrap_or_else(|e| e.into_inner());
            if input.stop {
                return;
            }
            let mut relevant = false;
            match event {
                Ok(event) => {
                    if matches!(event.kind, EventKind::Access(_)) {
                        return;
                    }
                    if event.need_rescan() || event.paths.is_empty() {
                        relevant = true;
                        input.changes.rescan();
                        inc(&self.counts.overflows);
                    }
                    for path in event.paths {
                        if path.starts_with(&self.cache) {
                            continue;
                        }
                        let Ok(relative) = path.strip_prefix(&self.root) else {
                            continue;
                        };
                        relevant = true;
                        let Some(path) = relative.to_str() else {
                            input.changes.rescan();
                            continue;
                        };
                        let path = path.replace('\\', "/");
                        if path.is_empty() {
                            input.changes.rescan();
                            input.changes.rearm = true;
                        } else {
                            input.changes.registry |= path.ends_with(".meta")
                                || !matches!(
                                    event.kind,
                                    EventKind::Modify(notify::event::ModifyKind::Data(_))
                                );
                            if input.changes.add(path, &self.limits) {
                                inc(&self.counts.overflows);
                            }
                        }
                    }
                }
                Err(error) => {
                    relevant = true;
                    input.changes.rescan();
                    input.changes.rearm = true;
                    input.error = Some(message(error));
                    inc(&self.counts.errors);
                }
            }
            if !relevant || input.changes.empty() {
                return;
            }
            inc(&self.counts.events);
            let now = Instant::now();
            input.first.get_or_insert(now);
            input.last = Some(now);
            self.wake.notify_one();
        }
        fn publish(&self, mut update: WatchUpdate) {
            let mut output = self.output.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(mut prior) = output.take() {
                prior.changes.merge(update.changes, &self.limits);
                update.changes = prior.changes;
                if update.registry.is_none() {
                    update.registry = prior.registry;
                }
                if update.error.is_none() {
                    update.error = prior.error;
                }
            }
            *output = Some(update);
        }
    }
    pub(crate) struct DevelopmentWatcher {
        shared: Arc<Shared>,
        thread: Option<JoinHandle<()>>,
    }
    impl DevelopmentWatcher {
        pub fn new(
            root: &AssetRoot,
            cache: &Path,
            limits: DevelopmentWatchConfig,
        ) -> Result<Self, String> {
            if root.is_packed() {
                return Err("packed roots cannot be watched".into());
            }
            let cache = anchored_cache(cache)?;
            if root.path().starts_with(&cache) {
                return Err("watch cook cache cannot contain the asset root".into());
            }
            let shared = Arc::new(Shared {
                input: Default::default(),
                wake: Condvar::new(),
                output: Default::default(),
                root: root.path().to_owned(),
                cache,
                limits,
                counts: Default::default(),
            });
            let callback = shared.clone();
            let mut native = notify::recommended_watcher(move |event| callback.accept(event))
                .map_err(|e| e.to_string())?;
            native
                .watch(root.path(), RecursiveMode::Recursive)
                .map_err(|e| e.to_string())?;
            if let Some(parent) = root.path().parent() {
                native
                    .watch(parent, RecursiveMode::NonRecursive)
                    .map_err(|e| e.to_string())?;
            }
            let worker = shared.clone();
            let root = root.clone();
            let thread = thread::Builder::new()
                .name("ube-asset-watch".into())
                .spawn(move || {
                    let mut retry_registry = false;
                    loop {
                        let mut input = worker.input.lock().unwrap_or_else(|e| e.into_inner());
                        while !input.stop {
                            let Some(first) = input.first else {
                                input = worker.wake.wait(input).unwrap_or_else(|e| e.into_inner());
                                continue;
                            };
                            let deadline = (input.last.unwrap() + worker.limits.debounce)
                                .min(first + worker.limits.max_delay);
                            let wait = deadline.saturating_duration_since(Instant::now());
                            if wait.is_zero() {
                                break;
                            }
                            input = worker
                                .wake
                                .wait_timeout(input, wait)
                                .unwrap_or_else(|e| e.into_inner())
                                .0;
                        }
                        if input.stop {
                            break;
                        }
                        let changes = std::mem::take(&mut input.changes);
                        let error = input.error.take();
                        input.first = None;
                        input.last = None;
                        drop(input);
                        inc(&worker.counts.batches);
                        let registry = if changes.registry || retry_registry {
                            inc(&worker.counts.rescans);
                            // Parent events allow a removed/recreated root to rearm.
                            // notify's Windows backend inserts raw watch handles;
                            // repeated watch(path) does not dispose the previous one.
                            // Rearm only lifecycle/error hints, explicitly retiring it first.
                            let rearmed = if changes.rearm {
                                let _ = native.unwatch(root.path());
                                native
                                    .watch(root.path(), RecursiveMode::Recursive)
                                    .map_err(message)
                            } else {
                                Ok(())
                            };
                            let result = rearmed
                                .and_then(|_| AssetRegistry::scan_legacy(&root).map_err(message));
                            retry_registry = result.is_err();
                            if retry_registry {
                                inc(&worker.counts.errors);
                            }
                            Some(result)
                        } else {
                            None
                        };
                        worker.publish(WatchUpdate {
                            changes,
                            registry,
                            error,
                        });
                    }
                    drop(native);
                })
                .map_err(|e| e.to_string())?;
            Ok(Self {
                shared,
                thread: Some(thread),
            })
        }
        pub fn take(&self) -> Option<WatchUpdate> {
            self.shared.output.try_lock().ok()?.take()
        }
        pub fn stats(&self) -> DevelopmentWatchStats {
            let c = &self.shared.counts;
            DevelopmentWatchStats {
                active: true,
                events: c.events.load(Ordering::Relaxed),
                overflows: c.overflows.load(Ordering::Relaxed),
                batches: c.batches.load(Ordering::Relaxed),
                rescans: c.rescans.load(Ordering::Relaxed),
                errors: c.errors.load(Ordering::Relaxed),
                ..Default::default()
            }
        }
    }
    fn anchored_cache(path: &Path) -> Result<PathBuf, String> {
        let mut existing = std::path::absolute(path).map_err(|e| e.to_string())?;
        let mut tail = Vec::new();
        let mut base = loop {
            match existing.canonicalize() {
                Ok(base) => break base,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    tail.push(
                        existing
                            .file_name()
                            .ok_or("cache has no existing ancestor")?
                            .to_owned(),
                    );
                    if !existing.pop() {
                        return Err("cache has no existing ancestor".into());
                    }
                }
                Err(error) => return Err(error.to_string()),
            }
        };
        for part in tail.into_iter().rev() {
            base.push(part);
        }
        Ok(base)
    }
    impl Drop for DevelopmentWatcher {
        fn drop(&mut self) {
            {
                let mut input = self.shared.input.lock().unwrap_or_else(|e| e.into_inner());
                input.stop = true;
                self.shared.wake.notify_all();
            }
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }
    #[cfg(test)]
    mod tests;
}

#[cfg(test)]
mod config_tests {
    use super::*;
    #[test]
    fn watch_configuration_requires_explicit_feature_and_cooking_with_bounded_timing_and_paths() {
        let mut server = crate::AssetServerConfig {
            development_watch: Some(Default::default()),
            ..Default::default()
        };
        assert!(server.validate().is_err());
        server.development_cook_cache = Some("target/test-cache".into());
        assert_eq!(
            server.validate().is_ok(),
            cfg!(feature = "development-watch")
        );
        let limits = DevelopmentWatchConfig::default();
        assert!(limits.validate().is_ok());
        for invalid in [
            DevelopmentWatchConfig {
                debounce: Duration::ZERO,
                ..limits.clone()
            },
            DevelopmentWatchConfig {
                max_paths: 0,
                ..limits.clone()
            },
            DevelopmentWatchConfig {
                max_path_bytes: 1024 * 1024 + 1,
                ..limits.clone()
            },
            DevelopmentWatchConfig {
                max_delay: Duration::from_millis(1),
                ..limits
            },
        ] {
            assert!(invalid.validate().is_err());
        }
    }
}
