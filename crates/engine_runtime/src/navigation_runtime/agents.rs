use super::*;
use engine_navigation::{NavError, NavSearchBudget, NavSearchStatus};
use engine_physics::{ActorDrive, ActorSnapshot, NavGeometryError};
use glam::Vec3;
use std::time::Duration;
impl NavigationRuntime {
    /// One shared counted search/endpoint/separation budget, rotating admission
    /// order. Steering feeds the ordinary native actor motors, never a pose edit.
    #[cfg_attr(
        feature = "profiling",
        tracing::instrument(level = "trace", target = "ube::frame", name = "navigation", skip_all)
    )]
    pub(crate) fn step(
        &mut self,
        scene: &Scene,
        physics: &mut PhysicsWorld,
        tick: u64,
        step: Duration,
    ) {
        let mut entries = scene
            .nav_agents()
            .map(|(e, v)| (scene.persistent_id(e).expect("live agent identity"), e, *v))
            .collect::<Vec<_>>();
        entries.sort_by_key(|x| x.0);
        let positions = entries
            .iter()
            .filter_map(|(id, _, _)| {
                physics
                    .actor_snapshot(scene, &EntityRef::new(*id))
                    .ok()
                    .map(|s| (*id, s))
            })
            .collect::<Vec<_>>();
        let mut search = NavSearchBudget::new(NAV_SEARCH_OPERATIONS).expect("fixed search budget");
        let mut geometry =
            NavWorkBudget::new(NAV_ENDPOINT_OPERATIONS).expect("fixed endpoint budget");
        let mut admitted = 0;
        let mut separation_checks = 0;
        let mut steered = 0;
        let mut events = Vec::new();
        let count = entries.len();
        for offset in 0..count {
            let (id, entity, definition) = entries[(self.cursor + offset) % count];
            let target = EntityRef::new(id);
            let agent = self.agents.entry(id).or_insert_with(|| Agent {
                definition,
                search: None,
                path: None,
                waypoint: 0,
                repath_at: 0,
                status: NavigationAgentStatus::Pending,
                previous: None,
                stalled: 0,
            });
            let before = agent.status.clone();
            let prepared = (|| -> Result<(&Profile, ActorSnapshot, [f32; 3]), String> {
                let goal = definition.goal.ok_or_else(|| "idle".to_owned())?;
                if physics.player_actor() == Some(&target) {
                    return Err("selected player input owns this actor".into());
                }
                let profile = self
                    .profiles
                    .get(&definition.profile)
                    .ok_or_else(|| "navigation profile is missing".to_owned())?;
                definition.validate_actor(
                    scene
                        .actor(entity)
                        .ok_or_else(|| "navigation actor intent is missing".to_owned())?,
                    &profile.definition,
                    scene
                        .actor_motor(entity)
                        .ok_or_else(|| "actor motor is missing".to_owned())?
                        .stance,
                )?;
                // The bake must query exactly the same bilateral collision layers
                // as the driven actor; do not guess compatibility from shape alone.
                if scene.collision_profile(entity).unwrap_or_default().layers
                    != profile.definition.layers
                {
                    return Err("actor collision layers differ from navigation profile".into());
                }
                let snapshot = physics.actor_snapshot(scene, &target).map_err(reason)?;
                Ok((profile, snapshot, goal))
            })();
            match prepared {
                Err(error) => {
                    agent.path = None;
                    agent.search = None;
                    agent.previous = None;
                    agent.stalled = 0;
                    agent.status = if definition.goal.is_none() {
                        NavigationAgentStatus::Idle
                    } else {
                        NavigationAgentStatus::Suspended { reason: error }
                    };
                }
                Ok((profile, snapshot, goal)) => {
                    let feet = snapshot.feet();
                    if Vec3::from(feet).distance(Vec3::from(goal)) <= definition.arrival_radius {
                        agent.path = None;
                        agent.search = None;
                        agent.status = NavigationAgentStatus::Arrived;
                        agent.stalled = 0;
                    } else if let Some(graph) = profile.worker.graph() {
                        if let Some(previous) = agent.previous {
                            let movement =
                                Vec3::new(feet[0] - previous[0], 0., feet[2] - previous[2])
                                    .length();
                            if agent.status == NavigationAgentStatus::Moving
                                && snapshot.state.grounded
                                && movement < definition.speed * step.as_secs_f32() * 0.05
                            {
                                agent.stalled = agent.stalled.saturating_add(1);
                            } else {
                                agent.stalled = 0;
                            }
                            if agent.stalled >= definition.repath_ticks {
                                agent.path = None;
                                agent.search = None;
                                agent.repath_at = tick;
                                agent.stalled = 0;
                            }
                        }
                        agent.previous = Some(feet);
                        if agent.path.is_none()
                            && agent.search.is_none()
                            && tick >= agent.repath_at
                            && admitted < NAV_ENDPOINT_ADMISSIONS
                        {
                            admitted += 1;
                            match graph.begin_search(feet, goal, &mut geometry) {
                                Ok(job) => {
                                    agent.search = Some(job);
                                    agent.status = NavigationAgentStatus::Pending;
                                    agent.repath_at =
                                        tick.saturating_add(definition.repath_ticks.into());
                                }
                                Err(NavError::Geometry(NavGeometryError::Limit(_))) => {
                                    agent.status = NavigationAgentStatus::Pending
                                }
                                Err(NavError::Endpoint | NavError::NoPath) => {
                                    agent.status = NavigationAgentStatus::NoPath;
                                    agent.repath_at =
                                        tick.saturating_add(definition.repath_ticks.into());
                                }
                                Err(e) => {
                                    agent.status =
                                        NavigationAgentStatus::Suspended { reason: reason(e) };
                                    agent.repath_at =
                                        tick.saturating_add(definition.repath_ticks.into());
                                }
                            }
                        }
                        if let Some(job) = &mut agent.search {
                            if tick.is_multiple_of(120) {
                                tracing::debug!(tick, ?target, stats=?job.stats(),
                                    memory=?job.memory(), mesh=?graph.stats(),
                                    "navigation pending search progress");
                            }
                            match job.advance(&mut search, NAV_SEARCH_QUANTUM) {
                                Ok(NavSearchStatus::Complete) => {
                                    agent.path = job.take_path();
                                    agent.waypoint = 1;
                                    agent.search = None;
                                    agent.status = NavigationAgentStatus::Moving;
                                }
                                Ok(NavSearchStatus::NoPath) => {
                                    agent.search = None;
                                    agent.status = NavigationAgentStatus::NoPath;
                                }
                                Ok(NavSearchStatus::Pending) => {
                                    agent.status = NavigationAgentStatus::Pending
                                }
                                Ok(NavSearchStatus::Failed) | Err(_) => {
                                    agent.search = None;
                                    agent.status = NavigationAgentStatus::Suspended {
                                        reason: "path search failed".into(),
                                    };
                                }
                            }
                        }
                        if let Some(path) = &agent.path {
                            let points = path.points();
                            // Only the next segment is consumed in a tick; no
                            // unbudgeted whole-route scan or old-start rewind.
                            if agent.waypoint + 1 < points.len()
                                && Vec3::from(feet).distance(Vec3::from(points[agent.waypoint]))
                                    <= definition.arrival_radius
                            {
                                agent.waypoint += 1;
                            }
                            if let Some(point) = points.get(agent.waypoint) {
                                let remaining =
                                    Vec3::new(point[0] - feet[0], 0., point[2] - feet[2]);
                                let mut separation = Vec3::ZERO;
                                for (other_id, other) in &positions {
                                    if separation_checks == NAV_SEPARATION_CHECKS {
                                        break;
                                    }
                                    separation_checks += 1;
                                    if *other_id == id
                                        || (other.feet()[1] - feet[1]).abs()
                                            > snapshot.character.standing_half_height * 2.
                                    {
                                        continue;
                                    }
                                    let delta = Vec3::new(
                                        feet[0] - other.feet()[0],
                                        0.,
                                        feet[2] - other.feet()[2],
                                    );
                                    let distance = delta.length();
                                    if distance < definition.separation_radius {
                                        let direction = if distance > 0.0001 {
                                            delta / distance
                                        } else if id < *other_id {
                                            Vec3::X
                                        } else {
                                            -Vec3::X
                                        };
                                        separation += direction
                                            * (1. - distance / definition.separation_radius);
                                    }
                                }
                                let velocity = (remaining.normalize_or_zero()
                                    + separation * definition.separation_strength)
                                    .normalize_or_zero()
                                    * definition
                                        .speed
                                        .min(remaining.length() / step.as_secs_f32());
                                match physics.drive_actor(
                                    scene,
                                    &target,
                                    ActorDrive {
                                        horizontal_velocity: velocity.to_array(),
                                        ..Default::default()
                                    },
                                ) {
                                    Ok(_) => {
                                        steered += 1;
                                        agent.status = NavigationAgentStatus::Moving;
                                    }
                                    Err(e) => {
                                        agent.path = None;
                                        agent.search = None;
                                        agent.status =
                                            NavigationAgentStatus::Suspended { reason: reason(e) };
                                    }
                                }
                            }
                        }
                    } else {
                        agent.path = None;
                        agent.search = None;
                        agent.status = match &profile.status {
                            NavigationProfileStatus::Building => NavigationAgentStatus::Pending,
                            _ => NavigationAgentStatus::Suspended {
                                reason: "navigation profile is not ready".into(),
                            },
                        };
                    }
                }
            }
            if before != agent.status {
                events.push(NavigationEvent::Agent {
                    target,
                    status: agent.status.clone(),
                });
            }
        }
        self.cursor = if count == 0 {
            0
        } else {
            (self.cursor + 1) % count
        };
        self.stats.search_operations = search.stats().used;
        self.stats.endpoint_operations = geometry.stats().used;
        self.stats.endpoint_admissions = admitted;
        self.stats.separation_checks = separation_checks;
        self.stats.steered_agents = steered;
        self.stats.pending_searches = self.agents.values().filter(|a| a.search.is_some()).count();
        for event in events {
            self.event(event);
        }
    }
}
