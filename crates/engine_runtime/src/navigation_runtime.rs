//! Ordinary gameplay owner for transient navigation. No meshes/jobs enter saves.
use engine_navigation::{NavBuildPoll, NavBuildWorker, NavOwner, NavPath, NavRegion, NavSearch};
use engine_physics::{NavGeometryFilter, NavGeometryKey, NavWorkBudget, PhysicsWorld};
use engine_scene::{EntityRef, NavAgent, NavWorldDefinition, PersistentId, Scene};
use std::collections::BTreeMap;
mod agents;
mod debug_draw;
pub use debug_draw::{NavigationDebugGeometry, NavigationDebugOptions, NavigationDebugStats};
pub const NAV_SEARCH_OPERATIONS: usize = 4096;
pub const NAV_ENDPOINT_OPERATIONS: u64 = 250000;
pub const NAV_ENDPOINT_ADMISSIONS: usize = 4;
pub const NAV_SEARCH_QUANTUM: usize = 64;
pub const NAV_SEPARATION_CHECKS: usize = 65536;
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavigationProfileStatus {
    Building,
    Ready,
    Disabled,
    Failed { reason: String },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavigationAgentStatus {
    Idle,
    Pending,
    Moving,
    Arrived,
    NoPath,
    Suspended { reason: String },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavigationEvent {
    Profile {
        profile: u8,
        status: NavigationProfileStatus,
    },
    Agent {
        target: EntityRef,
        status: NavigationAgentStatus,
    },
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NavigationStats {
    pub ready_profiles: usize,
    pub building_profiles: usize,
    pub pending_searches: usize,
    pub capture_operations: u64,
    pub search_operations: usize,
    pub endpoint_operations: u64,
    pub endpoint_admissions: usize,
    pub separation_checks: usize,
    pub steered_agents: usize,
    pub dropped_events: u64,
}
struct Profile {
    definition: NavWorldDefinition,
    owner: NavOwner,
    worker: NavBuildWorker,
    attempted: Option<NavGeometryKey>,
    published: Option<NavGeometryKey>,
    status: NavigationProfileStatus,
}
struct Agent {
    definition: NavAgent,
    search: Option<NavSearch>,
    path: Option<NavPath>,
    waypoint: usize,
    repath_at: u64,
    status: NavigationAgentStatus,
    previous: Option<[f32; 3]>,
    stalled: u32,
}
#[derive(Default)]
pub(crate) struct NavigationRuntime {
    profiles: BTreeMap<u8, Profile>,
    agents: BTreeMap<PersistentId, Agent>,
    events: Vec<NavigationEvent>,
    stats: NavigationStats,
    cursor: usize,
}
fn reason(error: impl std::fmt::Display) -> String {
    error.to_string().chars().take(512).collect()
}
impl NavigationRuntime {
    pub(crate) fn unavailable(&mut self) {
        self.agents.clear();
        for profile in self.profiles.values_mut() {
            profile.worker.poll_unavailable(profile.owner);
            profile.attempted = None;
            profile.published = None;
            profile.status = if profile.definition.enabled {
                NavigationProfileStatus::Building
            } else {
                NavigationProfileStatus::Disabled
            };
        }
        self.stats.ready_profiles = 0;
        self.stats.pending_searches = 0;
        self.stats.building_profiles = self
            .profiles
            .values()
            .filter(|p| p.definition.enabled)
            .count();
    }
    fn event(&mut self, event: NavigationEvent) {
        if self.events.len() < 1024 {
            self.events.push(event);
        } else {
            self.stats.dropped_events = self.stats.dropped_events.saturating_add(1);
        }
    }
    pub(crate) fn take_events(&mut self) -> Vec<NavigationEvent> {
        std::mem::take(&mut self.events)
    }
    pub(crate) fn stats(&self) -> NavigationStats {
        self.stats
    }
    pub(crate) fn profile_status(&self, profile: u8) -> Option<NavigationProfileStatus> {
        self.profiles.get(&profile).map(|p| p.status.clone())
    }
    pub(crate) fn agent_status(
        &self,
        scene: &Scene,
        target: &EntityRef,
    ) -> Option<NavigationAgentStatus> {
        let e = target.resolved(scene)?;
        let definition = scene.nav_agent(e)?;
        Some(
            self.agents
                .get(&target.id())
                .filter(|a| a.definition == *definition)
                .map_or_else(
                    || {
                        if definition.goal.is_some() {
                            NavigationAgentStatus::Pending
                        } else {
                            NavigationAgentStatus::Idle
                        }
                    },
                    |a| a.status.clone(),
                ),
        )
    }
    pub(crate) fn path(&self, scene: &Scene, target: &EntityRef) -> Option<&[[f32; 3]]> {
        let definition = scene.nav_agent(target.resolved(scene)?)?;
        let agent = self
            .agents
            .get(&target.id())
            .filter(|a| a.definition == *definition)?;
        let profile = self.profiles.get(&definition.profile)?;
        let path = agent.path.as_ref()?;
        profile
            .worker
            .graph()
            .filter(|g| g.path_is_current(path))
            .map(|_| path.points())
    }
    pub(crate) fn cells(&self, profile: u8) -> impl Iterator<Item = [f32; 3]> + '_ {
        self.profiles
            .get(&profile)
            .and_then(|p| p.worker.graph())
            .into_iter()
            .flat_map(|g| g.nodes().map(|n| n.surface.point))
    }
    /// Poll before input/callbacks. Native sync must already be complete. This
    /// also releases stale jobs/paths while replay waits without advancing time.
    pub(crate) fn refresh(
        &mut self,
        scene: &Scene,
        physics: &PhysicsWorld,
    ) -> Result<bool, String> {
        let definitions = scene
            .nav_worlds()
            .map(|(_, v)| (v.profile, v.clone()))
            .collect::<BTreeMap<_, _>>();
        for (slot, profile) in &self.profiles {
            if definitions.get(slot) != Some(&profile.definition) {
                profile.worker.cancel();
            }
        }
        self.profiles
            .retain(|slot, p| definitions.get(slot) == Some(&p.definition));
        for (slot, definition) in definitions {
            if let std::collections::btree_map::Entry::Vacant(entry) = self.profiles.entry(slot) {
                let owner = NavOwner::new().map_err(reason)?;
                entry.insert(Profile {
                    definition,
                    owner,
                    worker: NavBuildWorker::new(owner),
                    attempted: None,
                    published: None,
                    status: NavigationProfileStatus::Building,
                });
            }
        }
        let mut capture = NavWorkBudget::new(500000).expect("fixed valid capture budget");
        let mut changes = Vec::new();
        for (&slot, profile) in &mut self.profiles {
            let before = profile.status.clone();
            if !profile.definition.enabled {
                profile.worker.poll_unavailable(profile.owner);
                profile.attempted = None;
                profile.published = None;
                profile.status = NavigationProfileStatus::Disabled;
            } else {
                let source = physics
                    .navigation_geometry(
                        NavGeometryFilter {
                            mask: profile.definition.mask,
                            interaction: profile.definition.layers,
                        },
                        Default::default(),
                    )
                    .and_then(|s| s.with_scene_obstacles(scene, &mut capture));
                match source {
                    Err(error) => {
                        profile.worker.poll_unavailable(profile.owner);
                        profile.attempted = None;
                        profile.published = None;
                        profile.status = NavigationProfileStatus::Failed {
                            reason: reason(error),
                        };
                    }
                    Ok(source) => {
                        let key = source.key();
                        match profile
                            .worker
                            .poll(profile.owner, &profile.definition.settings, &key)
                        {
                            NavBuildPoll::Discarded { .. } => {
                                // An in-flight build may have been cancelled when the
                                // geometry briefly changed and since changed back.
                                profile.attempted = None;
                            }
                            NavBuildPoll::Failed { error, .. } => {
                                profile.status = NavigationProfileStatus::Failed {
                                    reason: reason(error),
                                }
                            }
                            _ => {}
                        }
                        if profile.worker.graph().is_some() {
                            profile.published = Some(key);
                            profile.attempted = None;
                            profile.status = NavigationProfileStatus::Ready;
                        } else if profile.worker.is_busy() {
                            profile.status = NavigationProfileStatus::Building;
                        } else if profile.attempted.as_ref() != Some(&key) {
                            let region = profile
                                .published
                                .as_ref()
                                .and_then(|old| source.changed_bounds(old, &mut capture).ok())
                                .and_then(|bounds| {
                                    let first = *bounds.first()?;
                                    let mut region = first;
                                    for b in bounds {
                                        for axis in 0..3 {
                                            region[0][axis] = region[0][axis].min(b[0][axis]);
                                            region[1][axis] = region[1][axis].max(b[1][axis]);
                                        }
                                    }
                                    Some(NavRegion { bounds: region })
                                });
                            let request = if let Some(region) = region {
                                profile.worker.request_region(
                                    source,
                                    profile.definition.settings.clone(),
                                    region,
                                    100000000,
                                )
                            } else {
                                profile.worker.request_full(
                                    source,
                                    profile.definition.settings.clone(),
                                    100000000,
                                )
                            };
                            profile.attempted = Some(key);
                            profile.status = match request {
                                Ok(_) => NavigationProfileStatus::Building,
                                Err(e) => NavigationProfileStatus::Failed { reason: reason(e) },
                            };
                        }
                    }
                }
            }
            if profile.status != before {
                changes.push(NavigationEvent::Profile {
                    profile: slot,
                    status: profile.status.clone(),
                });
            }
        }
        self.agents.retain(|id, agent| {
            scene
                .find_persistent(*id)
                .and_then(|e| scene.nav_agent(e))
                .is_some_and(|v| v == &agent.definition)
        });
        for agent in self.agents.values_mut() {
            let graph = self
                .profiles
                .get(&agent.definition.profile)
                .and_then(|p| p.worker.graph());
            if agent
                .path
                .as_ref()
                .is_some_and(|p| graph.is_none_or(|g| !g.path_is_current(p)))
                || agent
                    .search
                    .as_ref()
                    .is_some_and(|s| graph.is_none_or(|g| !s.belongs_to(g)))
            {
                agent.path = None;
                agent.search = None;
                agent.repath_at = 0;
                agent.status = NavigationAgentStatus::Pending;
            }
        }
        for event in changes {
            self.event(event);
        }
        self.stats.capture_operations = capture.stats().used;
        self.stats.ready_profiles = self
            .profiles
            .values()
            .filter(|p| p.status == NavigationProfileStatus::Ready)
            .count();
        self.stats.building_profiles = self
            .profiles
            .values()
            .filter(|p| p.status == NavigationProfileStatus::Building)
            .count();
        if let Some(error) = self.profiles.values().find_map(|p| {
            if let NavigationProfileStatus::Failed { reason } = &p.status {
                Some(reason.clone())
            } else {
                None
            }
        }) {
            return Err(error);
        }
        Ok(self.stats.building_profiles == 0)
    }
}
impl Drop for NavigationRuntime {
    fn drop(&mut self) {
        for profile in self.profiles.values() {
            profile.worker.cancel();
        }
        self.agents.clear();
        for profile in self.profiles.values_mut() {
            profile.worker.shutdown();
        }
    }
}
#[cfg(test)]
mod tests;
