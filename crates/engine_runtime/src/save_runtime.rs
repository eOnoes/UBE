//! Complete immutable scene/game/session payloads and private candidate preparation.
//! IO workers and native resource-gated publication are integrated separately.
use crate::{
    CameraMode, GamePlugin, PlayerSnapshot, camera_controller::CameraController,
    simulation::Simulation,
};
use engine_core::CameraConfig;
use engine_physics::{CharacterConfig, CharacterState, PhysicsWorld, PlayerStance};
use engine_scene::{ComponentRegistry, PrefabLibrary, Scene, SceneDocument};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, Write},
    sync::Arc,
};

/// Session wire version written for games without cell streaming.
pub const SESSION_FORMAT_VERSION: u32 = 3;
/// Session wire version containing the resident grid and dormant cell documents.
pub const STREAMED_SESSION_VERSION: u32 = 4;
/// Session containing content-pinned district files that can be read on demand.
pub const FILE_CELL_SESSION_VERSION: u32 = 5;
fn capture_version(state: Option<&engine_scene::SavedWorldCells>) -> u32 {
    match state {
        Some(s) if s.uses_files() => FILE_CELL_SESSION_VERSION,
        Some(_) => STREAMED_SESSION_VERSION,
        None => SESSION_FORMAT_VERSION,
    }
}
pub const MAX_GAME_STATE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ViewState {
    pub yaw: f32,
    pub pitch: f32,
    pub mode: CameraMode,
    pub sprint_energy: f32,
    pub sprinting: bool,
}
/// Authoritative values only. Held keys, queued jumps, mouse capture, input
/// edges, eye smoothing, interpolation and native device/voice handles are omitted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionState {
    pub seed: u64,
    pub completed_tick: u64,
    pub rng_version: u32,
    pub fixed_step_nanos: u64,
    pub character: CharacterConfig,
    pub motor: CharacterState,
    pub physics_events: engine_physics::PhysicsEventState,
    pub player_actor: Option<engine_scene::EntityRef>,
    pub camera: CameraConfig,
    pub view: ViewState,
}
impl SessionState {
    fn validate_actor(&self, scene: &Scene) -> Result<(), SessionError> {
        if let Some(target) = &self.player_actor {
            let e = target
                .resolved(scene)
                .ok_or_else(|| SessionError::Invalid("saved player actor is missing".into()))?;
            let definition = scene.actor(e).ok_or_else(|| {
                SessionError::Invalid("saved player target has no actor intent".into())
            })?;
            let state = scene
                .actor_motor(e)
                .ok_or_else(|| SessionError::Invalid("saved player motor is missing".into()))?;
            definition
                .validate_target(scene, e, state)
                .map_err(SessionError::Invalid)?;
            let world = scene
                .world_matrix(e)
                .ok_or_else(|| SessionError::Invalid("saved player world pose missing".into()))?;
            let motor = CharacterState {
                position: [world[3][0], world[3][1], world[3][2]],
                stance: state.stance,
                vertical_velocity: state.vertical_velocity,
                grounded: state.grounded,
            };
            if self.character != definition.character || self.motor != motor {
                return Err(SessionError::Invalid(
                    "saved player actor and compatibility motor disagree".into(),
                ));
            }
        }
        Ok(())
    }
    pub fn playtime_millis(&self) -> Result<u64, SessionError> {
        u64::try_from(
            u128::from(self.completed_tick) * u128::from(self.fixed_step_nanos) / 1_000_000,
        )
        .map_err(|_| SessionError::Invalid("session playtime is exhausted".into()))
    }
    pub fn validate(&self) -> Result<(), SessionError> {
        self.physics_events
            .validate()
            .map_err(|e| SessionError::Invalid(e.to_string()))?;
        self.motor
            .validate(self.character)
            .map_err(|e| SessionError::Invalid(e.to_string()))?;
        self.camera
            .validate()
            .map_err(|e| SessionError::Invalid(e.to_string()))?;
        if self.rng_version != crate::SimulationTick::ALGORITHM_VERSION
            || self.fixed_step_nanos != crate::simulation::SIMULATION_STEP.as_nanos() as u64
            || self.completed_tick == u64::MAX
            || !self.view.yaw.is_finite()
            || self.view.yaw.abs() > 1_000_000.
            || !self.view.pitch.is_finite()
            || self.view.pitch.abs() > 1.54
            || !self.view.sprint_energy.is_finite()
            || !(0.0..=self.character.sprint_energy_capacity).contains(&self.view.sprint_energy)
            || (self.view.sprinting
                && (self.motor.stance != PlayerStance::Standing || self.view.sprint_energy == 0.0))
        {
            return Err(SessionError::Invalid(
                "invalid saved clock or view/controller state".into(),
            ));
        }
        self.playtime_millis()?;
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameSaveState {
    pub version: u32,
    pub bytes: Vec<u8>,
}
impl GameSaveState {
    fn validate(&self) -> Result<(), SessionError> {
        if self.version == 0 || self.bytes.len() > MAX_GAME_STATE_BYTES {
            return Err(SessionError::Invalid(
                "invalid game state version or byte limit".into(),
            ));
        }
        Ok(())
    }
}
/// Produces an independent plugin. It receives only the candidate scene and
/// saved values, never the active plugin. External side effects in arbitrary
/// application code cannot be rolled back by the engine.
pub trait GameSaveFactory {
    fn prepare(
        &self,
        state: &GameSaveState,
        scene: &Scene,
        session: &SessionState,
    ) -> Result<Box<dyn GamePlugin>, String>;
}
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("invalid saved session: {0}")]
    Invalid(String),
    #[error("unsupported saved session version {0}")]
    Unsupported(u32),
    #[error("game-state preparation failed: {0}")]
    Game(String),
    #[error("saved scene failed validation: {0}")]
    Scene(#[from] engine_scene::SceneDataError),
}
/// Fields are immutable after capture/decoding. Framing/checksum validation is
/// provided by save_format; schema/prefab/game/physics validation is prepare().
#[derive(Debug, Serialize)]
pub struct SaveSnapshot {
    version: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    world_cells: Option<engine_scene::SavedWorldCells>,
    scene: SceneDocument,
    session: SessionState,
    game: Option<GameSaveState>,
}
impl SaveSnapshot {
    pub fn encode_record(
        &self,
        codec: &crate::save_format::GameSaveCodec,
        generation: u64,
        game_version: &str,
        unix_millis: u64,
    ) -> Result<Vec<u8>, SessionError> {
        codec
            .encode(
                generation,
                game_version,
                unix_millis,
                self.session.playtime_millis()?,
                &self.encode()?,
            )
            .map_err(SessionError::Invalid)
    }
    pub fn decode_record(
        codec: &crate::save_format::GameSaveCodec,
        bytes: &[u8],
    ) -> Result<(crate::save_format::SaveHeader, Self), SessionError> {
        let (header, payload) = codec
            .decode(bytes)
            .map_err(|e| SessionError::Invalid(e.to_string()))?;
        let snapshot = Self::decode(payload)?;
        if header.playtime_millis != snapshot.session.playtime_millis()? {
            return Err(SessionError::Invalid(
                "header and saved clock playtime differ".into(),
            ));
        }
        Ok((header, snapshot))
    }
    /// Call at a completed fixed boundary, after collision sync and game feedback.
    /// Mutable state hidden in SceneUpdate closures is not captured by this API;
    /// the runtime must reject that unsupported persistence configuration.
    pub fn capture(
        scene: &Scene,
        session: SessionState,
        plugin: Option<&dyn GamePlugin>,
    ) -> Result<Self, SessionError> {
        session.validate()?;
        session.validate_actor(scene)?;
        let world_cells = scene.saved_world_cells()?;
        let scene = scene.to_document()?;
        let game = plugin
            .map(GamePlugin::save_state)
            .transpose()
            .map_err(SessionError::Game)?;
        let snapshot = Self {
            version: capture_version(world_cells.as_ref()),
            world_cells,
            scene,
            session,
            game,
        };
        snapshot.validate_metadata()?;
        // Admit the complete snapshot before any caller can dispatch IO.
        snapshot.encode()?;
        Ok(snapshot)
    }
    pub fn session(&self) -> &SessionState {
        &self.session
    }
    pub fn scene(&self) -> &SceneDocument {
        &self.scene
    }
    pub fn game(&self) -> Option<&GameSaveState> {
        self.game.as_ref()
    }
    fn validate_metadata(&self) -> Result<(), SessionError> {
        if self.version != capture_version(self.world_cells.as_ref()) {
            return Err(SessionError::Unsupported(self.version));
        }
        self.session.validate()?;
        if let Some(game) = &self.game {
            game.validate()?;
        }
        Ok(())
    }
    pub fn encode(&self) -> Result<Vec<u8>, SessionError> {
        self.validate_metadata()?;
        struct Bounded(Vec<u8>);
        impl Write for Bounded {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if bytes.len() > crate::save_format::MAX_SAVE_PAYLOAD.saturating_sub(self.0.len()) {
                    return Err(io::Error::other(
                        "complete snapshot exceeds save payload limit",
                    ));
                }
                self.0.extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut output = Bounded(Vec::new());
        serde_json::to_writer(&mut output, self)
            .map_err(|e| SessionError::Invalid(e.to_string()))?;
        Ok(output.0)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, SessionError> {
        if bytes.len() > crate::save_format::MAX_SAVE_PAYLOAD {
            return Err(SessionError::Invalid("snapshot byte limit".into()));
        }
        // Parse directly into typed fields. A Value intermediary silently keeps
        // the last duplicate map key, weakening the original strict decoder.
        fn present<'de, D: serde::Deserializer<'de>>(
            d: D,
        ) -> Result<Option<engine_physics::PhysicsEventState>, D::Error> {
            engine_physics::PhysicsEventState::deserialize(d).map(Some)
        }
        fn present_player<'de, D: serde::Deserializer<'de>>(
            d: D,
        ) -> Result<Option<Option<engine_scene::EntityRef>>, D::Error> {
            Option::<engine_scene::EntityRef>::deserialize(d).map(Some)
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct SessionWire {
            seed: u64,
            completed_tick: u64,
            rng_version: u32,
            fixed_step_nanos: u64,
            character: CharacterConfig,
            motor: CharacterState,
            #[serde(default, deserialize_with = "present")]
            physics_events: Option<engine_physics::PhysicsEventState>,
            #[serde(default, deserialize_with = "present_player")]
            player_actor: Option<Option<engine_scene::EntityRef>>,
            camera: CameraConfig,
            view: ViewState,
        }
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            version: u32,
            world_cells: Option<engine_scene::SavedWorldCells>,
            scene: SceneDocument,
            session: SessionWire,
            game: Option<GameSaveState>,
        }
        let wire: Wire =
            serde_json::from_slice(bytes).map_err(|e| SessionError::Invalid(e.to_string()))?;
        let catalog_matches = match wire.version {
            1 | 2 => wire.world_cells.is_none(),
            SESSION_FORMAT_VERSION | STREAMED_SESSION_VERSION | FILE_CELL_SESSION_VERSION => {
                wire.version == capture_version(wire.world_cells.as_ref())
            }
            other => return Err(SessionError::Unsupported(other)),
        };
        if !catalog_matches {
            return Err(SessionError::Invalid(
                "streamed save version and cell catalog disagree".into(),
            ));
        }
        let physics_events = match (wire.version, wire.session.physics_events) {
            (1, None) => Default::default(),
            (1, Some(_)) => {
                return Err(SessionError::Invalid(
                    "v1 session cannot contain v2 event history".into(),
                ));
            }
            (
                2 | SESSION_FORMAT_VERSION | STREAMED_SESSION_VERSION | FILE_CELL_SESSION_VERSION,
                Some(state),
            ) => state,
            (
                2 | SESSION_FORMAT_VERSION | STREAMED_SESSION_VERSION | FILE_CELL_SESSION_VERSION,
                None,
            ) => {
                return Err(SessionError::Invalid(
                    "v2/v3 session requires event history".into(),
                ));
            }
            (other, _) => return Err(SessionError::Unsupported(other)),
        };
        let player_actor = match (wire.version, wire.session.player_actor) {
            (1 | 2, None) => None,
            (1 | 2, Some(_)) => {
                return Err(SessionError::Invalid(
                    "legacy session cannot contain v3 player binding".into(),
                ));
            }
            (
                SESSION_FORMAT_VERSION | STREAMED_SESSION_VERSION | FILE_CELL_SESSION_VERSION,
                Some(binding),
            ) => binding,
            (
                SESSION_FORMAT_VERSION | STREAMED_SESSION_VERSION | FILE_CELL_SESSION_VERSION,
                None,
            ) => {
                return Err(SessionError::Invalid(
                    "v3 session requires explicit player binding or null".into(),
                ));
            }
            (other, _) => return Err(SessionError::Unsupported(other)),
        };
        let snapshot = Self {
            version: capture_version(wire.world_cells.as_ref()),
            world_cells: wire.world_cells,
            scene: wire.scene,
            session: SessionState {
                seed: wire.session.seed,
                completed_tick: wire.session.completed_tick,
                rng_version: wire.session.rng_version,
                fixed_step_nanos: wire.session.fixed_step_nanos,
                character: wire.session.character,
                motor: wire.session.motor,
                physics_events,
                player_actor,
                camera: wire.session.camera,
                view: wire.session.view,
            },
            game: wire.game,
        };
        snapshot.validate_metadata()?;
        Ok(snapshot)
    }
    /// Prepares every CPU-owned value privately. Native callers must subsequently
    /// validate assets/GPU readiness before a single owner-thread publication.
    pub fn prepare(
        self,
        registry: Arc<ComponentRegistry>,
        prefabs: &PrefabLibrary,
        factory: Option<&dyn GameSaveFactory>,
    ) -> Result<PreparedGameSession, SessionError> {
        self.validate_metadata()?;
        let scene = Scene::from_document_with_prefabs(&self.scene, registry, prefabs)?;
        if !scene.mesh_colliders_resolved() {
            return Err(SessionError::Invalid(
                "mesh snapshots require resource-aware saved-session preparation".into(),
            ));
        }
        self.prepare_resolved(scene, factory)
    }
    pub(crate) fn prepare_resolved(
        self,
        mut scene: Scene,
        factory: Option<&dyn GameSaveFactory>,
    ) -> Result<PreparedGameSession, SessionError> {
        self.validate_metadata()?;
        if let Some(state) = self.world_cells {
            scene.restore_world_cells(state)?;
        }
        let mut plugin = match (self.game.as_ref(), factory) {
            (Some(state), Some(factory)) => Some(
                factory
                    .prepare(state, &scene, &self.session)
                    .map_err(SessionError::Game)?,
            ),
            (None, None) => None,
            _ => {
                return Err(SessionError::Game(
                    "save and game factory persistence modes differ".into(),
                ));
            }
        };
        if let Some(plugin) = plugin.as_mut() {
            plugin.on_scene_replaced(&mut scene);
        }
        // Hooks run on the fresh candidate before geometry/resources are built.
        scene.to_document()?;
        self.session.validate_actor(&scene)?;
        let pending_mesh_physics = (!scene.mesh_colliders_resolved()).then_some((
            self.session.motor,
            self.session.character,
            self.session.player_actor.clone(),
        ));
        let mut physics = if pending_mesh_physics.is_some() {
            PhysicsWorld::from_character_state(
                &Scene::new(),
                self.session.motor,
                self.session.character,
            )
        } else if let Some(target) = &self.session.player_actor {
            PhysicsWorld::from_player_actor_state(
                &scene,
                target.clone(),
                self.session.motor,
                self.session.character,
            )
        } else {
            PhysicsWorld::from_character_state(&scene, self.session.motor, self.session.character)
        }
        .map_err(|e| SessionError::Invalid(e.to_string()))?;
        physics
            .restore_event_state(self.session.physics_events.clone())
            .map_err(|e| SessionError::Invalid(e.to_string()))?;
        let camera = CameraController::from_session_state(&self.session)?;
        scene.take_physics_changes();
        Ok(PreparedGameSession {
            simulation: Simulation::from_saved_scene(scene, self.session.completed_tick),
            camera,
            physics,
            plugin,
            seed: self.session.seed,
            pending_mesh_physics,
        })
    }
}
pub struct PreparedGameSession {
    pending_mesh_physics: Option<(
        CharacterState,
        CharacterConfig,
        Option<engine_scene::EntityRef>,
    )>,
    pub(crate) simulation: Simulation,
    pub(crate) camera: CameraController,
    pub(crate) physics: PhysicsWorld,
    pub(crate) plugin: Option<Box<dyn GamePlugin>>,
    pub(crate) seed: u64,
}
impl PreparedGameSession {
    pub(crate) fn resolve_mesh_physics(&mut self) -> Result<(), SessionError> {
        if let Some((motor, character, target)) = self.pending_mesh_physics.clone() {
            let event_state = self.physics.event_state();
            self.physics = if let Some(target) = target {
                PhysicsWorld::from_player_actor_state(
                    self.simulation.scene(),
                    target,
                    motor,
                    character,
                )
            } else {
                PhysicsWorld::from_character_state(self.simulation.scene(), motor, character)
            }
            .map_err(|e| SessionError::Invalid(e.to_string()))?;
            self.physics
                .restore_event_state(event_state)
                .map_err(|e| SessionError::Invalid(e.to_string()))?;
            self.simulation.scene_mut().take_physics_changes();
            self.pending_mesh_physics = None;
        }
        Ok(())
    }
    pub fn scene(&self) -> &Scene {
        self.simulation.scene()
    }
    pub fn player(&self) -> PlayerSnapshot {
        self.camera.player_snapshot()
    }
    pub fn session(&self) -> Result<SessionState, SessionError> {
        let mut state = self.camera.session_state(
            &self.physics,
            self.seed,
            self.simulation.completed_tick(),
        )?;
        if let Some((_, _, target)) = &self.pending_mesh_physics {
            state.player_actor = target.clone();
        }
        state.validate_actor(self.simulation.scene())?;
        Ok(state)
    }
    pub fn game(&self) -> Option<&dyn GamePlugin> {
        self.plugin.as_deref()
    }
}
#[cfg(test)]
mod tests;
