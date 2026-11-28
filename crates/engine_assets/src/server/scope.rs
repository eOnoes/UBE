//! Isolated immutable resource attempts for staged world publication.
use super::*;
#[cfg(test)]
mod tests;
const MAX_SCOPES: usize = 4096;

pub(super) struct ScopeState {
    pub(super) server: u64,
    pub(super) serial: u64,
    generation: AtomicU64,
}
impl ScopeState {
    pub(super) fn invalidate(&self) {
        let _ = self
            .generation
            .try_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                Some(value.saturating_add(1))
            });
    }
}
/// Requests share by type/identity inside one scope, while other scopes and
/// ordinary requests retain separate versions. Ready/Failed attempts never
/// reload in place. Retain the scope to observe source invalidation.
///
/// The registry view is frozen; source bytes are read by bounded workers, not
/// frozen at construction. A publisher must reject an invalidated scope and
/// validate current definition/game state at its final publication boundary.
#[derive(Clone)]
pub struct AssetScope {
    pub(super) state: Arc<ScopeState>,
    pub(super) registry: Arc<AssetRegistry>,
}
/// Lightweight invalidation observer. After publication, retain this instead of
/// the request scope when no further requests need its captured registry view.
#[derive(Clone)]
pub struct AssetScopeMonitor {
    state: Arc<ScopeState>,
}
impl PartialEq for AssetScopeMonitor {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.state, &other.state)
    }
}
impl Eq for AssetScopeMonitor {}
impl AssetScopeMonitor {
    pub fn invalidation_generation(&self) -> u64 {
        self.state.generation.load(Ordering::Acquire)
    }
    pub fn is_invalidated(&self) -> bool {
        self.invalidation_generation() != 0
    }
}
impl AssetScope {
    pub fn monitor(&self) -> AssetScopeMonitor {
        AssetScopeMonitor {
            state: self.state.clone(),
        }
    }
    pub fn registry(&self) -> &AssetRegistry {
        &self.registry
    }
    /// Monotonic invalidation token, not an exact filesystem-event count.
    /// Saturation permanently invalidates this scope; it never wraps to valid.
    pub fn invalidation_generation(&self) -> u64 {
        self.state.generation.load(Ordering::Acquire)
    }
    pub fn is_invalidated(&self) -> bool {
        self.invalidation_generation() != 0
    }
}
impl fmt::Debug for AssetScopeMonitor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AssetScopeMonitor")
            .field("server", &self.state.server)
            .field("serial", &self.state.serial)
            .field("invalidation", &self.invalidation_generation())
            .finish()
    }
}
impl fmt::Debug for AssetScope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AssetScope")
            .field("server", &self.state.server)
            .field("serial", &self.state.serial)
            .field("invalidation", &self.invalidation_generation())
            .finish_non_exhaustive()
    }
}
impl AssetServer {
    /// Captures the current metadata view; no decoder or upload runs here.
    /// Dropped scopes are removed from tracking even if their immutable asset
    /// handles remain cached. At most4096 distinct retained scopes/monitors.
    pub fn create_scope(&mut self) -> Result<AssetScope, String> {
        self.create_scope_with_registry(self.registry.clone())
    }
    /// Prepare against an explicit immutable metadata view without changing the
    /// registry used by working ordinary requests. The view must belong to this
    /// server's root. Resource readiness remains the publisher's responsibility.
    pub fn create_scope_with_registry(
        &mut self,
        registry: Arc<AssetRegistry>,
    ) -> Result<AssetScope, String> {
        self.scopes.retain(|scope| scope.strong_count() != 0);
        if self.scopes.len() >= MAX_SCOPES {
            return Err("active asset scope limit reached".into());
        }
        let serial = self
            .next_scope
            .checked_add(1)
            .ok_or("asset scope identity exhausted")?;
        let state = Arc::new(ScopeState {
            server: self.id,
            serial,
            generation: AtomicU64::new(0),
        });
        self.scopes.push(Arc::downgrade(&state));
        self.next_scope = serial;
        Ok(AssetScope { state, registry })
    }
    /// Adopt a validated candidate's metadata at publication. Other scopes are
    /// invalidated; the chosen scope keeps its generation so its monitor starts
    /// clean. This alone does not publish scene or game state.
    pub fn adopt_scope_registry(&mut self, scope: &AssetScope) -> Result<(), String> {
        if scope.state.server != self.id {
            return Err("asset scope belongs to another server".into());
        }
        if scope.is_invalidated() {
            return Err("asset scope was invalidated before publication".into());
        }
        self.scopes.retain(|entry| {
            if let Some(entry) = entry.upgrade() {
                if !Arc::ptr_eq(&entry, &scope.state) {
                    entry.invalidate();
                }
                true
            } else {
                false
            }
        });
        self.registry = scope.registry.clone();
        Ok(())
    }
    /// A fresh scoped attempt cannot replace resources used by another scope
    /// or by an ordinary shared handle, including the same AssetId.
    pub fn load_scoped<T: Send + Sync + 'static>(
        &mut self,
        scope: &AssetScope,
        request: impl Into<AssetRequest>,
    ) -> Result<Handle<T>, String> {
        if scope.state.server != self.id {
            return Err("asset scope belongs to another server".into());
        }
        if scope.is_invalidated() {
            return Err("asset scope was invalidated; create a new scope".into());
        }
        if self.next == u64::MAX {
            return Err("asset request identity exhausted".into());
        }
        Ok(self.load_attempt(request.into(), false, Some(scope)))
    }
    pub(super) fn invalidate_scopes(&mut self) {
        self.scopes.retain(|scope| {
            if let Some(scope) = scope.upgrade() {
                scope.invalidate();
                true
            } else {
                false
            }
        });
    }
}
