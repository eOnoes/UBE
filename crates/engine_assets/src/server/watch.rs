use super::*;
use crate::watcher::DevelopmentWatcher;
#[derive(Default)]
pub(super) struct WatchState {
    pub service: Option<DevelopmentWatcher>,
    pub dirty: std::collections::HashSet<AssetKey>,
    error: Option<Arc<str>>,
    blocked: bool,
    reloads: usize,
    rejected: usize,
}
impl WatchState {
    pub(super) fn new(root: &AssetRoot, config: &AssetServerConfig) -> Result<Self, ServerError> {
        let service = config
            .development_watch
            .as_ref()
            .map(|limits| {
                DevelopmentWatcher::new(
                    root,
                    config.development_cook_cache.as_ref().unwrap(),
                    limits.clone(),
                )
                .map_err(|error| ServerError::Watch(error.into()))
            })
            .transpose()?;
        Ok(Self {
            service,
            ..Default::default()
        })
    }
}
impl AssetServer {
    pub fn development_watch_stats(&self) -> crate::DevelopmentWatchStats {
        let mut stats = self
            .watching
            .service
            .as_ref()
            .map_or_else(Default::default, |s| s.stats());
        stats.reloads = self.watching.reloads;
        stats.rejected = self.watching.rejected;
        stats.pending_targets = self.watching.dirty.len();
        stats
    }
    pub fn development_watch_error(&self) -> Option<Arc<str>> {
        self.watching.error.clone()
    }
    pub(super) fn poll_watch(&mut self) {
        if let Some(update) = self.watching.service.as_ref().and_then(|s| s.take()) {
            self.watching.error = update.error;
            if let Some(registry) = update.registry {
                match registry {
                    Ok(registry) => {
                        self.set_registry(registry);
                        self.watching.blocked = false;
                    }
                    Err(error) => {
                        self.invalidate_scopes();
                        tracing::warn!(%error, "asset watch registry refresh rejected; retaining working assets");
                        self.watching.error = Some(error);
                        self.watching.blocked = true;
                    }
                }
            }
            for (key, entry) in &self.entries {
                if entry.reload_target.is_some()
                    || matches!(entry.request.identity, Identity::Invalid(_))
                {
                    continue;
                }
                let affected = update.changes.all
                    || self.watching.blocked
                    || entry.state == AssetState::Pending
                    || matches!(entry.state, AssetState::Failed(_))
                    || self.reloads.contains_key(key)
                    || matches!(entry.reload_state, ReloadState::Failed(_))
                    || update.changes.affects(&entry.path)
                    || update.changes.affects(&format!("{}.meta", entry.path))
                    || entry.dependencies.iter().any(|p| update.changes.affects(p))
                    || matches!(entry.request.identity, Identity::Id(id) if self.registry.path(id).is_none_or(|p| p.as_str() != entry.path));
                if entry.request.scope != 0 {
                    if affected && let Some(scope) = entry.scope.as_ref().and_then(Weak::upgrade) {
                        scope.invalidate();
                    }
                    continue;
                }
                if affected {
                    self.watching.dirty.insert(*key);
                    if let Some(stage) = self.reloads.get(key).and_then(|key| self.entries.get(key))
                    {
                        stage.cancelled.store(true, Ordering::Release);
                    }
                }
            }
        }
        self.watching
            .dirty
            .retain(|key| self.entries.contains_key(key));
        if self.watching.blocked {
            return;
        }
        let mut dirty: Vec<_> = self.watching.dirty.iter().copied().collect();
        dirty.sort_unstable();
        for key in dirty {
            let Some(entry) = self.entries.get(&key) else {
                continue;
            };
            if entry.lease.strong_count() == 0 || entry.state == AssetState::Pending {
                continue;
            }
            // Keep capacity rejections pending until a later commit; no lost refresh.
            if !self.reload_capacity_available() {
                break;
            }
            match self.refresh_key(key, true) {
                Ok(()) => self.watching.reloads = self.watching.reloads.saturating_add(1),
                Err(error) => {
                    self.watching.rejected = self.watching.rejected.saturating_add(1);
                    tracing::warn!(%error, "watched asset refresh rejected; retaining working version");
                    self.entries.get_mut(&key).unwrap().reload_state =
                        ReloadState::Failed(error.into());
                }
            }
            self.watching.dirty.remove(&key);
        }
    }
}

#[cfg(test)]
mod tests;
