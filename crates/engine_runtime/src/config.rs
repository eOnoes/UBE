use engine_core::{CameraConfig, RenderSettings, WindowSettings};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::input::InputMap;
use engine_physics::CharacterConfig;
use engine_scene::Scene;

use crate::{CameraMode, game::GamePlugin, simulation::SceneUpdate};
#[cfg(test)]
mod component_registry_tests;
mod settings;

#[cfg(all(test, feature = "development-watch"))]
mod watch_tests {
    use super::*;
    #[test]
    fn app_watch_defaults_follow_build_profile_and_disabling_cooking_also_disables_watching() {
        let config = AppConfig::new("watch configuration");
        assert_eq!(
            config.asset_server_config().development_watch.is_some(),
            cfg!(debug_assertions)
        );
        let config = config.with_development_cook_cache(None);
        assert!(config.asset_server_config().development_watch.is_none());
        assert!(
            config
                .asset_server_config()
                .development_cook_cache
                .is_none()
        );
        let config = config
            .with_development_cook_cache(Some("target/asset-cache".into()))
            .with_development_watch(Some(Default::default()));
        assert!(config.asset_server_config().validate().is_ok());
    }
}

/// Application-facing runtime configuration.
pub struct AppConfig {
    title: String,
    identity: Option<crate::save_format::GameIdentity>,
    user_data_base: Option<PathBuf>,
    prepared_user_data: Option<crate::user_data::UserDataPaths>,
    persistent_settings: bool,
    pub(crate) settings_menu_key: Option<crate::input::InputKey>,
    save_options: Option<crate::save_control::SaveOptions>,
    save_backend_factory: Option<std::sync::Arc<dyn crate::save_backend::SaveBackendFactory>>,
    save_factory: Option<Box<dyn crate::save_runtime::GameSaveFactory>>,
    asset_root: Option<PathBuf>,
    captured_assets: Option<engine_assets::PinnedAssetRoot>,
    simulation_seed: u64,
    playtest_session: Option<crate::playtest::live::LiveSessionConfig>,
    ui_font: Option<String>,
    scene_from_root: bool,
    window: WindowSettings,
    render: RenderSettings,
    camera: CameraConfig,
    scene_path: PathBuf,
    initial_scene: Option<Scene>,
    component_registry: std::sync::Arc<crate::ComponentRegistry>,
    components_prepared: bool,
    scene_update: Option<SceneUpdate>,
    game_plugin: Option<Box<dyn GamePlugin>>,
    audio_output: engine_audio::AudioOutputSettings,
    audio_policy_explicit: bool,
    footstep_sound_path: Option<PathBuf>,
    sound_effects: Vec<(String, PathBuf)>,
    streaming_sounds: Vec<(
        String,
        PathBuf,
        engine_audio::streaming::AudioStreamSettings,
    )>,
    sound_policies: std::collections::HashMap<String, engine_audio::SoundPolicy>,
    footstep_policy: engine_audio::SoundPolicy,
    workspace_scene_path: PathBuf,
    pub(crate) world_catalog_path: Option<String>,
    camera_mode: CameraMode,
    pub(crate) player_start: Option<([f32; 3], [f32; 2])>,
    character: CharacterConfig,
    input_map: InputMap,
    collision_layers: engine_scene::CollisionLayerCatalog,
    ui_scale: f32,
    assets: engine_assets::AssetServerConfig,
    asset_commit: engine_assets::CommitBudget,
    frame_draws: engine_render::FrameDrawLimits,
    pose_cache_bytes: usize,
    memory_budgets: crate::MemoryBudgets,
}

#[cfg(test)]
#[test]
fn player_start_rejects_invalid_positions_and_directions() {
    let start = |p, yaw, pitch| AppConfig::new("start").with_player_start(p, yaw, pitch);
    assert!(start([0., 0., f32::NAN], 0., 0.).is_err());
    assert!(start([crate::MAX_COORDINATE + 1., 0., 0.], 0., 0.).is_err());
    assert!(start([0.; 3], f32::INFINITY, 0.).is_err());
    assert!(start([0.; 3], 0., 1.6).is_err());
    assert!(start([-4., 0.91, 8.], 0.5, -0.25).is_ok());
}

impl AppConfig {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            identity: None,
            user_data_base: None,
            prepared_user_data: None,
            persistent_settings: false,
            settings_menu_key: None,
            save_options: None,
            save_backend_factory: None,
            save_factory: None,
            asset_root: None,
            captured_assets: None,
            simulation_seed: 0,
            playtest_session: None,
            ui_font: None,
            scene_from_root: true,
            window: WindowSettings::default(),
            render: RenderSettings::default(),
            camera: CameraConfig::default(),
            scene_path: PathBuf::from("scenes/orbit.scene.json"),
            initial_scene: None,
            component_registry: Default::default(),
            components_prepared: false,
            scene_update: None,
            game_plugin: None,
            audio_output: Default::default(),
            audio_policy_explicit: false,
            footstep_sound_path: Some(PathBuf::from("audio/footstep.wav")),
            sound_effects: Vec::new(),
            streaming_sounds: Vec::new(),
            sound_policies: Default::default(),
            footstep_policy: Default::default(),
            world_catalog_path: None,
            workspace_scene_path: PathBuf::from("artifacts/runtime/edited.scene.json"),
            camera_mode: CameraMode::default(),
            player_start: None,
            character: CharacterConfig::default(),
            input_map: InputMap::default(),
            collision_layers: Default::default(),
            ui_scale: 1.0,
            assets: engine_assets::AssetServerConfig {
                development_watch: cfg!(all(feature = "development-watch", debug_assertions))
                    .then(Default::default),
                development_cook_cache: if cfg!(all(feature = "development-cook", debug_assertions))
                {
                    Some(PathBuf::from("target/asset-cache"))
                } else {
                    None
                },
                ..Default::default()
            },
            memory_budgets: Default::default(),
            asset_commit: Default::default(),
            frame_draws: Default::default(),
            pose_cache_bytes: 64 * 1024 * 1024,
        }
    }

    /// Selects the stable per-game storage namespace; no filesystem IO occurs here.
    pub fn with_identity(
        mut self,
        studio: &str,
        game: &str,
    ) -> Result<Self, crate::user_data::UserDataError> {
        self.identity = Some(
            crate::save_format::GameIdentity::new(studio, game)
                .map_err(crate::user_data::UserDataError::Invalid)?,
        );
        self.prepared_user_data = None;
        Ok(self)
    }
    /// Overrides the roaming base for portable hosts and isolated tests.
    pub fn with_user_data_base(mut self, base: impl Into<PathBuf>) -> Self {
        self.user_data_base = Some(base.into());
        self.prepared_user_data = None;
        self
    }
    pub fn game_identity(&self) -> Option<&crate::save_format::GameIdentity> {
        self.identity.as_ref()
    }
    pub fn with_save_control(
        mut self,
        handle: crate::save_control::SaveHandle,
        game_version: impl Into<String>,
    ) -> Self {
        self.save_options = Some(crate::save_control::SaveOptions {
            handle,
            version: game_version.into(),
        });
        self
    }
    /// Replace worker storage (for example, an observed SaveFs in acceptance).
    /// Root validation and owner-thread candidate publication stay unchanged.
    pub fn with_save_backend_factory(
        mut self,
        factory: impl crate::save_backend::SaveBackendFactory + 'static,
    ) -> Self {
        self.save_backend_factory = Some(std::sync::Arc::new(factory));
        self
    }
    pub(crate) fn take_save_backend_factory(
        &mut self,
    ) -> std::sync::Arc<dyn crate::save_backend::SaveBackendFactory> {
        self.save_backend_factory
            .take()
            .unwrap_or_else(|| std::sync::Arc::new(crate::save_backend::NativeSaveBackendFactory))
    }
    pub fn with_save_factory(
        mut self,
        factory: impl crate::save_runtime::GameSaveFactory + 'static,
    ) -> Self {
        self.save_factory = Some(Box::new(factory));
        self
    }
    pub(crate) fn take_save_options(&mut self) -> Option<crate::save_control::SaveOptions> {
        self.save_options.take()
    }
    pub(crate) fn take_save_factory(
        &mut self,
    ) -> Option<Box<dyn crate::save_runtime::GameSaveFactory>> {
        self.save_factory.take()
    }
    pub(crate) fn validate_save_configuration(&self) -> Result<(), crate::RuntimeError> {
        let invalid = crate::RuntimeError::asset_settings;
        let Some(options) = &self.save_options else {
            if self.save_backend_factory.is_some() {
                return Err(invalid("save backend factory requires save control"));
            }
            if self.save_factory.is_some() {
                return Err(invalid("save factory requires save control"));
            }
            return Ok(());
        };
        let identity = self
            .identity
            .clone()
            .ok_or_else(|| invalid("save control requires a game identity"))?;
        crate::save_format::GameSaveCodec::new(identity)
            .encode(1, &options.version, 0, 0, b"")
            .map_err(|e| invalid(&e))?;
        if self.scene_update.is_some() {
            return Err(invalid(
                "complete saves do not support opaque SceneUpdate closure state; use persistent components and GamePlugin",
            ));
        }
        if self.game_plugin.is_some() != self.save_factory.is_some() {
            return Err(invalid(
                "game plugins with save control require a fresh game save factory",
            ));
        }
        Ok(())
    }
    pub(crate) fn adopt_saved_session(&mut self, session: &crate::save_runtime::SessionState) {
        self.simulation_seed = session.seed;
        self.character = session.character;
        self.camera = session.camera;
        self.camera_mode = session.view.mode;
    }
    pub fn user_data_paths(&self) -> Option<&crate::user_data::UserDataPaths> {
        self.prepared_user_data.as_ref()
    }
    /// Creates only studio/game and its saves/logs directories. Existing files are preserved.
    pub fn initialize_user_data(
        &mut self,
    ) -> Result<Option<&crate::user_data::UserDataPaths>, crate::user_data::UserDataError> {
        let Some(identity) = self.identity.as_ref() else {
            if self.user_data_base.is_some() {
                return Err(crate::user_data::UserDataError::Invalid(
                    "explicit user-data base requires a game identity".into(),
                ));
            }
            return Ok(None);
        };
        self.prepared_user_data = Some(match &self.user_data_base {
            Some(base) => crate::user_data::UserDataPaths::from_base(base, identity)?,
            None => crate::user_data::UserDataPaths::from_roaming(identity)?,
        });
        Ok(self.prepared_user_data.as_ref())
    }

    /// Enable/disable automatic worker cooking; requires the development-cook build feature.
    pub fn with_development_cook_cache(mut self, path: Option<PathBuf>) -> Self {
        if path.is_none() {
            self.assets.development_watch = None;
        }
        self.assets.development_cook_cache = path;
        self
    }
    pub fn with_development_watch(
        mut self,
        watch: Option<engine_assets::DevelopmentWatchConfig>,
    ) -> Self {
        self.assets.development_watch = watch;
        self
    }
    pub fn with_development_cook_policy(mut self, policy: engine_assets::CookCachePolicy) -> Self {
        self.assets.development_cook_policy = policy;
        self
    }
    pub fn with_model_pose_cache_bytes(mut self, bytes: usize) -> Self {
        self.pose_cache_bytes = bytes;
        self
    }
    pub fn model_pose_cache_bytes(&self) -> usize {
        self.pose_cache_bytes
    }
    pub fn with_frame_draw_limits(mut self, limits: engine_render::FrameDrawLimits) -> Self {
        self.frame_draws = limits;
        self
    }
    pub fn frame_draw_limits(&self) -> engine_render::FrameDrawLimits {
        self.frame_draws
    }
    pub fn with_asset_server_config(mut self, settings: engine_assets::AssetServerConfig) -> Self {
        self.assets = settings;
        self
    }
    pub fn asset_server_config(&self) -> &engine_assets::AssetServerConfig {
        &self.assets
    }
    pub fn with_memory_budgets(mut self, budgets: crate::MemoryBudgets) -> Self {
        self.memory_budgets = budgets;
        self
    }
    pub fn memory_budgets(&self) -> crate::MemoryBudgets {
        self.memory_budgets
    }
    pub fn with_asset_commit_budget(mut self, budget: engine_assets::CommitBudget) -> Self {
        self.asset_commit = budget;
        self
    }
    pub fn asset_commit_budget(&self) -> engine_assets::CommitBudget {
        self.asset_commit
    }
    pub fn with_asset_root(mut self, root: impl Into<PathBuf>) -> Self {
        self.captured_assets = None;
        self.asset_root = Some(root.into());
        self
    }
    pub fn asset_root(&self) -> Option<&Path> {
        self.asset_root.as_deref()
    }
    /// Explicit root-relative font. Missing/invalid explicit fonts are startup errors.
    pub fn with_ui_font(mut self, path: impl Into<String>) -> Self {
        self.ui_font = Some(path.into());
        self
    }
    pub fn ui_font(&self) -> Option<&str> {
        self.ui_font.as_deref()
    }
    pub fn with_scene_asset(mut self, path: impl Into<String>) -> Self {
        self.scene_path = PathBuf::from(path.into());
        self.scene_from_root = true;
        self.initial_scene = None;
        self
    }
    pub(crate) fn scene_from_root(&self) -> bool {
        self.scene_from_root
    }

    pub fn with_window_settings(mut self, settings: WindowSettings) -> Self {
        self.window = settings;
        self
    }
    pub fn with_render_settings(mut self, settings: RenderSettings) -> Self {
        self.render = settings;
        self
    }
    pub fn with_camera_config(mut self, settings: CameraConfig) -> Self {
        self.camera = settings;
        self
    }
    pub fn window_settings(&self) -> WindowSettings {
        self.window
    }
    pub fn render_settings(&self) -> RenderSettings {
        self.render
    }
    pub fn camera_config(&self) -> CameraConfig {
        self.camera
    }
    pub(crate) fn validate_settings(&self) -> Result<(), crate::RuntimeError> {
        self.validate_save_configuration()?;
        self.audio_output
            .validate()
            .map_err(crate::RuntimeError::audio_settings)?;
        self.footstep_policy
            .validate()
            .map_err(|e| crate::RuntimeError::asset_settings(&e.to_string()))?;
        let mut names = std::collections::HashSet::new();
        for name in self
            .sound_effects
            .iter()
            .map(|(name, _)| name)
            .chain(self.streaming_sounds.iter().map(|(name, _, _)| name))
        {
            if name.is_empty() || !names.insert(name) {
                return Err(crate::RuntimeError::asset_settings(
                    "sound names must be nonempty and unique across clips and streams",
                ));
            }
        }
        for (_, _, settings) in &self.streaming_sounds {
            settings
                .validate()
                .map_err(|e| crate::RuntimeError::asset_settings(&e.to_string()))?;
        }
        for (name, policy) in &self.sound_policies {
            policy
                .validate()
                .map_err(|e| crate::RuntimeError::asset_settings(&e.to_string()))?;
            if !names.contains(name) {
                return Err(crate::RuntimeError::asset_settings(&format!(
                    "sound policy references unregistered sound {name:?}"
                )));
            }
        }
        if self.pose_cache_bytes > 512 * 1024 * 1024 {
            return Err(crate::RuntimeError::asset_settings(
                "model pose cache maximum is 512 MiB",
            ));
        }
        self.frame_draws
            .validate()
            .map_err(|e| crate::RuntimeError::render(e.into()))?;
        self.assets
            .validate()
            .map_err(crate::RuntimeError::asset_server)?;
        if self.asset_commit.bytes > 0 && self.asset_commit.bytes < 4 {
            return Err(crate::RuntimeError::asset_settings(
                "positive GPU upload allowance must be at least four bytes",
            ));
        }
        if std::time::Instant::now()
            .checked_add(self.asset_commit.time)
            .is_none()
        {
            return Err(crate::RuntimeError::asset_settings(
                "asset commit time allowance is too large",
            ));
        }

        self.window
            .validate()
            .and_then(|_| self.render.validate())
            .and_then(|_| self.camera.validate())
            .map_err(crate::RuntimeError::settings)
    }

    /// Uses validated movement, capsule and slope settings at runtime startup.
    pub fn with_character(mut self, character: CharacterConfig) -> Self {
        self.character = character;
        self
    }

    pub(crate) fn character(&self) -> CharacterConfig {
        self.character
    }

    /// Accessibility multiplier on top of native display scaling. Validated before startup.
    pub fn with_ui_scale(mut self, scale: f32) -> Self {
        self.ui_scale = scale;
        self
    }
    pub fn ui_scale(&self) -> f32 {
        self.ui_scale
    }
    pub(crate) fn validate_ui_scale(&self) -> Result<(), crate::RuntimeError> {
        if !self.ui_scale.is_finite() || !(0.5..=3.0).contains(&self.ui_scale) {
            return Err(crate::RuntimeError::ui_scale());
        }
        Ok(())
    }

    pub fn with_input_map(mut self, map: InputMap) -> Self {
        self.input_map = map;
        self
    }
    /// Names an explicit stable game layer slot (0..16). Saved masks retain their
    /// bit identity if new names are added; keep assignments stable across releases.
    pub fn with_collision_layer(
        mut self,
        slot: u8,
        name: impl Into<String>,
    ) -> Result<Self, engine_scene::CollisionLayerError> {
        self.collision_layers.register(slot, name)?;
        Ok(self)
    }
    pub fn collision_layers(&self) -> &engine_scene::CollisionLayerCatalog {
        &self.collision_layers
    }
    pub(crate) fn settings_input_map(&self) -> &InputMap {
        &self.input_map
    }
    pub(crate) fn take_input_map(&mut self) -> InputMap {
        if self.settings_menu_key.is_some() {
            self.input_map.clone()
        } else {
            std::mem::take(&mut self.input_map)
        }
    }

    pub fn with_scene_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.scene_path = path.into();
        self.scene_from_root = false;
        self.initial_scene = None;
        self
    }

    /// Starts with an application-built scene instead of reading the configured scene path.
    pub fn with_scene(mut self, scene: Scene) -> Self {
        self.component_registry = scene.component_registry().clone();
        self.components_prepared = false;
        self.initial_scene = Some(scene);
        self
    }

    /// Runs an application scene control after each fixed simulation step.
    pub fn with_scene_update(mut self, update: impl FnMut(&mut Scene, Duration) + 'static) -> Self {
        self.scene_update = Some(Box::new(update));
        self
    }

    /// Installs renderer-neutral application gameplay hooks.
    pub fn with_game_plugin(mut self, plugin: impl GamePlugin) -> Self {
        self.components_prepared = false;
        self.game_plugin = Some(Box::new(plugin));
        self
    }
    /// The last with_scene/with_component_registry call selects the initial schema.
    pub fn with_component_registry(
        mut self,
        registry: std::sync::Arc<crate::ComponentRegistry>,
    ) -> Self {
        self.component_registry = registry;
        self.components_prepared = false;
        self
    }
    pub fn component_registry(&self) -> &std::sync::Arc<crate::ComponentRegistry> {
        &self.component_registry
    }
    pub(crate) fn prepare_component_registry(&mut self) -> Result<(), crate::ComponentError> {
        if self.components_prepared {
            return Ok(());
        }
        let mut registry = (*self.component_registry).clone();
        if let Some(plugin) = self.game_plugin.as_mut() {
            plugin.register_components(&mut registry)?;
        }
        let registry = std::sync::Arc::new(registry);
        if let Some(scene) = self.initial_scene.as_mut() {
            scene.bind_component_registry(registry.clone())?;
        }
        self.component_registry = registry;
        self.components_prepared = true;
        Ok(())
    }

    /// Optional audio is the default. Required fails startup if its first open fails.
    /// Explicit Disabled stays disabled when sound bindings are added afterward.
    pub fn with_audio_output(mut self, settings: engine_audio::AudioOutputSettings) -> Self {
        self.audio_output = settings;
        self.audio_policy_explicit = true;
        self
    }
    pub fn audio_output_settings(&self) -> engine_audio::AudioOutputSettings {
        self.audio_output
    }
    fn enable_implicit_audio(&mut self) {
        if !self.audio_policy_explicit {
            self.audio_output.policy = engine_audio::AudioOutputPolicy::Optional;
        }
    }

    /// Registers a WAV clip for gameplay-context and feedback sound requests.
    pub fn with_sound_effect(mut self, name: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        self.enable_implicit_audio();
        self.sound_effects.push((name.into(), path.into()));
        self
    }
    /// Registers streamed WAV/Ogg music or ambience for ordinary SoundRequest/EmitterRequest.
    pub fn with_streaming_sound(self, name: impl Into<String>, path: impl Into<PathBuf>) -> Self {
        self.with_streaming_sound_settings(name, path, Default::default())
    }
    pub fn with_streaming_sound_settings(
        mut self,
        name: impl Into<String>,
        path: impl Into<PathBuf>,
        settings: engine_audio::streaming::AudioStreamSettings,
    ) -> Self {
        self.enable_implicit_audio();
        self.streaming_sounds
            .push((name.into(), path.into(), settings));
        self
    }
    pub fn streaming_sounds(
        &self,
    ) -> &[(
        String,
        PathBuf,
        engine_audio::streaming::AudioStreamSettings,
    )] {
        &self.streaming_sounds
    }
    /// Aliases of the same asset must use identical policies; admission is shared.
    pub fn with_sound_policy(
        mut self,
        name: impl Into<String>,
        policy: engine_audio::SoundPolicy,
    ) -> Self {
        self.sound_policies.insert(name.into(), policy);
        self
    }
    pub fn with_footstep_sound_policy(mut self, policy: engine_audio::SoundPolicy) -> Self {
        self.footstep_policy = policy;
        self
    }
    pub(crate) fn sound_policy(&self, name: &str) -> engine_audio::SoundPolicy {
        self.sound_policies.get(name).copied().unwrap_or_default()
    }
    pub(crate) fn footstep_sound_policy(&self) -> engine_audio::SoundPolicy {
        self.footstep_policy
    }

    /// Selects the WAV clip used for grounded character footsteps.
    pub fn with_footstep_sound_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.enable_implicit_audio();
        self.footstep_sound_path = Some(path.into());
        self
    }

    /// Clears sound bindings and disables output. Registering a new sound afterward
    /// selects optional output. To keep registered clips available with the device
    /// disabled, set an explicit disabled policy through `with_audio_output`.
    pub fn without_audio(mut self) -> Self {
        self.audio_output.policy = engine_audio::AudioOutputPolicy::Disabled;
        self.audio_policy_explicit = false;
        self.footstep_sound_path = None;
        self.sound_effects.clear();
        self.streaming_sounds.clear();
        self.sound_policies.clear();
        self
    }

    /// Load a registered .world.json alongside the base scene. Ctrl+Shift+S
    /// publishes the selected file-backed district when using loose assets.
    pub fn with_world_catalog(mut self, asset_path: impl Into<String>) -> Self {
        self.world_catalog_path = Some(asset_path.into());
        self
    }

    /// Selects the scene file written by F5 and read by F9 in the debug inspector.
    pub fn with_workspace_scene_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.workspace_scene_path = path.into();
        self
    }

    /// Places the standing capsule center in world metres at startup. Yaw and
    /// pitch are in radians; zero looks horizontally along negative Z.
    pub fn with_player_start(
        mut self,
        position: [f32; 3],
        yaw: f32,
        pitch: f32,
    ) -> Result<Self, crate::RuntimeError> {
        if !position
            .iter()
            .all(|v| v.is_finite() && v.abs() <= crate::MAX_COORDINATE)
        {
            return Err(crate::RuntimeError::asset_settings(
                "invalid player start position",
            ));
        }
        if !crate::camera_controller::valid_look(yaw, pitch) {
            return Err(crate::RuntimeError::asset_settings(
                "invalid player start direction",
            ));
        }
        self.player_start = Some((position, [yaw, pitch]));
        Ok(self)
    }

    /// Selects the initial gameplay camera. V cycles modes at runtime.
    pub fn with_camera_mode(mut self, mode: CameraMode) -> Self {
        self.camera_mode = mode;
        self
    }

    /// Captured loose/private pack bytes remain owned through all runtime root clones.
    pub fn with_captured_assets(mut self, root: engine_assets::PinnedAssetRoot) -> Self {
        self.set_captured_assets(root);
        self
    }
    pub(crate) fn set_captured_assets(&mut self, root: engine_assets::PinnedAssetRoot) {
        self.asset_root = Some(root.origin().to_path_buf());
        self.captured_assets = Some(root);
    }
    pub fn with_simulation_seed(mut self, seed: u64) -> Self {
        self.simulation_seed = seed;
        self
    }
    pub fn with_playtest_session(
        mut self,
        session: crate::playtest::live::LiveSessionConfig,
    ) -> Self {
        self.playtest_session = Some(session);
        self
    }
    pub(crate) fn take_playtest_session(
        &mut self,
    ) -> Option<crate::playtest::live::LiveSessionConfig> {
        self.playtest_session.take()
    }
    #[cfg(feature = "playtest-headless")]
    pub(crate) fn playtest_report_path(&self) -> Option<&Path> {
        self.playtest_session.as_ref().map(|s| s.report_path())
    }
    pub fn simulation_seed(&self) -> u64 {
        self.simulation_seed
    }
    pub(crate) fn resolve_asset_root(
        &self,
    ) -> Result<engine_assets::AssetRoot, engine_assets::AssetPathError> {
        self.captured_assets.as_ref().map_or_else(
            || engine_assets::AssetRoot::discover(self.asset_root()),
            |r| Ok(r.root().clone()),
        )
    }
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn scene_path(&self) -> &Path {
        &self.scene_path
    }

    pub fn footstep_sound_path(&self) -> Option<&Path> {
        self.footstep_sound_path.as_deref()
    }

    pub fn sound_effects(&self) -> &[(String, PathBuf)] {
        &self.sound_effects
    }

    pub fn workspace_scene_path(&self) -> &Path {
        &self.workspace_scene_path
    }

    pub fn camera_mode(&self) -> CameraMode {
        self.camera_mode
    }

    pub(crate) fn take_initial_scene(&mut self) -> Option<Scene> {
        self.initial_scene.take()
    }

    pub(crate) fn take_scene_update(&mut self) -> Option<SceneUpdate> {
        self.scene_update.take()
    }

    pub(crate) fn take_game_plugin(&mut self) -> Option<Box<dyn GamePlugin>> {
        self.game_plugin.take()
    }
}

impl Default for AppConfig {
    fn default() -> Self {
        Self::new(format!(
            "{} — {}",
            engine_core::ENGINE_NAME,
            engine_core::RELEASE_VERSION
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_policy_defaults_and_legacy_binding_builders_are_explicit() {
        use engine_audio::{AudioOutputPolicy as Policy, AudioOutputSettings};
        assert_eq!(
            AppConfig::new("default").audio_output_settings().policy,
            Policy::Optional
        );
        let disabled = AppConfig::new("disabled").without_audio();
        assert_eq!(disabled.audio_output_settings().policy, Policy::Disabled);
        assert!(disabled.sound_effects().is_empty() && disabled.footstep_sound_path().is_none());
        // Preserve the established pattern: disable default footsteps, then add effects.
        let effects = disabled.with_sound_effect("probe", "audio/footstep.wav");
        assert_eq!(effects.audio_output_settings().policy, Policy::Optional);
        assert!(effects.footstep_sound_path().is_none());
        let explicit = effects
            .with_audio_output(AudioOutputSettings {
                policy: Policy::Disabled,
                ..Default::default()
            })
            .with_footstep_sound_path("audio/footstep.wav");
        assert_eq!(explicit.audio_output_settings().policy, Policy::Disabled);
        let required = explicit.with_audio_output(AudioOutputSettings {
            policy: Policy::Required,
            ..Default::default()
        });
        assert_eq!(required.audio_output_settings().policy, Policy::Required);
        assert_eq!(
            required.without_audio().audio_output_settings().policy,
            Policy::Disabled
        );
    }

    #[test]
    fn invalid_audio_settings_fail_before_native_or_asset_startup() {
        use engine_audio::AudioOutputSettings;
        for retry_interval in [
            Duration::ZERO,
            Duration::from_millis(99),
            Duration::from_secs(61),
        ] {
            let error = crate::run(
                AppConfig::new("must not open")
                    .with_asset_root("nonexistent-audio-preflight-root")
                    .with_audio_output(AudioOutputSettings {
                        retry_interval,
                        ..Default::default()
                    }),
            )
            .unwrap_err();
            assert!(crate::asset_runtime::describe_error(&error).contains("audio retry interval"));
        }
    }

    #[test]
    fn invalid_frame_draw_limits_fail_before_opening_a_native_window() {
        let app = AppConfig::new("must not open").with_frame_draw_limits(
            engine_render::FrameDrawLimits {
                staging_bytes: 0,
                ..Default::default()
            },
        );
        let error = crate::run(app).unwrap_err();
        let text = crate::asset_runtime::describe_error(&error);
        assert!(text.contains("invalid frame draw limits"), "{text}");
    }
    #[test]
    fn asset_service_and_upload_settings_are_validated_before_native_startup() {
        let defaults = AppConfig::default();
        assert_eq!(defaults.asset_server_config().workers, 2);
        assert_eq!(defaults.asset_commit_budget().bytes, 32 * 1024 * 1024);
        assert_eq!(
            defaults.asset_commit_budget().time,
            Duration::from_millis(2)
        );
        assert!(
            crate::run(AppConfig::new("must not open").with_asset_server_config(
                engine_assets::AssetServerConfig {
                    workers: 1,
                    ..Default::default()
                }
            ))
            .is_err()
        );
        for bytes in [1, 2, 3] {
            assert!(
                crate::run(AppConfig::new("must not open").with_asset_commit_budget(
                    engine_assets::CommitBudget {
                        bytes,
                        ..Default::default()
                    }
                ))
                .is_err()
            );
        }
        assert!(
            AppConfig::new("paused uploads")
                .with_asset_commit_budget(engine_assets::CommitBudget {
                    bytes: 0,
                    ..Default::default()
                })
                .validate_settings()
                .is_ok()
        );
    }
    #[test]
    fn asset_and_filesystem_scene_inputs_are_deliberately_distinct() {
        let c = AppConfig::new("x")
            .with_asset_root("game-data")
            .with_ui_font("fonts/custom.ttf");
        assert_eq!(c.asset_root(), Some(Path::new("game-data")));
        assert_eq!(c.ui_font(), Some("fonts/custom.ttf"));
        assert!(c.scene_from_root());
        assert!(!c.with_scene_path("authored.scene.json").scene_from_root());
        assert!(
            AppConfig::new("x")
                .with_scene_asset("scenes/level.json")
                .scene_from_root()
        );
    }
    #[test]
    fn all_startup_settings_reject_bad_input_before_opening_window() {
        assert!(
            crate::run(
                AppConfig::new("invalid").with_window_settings(WindowSettings {
                    width: 0,
                    ..Default::default()
                })
            )
            .is_err()
        );
        assert!(
            crate::run(
                AppConfig::new("invalid").with_render_settings(RenderSettings {
                    clear_color: [f64::NAN; 4],
                    ..Default::default()
                })
            )
            .is_err()
        );
        assert!(
            crate::run(AppConfig::new("invalid").with_camera_config(CameraConfig {
                near_plane: 0.0,
                ..Default::default()
            }))
            .is_err()
        );
    }
    #[test]
    fn ui_scale_rejects_bad_values_before_starting_a_native_window() {
        for scale in [f32::NAN, f32::INFINITY, 0.0, 0.49, 3.01] {
            assert!(crate::run(AppConfig::new("must not open").with_ui_scale(scale)).is_err());
        }
        assert!(
            AppConfig::new("test")
                .with_ui_scale(1.5)
                .validate_ui_scale()
                .is_ok()
        );
    }
    #[test]
    fn application_can_supply_scene_and_fixed_step_update() {
        let scene = Scene::new();
        let mut config = AppConfig::new("Test")
            .with_scene(scene.clone())
            .with_scene_update(|_, _| {});

        assert_eq!(
            config.take_initial_scene().unwrap().to_document().unwrap(),
            scene.to_document().unwrap()
        );
        assert!(config.take_scene_update().is_some());
    }

    #[test]
    fn audio_path_is_configurable_and_can_be_disabled() {
        let config = AppConfig::new("Test").with_footstep_sound_path("assets/custom.wav");
        assert_eq!(
            config.footstep_sound_path(),
            Some(Path::new("assets/custom.wav"))
        );
        assert_eq!(config.without_audio().footstep_sound_path(), None);
    }

    #[test]
    fn public_identity_and_initial_camera_are_configurable() {
        let default = AppConfig::default();
        assert_eq!(
            default.title(),
            format!(
                "{} — {}",
                engine_core::ENGINE_NAME,
                engine_core::RELEASE_VERSION
            )
        );
        assert_eq!(default.camera_mode(), CameraMode::FirstPerson);
        assert_eq!(
            AppConfig::new("Test")
                .with_camera_mode(CameraMode::TopDown)
                .camera_mode(),
            CameraMode::TopDown
        );
    }

    #[test]
    fn scene_path_is_application_configurable() {
        let config = AppConfig::new("Test").with_scene_path("assets/example.scene.json");

        assert_eq!(config.scene_path(), Path::new("assets/example.scene.json"));
    }
}

#[cfg(test)]
mod captured_root_tests {
    use super::*;
    #[test]
    fn typed_capture_and_seed_survive_config_then_latest_explicit_root_clears_capture() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../artifacts")
            .canonicalize()
            .unwrap();
        let source = base.join(format!(
            "config-snapshot-test-{}",
            engine_core::AssetId::random().unwrap()
        ));
        std::fs::create_dir(&source).unwrap();
        std::fs::write(source.join("x.bin"), b"old").unwrap();
        let root = engine_assets::AssetRoot::select(Some(&source), None, &source, &source).unwrap();
        let pin = root.pin_for_replay(Default::default()).unwrap();
        let private = pin.root().path().to_path_buf();
        let config = AppConfig::new("typed source")
            .with_captured_assets(pin)
            .with_simulation_seed(123);
        assert_eq!(config.simulation_seed(), 123);
        let resolved = config.resolve_asset_root().unwrap();
        assert_eq!(resolved.path(), private);
        std::fs::write(source.join("x.bin"), b"new").unwrap();
        assert_eq!(&*resolved.read_view("x.bin", 8).unwrap(), b"old");
        let config = config.with_asset_root(&source);
        assert_eq!(
            &*config
                .resolve_asset_root()
                .unwrap()
                .read_view("x.bin", 8)
                .unwrap(),
            b"new"
        );
        drop(config);
        drop(resolved);
        assert!(!private.exists());
        assert_eq!(
            source.canonicalize().unwrap().parent(),
            Some(base.as_path())
        );
        assert!(
            source
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("config-snapshot-test-")
        );
        std::fs::remove_dir_all(source).unwrap();
    }
}
