//! One real build thread per worker, with explicit owner/settings/geometry
//! publication guards. Completed stale results are joined and discarded.
use super::*;
use engine_physics::NavCancelToken;
use std::{
    num::NonZeroU64,
    sync::atomic::{AtomicU64, Ordering},
    thread::JoinHandle,
};
static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavOwner(NonZeroU64);
impl NavOwner {
    pub fn new() -> Result<Self, NavError> {
        let value = NEXT_OWNER
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
            .map_err(|_| NavError::Limit("navigation owner identity"))?;
        Ok(Self(
            NonZeroU64::new(value).ok_or(NavError::Limit("navigation owner identity"))?,
        ))
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavBuildTicket {
    owner: NavOwner,
    sequence: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavDiscardReason {
    OwnerChanged,
    SettingsChanged,
    GeometryChanged,
    GeometryUnavailable,
    Cancelled,
}
#[derive(Debug)]
pub enum NavBuildPoll {
    Idle,
    Pending {
        ticket: NavBuildTicket,
    },
    Published {
        ticket: NavBuildTicket,
        stats: NavBuildStats,
    },
    Discarded {
        ticket: NavBuildTicket,
        reason: NavDiscardReason,
        worker_panicked: bool,
    },
    Failed {
        ticket: NavBuildTicket,
        error: NavError,
    },
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NavShutdownStats {
    pub joined_builds: usize,
    pub worker_panicked: bool,
    pub cleared_mesh: bool,
}
struct Active {
    ticket: NavBuildTicket,
    settings: NavSettings,
    geometry: NavGeometryKey,
    cancel: NavCancelToken,
    thread: JoinHandle<Result<LayeredNavMesh, NavError>>,
}
pub struct NavBuildWorker {
    owner: NavOwner,
    next: u64,
    active: Option<Active>,
    latest: Option<LayeredNavMesh>,
    // At most one earlier graph for this owner. A reversible door or district
    // can return to either topology without another round of native walks.
    previous: Option<LayeredNavMesh>,
    usable: bool,
}
impl NavBuildWorker {
    pub fn new(owner: NavOwner) -> Self {
        Self {
            owner,
            next: 0,
            active: None,
            latest: None,
            previous: None,
            usable: false,
        }
    }
    pub fn is_busy(&self) -> bool {
        self.active.is_some()
    }
    /// Only meshes observed against current owner/settings/geometry are usable.
    /// A same-owner stale base remains private for a possible regional rebuild.
    /// Call poll (or poll_unavailable) with authoritative current state before
    /// each gameplay use; a cached graph cannot observe external scene changes.
    pub fn graph(&self) -> Option<&LayeredNavMesh> {
        self.latest.as_ref().filter(|_| self.usable)
    }
    pub fn reset_owner(&mut self, owner: NavOwner) {
        if owner != self.owner {
            self.cancel();
            self.latest = None;
            self.previous = None;
            self.usable = false;
            self.owner = owner;
        }
    }
    pub fn cancel(&self) {
        if let Some(active) = &self.active {
            active.cancel.cancel();
        }
    }
    pub fn request_full(
        &mut self,
        source: NavGeometrySnapshot,
        settings: NavSettings,
        work_limit: u64,
    ) -> Result<NavBuildTicket, NavError> {
        self.start(source, settings, None, work_limit)
    }
    pub fn request_region(
        &mut self,
        source: NavGeometrySnapshot,
        settings: NavSettings,
        region: NavRegion,
        work_limit: u64,
    ) -> Result<NavBuildTicket, NavError> {
        region.validate()?;
        let base = self
            .latest
            .as_ref()
            .filter(|mesh| mesh.settings() == &settings)
            .ok_or(NavError::Invalid(
                "regional build needs a matching previous mesh",
            ))?
            .clone();
        self.start(source, settings, Some((base, region)), work_limit)
    }
    fn start(
        &mut self,
        source: NavGeometrySnapshot,
        settings: NavSettings,
        region: Option<(LayeredNavMesh, NavRegion)>,
        work_limit: u64,
    ) -> Result<NavBuildTicket, NavError> {
        if self.active.is_some() {
            return Err(NavError::Busy);
        }
        settings.dimensions()?;
        let cancel = NavCancelToken::default();
        let budget = NavWorkBudget::new(work_limit)?.with_cancellation(cancel.clone());
        let sequence = self
            .next
            .checked_add(1)
            .ok_or(NavError::Limit("navigation build sequence"))?;
        let ticket = NavBuildTicket {
            owner: self.owner,
            sequence,
        };
        let geometry = source.key();
        let worker_settings = settings.clone();
        let thread = std::thread::Builder::new()
            .name("ube-navigation-build".into())
            .spawn(move || {
                let mut budget = budget;
                if let Some((mut base, region)) = region {
                    base.update_region(source, region, &mut budget)?;
                    Ok(base)
                } else {
                    LayeredNavMesh::build(source, worker_settings, &mut budget)
                }
            })
            .map_err(|_| NavError::Invalid("navigation worker thread could not start"))?;
        self.next = sequence;
        self.usable = self
            .latest
            .as_ref()
            .is_some_and(|mesh| mesh.settings() == &settings && mesh.geometry_key() == geometry);
        self.active = Some(Active {
            ticket,
            settings,
            geometry,
            cancel,
            thread,
        });
        Ok(ticket)
    }
    fn reason(
        active: &Active,
        owner: NavOwner,
        settings: &NavSettings,
        geometry: &NavGeometryKey,
    ) -> Option<NavDiscardReason> {
        if active.ticket.owner != owner {
            Some(NavDiscardReason::OwnerChanged)
        } else if &active.settings != settings {
            Some(NavDiscardReason::SettingsChanged)
        } else if &active.geometry != geometry {
            Some(NavDiscardReason::GeometryChanged)
        } else if active.cancel.is_cancelled() {
            Some(NavDiscardReason::Cancelled)
        } else {
            None
        }
    }
    /// Poll on the owner thread before exposing navigation to gameplay. A ready
    /// handle is still joined before any result is adopted. Guard checks also
    /// discard jobs that finished before a source/settings/lifecycle change.
    pub fn poll(
        &mut self,
        owner: NavOwner,
        settings: &NavSettings,
        geometry: &NavGeometryKey,
    ) -> NavBuildPoll {
        self.reset_owner(owner);
        let matches =
            |mesh: &LayeredNavMesh| mesh.settings() == settings && &mesh.geometry_key() == geometry;
        self.usable = self.latest.as_ref().is_some_and(matches);
        if !self.usable && self.active.is_none() && self.previous.as_ref().is_some_and(matches) {
            std::mem::swap(&mut self.latest, &mut self.previous);
            // Reuse the exact immutable topology and native geometry. Old routes
            // and searches still belong to their earlier publication.
            self.latest
                .as_mut()
                .expect("matched previous graph")
                .publication = Arc::new(());
            self.usable = true;
        }
        let Some(active) = self.active.as_ref() else {
            return NavBuildPoll::Idle;
        };
        let reason = Self::reason(active, owner, settings, geometry);
        if reason.is_some() {
            active.cancel.cancel();
        }
        if !active.thread.is_finished() {
            return NavBuildPoll::Pending {
                ticket: active.ticket,
            };
        }
        let active = self.active.take().expect("observed active build");
        let result = active.thread.join();
        if let Some(reason) = reason {
            return NavBuildPoll::Discarded {
                ticket: active.ticket,
                reason,
                worker_panicked: result.is_err(),
            };
        }
        match result {
            Err(_) => NavBuildPoll::Failed {
                ticket: active.ticket,
                error: NavError::Invalid("navigation worker panicked"),
            },
            Ok(Err(error)) => NavBuildPoll::Failed {
                ticket: active.ticket,
                error,
            },
            Ok(Ok(mesh)) => {
                if mesh.geometry_key() != active.geometry || mesh.settings() != &active.settings {
                    return NavBuildPoll::Failed {
                        ticket: active.ticket,
                        error: NavError::Invalid("navigation result stamp mismatch"),
                    };
                }
                let stats = mesh.stats();
                if let Some(prior) = self.latest.replace(mesh) {
                    if prior.settings() != settings {
                        self.previous = None;
                    } else if &prior.geometry_key() != geometry {
                        self.previous = Some(prior);
                    }
                }
                self.usable = true;
                NavBuildPoll::Published {
                    ticket: active.ticket,
                    stats,
                }
            }
        }
    }
    /// An unavailable authoritative collision source is not an empty map. Hide
    /// and release cached navigation, cancel work, and join/discard ready output
    /// without requiring a fabricated geometry key or waiting for source recovery.
    pub fn poll_unavailable(&mut self, owner: NavOwner) -> NavBuildPoll {
        self.reset_owner(owner);
        self.latest = None;
        self.previous = None;
        self.usable = false;
        let Some(active) = self.active.as_ref() else {
            return NavBuildPoll::Idle;
        };
        active.cancel.cancel();
        if !active.thread.is_finished() {
            return NavBuildPoll::Pending {
                ticket: active.ticket,
            };
        }
        let active = self
            .active
            .take()
            .expect("observed unavailable-source build");
        let reason = if active.ticket.owner != owner {
            NavDiscardReason::OwnerChanged
        } else {
            NavDiscardReason::GeometryUnavailable
        };
        let result = active.thread.join();
        NavBuildPoll::Discarded {
            ticket: active.ticket,
            reason,
            worker_panicked: result.is_err(),
        }
    }
    /// Cooperative cancellation, authoritative join and owned mesh release.
    /// Drop uses this too; no build thread is detached during owner shutdown.
    pub fn shutdown(&mut self) -> NavShutdownStats {
        self.cancel();
        self.previous = None;
        let mut stats = NavShutdownStats {
            cleared_mesh: self.latest.take().is_some(),
            ..Default::default()
        };
        self.usable = false;
        if let Some(active) = self.active.take() {
            stats.joined_builds = 1;
            stats.worker_panicked = active.thread.join().is_err();
        }
        stats
    }
}
impl Drop for NavBuildWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}
#[cfg(test)]
mod tests;
