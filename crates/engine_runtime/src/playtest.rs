//! Bounded CPU movement scenarios and controlled native sessions with same-build traces.
//! CPU scenario functions omit plugins/assets/rendering; see `live` for native sessions.
mod actions;
#[cfg(feature = "playtest-headless")]
pub mod headless;
pub mod live;
pub mod logs;
pub mod scene_assertions;
pub mod screenshots;
mod trace;
use crate::{
    CameraConfig, CameraMode, PlayerSnapshot, camera_controller::CameraController,
    input::ActionState, player_step,
};
pub use actions::RecordedActions;
use engine_physics::{CharacterConfig, PhysicsWorld, PlayerStance};
use engine_scene::{Scene, SceneDocument};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::OpenOptions,
    io::{Read, Write},
    path::Path,
    time::Duration,
};
pub const PLAYTEST_VERSION: u32 = 1;
pub const PLAYTEST_STEP_NANOS: u64 = crate::simulation::SIMULATION_STEP.as_nanos() as u64;
pub const MAX_PLAYTEST_TICKS: usize = 108_000;
pub const MAX_PLAYTEST_BYTES: usize = 64 * 1024 * 1024;
#[derive(Debug, thiserror::Error)]
pub enum PlaytestError {
    #[error("playtest I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("playtest JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("playtest validation: {0}")]
    Invalid(String),
}
pub(crate) fn invalid(s: impl Into<String>) -> PlaytestError {
    PlaytestError::Invalid(s.into().chars().take(1024).collect())
}
fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn build_digest() -> Result<String, PlaytestError> {
    let mut file = std::fs::File::open(std::env::current_exe()?)?;
    if file.metadata()?.len() > 1024 * 1024 * 1024 {
        return Err(invalid("executable exceeds fingerprint limit"));
    }
    let mut hash = Sha256::new();
    let mut bytes = [0; 64 * 1024];
    loop {
        let n = file.read(&mut bytes)?;
        if n == 0 {
            break;
        }
        hash.update(&bytes[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}
fn read_limited(path: &Path) -> Result<Vec<u8>, PlaytestError> {
    let file = std::fs::File::open(path)?;
    if file.metadata()?.len() > MAX_PLAYTEST_BYTES as u64 {
        return Err(invalid("file exceeds64MiB"));
    }
    let mut bytes = Vec::new();
    file.take(MAX_PLAYTEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_PLAYTEST_BYTES {
        return Err(invalid("file exceeds64MiB"));
    }
    Ok(bytes)
}
pub fn write_json_new(path: impl AsRef<Path>, value: &impl Serialize) -> Result<(), PlaytestError> {
    let bytes = serde_json::to_vec_pretty(value)?;
    if bytes.len() > MAX_PLAYTEST_BYTES {
        return Err(invalid("JSON exceeds64MiB"));
    }
    let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
    file.write_all(&bytes)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    Ok(())
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplayInput {
    pub actions: RecordedActions,
    pub look: [f32; 2],
}
impl ReplayInput {
    pub fn capture(actions: &ActionState, look: [f32; 2]) -> Result<Self, PlaytestError> {
        let v = Self {
            actions: RecordedActions::capture(actions)?,
            look,
        };
        v.validate()?;
        Ok(v)
    }
    fn validate(&self) -> Result<(), PlaytestError> {
        self.actions.validate()?;
        if !self.look.iter().all(|v| v.is_finite())
            || self.look[0].abs() > 1_000_000.
            || self.look[1].abs() > 1.54
        {
            return Err(invalid("look must be bounded finite yaw/pitch"));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaytestScenario {
    pub version: u32,
    pub seed: u64,
    pub scene: SceneDocument,
    pub start: [f32; 3],
    #[serde(default)]
    pub character: CharacterConfig,
    #[serde(default)]
    pub camera: CameraConfig,
    #[serde(default)]
    pub camera_mode: CameraMode,
    pub inputs: Vec<ReplayInput>,
    #[serde(default)]
    pub assertions: Vec<PlaytestAssertion>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", deny_unknown_fields, rename_all = "snake_case")]
pub enum PlaytestAssertion {
    Position {
        tick: u64,
        target: [f32; 3],
        radius: f32,
    },
    Grounded {
        tick: u64,
        expected: bool,
    },
    Stance {
        tick: u64,
        expected: PlayerStance,
    },
}
impl PlaytestAssertion {
    fn tick(&self) -> u64 {
        match self {
            Self::Position { tick, .. }
            | Self::Grounded { tick, .. }
            | Self::Stance { tick, .. } => *tick,
        }
    }
}
impl PlaytestScenario {
    pub fn load(path: impl AsRef<Path>) -> Result<Self, PlaytestError> {
        let bytes = read_limited(path.as_ref())?;
        let v: Self = serde_json::from_slice(&bytes)?;
        v.validate()?;
        Ok(v)
    }
    pub fn save_new(&self, path: impl AsRef<Path>) -> Result<(), PlaytestError> {
        self.validate()?;
        write_json_new(path, self)
    }
    pub fn validate(&self) -> Result<(), PlaytestError> {
        if self.version != PLAYTEST_VERSION {
            return Err(invalid("unsupported scenario version"));
        }
        if self.inputs.is_empty() || self.inputs.len() > MAX_PLAYTEST_TICKS {
            return Err(invalid("scenario needs1..108000ticks"));
        }
        if self.assertions.len() > 256 {
            return Err(invalid("at most256assertions"));
        }
        self.character
            .validate()
            .map_err(|e| invalid(e.to_string()))?;
        self.camera.validate().map_err(|e| invalid(e.to_string()))?;
        if !self
            .start
            .iter()
            .all(|v| v.is_finite() && v.abs() <= engine_scene::MAX_COORDINATE)
        {
            return Err(invalid("invalid starting capsule centre"));
        }
        let scene = Scene::from_document(&self.scene).map_err(|e| invalid(e.to_string()))?;
        if scene.entities().iter().any(|e| scene.model(*e).is_some()) {
            return Err(invalid(
                "model-backed scenes require the pending resource-ready replay integration",
            ));
        }
        for input in &self.inputs {
            input.validate()?;
        }
        for a in &self.assertions {
            if a.tick() == 0 || a.tick() > self.inputs.len() as u64 {
                return Err(invalid("assertion tick outside scenario"));
            }
            if let PlaytestAssertion::Position { target, radius, .. } = a
                && (!target
                    .iter()
                    .all(|v| v.is_finite() && v.abs() <= engine_scene::MAX_COORDINATE)
                    || !radius.is_finite()
                    || *radius < 0.
                    || *radius > engine_scene::MAX_COORDINATE)
            {
                return Err(invalid("invalid assertion target/radius"));
            }
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct RecordedPlayer {
    pub position: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub camera_mode: CameraMode,
    pub stance: PlayerStance,
    pub sprint_energy: f32,
    pub sprinting: bool,
    pub grounded: bool,
}
impl From<PlayerSnapshot> for RecordedPlayer {
    fn from(p: PlayerSnapshot) -> Self {
        Self {
            position: p.position,
            yaw: p.yaw,
            pitch: p.pitch,
            camera_mode: p.camera_mode,
            stance: p.stance,
            sprint_energy: p.sprint_energy,
            sprinting: p.sprinting,
            grounded: p.grounded,
        }
    }
}
impl RecordedPlayer {
    fn validate(&self) -> Result<(), PlaytestError> {
        if !self
            .position
            .iter()
            .all(|v| v.is_finite() && v.abs() <= engine_scene::MAX_COORDINATE)
            || !self.yaw.is_finite()
            || self.yaw.abs() > 1_000_000.
            || !self.pitch.is_finite()
            || self.pitch.abs() > 1.54
            || !self.sprint_energy.is_finite()
            || self.sprint_energy < 0.
            || self.sprint_energy > 1_000_000.
        {
            return Err(invalid("invalid recorded player"));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, Serialize)]
pub struct AssertionResult {
    pub tick: u64,
    pub passed: bool,
    pub detail: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct Divergence {
    pub tick: u64,
    pub expected: RecordedPlayer,
    pub actual: RecordedPlayer,
}
#[derive(Clone, Debug, Serialize)]
pub struct PlaytestReport {
    pub version: u32,
    pub passed: bool,
    pub seed: u64,
    pub completed_ticks: u64,
    pub build_sha256: String,
    pub scenario_sha256: String,
    pub trace_sha256: String,
    pub final_player: RecordedPlayer,
    pub assertions: Vec<AssertionResult>,
    pub first_divergence: Option<Divergence>,
    pub window_created: bool,
    pub physical_device_opened: bool,
    pub scope: &'static str,
}
struct PlayerWorld {
    scene: Scene,
    physics: PhysicsWorld,
    camera: CameraController,
}
impl PlayerWorld {
    fn new(spec: &PlaytestScenario) -> Result<Self, PlaytestError> {
        let mut scene = Scene::from_document(&spec.scene).map_err(|e| invalid(e.to_string()))?;
        let settings = spec
            .character
            .try_into()
            .map_err(|e: engine_physics::CharacterConfigError| invalid(e.to_string()))?;
        let mut camera = CameraController::with_character(spec.camera_mode, settings);
        camera.set_camera_config(
            spec.camera
                .try_into()
                .map_err(|e: engine_core::SettingsError| invalid(e.to_string()))?,
        );
        camera.respawn(spec.start);
        let physics = PhysicsWorld::with_settings(&scene, spec.start, settings);
        scene.take_physics_changes();
        camera.apply_physics_correction(physics.position());
        Ok(Self {
            scene,
            physics,
            camera,
        })
    }
    fn step(&mut self, input: &ReplayInput) -> Result<RecordedPlayer, PlaytestError> {
        if !self.camera.set_playtest_look(input.look[0], input.look[1]) {
            return Err(invalid("invalid look"));
        }
        let actions = input.actions.restore()?;
        player_step::sync(&mut self.scene, &mut self.physics, &mut self.camera);
        player_step::update(
            &mut self.camera,
            &mut self.physics,
            &actions,
            Duration::from_nanos(PLAYTEST_STEP_NANOS),
        );
        let player: RecordedPlayer = self.camera.player_snapshot().into();
        player.validate()?;
        Ok(player)
    }
}
fn assertion(a: &PlaytestAssertion, p: &RecordedPlayer) -> AssertionResult {
    let (passed, detail) = match a {
        PlaytestAssertion::Position { target, radius, .. } => {
            let distance = p
                .position
                .iter()
                .zip(target)
                .map(|(a, b)| (f64::from(*a) - f64::from(*b)).powi(2))
                .sum::<f64>()
                .sqrt();
            (
                distance <= f64::from(*radius),
                format!("distance={distance:.9},radius={radius}"),
            )
        }
        PlaytestAssertion::Grounded { expected, .. } => (
            p.grounded == *expected,
            format!("grounded={},expected={expected}", p.grounded),
        ),
        PlaytestAssertion::Stance { expected, .. } => (
            p.stance == *expected,
            format!("stance={:?},expected={expected:?}", p.stance),
        ),
    };
    AssertionResult {
        tick: a.tick(),
        passed,
        detail,
    }
}
pub fn record_playtest(
    spec: &PlaytestScenario,
    path: impl AsRef<Path>,
) -> Result<PlaytestReport, PlaytestError> {
    spec.validate()?;
    let build = build_digest()?;
    let scenario = digest(&serde_json::to_vec(spec)?);
    let mut writer = trace::Writer::new(
        path.as_ref(),
        &build,
        &scenario,
        spec.inputs.len(),
        spec.seed,
    )?;
    let mut world = PlayerWorld::new(spec)?;
    let mut results = Vec::new();
    let mut last: RecordedPlayer = world.camera.player_snapshot().into();
    for (i, input) in spec.inputs.iter().enumerate() {
        let tick = i as u64 + 1;
        last = world.step(input)?;
        writer.tick(tick, input, &last)?;
        for a in spec.assertions.iter().filter(|a| a.tick() == tick) {
            results.push(assertion(a, &last));
        }
    }
    let trace = writer.finish()?;
    Ok(PlaytestReport {
        version: PLAYTEST_VERSION,
        passed: results.iter().all(|r| r.passed),
        seed: spec.seed,
        completed_ticks: spec.inputs.len() as u64,
        build_sha256: build,
        scenario_sha256: scenario,
        trace_sha256: trace,
        final_player: last,
        assertions: results,
        first_divergence: None,
        window_created: false,
        physical_device_opened: false,
        scope: "engine fixed-step movement; game/plugins/assets/rendering not executed",
    })
}
pub fn replay_playtest(
    spec: &PlaytestScenario,
    path: impl AsRef<Path>,
) -> Result<PlaytestReport, PlaytestError> {
    spec.validate()?;
    let build = build_digest()?;
    let scenario = digest(&serde_json::to_vec(spec)?);
    let tape = trace::load(
        path.as_ref(),
        &build,
        &scenario,
        spec.inputs.len(),
        spec.seed,
    )?;
    let mut world = PlayerWorld::new(spec)?;
    let mut results = Vec::new();
    let mut last: RecordedPlayer = world.camera.player_snapshot().into();
    let mut divergence = None;
    let mut completed = 0;
    for frame in tape.frames {
        last = world.step(&frame.input)?;
        completed = frame.tick;
        for a in spec.assertions.iter().filter(|a| a.tick() == frame.tick) {
            results.push(assertion(a, &last));
        }
        if last != frame.player {
            divergence = Some(Divergence {
                tick: frame.tick,
                expected: frame.player,
                actual: last.clone(),
            });
            break;
        }
    }
    for a in spec.assertions.iter().filter(|a| a.tick() > completed) {
        results.push(AssertionResult {
            tick: a.tick(),
            passed: false,
            detail: "not executed after replay divergence".into(),
        });
    }
    Ok(PlaytestReport {
        version: PLAYTEST_VERSION,
        passed: divergence.is_none() && results.iter().all(|r| r.passed),
        seed: spec.seed,
        completed_ticks: completed,
        build_sha256: build,
        scenario_sha256: scenario,
        trace_sha256: tape.digest,
        final_player: last,
        assertions: results,
        first_divergence: divergence,
        window_created: false,
        physical_device_opened: false,
        scope: "engine fixed-step movement; game/plugins/assets/rendering not executed",
    })
}
pub fn write_failure_new(
    path: impl AsRef<Path>,
    error: &PlaytestError,
) -> Result<(), PlaytestError> {
    write_json_new(
        path,
        &serde_json::json!({"version":PLAYTEST_VERSION,"passed":false,"error":error.to_string().chars().take(2048).collect::<String>(),"window_created":false,"physical_device_opened":false}),
    )
}
#[cfg(test)]
mod tests;
