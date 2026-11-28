//! Context-first gameplay and bounded, session-scoped structural commands.
use crate::{AssetView, GameContext, HudModel, PlayerSnapshot, SimulationTick, input::ActionState};
use engine_scene::{Component, EntityRef, ModelReference, PrefabBlueprint, Scene, Transform};
use std::{
    fmt,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

pub const MAX_GAMEPLAY_COMMANDS: usize = 256;

pub(crate) enum GameplayAudioRequest {
    Sound(crate::SoundRequest),
    Emitter(crate::EmitterRequest),
}

static NEXT_DOMAIN: AtomicU64 = AtomicU64::new(1);

/// Runtime-only correlation. Never serialize tickets as persistent game intent.
#[derive(Clone, Copy, Eq, PartialEq)]
pub struct CommandTicket {
    domain: u64,
    sequence: u64,
}
impl fmt::Debug for CommandTicket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("CommandTicket")
            .field(&self.sequence)
            .finish()
    }
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CommandError {
    QueueFull,
    Exhausted,
    MissingEntity,
    Invalid(String),
}
impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::QueueFull => f.write_str("gameplay command limit reached"),
            Self::Exhausted => f.write_str("gameplay command identity exhausted"),
            Self::MissingEntity => f.write_str("gameplay target no longer exists"),
            Self::Invalid(message) => write!(f, "gameplay command rejected: {message}"),
        }
    }
}
impl std::error::Error for CommandError {}
pub(crate) fn invalid(error: impl fmt::Display) -> CommandError {
    CommandError::Invalid(error.to_string().chars().take(512).collect())
}
#[derive(Clone, Debug)]
pub enum CommandOutcome {
    PlayerSelected {
        target: Option<EntityRef>,
    },
    Spawned(EntityRef),
    Despawned {
        target: EntityRef,
        removed: usize,
    },
    ColliderChanged {
        target: EntityRef,
    },
    BodyChanged {
        target: EntityRef,
    },
    /// Drive intent accepted for the following solver step, not a promise of an
    /// unobstructed displacement. Newer same-tick intent for this actor wins.
    ActorDriven {
        target: EntityRef,
    },
}
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum GameEvent {
    AnimationMarker {
        entity: EntityRef,
        tick: u64,
        marker: engine_assets::rig::playback::AnimationMarkerHit,
    },
    AnimationCompleted {
        entity: EntityRef,
        tick: u64,
        completion: engine_assets::rig::playback::AnimationCompletion,
    },
    Navigation {
        completed_tick: u64,
        event: crate::NavigationEvent,
    },
    /// Previous solver boundary, delivered before this tick's game update.
    Physics {
        completed_tick: u64,
        event: engine_physics::PhysicsEvent,
    },
    CommandCompleted {
        ticket: CommandTicket,
        completed_tick: u64,
        result: Result<CommandOutcome, CommandError>,
    },
}
/// Logical time for this fixed update; no desktop/wall-clock time drives simulation.
#[derive(Clone, Copy, Debug)]
pub struct GameClock {
    tick: SimulationTick,
    step: Duration,
}
impl GameClock {
    pub fn tick(self) -> SimulationTick {
        self.tick
    }
    pub fn step(self) -> Duration {
        self.step
    }
    /// End time of the logical tick currently being updated, saturating at Duration::MAX.
    pub fn elapsed(self) -> Duration {
        let nanos = self
            .step
            .as_nanos()
            .saturating_mul(self.tick.number().into());
        let seconds = nanos / 1_000_000_000;
        if seconds > u64::MAX.into() {
            Duration::MAX
        } else {
            Duration::new(seconds as u64, (nanos % 1_000_000_000) as u32)
        }
    }
}
enum Request {
    SelectPlayer(Option<EntityRef>),
    Spawn(Transform),
    Despawn(EntityRef),
    Prefab(
        Arc<PrefabBlueprint>,
        Transform,
        Option<EntityRef>,
        Option<Box<crate::asset_runtime::ResourceAttempt>>,
    ),
    Collider(
        EntityRef,
        Option<engine_scene::ColliderShape>,
        Option<Box<crate::asset_runtime::ResourceAttempt>>,
    ),
    Body(EntityRef, engine_physics::BodyCommand),
    Actor(EntityRef, engine_physics::ActorDrive),
}
pub(crate) struct GameplayServices {
    pub(crate) navigation: crate::navigation_runtime::NavigationRuntime,
    pub(crate) camera_obstruction: Option<crate::camera_obstruction::CameraObstruction>,
    pub(crate) camera_obstruction_error: Option<engine_physics::PhysicsQueryError>,
    domain: Option<u64>,
    next: u64,
    pending: Vec<(CommandTicket, Request)>,
    events: Vec<GameEvent>,
    event_config: Option<engine_physics::PhysicsEventConfig>,
    pub(crate) hud: Option<HudModel>,
}
impl Default for GameplayServices {
    fn default() -> Self {
        Self {
            navigation: Default::default(),
            camera_obstruction: None,
            camera_obstruction_error: None,
            domain: NEXT_DOMAIN
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
                .ok(),
            next: 0,
            pending: Vec::new(),
            events: Vec::new(),
            event_config: None,
            hud: None,
        }
    }
}
impl GameplayServices {
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
    pub(crate) fn take_events(&mut self) -> Vec<GameEvent> {
        std::mem::take(&mut self.events)
    }
    fn push(&mut self, request: Request) -> Result<CommandTicket, CommandError> {
        if self.pending.len() >= MAX_GAMEPLAY_COMMANDS {
            return Err(CommandError::QueueFull);
        }
        let domain = self.domain.ok_or(CommandError::Exhausted)?;
        let next = self.next.checked_add(1).ok_or(CommandError::Exhausted)?;
        let ticket = CommandTicket {
            domain,
            sequence: next,
        };
        self.next = next;
        self.pending.push((ticket, request));
        Ok(ticket)
    }
    pub(crate) fn resources_loaded(&self, assets: &crate::asset_runtime::RuntimeAssets) -> bool {
        self.pending
            .iter()
            .filter_map(|(_, request)| match request {
                Request::Prefab(_, _, _, attempt) | Request::Collider(_, _, attempt) => {
                    attempt.as_deref()
                }
                _ => None,
            })
            .all(|attempt| attempt.loaded(assets))
    }
    #[cfg(test)]
    fn commit(&mut self, scene: &mut Scene, tick: u64) {
        self.commit_selected(scene, tick, None, None);
    }
    #[cfg(test)]
    pub(crate) fn commit_with_assets(
        &mut self,
        scene: &mut Scene,
        tick: u64,
        assets: &mut crate::asset_runtime::RuntimeAssets,
    ) {
        self.commit_selected(scene, tick, Some(assets), None);
    }
    #[cfg_attr(
        feature = "profiling",
        tracing::instrument(level = "trace", target = "ube::frame", name = "commands", skip_all)
    )]
    pub(crate) fn commit_with_world(
        &mut self,
        scene: &mut Scene,
        tick: u64,
        assets: &mut crate::asset_runtime::RuntimeAssets,
        physics: &mut engine_physics::PhysicsWorld,
    ) -> bool {
        if let Some(config) = self.event_config.take() {
            physics
                .set_event_config(config)
                .expect("validated event configuration");
        }
        self.commit_selected(scene, tick, Some(assets), Some(physics))
    }
    fn commit_selected(
        &mut self,
        scene: &mut Scene,
        tick: u64,
        mut assets: Option<&mut crate::asset_runtime::RuntimeAssets>,
        mut physics: Option<&mut engine_physics::PhysicsWorld>,
    ) -> bool {
        let mut retained = Vec::new();
        let mut resource_pending = false;
        let mut depenetrated = false;
        for (ticket, mut request) in std::mem::take(&mut self.pending) {
            if resource_pending && matches!(request, Request::Prefab(..) | Request::Collider(..)) {
                retained.push((ticket, request));
                continue;
            }
            let result = match request {
                Request::SelectPlayer(ref target) => (|| {
                    let physics = physics
                        .as_deref_mut()
                        .ok_or_else(|| invalid("physics services unavailable"))?;
                    let before = physics.position();
                    let changes = scene.take_physics_changes();
                    physics.sync(scene, changes);
                    physics
                        .select_player_actor(scene, target.clone())
                        .map_err(invalid)?;
                    depenetrated |= physics.position() != before;
                    Ok(CommandOutcome::PlayerSelected {
                        target: target.clone(),
                    })
                })(),
                Request::Actor(ref target, drive) => target
                    .resolved(scene)
                    .ok_or(CommandError::MissingEntity)
                    .and_then(|entity| {
                        let physics = physics
                            .as_deref_mut()
                            .ok_or_else(|| invalid("physics services unavailable"))?;
                        if physics.player_actor()!=Some(target) && scene.nav_agent(entity).is_some_and(|v|v.goal.is_some()) {return Err(invalid("active navigation goal owns this actor; clear the goal before manual driving"));}
                        let before = physics.position();
                        let result = physics
                            .commit_actor_drive(scene, target, drive)
                            .map_err(invalid);
                        depenetrated |= physics.position() != before;
                        result.map(|_| CommandOutcome::ActorDriven {
                            target: target.clone(),
                        })
                    }),
                Request::Body(ref target, command) => target
                    .resolved(scene)
                    .ok_or(CommandError::MissingEntity)
                    .and_then(|_| {
                        let physics = physics
                            .as_deref_mut()
                            .ok_or_else(|| invalid("physics services unavailable"))?;
                        let before = physics.position();
                        let result = physics
                            .apply_body_command(scene, target, command)
                            .map_err(invalid);
                        depenetrated |= physics.position() != before;
                        result.map(|_| CommandOutcome::BodyChanged {
                            target: target.clone(),
                        })
                    }),
                Request::Spawn(transform) => scene
                    .try_spawn(transform)
                    .map_err(invalid)
                    .and_then(|entity| scene.entity_ref(entity).ok_or(CommandError::MissingEntity))
                    .map(CommandOutcome::Spawned),
                Request::Despawn(target) => target
                    .resolved(scene)
                    .ok_or(CommandError::MissingEntity)
                    .map(|entity| CommandOutcome::Despawned {
                        removed: scene.despawn_recursive(entity),
                        target,
                    }),
                Request::Prefab(ref blueprint, transform, ref parent, ref mut attempt) => {
                    if let Some(assets) = assets.as_deref_mut() {
                        let result = assets.prepare_command(scene, attempt, |candidate| {
                            let parent = parent
                                .as_ref()
                                .map(|p| p.resolved(candidate).ok_or(CommandError::MissingEntity))
                                .transpose()?;
                            let entity = candidate
                                .instantiate_prefab(blueprint, transform, parent)
                                .map_err(invalid)?;
                            Ok(CommandOutcome::Spawned(
                                candidate
                                    .entity_ref(entity)
                                    .ok_or(CommandError::MissingEntity)?,
                            ))
                        });
                        match result {
                            Ok(None) => {
                                resource_pending = true;
                                retained.push((ticket, request));
                                continue;
                            }
                            Ok(Some(outcome)) => Ok(outcome),
                            Err(error) => Err(error),
                        }
                    } else {
                        let resolved = parent
                            .clone()
                            .map(|p| p.resolved(scene).ok_or(CommandError::MissingEntity))
                            .transpose();
                        resolved
                            .and_then(|parent| {
                                scene
                                    .instantiate_prefab(blueprint, transform, parent)
                                    .map_err(invalid)
                            })
                            .and_then(|entity| {
                                scene.entity_ref(entity).ok_or(CommandError::MissingEntity)
                            })
                            .map(CommandOutcome::Spawned)
                    }
                }
                Request::Collider(ref target, ref shape, ref mut attempt) => {
                    let result = assets
                        .as_deref_mut()
                        .ok_or_else(|| invalid("resource services unavailable"))
                        .and_then(|assets| {
                            assets.prepare_command(scene, attempt, |candidate| {
                                let entity = target
                                    .resolved(candidate)
                                    .ok_or(CommandError::MissingEntity)?;
                                candidate
                                    .try_set_collider_shape(entity, shape.clone())
                                    .map_err(invalid)?;
                                Ok(CommandOutcome::ColliderChanged {
                                    target: target.clone(),
                                })
                            })
                        });
                    match result {
                        Ok(None) => {
                            resource_pending = true;
                            retained.push((ticket, request));
                            continue;
                        }
                        Ok(Some(outcome)) => Ok(outcome),
                        Err(error) => Err(error),
                    }
                }
            };
            self.events.push(GameEvent::CommandCompleted {
                ticket,
                completed_tick: tick,
                result,
            });
        }
        self.pending = retained;
        depenetrated
    }
}
/// Borrowed only for the current callback. Structural mutations commit afterward.
pub struct GameplayContext<'a> {
    pub(crate) audio_requests: &'a mut Vec<GameplayAudioRequest>,
    pub(crate) scene: &'a mut Scene,
    pub(crate) read: GameContext<'a>,
    pub(crate) camera: &'a crate::camera_controller::CameraController,
    pub(crate) viewport_aspect: f32,
    pub(crate) step: Duration,
    pub(crate) services: &'a mut GameplayServices,
    pub(crate) physics: &'a engine_physics::PhysicsWorld,
    pub(crate) layers: &'a engine_scene::CollisionLayerCatalog,
}
impl GameplayContext<'_> {
    pub fn clock(&self) -> GameClock {
        GameClock {
            tick: self.read.simulation_tick(),
            step: self.step,
        }
    }
    pub fn player(&self) -> PlayerSnapshot {
        self.read.player()
    }
    /// Width divided by height of the native surface for this tick. Windowless games
    /// use the configured window dimensions. Replay restores the recorded ratio.
    pub fn viewport_aspect(&self) -> f32 {
        self.viewport_aspect
    }
    /// Cast through the centre of the fixed-step camera at the supplied aspect ratio.
    /// Obstructed third-person views use the same safety solver as frame capture.
    pub fn camera_raycast(
        &self,
        aspect: f32,
        max_distance: f32,
        filter: engine_physics::PhysicsQueryFilter<'_>,
    ) -> Result<Option<engine_physics::QueryHit>, engine_physics::PhysicsQueryError> {
        if !aspect.is_finite() || !(1.0 / 4096.0..=4096.0).contains(&aspect) {
            return Err(engine_physics::PhysicsQueryError::Invalid(
                "invalid camera aspect ratio",
            ));
        }
        let view = self
            .camera
            .authoritative_camera_obstructed(self.physics, aspect)?;
        let origin = view.position();
        let direction = std::array::from_fn(|i| view.target()[i] - origin[i]);
        self.physics
            .queries()
            .raycast(origin, direction, max_distance, filter)
    }
    pub fn player_actor(&self) -> Option<&EntityRef> {
        self.physics.player_actor()
    }
    /// Select after this callback, before input and the shared solver step.
    /// Player input owns this actor's drive; issue NPC drives to other actors.
    pub fn request_player_actor(
        &mut self,
        target: Option<EntityRef>,
    ) -> Result<CommandTicket, CommandError> {
        if let Some(target) = &target {
            let e = target
                .resolved(self.scene)
                .ok_or(CommandError::MissingEntity)?;
            let definition = self
                .scene
                .actor(e)
                .ok_or_else(|| invalid("player target has no actor intent"))?;
            definition
                .validate_target(self.scene, e, self.scene.actor_motor(e).unwrap_or_default())
                .map_err(invalid)?;
        }
        self.services.push(Request::SelectPlayer(target))
    }
    pub fn actions(&self) -> &ActionState {
        self.read.actions()
    }
    pub fn assets(&self) -> &AssetView<'_> {
        self.read.assets()
    }
    /// Request a typed asset from this game's normal workers. Retain the handle
    /// while the game needs it and inspect its state through `assets()`.
    pub fn request_asset<T: Send + Sync + 'static>(
        &mut self,
        request: impl Into<engine_assets::AssetRequest>,
    ) -> Result<engine_assets::Handle<T>, CommandError> {
        Ok(self.read.assets.loader()?.load(request))
    }

    /// Retry a cached failure. Existing handles keep their previous state.
    pub fn retry_failed_asset<T: Send + Sync + 'static>(
        &mut self,
        request: impl Into<engine_assets::AssetRequest>,
    ) -> Result<engine_assets::Handle<T>, CommandError> {
        Ok(self.read.assets.loader()?.retry_failed(request))
    }

    pub fn scene(&self) -> &Scene {
        self.scene
    }
    pub fn set_rigid_body(
        &mut self,
        target: &EntityRef,
        body: Option<engine_scene::RigidBody>,
    ) -> Result<(), CommandError> {
        let entity = target
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        self.scene.try_set_rigid_body(entity, body).map_err(invalid)
    }
    pub fn set_body_motion(
        &mut self,
        target: &EntityRef,
        motion: engine_scene::BodyMotion,
    ) -> Result<(), CommandError> {
        let entity = target
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        self.scene
            .try_set_body_motion(entity, motion)
            .map_err(invalid)
    }
    /// Checked persistent intent on a joint entity. Native activation follows
    /// at the physics boundary; missing endpoints later suspend this intent.
    pub fn set_joint(
        &mut self,
        owner: &EntityRef,
        joint: Option<engine_scene::JointDefinition>,
    ) -> Result<(), CommandError> {
        let entity = owner
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        self.scene.try_set_joint(entity, joint).map_err(invalid)
    }
    /// Current native snapshot, unchanged by setters until the next sync.
    pub fn joint_status(&self, owner: &EntityRef) -> Option<engine_physics::JointStatus> {
        self.physics.joint_status(self.scene, owner)
    }
    pub fn joint_stats(&self) -> engine_physics::JointStats {
        self.physics.joint_stats()
    }
    pub fn set_actor(
        &mut self,
        target: &EntityRef,
        definition: Option<engine_scene::ActorDefinition>,
    ) -> Result<(), CommandError> {
        let entity = target
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        self.scene
            .try_set_actor(entity, definition)
            .map_err(invalid)
    }
    pub fn set_nav_obstacle(
        &mut self,
        target: &EntityRef,
        value: Option<engine_scene::NavObstacle>,
    ) -> Result<(), CommandError> {
        let entity = target
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        self.scene
            .try_set_nav_obstacle(entity, value)
            .map_err(invalid)
    }
    pub fn set_nav_world(
        &mut self,
        target: &EntityRef,
        value: Option<engine_scene::NavWorldDefinition>,
    ) -> Result<(), CommandError> {
        let entity = target
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        self.scene.try_set_nav_world(entity, value).map_err(invalid)
    }
    pub fn set_nav_agent(
        &mut self,
        target: &EntityRef,
        value: Option<engine_scene::NavAgent>,
    ) -> Result<(), CommandError> {
        let entity = target
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        self.scene.try_set_nav_agent(entity, value).map_err(invalid)
    }
    pub fn actor_status(&self, target: &EntityRef) -> Option<engine_physics::ActorStatus> {
        self.physics.actor_status(self.scene, target)
    }
    pub fn actor_snapshot(
        &self,
        target: &EntityRef,
    ) -> Result<engine_physics::ActorSnapshot, CommandError> {
        self.physics
            .actor_snapshot(self.scene, target)
            .map_err(invalid)
    }
    /// Last synchronized navigation state, before this callback's authored edits.
    pub fn navigation_profile_status(&self, profile: u8) -> Option<crate::NavigationProfileStatus> {
        self.services.navigation.profile_status(profile)
    }
    pub fn navigation_agent_status(
        &self,
        target: &EntityRef,
    ) -> Option<crate::NavigationAgentStatus> {
        self.services.navigation.agent_status(self.scene, target)
    }
    /// Last completed safety-query failure; gameplay keeps running so controls can recover.
    pub fn camera_obstruction_error(&self) -> Option<engine_physics::PhysicsQueryError> {
        self.services.camera_obstruction_error
    }
    /// Last complete fixed-step safety; actual viewport presentation is reported separately.
    pub fn camera_obstruction(&self) -> Option<&crate::camera_obstruction::CameraObstruction> {
        self.services.camera_obstruction.as_ref()
    }
    pub fn navigation_stats(&self) -> crate::NavigationStats {
        self.services.navigation.stats()
    }
    pub fn navigation_debug(
        &self,
        options: crate::NavigationDebugOptions,
    ) -> Result<crate::NavigationDebugGeometry, CommandError> {
        self.services
            .navigation
            .debug_geometry(self.scene, self.physics, options)
            .map_err(invalid)
    }
    pub fn navigation_path(&self, target: &EntityRef) -> Option<&[[f32; 3]]> {
        self.services.navigation.path(self.scene, target)
    }
    pub fn navigation_cells(&self, profile: u8) -> impl Iterator<Item = [f32; 3]> + '_ {
        self.services.navigation.cells(profile)
    }
    pub fn actor_stats(&self) -> engine_physics::ActorStats {
        self.physics.actor_stats()
    }
    /// Scalar/scene validation occurs before admission; native ownership is
    /// synchronized and checked at commit. Queries remain at callback entry.
    pub fn request_actor_drive(
        &mut self,
        target: EntityRef,
        drive: engine_physics::ActorDrive,
    ) -> Result<CommandTicket, CommandError> {
        drive.validate().map_err(invalid)?;
        let entity = target
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        if self.physics.player_actor() != Some(&target)
            && self
                .scene
                .nav_agent(entity)
                .is_some_and(|v| v.goal.is_some())
        {
            return Err(invalid(
                "active navigation goal owns this actor; clear the goal before manual driving",
            ));
        }
        let definition = self
            .scene
            .actor(entity)
            .ok_or_else(|| invalid("target has no actor intent"))?;
        definition
            .validate_target(
                self.scene,
                entity,
                self.scene.actor_motor(entity).unwrap_or_default(),
            )
            .map_err(invalid)?;
        self.services.push(Request::Actor(target, drive))
    }
    /// Persistent session configuration; takes effect for the following solver step.
    pub fn set_physics_event_config(
        &mut self,
        config: engine_physics::PhysicsEventConfig,
    ) -> Result<(), CommandError> {
        config.validate().map_err(invalid)?;
        self.services.event_config = Some(config);
        Ok(())
    }
    pub fn physics_event_config(&self) -> engine_physics::PhysicsEventConfig {
        self.services
            .event_config
            .unwrap_or_else(|| self.physics.event_config())
    }
    /// Snapshot synchronized at callback entry. Edits in this callback become
    /// query-visible after command publication and the following physics sync.
    pub fn physics(&self) -> engine_physics::PhysicsQueries<'_> {
        self.physics.queries()
    }
    pub fn collision_layer(&self, name: &str) -> Option<engine_scene::LayerMask> {
        self.layers.layer(name)
    }
    pub fn set_collision_profile(
        &mut self,
        target: &EntityRef,
        profile: engine_scene::CollisionProfile,
    ) -> Result<(), CommandError> {
        let entity = target
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        self.scene
            .set_collision_profile(entity, profile)
            .map_err(invalid)
    }
    pub fn set_collider(
        &mut self,
        target: &EntityRef,
        collider: Option<engine_scene::BoxCollider>,
    ) -> Result<(), CommandError> {
        let entity = target
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        self.scene
            .try_set_collider(entity, collider)
            .map_err(invalid)
    }
    pub fn set_collider_shape(
        &mut self,
        target: &EntityRef,
        shape: Option<engine_scene::ColliderShape>,
    ) -> Result<(), CommandError> {
        let entity = target
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        if let Some(engine_scene::ColliderShape::CookedMesh { source }) = &shape {
            if matches!(self.scene.collider_shape(entity),Some(engine_scene::ColliderShape::CookedMesh {source:old}) if old==*source&&old.geometry().is_some())
            {
                return self
                    .scene
                    .try_set_collider_shape(entity, shape)
                    .map_err(invalid);
            }
            let (source, geometry) = self
                .read
                .assets()
                .leases
                .prepared_mesh(source, self.read.assets().server())
                .map_err(invalid)?;
            return self
                .scene
                .try_set_resolved_mesh_collider(entity, source, geometry)
                .map_err(invalid);
        }
        self.scene
            .try_set_collider_shape(entity, shape)
            .map_err(invalid)
    }
    pub fn spawn(&mut self, transform: Transform) -> Result<CommandTicket, CommandError> {
        self.services.push(Request::Spawn(transform))
    }
    pub fn despawn(&mut self, target: EntityRef) -> Result<CommandTicket, CommandError> {
        self.services.push(Request::Despawn(target))
    }
    /// Resource-aware placement. A waiting request preserves the working scene;
    /// its ticket completes only when resources and final transforms validate.
    pub fn instantiate(
        &mut self,
        blueprint: Arc<PrefabBlueprint>,
        transform: Transform,
        parent: Option<EntityRef>,
    ) -> Result<CommandTicket, CommandError> {
        self.services
            .push(Request::Prefab(blueprint, transform, parent, None))
    }
    /// Deferred resource-aware edit. The old collider stays live while resources
    /// load; completion is reported on the following tick with this ticket.
    pub fn request_collider_shape(
        &mut self,
        target: EntityRef,
        shape: Option<engine_scene::ColliderShape>,
    ) -> Result<CommandTicket, CommandError> {
        self.services.push(Request::Collider(target, shape, None))
    }
    /// Applies after this callback, with one correlated result on the next tick.
    /// Queries stay at their callback-entry snapshot. Forces/torques last one
    /// solver step; sustained thrust belongs in game state. Invalid numeric
    /// input rejects before admission; stale/unsupported targets fail at commit.
    pub fn request_body_command(
        &mut self,
        target: EntityRef,
        command: engine_physics::BodyCommand,
    ) -> Result<CommandTicket, CommandError> {
        command.validate().map_err(invalid)?;
        self.services.push(Request::Body(target, command))
    }
    pub fn set_transform(
        &mut self,
        target: &EntityRef,
        transform: Transform,
    ) -> Result<(), CommandError> {
        let entity = target
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        self.scene
            .try_set_local_transform(entity, transform)
            .map_err(invalid)
    }
    /// Position a prop in world coordinates, accounting for its existing scene parent.
    pub fn set_world_matrix(
        &mut self,
        target: &EntityRef,
        matrix: [[f32; 4]; 4],
    ) -> Result<(), CommandError> {
        let entity = target
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        self.scene
            .try_set_world_matrix(entity, matrix)
            .map_err(invalid)
    }
    /// Change a scene light during gameplay while retaining its entity and parent transform.
    pub fn set_light(
        &mut self,
        target: &EntityRef,
        light: Option<crate::SceneLight>,
    ) -> Result<(), CommandError> {
        let entity = target
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        self.scene.try_set_light(entity, light).map_err(invalid)
    }
    /// Replace an actor's animation state after validating its clocks and blend parameters.
    pub fn set_animator(
        &mut self,
        target: &EntityRef,
        animator: Option<engine_scene::animator::Animator>,
    ) -> Result<(), CommandError> {
        let entity = target
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        self.scene
            .try_set_animator(entity, animator)
            .map_err(invalid)
    }
    /// Equip or detach a visual prop. The scene retains the joint binding across saves.
    pub fn set_joint_attachment(
        &mut self,
        prop: &EntityRef,
        binding: Option<engine_scene::animator::AttachToJoint>,
    ) -> Result<(), CommandError> {
        let entity = prop
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        self.scene
            .try_set_joint_attachment(entity, binding)
            .map_err(invalid)
    }
    pub fn set_model(
        &mut self,
        target: &EntityRef,
        model: Option<ModelReference>,
    ) -> Result<(), CommandError> {
        let entity = target
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        if self.scene.set_model(entity, model) {
            Ok(())
        } else {
            Err(CommandError::MissingEntity)
        }
    }
    pub fn insert_component<T: Component>(
        &mut self,
        target: &EntityRef,
        value: T,
    ) -> Result<Option<T>, CommandError> {
        let entity = target
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        self.scene.insert_component(entity, value).map_err(invalid)
    }
    /// Stages one cloned game component and validates it before replacing the live value.
    pub fn edit_component<T: Component>(
        &mut self,
        target: &EntityRef,
        edit: impl FnOnce(&mut T),
    ) -> Result<(), CommandError> {
        let entity = target
            .resolved(self.scene)
            .ok_or(CommandError::MissingEntity)?;
        let mut value = self
            .scene
            .component::<T>(entity)
            .cloned()
            .ok_or_else(|| invalid(format!("component {} is absent", T::TYPE_NAME)))?;
        edit(&mut value);
        self.scene
            .insert_component(entity, value)
            .map_err(invalid)?;
        Ok(())
    }
    /// Queue a voice on this fixed tick. Admission is reported through
    /// `GamePlugin::on_voice_started` after scene commands have committed.
    pub fn play_sound(&mut self, request: crate::SoundRequest) -> Result<(), CommandError> {
        self.queue_audio(GameplayAudioRequest::Sound(request))
    }

    /// Queue a spatial voice attached to an entity. Its position and generation
    /// are checked against the committed scene when the engine starts the voice.
    pub fn play_emitter(&mut self, request: crate::EmitterRequest) -> Result<(), CommandError> {
        self.queue_audio(GameplayAudioRequest::Emitter(request))
    }

    fn queue_audio(&mut self, request: GameplayAudioRequest) -> Result<(), CommandError> {
        if self.audio_requests.len() >= MAX_GAMEPLAY_COMMANDS {
            return Err(CommandError::QueueFull);
        }
        self.audio_requests.push(request);
        Ok(())
    }

    pub fn set_hud(&mut self, hud: HudModel) {
        self.services.hud = Some(hud);
    }
}

#[cfg(test)]
mod tests;
