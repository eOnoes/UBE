//! Acceptance-only observation through public gameplay callbacks, never engine internals.
use engine::{
    save_control::SaveHandle,
    save_runtime::{GameSaveFactory, GameSaveState, SessionState},
    *,
};
use engine_street::{Factory, State, Street};
use std::sync::{Arc, Mutex};
#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub tick: u64,
    pub prompt: String,
    pub profile: Option<NavigationProfileStatus>,
    pub agent: Option<NavigationAgentStatus>,
    pub path: Vec<[f32; 3]>,
    pub player_feet: Option<[f32; 3]>,
    pub npc_feet: Option<[f32; 3]>,
    pub joint_active: bool,
    pub door_angle: f32,
    pub blocker_enabled: bool,
    pub closed_route_seen: bool,
    pub open_route_seen: bool,
    pub errors: Vec<String>,
    pub cooked_colliders: usize,
    pub cooked_floor_query: bool,
}
pub type Observer = Arc<Mutex<Seen>>;
pub fn doorway_crossing(path: &[[f32; 3]]) -> Option<f32> {
    path.windows(2).find_map(|p| {
        let (a, b) = (p[0], p[1]);
        if (a[0] < -2. && b[0] >= -2.) || (b[0] < -2. && a[0] >= -2.) {
            Some(a[2] + (b[2] - a[2]) * (-2. - a[0]) / (b[0] - a[0]))
        } else {
            None
        }
    })
}
pub struct Observed {
    inner: Box<dyn GamePlugin>,
    state: State,
    seen: Observer,
    first: bool,
}
impl Observed {
    pub fn new(game: Street, seen: Observer) -> Self {
        Self {
            state: game.state.clone(),
            inner: Box::new(game),
            seen,
            first: false,
        }
    }
}
impl GamePlugin for Observed {
    fn fixed_update_gameplay(&mut self, c: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        if self.first {
            *self.seen.lock().expect("acceptance observer poisoned") = Seen::default();
            self.first = false;
        }
        let result = self.inner.fixed_update_gameplay(c);
        let mut seen = self.seen.lock().expect("acceptance observer poisoned");
        seen.prompt = self.inner.hud().prompt;
        seen.tick = c.clock().tick().number();
        seen.profile = c.navigation_profile_status(0);
        seen.agent = c.navigation_agent_status(&self.state.npc);
        seen.path = c.navigation_path(&self.state.npc).unwrap_or(&[]).to_vec();
        seen.player_feet = c.actor_snapshot(&self.state.player).ok().map(|s| s.feet());
        seen.npc_feet = c.actor_snapshot(&self.state.npc).ok().map(|s| s.feet());
        seen.joint_active = c.joint_status(&self.state.joint) == Some(JointStatus::Active);
        seen.cooked_colliders = c
            .scene()
            .entities()
            .into_iter()
            .filter(|&e| {
                matches!(
                    c.scene().collider_shape(e),
                    Some(ColliderShape::CookedMesh { .. })
                )
            })
            .count();
        seen.cooked_floor_query=c.physics().raycast([8.,5.,4.],[0.,-1.,0.],10.,
            PhysicsQueryFilter {mask:LayerMask::WORLD,..Default::default()}).ok().flatten().is_some_and(|hit|
            hit.point[1].abs()<0.003 && hit.entity.resolved(c.scene()).is_some_and(|e|
                matches!(c.scene().collider_shape(e),Some(ColliderShape::CookedMesh {source})
                    if source.geometry().is_some() && source.selection().kind==CookedMeshKind::TriangleMesh)));
        if let Some(e) = self.state.door.resolved(c.scene())
            && let Some(m) = c.scene().world_matrix(e)
        {
            seen.door_angle = m[2][0].atan2(m[2][2]);
        }
        seen.blocker_enabled = self
            .state
            .blocker
            .resolved(c.scene())
            .and_then(|e| c.scene().nav_obstacle(e))
            .is_some_and(|b| b.enabled);
        if let Some(z) = doorway_crossing(&seen.path) {
            seen.closed_route_seen |= seen.blocker_enabled && z > 2.2;
            seen.open_route_seen |= !seen.blocker_enabled && (-1.8..=-0.2).contains(&z);
        }
        result
    }
    fn on_game_event(&mut self, c: &mut GameplayContext<'_>, event: &GameEvent) {
        self.inner.on_game_event(c, event);
        if let GameEvent::CommandCompleted {
            result: Err(error), ..
        } = event
        {
            self.seen
                .lock()
                .expect("acceptance observer poisoned")
                .errors
                .push(error.to_string());
        }
    }
    fn save_state(&self) -> Result<GameSaveState, String> {
        self.inner.save_state()
    }
    fn playtest_state(&self) -> Option<String> {
        self.inner.playtest_state()
    }
    fn hud(&self) -> HudModel {
        self.inner.hud()
    }
}
pub struct ObservedFactory {
    base: Factory,
    seen: Observer,
}
impl ObservedFactory {
    pub fn new(handle: SaveHandle, seen: Observer) -> Self {
        Self {
            base: Factory { handle },
            seen,
        }
    }
}
impl GameSaveFactory for ObservedFactory {
    fn prepare(
        &self,
        saved: &GameSaveState,
        scene: &Scene,
        session: &SessionState,
    ) -> Result<Box<dyn GamePlugin>, String> {
        let inner = self.base.prepare(saved, scene, session)?;
        let state = serde_json::from_slice(&saved.bytes).map_err(|e| e.to_string())?;
        Ok(Box::new(Observed {
            inner,
            state,
            seen: self.seen.clone(),
            first: true,
        }))
    }
}
