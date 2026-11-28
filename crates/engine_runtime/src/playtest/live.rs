//! Controlled native sessions. The CPU scenario API remains separate.
use super::*;
use std::{fs::File, path::PathBuf, time::Instant};
mod codec;
#[cfg(test)]
mod tests;
const VERSION: u32 = 1;
const MAX_GAME_STATE: usize = 16 * 1024;

/// Diagnostic sessions require disabled physical audio and explicit plugin state.
#[derive(Clone, Debug)]
pub struct LiveSessionConfig {
    trace: PathBuf,
    report: PathBuf,
    record_ticks: Option<usize>,
    screenshots: Vec<super::screenshots::ScreenshotRequest>,
    scene_assertions: Vec<super::scene_assertions::SceneAssertion>,
    log_capture: Option<super::logs::LogCapture>,
    pub(crate) asset_limits: engine_assets::AssetSnapshotLimits,
    resource_timeout: Duration,
}
impl LiveSessionConfig {
    #[cfg(feature = "playtest-headless")]
    pub(crate) fn report_path(&self) -> &Path {
        &self.report
    }
    pub fn record(trace: impl Into<PathBuf>, report: impl Into<PathBuf>, ticks: usize) -> Self {
        Self {
            trace: trace.into(),
            report: report.into(),
            record_ticks: Some(ticks),
            screenshots: Vec::new(),
            scene_assertions: Vec::new(),
            log_capture: None,
            asset_limits: Default::default(),
            resource_timeout: Duration::from_secs(30),
        }
    }
    pub fn replay(trace: impl Into<PathBuf>, report: impl Into<PathBuf>) -> Self {
        Self {
            trace: trace.into(),
            report: report.into(),
            record_ticks: None,
            screenshots: Vec::new(),
            scene_assertions: Vec::new(),
            log_capture: None,
            asset_limits: Default::default(),
            resource_timeout: Duration::from_secs(30),
        }
    }
    pub fn with_screenshots(
        mut self,
        requests: Vec<super::screenshots::ScreenshotRequest>,
    ) -> Self {
        self.screenshots = requests;
        self
    }
    pub fn with_scene_assertions(
        mut self,
        checks: Vec<super::scene_assertions::SceneAssertion>,
    ) -> Self {
        self.scene_assertions = checks;
        self
    }
    pub fn with_asset_limits(mut self, limits: engine_assets::AssetSnapshotLimits) -> Self {
        self.asset_limits = limits;
        self
    }
    /// Maximum continuous wait for assets, audio bindings and navigation before
    /// consuming a tick. Default30s; validated1ms..1hour at session preparation.
    /// This does not extend the headless runner's overall observed wall budget.
    pub fn with_resource_timeout(mut self, timeout: Duration) -> Self {
        self.resource_timeout = timeout;
        self
    }
    pub fn with_log_assertions(mut self, capture: super::logs::LogCapture) -> Self {
        self.log_capture = Some(capture);
        self
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Identity {
    build: String,
    assets: String,
    settings: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) checkpoint_tick: Option<u64>,
    seed: u64,
}
impl Identity {
    pub(crate) fn new(config: &crate::AppConfig, assets: &str) -> Result<Self, PlaytestError> {
        Ok(Self {
            build: build_digest()?,
            checkpoint_tick: None,
            assets: assets.into(),
            settings: digest(&serde_json::to_vec(&(
                config.character(),
                config.camera_config(),
                config.camera_mode(),
                config.simulation_seed(),
                config.collision_layers(),
            ))?),
            seed: config.simulation_seed(),
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation {
    pub player: RecordedPlayer,
    pub scene_sha256: String,
    pub game_state: Option<String>,
}
impl Observation {
    pub(crate) fn capture(
        scene: &Scene,
        player: PlayerSnapshot,
        plugin: Option<&dyn crate::GamePlugin>,
    ) -> Result<Self, PlaytestError> {
        let game_state = match plugin {
            Some(plugin) => Some(
                plugin
                    .playtest_state()
                    .ok_or_else(|| invalid("live playtest plugins must supply playtest_state"))?,
            ),
            None => None,
        };
        // Include transient generations as well as all persisted scene fields/poses.
        // Stable-ID assertions run separately without changing the trace wire format.
        let entities = scene.entities();
        if entities.len() > 65536 {
            return Err(invalid("live scene observation exceeds65536entities"));
        }
        let handles: Vec<_> = entities
            .into_iter()
            .map(|e| (e.index(), e.generation()))
            .collect();
        struct HashWriter {
            hash: Sha256,
            bytes: usize,
        }
        impl Write for HashWriter {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                if bytes.len() > MAX_PLAYTEST_BYTES.saturating_sub(self.bytes) {
                    return Err(std::io::Error::other("scene observation exceeds64MiB"));
                }
                self.hash.update(bytes);
                self.bytes += bytes.len();
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let mut hash = HashWriter {
            hash: Sha256::new(),
            bytes: 0,
        };
        serde_json::to_writer(
            &mut hash,
            &(
                scene
                    .to_document()
                    .map_err(|error| invalid(error.to_string()))?,
                handles,
            ),
        )?;
        let value = Self {
            player: player.into(),
            scene_sha256: format!("{:x}", hash.hash.finalize()),
            game_state,
        };
        value.validate()?;
        Ok(value)
    }
    fn validate(&self) -> Result<(), PlaytestError> {
        self.player.validate()?;
        if !sha_valid(&self.scene_sha256)
            || self
                .game_state
                .as_ref()
                .is_some_and(|s| s.len() > MAX_GAME_STATE)
        {
            return Err(invalid(
                "invalid scene fingerprint or game state exceeds16KiB",
            ));
        }
        Ok(())
    }
}
// Traces written before viewport recording used square interaction queries.
fn legacy_viewport_aspect() -> f32 {
    1.0
}
fn validate_viewport_aspect(aspect: f32) -> Result<(), PlaytestError> {
    if !aspect.is_finite() || aspect <= 0.0 {
        return Err(invalid("live viewport aspect must be finite and positive"));
    }
    Ok(())
}
fn sha_valid(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Frame {
    tick: u64,
    #[serde(default = "legacy_viewport_aspect")]
    viewport_aspect: f32,
    input: ReplayInput,
    after: Observation,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Header {
    version: u32,
    step_nanos: u64,
    sample_version: u32,
    identity: Identity,
    ticks: usize,
    initial: Observation,
}
#[derive(Clone, Debug, Serialize)]
pub struct LiveDivergence {
    pub tick: u64,
    pub expected_player: RecordedPlayer,
    pub actual_player: RecordedPlayer,
    pub expected_scene_sha256: String,
    pub actual_scene_sha256: String,
    pub expected_game_state: Option<String>,
    pub actual_game_state: Option<String>,
}
#[derive(Clone, Debug, Serialize)]
pub struct CheckpointResult {
    pub completed_tick: u64,
    pub generation: u64,
    pub snapshot_sha256: String,
}
#[derive(Clone, Debug, Serialize)]
pub struct LiveReport {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checkpoint: Option<CheckpointResult>,
    pub log_assertion: Option<super::logs::LogReport>,
    pub scene_assertions: Vec<super::scene_assertions::SceneAssertionResult>,
    pub execution: &'static str,
    pub window_created: bool,
    pub physical_device_opened: bool,
    pub screenshots: Vec<super::screenshots::ScreenshotResult>,
    pub version: u32,
    pub passed: bool,
    pub mode: &'static str,
    pub completed_ticks: u64,
    pub expected_ticks: usize,
    pub build_sha256: String,
    pub assets_sha256: String,
    pub settings_sha256: String,
    pub trace_sha256: Option<String>,
    pub first_divergence: Option<LiveDivergence>,
    pub error: Option<String>,
    pub physical_audio_disabled: bool,
    pub scope: &'static str,
}
enum Mode {
    Record(Option<codec::Writer>),
    Replay(codec::Tape),
}
pub(crate) struct Session {
    checkpoint: Option<CheckpointResult>,
    execution: &'static str,
    window_created: bool,
    #[cfg(feature = "playtest-headless")]
    report_cache: Option<LiveReport>,
    mode: Mode,
    screenshots: super::screenshots::Manager,
    logs: Option<super::logs::ActiveCapture>,
    scene_assertions: super::scene_assertions::Manager,
    identity: Identity,
    report: File,
    expected: usize,
    completed: u64,
    started: bool,
    finished: Option<bool>,
    trace_sha256: Option<String>,
    divergence: Option<LiveDivergence>,
    waiting: Option<Instant>,
    resource_timeout: Duration,
}
impl Session {
    pub(crate) fn prepare(
        config: LiveSessionConfig,
        identity: Identity,
    ) -> Result<Self, PlaytestError> {
        if config.resource_timeout < Duration::from_millis(1)
            || config.resource_timeout > Duration::from_secs(3600)
        {
            return Err(invalid("live resource timeout must be1ms..1hour"));
        }
        if config
            .record_ticks
            .is_some_and(|n| n == 0 || n > MAX_PLAYTEST_TICKS)
        {
            return Err(invalid("live recording needs1..108000ticks"));
        }
        let mut report = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&config.report)?;
        let prepared = (|| -> Result<_, PlaytestError> {
            let logs = config
                .log_capture
                .map(super::logs::LogCapture::begin)
                .transpose()?;
            let (mode, ticks, sha) = if let Some(ticks) = config.record_ticks {
                (
                    Mode::Record(Some(codec::Writer::new(&config.trace)?)),
                    ticks,
                    None,
                )
            } else {
                let tape = codec::load(&config.trace, &identity)?;
                let ticks = tape.header.ticks;
                let sha = tape.digest.clone();
                (Mode::Replay(tape), ticks, Some(sha))
            };
            let screenshots = super::screenshots::Manager::new(config.screenshots, ticks)?;
            let assertions = super::scene_assertions::Manager::new(config.scene_assertions, ticks)?;
            Ok((mode, ticks, sha, screenshots, logs, assertions))
        })();
        let (mode, expected, trace_sha256, screenshots, logs, assertions) = match prepared {
            Ok(value) => value,
            Err(error) => {
                serde_json::to_writer_pretty(
                    &mut report,
                    &serde_json::json!({"version":VERSION,"passed":false,"error":error.to_string(),"completed_ticks":0,"window_created":false,"physical_device_opened":false}),
                )?;
                report.sync_all()?;
                return Err(error);
            }
        };
        Ok(Self {
            execution: "native",
            window_created: false,
            #[cfg(feature = "playtest-headless")]
            report_cache: None,
            checkpoint: None,
            mode,
            screenshots,
            logs,
            scene_assertions: assertions,
            identity,
            report,
            expected,
            completed: 0,
            started: false,
            finished: None,
            trace_sha256,
            divergence: None,
            waiting: None,
            resource_timeout: config.resource_timeout,
        })
    }
    pub(crate) fn check_scene(&mut self, tick: u64, scene: &Scene) -> Result<(), PlaytestError> {
        self.scene_assertions.check(tick, scene)
    }
    pub(crate) fn is_replay(&self) -> bool {
        matches!(self.mode, Mode::Replay(_))
    }
    #[cfg(feature = "playtest-headless")]
    pub(crate) fn checkpoint_restored(&mut self, result: CheckpointResult) {
        self.checkpoint = Some(result);
    }
    #[cfg(feature = "playtest-headless")]
    pub(crate) fn headless(&mut self) {
        self.execution = "headless";
    }
    pub(crate) fn note_window(&mut self) {
        self.window_created = true;
    }
    #[cfg(feature = "playtest-headless")]
    pub(crate) fn ticks(&self) -> usize {
        self.expected
    }
    #[cfg(feature = "playtest-headless")]
    pub(crate) fn completed(&self) -> u64 {
        self.completed
    }
    #[cfg(feature = "playtest-headless")]
    pub(crate) fn take_report(&mut self) -> Option<LiveReport> {
        self.report_cache.take()
    }
    pub(crate) fn needs_initial(&self) -> bool {
        !self.started
    }
    pub(crate) fn initial_look(&self) -> Option<[f32; 2]> {
        match &self.mode {
            Mode::Replay(tape) => Some([
                tape.header.initial.player.yaw,
                tape.header.initial.player.pitch,
            ]),
            Mode::Record(_) => None,
        }
    }
    pub(crate) fn done(&self) -> bool {
        self.state_done()
            || self
                .logs
                .as_ref()
                .is_some_and(super::logs::ActiveCapture::failed)
    }
    fn state_done(&self) -> bool {
        (self.completed == self.expected as u64 && !self.screenshots.pending())
            || self.divergence.is_some()
            || self.screenshots.failed()
    }
    pub(crate) fn resources(&mut self, ready: bool) -> Result<bool, PlaytestError> {
        if ready {
            self.waiting = None;
            return Ok(true);
        }
        let since = self.waiting.get_or_insert_with(Instant::now);
        if since.elapsed() > self.resource_timeout {
            return Err(invalid(format!(
                "live playtest resource readiness exceeded{}milliseconds",
                self.resource_timeout.as_millis()
            )));
        }
        Ok(false)
    }
    pub(crate) fn start(&mut self, initial: Observation) -> Result<(), PlaytestError> {
        if self.started {
            return Ok(());
        }
        initial.validate()?;
        match &mut self.mode {
            Mode::Record(Some(writer)) => writer.header(&Header {
                version: VERSION,
                step_nanos: PLAYTEST_STEP_NANOS,
                sample_version: crate::SimulationTick::ALGORITHM_VERSION,
                identity: self.identity.clone(),
                ticks: self.expected,
                initial,
            })?,
            Mode::Replay(tape) if tape.header.initial != initial => {
                return Err(invalid("live initial player/scene/game state mismatch"));
            }
            Mode::Replay(_) => {}
            Mode::Record(None) => return Err(invalid("recording already finalized")),
        }
        self.started = true;
        Ok(())
    }
    pub(crate) fn input(
        &self,
        tick: u64,
        actions: impl FnOnce() -> ActionState,
        look: [f32; 2],
        viewport_aspect: f32,
    ) -> Result<(ReplayInput, f32), PlaytestError> {
        if !self.started || self.done() || tick != self.completed + 1 {
            return Err(invalid("invalid live input boundary"));
        }
        match &self.mode {
            Mode::Record(_) => {
                validate_viewport_aspect(viewport_aspect)?;
                Ok((ReplayInput::capture(&actions(), look)?, viewport_aspect))
            }
            Mode::Replay(tape) => {
                let frame = &tape.frames[self.completed as usize];
                Ok((frame.input.clone(), frame.viewport_aspect))
            }
        }
    }
    pub(crate) fn observe(
        &mut self,
        tick: u64,
        (input, viewport_aspect): (ReplayInput, f32),
        after: Observation,
    ) -> Result<bool, PlaytestError> {
        if !self.started || self.state_done() || tick != self.completed + 1 {
            return Err(invalid("invalid live observation boundary"));
        }
        after.validate()?;
        input.validate()?;
        validate_viewport_aspect(viewport_aspect)?;
        match &mut self.mode {
            Mode::Record(Some(writer)) => writer.tick(&Frame {
                tick,
                viewport_aspect,
                input,
                after,
            })?,
            Mode::Replay(tape) => {
                let expected = &tape.frames[self.completed as usize].after;
                if *expected != after {
                    self.divergence = Some(LiveDivergence {
                        tick,
                        expected_player: expected.player.clone(),
                        actual_player: after.player.clone(),
                        expected_scene_sha256: expected.scene_sha256.clone(),
                        actual_scene_sha256: after.scene_sha256,
                        expected_game_state: expected.game_state.clone(),
                        actual_game_state: after.game_state,
                    });
                }
            }
            Mode::Record(None) => return Err(invalid("recording already finalized")),
        }
        self.completed = tick;
        if self.divergence.is_some() {
            return Err(invalid(format!("live replay diverged at tick{tick}")));
        }
        self.screenshots.reached(tick);
        Ok(!self.done() && !self.screenshots.pending())
    }
    pub(crate) fn capture_pending(&self) -> bool {
        self.screenshots.pending()
    }
    pub(crate) fn capture_aspect(&self) -> Option<f32> {
        self.screenshots.pending_aspect()
    }
    pub(crate) fn freeze_capture_camera(&mut self, camera: engine_render::Camera) {
        self.screenshots.freeze(camera);
    }
    pub(crate) fn capture_view(
        &self,
    ) -> Result<Option<super::screenshots::CaptureView>, PlaytestError> {
        self.screenshots.view()
    }
    pub(crate) fn accept_capture(
        &mut self,
        frame: engine_render::CapturedFrame,
    ) -> Result<(), PlaytestError> {
        self.screenshots.accept(frame)
    }
    pub(crate) fn fail_capture(&mut self, error: &str) {
        self.screenshots.fail(error);
    }
    pub(crate) fn finish(&mut self, error: Option<String>) -> Result<bool, PlaytestError> {
        if let Some(passed) = self.finished {
            return Ok(passed);
        }
        let mut error = error.map(|s| s.chars().take(4096).collect::<String>());
        let log_assertion = self.logs.take().map(|mut logs| logs.finish());
        if log_assertion.as_ref().is_some_and(|r| !r.passed) && error.is_none() {
            error = Some("no-error-log assertion failed; inspect log_assertion".into());
        }
        if !self.done() && error.is_none() {
            error = Some("live session closed before all ticks completed".into());
        }
        if self.completed == self.expected as u64
            && error.is_none()
            && let Mode::Record(writer) = &mut self.mode
            && let Some(writer) = writer.take()
        {
            match writer.finish(self.completed as usize) {
                Ok(sha) => self.trace_sha256 = Some(sha),
                Err(e) => error = Some(e.to_string()),
            }
        }
        if !self.scene_assertions.all_passed() && error.is_none() {
            error = Some("scene assertions failed or were not reached".into());
        }
        let passed = self.completed == self.expected as u64
            && self.divergence.is_none()
            && error.is_none()
            && self.screenshots.all_passed();
        let report = LiveReport {
            checkpoint: self.checkpoint.take(),
            log_assertion,
            scene_assertions: self.scene_assertions.results(),
            execution: self.execution,
            window_created: self.window_created,
            physical_device_opened: false,
            screenshots: self.screenshots.results(),
            version: VERSION,
            passed,
            mode: if self.is_replay() { "replay" } else { "record" },
            completed_ticks: self.completed,
            expected_ticks: self.expected,
            build_sha256: self.identity.build.clone(),
            assets_sha256: self.identity.assets.clone(),
            settings_sha256: self.identity.settings.clone(),
            trace_sha256: self.trace_sha256.clone(),
            first_divergence: self.divergence.clone(),
            error,
            physical_audio_disabled: true,
            scope: "controlled native fixed-step player/scene/explicit-game-state; same-build/same-machine",
        };
        self.finished = Some(false);
        serde_json::to_writer_pretty(&mut self.report, &report)?;
        self.report.write_all(b"\n")?;
        self.report.sync_all()?;
        self.finished = Some(passed);
        #[cfg(feature = "playtest-headless")]
        {
            self.report_cache = Some(report);
        }
        Ok(passed)
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        if self.finished.is_none()
            && let Err(error) = self.finish(Some("live session dropped before finalization".into()))
        {
            tracing::warn!(%error, "live playtest failure report could not be finalized");
        }
    }
}
