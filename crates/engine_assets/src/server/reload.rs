//! Replacement entries are private staging slots. The ordinary bounded decode and
//! upload pipeline processes them without touching the currently published slot.
use super::*;

impl AssetServer {
    pub fn reload_state<T>(&self, handle: &Handle<T>) -> Option<ReloadState> {
        let entry = self.entries.get(&handle.key())?;
        // Observed changes may be queued behind bounded worker admission or an
        // initial decode. Publishers must not treat the old payload as current
        // in that interval merely because a replacement has not started yet.
        #[cfg(feature = "development-watch")]
        if self.watching.dirty.contains(&handle.key()) {
            return Some(ReloadState::Pending);
        }
        Some(entry.reload_state.clone())
    }

    /// Explicit loose-source refresh. A current registry snapshot is required when
    /// metadata or paths change. Accepted requests supersede earlier replacements;
    /// admission errors leave an already accepted attempt intact. This does not
    /// watch files or refresh dependent assets automatically.
    pub fn reload<T: Send + Sync + 'static>(&mut self, handle: &Handle<T>) -> Result<(), String> {
        self.reload_key(handle.key())
    }
    pub(super) fn reload_key(&mut self, target: AssetKey) -> Result<(), String> {
        self.refresh_key(target, false)
    }
    pub(super) fn refresh_key(
        &mut self,
        target: AssetKey,
        retry_initial: bool,
    ) -> Result<(), String> {
        if self.root.is_packed() {
            return Err("packed assets are immutable; reload requires a loose asset root".into());
        }
        if self.root.is_captured() {
            return Err("captured assets are immutable; use a new root capture".into());
        }
        let original = self.entries.get(&target).ok_or("unknown asset handle")?;
        if original.request.scope != 0 {
            return Err("scoped asset versions are immutable; create a new scope".into());
        }
        if (original.state != AssetState::Ready
            && !(retry_initial && matches!(original.state, AssetState::Failed(_))))
            || original.reload_target.is_some()
        {
            return Err("reload requires a Ready asset".into());
        }
        // Count even cancelled slots until the next owner-thread cleanup. Neither
        // supersession nor stalled workers can grow staging allocations unboundedly.
        if !self.reload_capacity_available() {
            return Err("pending asset reload limit reached; commit before retrying".into());
        }
        let path = match original.request.identity {
            Identity::Id(id) => self.registry.path(id).cloned().ok_or_else(|| {
                format!("reload source ID {id} is absent from the current registry")
            })?,
            _ => self
                .root
                .virtual_path(&original.path)
                .map_err(|e| e.to_string())?,
        };
        let metadata = self
            .registry
            .metadata(path.as_str())
            .map_err(|e| e.to_string())?
            .cloned();
        let loader = self
            .loaders
            .get(&original.request.ty)
            .cloned()
            .ok_or("no decoder registered")?;
        let request = original.request.clone();
        let kind = original.kind;
        let lease = original.lease.clone();
        self.next = self
            .next
            .checked_add(1)
            .ok_or("asset request identity exhausted")?;
        let key = AssetKey {
            server: self.id,
            serial: self.next,
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        let entry = Entry {
            scope: None,
            dependencies: Vec::new(),
            backend_key: key,
            reload_target: Some(target),
            reload_state: ReloadState::Idle,
            request,
            path: path.as_str().into(),
            kind,
            lease,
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
        if let Some(old) = self.reloads.insert(target, key)
            && let Some(entry) = self.entries.get(&old)
        {
            entry.cancelled.store(true, Ordering::Release);
        }
        self.entries.get_mut(&target).unwrap().reload_state = ReloadState::Pending;
        self.entries.insert(key, entry);
        self.waiting.push_back(Job {
            key,
            context: LoadContext {
                root: self.root.clone(),
                path,
                metadata,
                cancelled,
                registry: self.registry.clone(),
                development_cook: self.development_cook.clone(),
                dependencies: DependencyTracker::default(),
            },
            loader,
        });
        self.dispatch();
        Ok(())
    }
    pub(super) fn reload_capacity_available(&self) -> bool {
        self.entries
            .values()
            .filter(|e| e.reload_target.is_some())
            .count()
            < self.config.max_pending
            && self.outstanding.saturating_add(self.waiting.len()) < self.config.max_pending
            && self
                .entries
                .values()
                .filter(|e| e.state == AssetState::Pending)
                .count()
                < self.config.max_pending
    }

    pub(super) fn settle_reloads(
        &mut self,
        uploader: &mut impl AssetUploader,
        report: &mut CommitReport,
    ) {
        let stages: Vec<_> = self
            .entries
            .iter()
            .filter_map(|(key, entry)| {
                let target = entry.reload_target?;
                let current = self.reloads.get(&target) == Some(key);
                let live = self
                    .entries
                    .get(&target)
                    .is_some_and(|e| e.lease.strong_count() > 0);
                let discard = !current || !live || entry.cancelled.load(Ordering::Acquire);
                (discard || entry.state != AssetState::Pending).then_some((*key, target, discard))
            })
            .collect();
        for (key, target, discard) in stages {
            let stage = self.entries.remove(&key).unwrap();
            self.cpu_bytes_cache.set(None);
            stage.cancelled.store(true, Ordering::Release);
            let current = self.reloads.get(&target) == Some(&key);
            if current {
                self.reloads.remove(&target);
            }
            let Some(original) = self.entries.get_mut(&target) else {
                uploader.discard(stage.backend_key, stage.resident);
                continue;
            };
            if discard {
                uploader.discard(stage.backend_key, stage.resident);
                if current {
                    original.reload_state = ReloadState::Idle;
                }
            } else if let AssetState::Failed(error) = stage.state {
                uploader.discard(stage.backend_key, stage.resident);
                if matches!(original.state, AssetState::Failed(_)) {
                    original.state = AssetState::Failed(error.clone());
                }
                original.reload_state = ReloadState::Failed(error);
            } else {
                // No user/backend callback can observe the intermediate state.
                // The completed replacement owns a distinct backend key, so
                // discarding the old version cannot delete the new resource.
                let backend_key =
                    uploader.promote(original.backend_key, stage.backend_key, original.resident);
                original.cancelled.store(true, Ordering::Release);
                original.backend_key = backend_key;
                original.state = AssetState::Ready;
                original.path = stage.path;
                original.payload = stage.payload;
                original.resident = stage.resident;
                original.uploaded = stage.uploaded;
                original.transfer_bytes = stage.transfer_bytes;
                original.gpu_bytes = stage.gpu_bytes;
                original.decode_thread = stage.decode_thread;
                original.dependencies = stage.dependencies;
                original.reload_state = ReloadState::Applied;
                report.reloaded += 1;
            }
        }
        self.waiting.retain(|job| !job.context.is_cancelled());
        self.uploads.retain(|key| self.entries.contains_key(key));
    }
}

#[cfg(test)]
mod tests;
