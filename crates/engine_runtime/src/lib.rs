pub mod camera_obstruction;
pub mod diagnostics;
#[cfg(feature = "playtest-headless")]
pub mod headless_game;
#[cfg(feature = "profiling")]
pub mod profiling;
pub mod save_backend;
pub mod save_control;
pub mod save_format;
pub mod save_fs;
pub mod save_runtime;
pub mod save_store;
pub mod settings;
mod settings_menu;
pub mod user_data;
pub use engine_scene::migration;
#[cfg(all(test, feature = "resource-churn"))]
mod modular_kit_proof;
#[cfg(feature = "resource-churn")]
mod resource_churn;
#[cfg(feature = "resource-churn")]
pub use resource_churn::{ResourceChurnConfig, run_resource_churn};
mod material_runtime;
mod mesh_runtime;
#[cfg(any(feature = "resource-churn", feature = "playtest-headless"))]
mod process_memory;
pub use material_runtime::MaterialBindingStats;
mod resources;
/// Optional offline tooling for game-owned schema validation and packaging.
#[cfg(feature = "asset-tools")]
pub mod asset_tools {
    pub use engine_assets::pack::PackWriteReport;
    pub use engine_assets::pack_builder::{build_pack_with_registry, check_pack_with_registry};
    pub use engine_assets::prefab::load_prefab_blueprint;
    pub use engine_assets::validation::{
        AssetMetrics, ValidationReport, check_assets_with_registry,
    };
}
pub use asset_runtime::ModelPoseStats;
pub use engine_core::{
    AffineTransform, ModelNodeSelector, ModelNodeTransform, ModelPose, ModelPoseError,
};
pub use engine_core::{
    AntiAliasing, CameraCollisionConfig, CameraConfig, PresentPreference, PresentationMode,
    PresentationStatus, RenderSettings, SettingsError, SunShadowSettings, WindowMode,
    WindowSettings,
};
pub use engine_render::{DrawMemory, FrameDrawLimitError, FrameDrawLimits, FrameDrawStats};
pub use resources::{AssetView, GameContext};
mod asset_runtime;
mod audio_runtime;
pub use asset_runtime::{load_scene_from_asset_root, load_scene_from_asset_root_with_registry};
pub use audio_runtime::{AudioStats, register_sound_loader, register_stream_loader};
pub use engine_assets::prefab::{PrefabAsset, load_prefab_blueprint};
pub use engine_assets::{AssetScope, AssetScopeMonitor};
pub use engine_assets::{animation, rig};
mod camera_controller;
mod camera_mode;
mod config;
mod debug;
mod error;
mod game;
mod game_hud;
mod gameplay_context;
pub use gameplay_context::{
    CommandError, CommandOutcome, CommandTicket, GameClock, GameEvent, GameplayContext,
    MAX_GAMEPLAY_COMMANDS,
};
mod gameplay_step;
mod navigation_runtime;
pub use engine_render::{DebugLine, MAX_DEBUG_LINES};
pub use navigation_runtime::{
    NAV_ENDPOINT_ADMISSIONS, NAV_ENDPOINT_OPERATIONS, NAV_SEARCH_OPERATIONS, NAV_SEARCH_QUANTUM,
    NAV_SEPARATION_CHECKS, NavigationAgentStatus, NavigationEvent, NavigationProfileStatus,
    NavigationStats,
};
pub use navigation_runtime::{
    NavigationDebugGeometry, NavigationDebugOptions, NavigationDebugStats,
};
pub mod input;
mod interpolation;
mod live_runtime;
mod memory;
pub use memory::{MemoryBudgets, MemoryCounter};
mod movement_audio;
mod player_step;
pub mod playtest;
mod screenshot_runtime;
mod simulation;
mod simulation_tick;
pub use simulation_tick::SimulationTick;
mod ui;

pub use camera_mode::CameraMode;
pub use config::AppConfig;
pub use engine_assets::world_catalog::WorldCatalog;
pub use engine_core::{CARGO_PACKAGE_VERSION, ENGINE_NAME, ENGINE_SHORT_NAME, RELEASE_VERSION};
use engine_physics::ValidatedCharacterConfig;
pub use engine_physics::{ActorDrive, ActorError, ActorSnapshot, ActorStats, ActorStatus};
pub use engine_physics::{BodyCommand, BodyCommandError, DynamicsError, DynamicsStepReport};
pub use engine_physics::{
    CharacterConfig, CharacterConfigError, CharacterState, CharacterStateError, PlayerStance,
};
pub use engine_physics::{JointStats, JointStatus};
pub use engine_physics::{
    MAX_PHYSICS_EVENT_PAIRS, MAX_PHYSICS_EVENTS, PhysicsEvent, PhysicsEventConfig,
    PhysicsEventError, PhysicsEventKind, PhysicsEventState, PhysicsPair,
};
pub use engine_physics::{
    MAX_QUERY_EXCLUSIONS, MAX_QUERY_HITS, PhysicsQueries, PhysicsQueryError, PhysicsQueryFilter,
    QueryHit, QueryPose, QueryShape, SensorSelection,
};
pub use engine_scene::ColliderShape;
pub use engine_scene::{ActorDefinition, ActorMotorFrame, ActorMotorState, MAX_ACTORS};
pub use engine_scene::{AudioEmitter, SceneLight};
pub use engine_scene::{BodyFrame, CellTransition, WorldCell, WorldCellFile, WorldStreamer};
pub use engine_scene::{BodyKind, BodyMass, BodyMotion, RigidBody};
pub use engine_scene::{
    BoxCollider, ColliderError, Component, ComponentApplyReport, ComponentCodec,
    ComponentDescriptor, ComponentError, ComponentField, ComponentFieldKind, ComponentInspection,
    ComponentPolicy, ComponentRecord, ComponentRegistry, ComponentValue, Entity, EntityRef,
    IdentityError, KeepTransform, MAX_COORDINATE, MAX_HIERARCHY_DEPTH, MAX_ORDINARY_ID, MAX_SCALE,
    MAX_SCENE_BYTES, ModelReference, PersistentId, PhysicsChanges, PreparedComponents, QueryStats,
    RemovalStats, SCENE_FORMAT_VERSION, Scene, SceneDataError, SceneDocument, SceneEntity,
    SceneError, SceneFileError, SceneIdentity, SceneMutationError, Transform, WorldTransformStats,
    load_scene, load_scene_with_prefabs, load_scene_with_registry, save_scene, save_scene_atomic,
};
pub use engine_scene::{
    CollisionLayerCatalog, CollisionLayerError, CollisionLayers, CollisionProfile, LayerMask,
    MAX_GAME_COLLISION_LAYERS,
};
pub use engine_scene::{CookedMeshKind, MeshColliderReference, MeshColliderSelection};
pub use engine_scene::{HingeMotor, JointDefinition, JointFrame, JointKind, MAX_PHYSICS_JOINTS};
pub use engine_scene::{
    MAX_NAV_AGENTS, MAX_NAV_PROFILES, NavAgent, NavSettings, NavSettingsError, NavWorldDefinition,
};
pub use engine_scene::{MAX_NAV_OBSTACLES, NavObstacle};
pub use engine_scene::{
    MAX_PREFAB_BYTES, MAX_PREFAB_NESTING, MAX_PREFAB_NODES, PREFAB_FORMAT_VERSION, PrefabAddedNode,
    PrefabBlueprint, PrefabBlueprintNode, PrefabComponentEdit, PrefabComponentPatch,
    PrefabDocument, PrefabError, PrefabInstanceRecord, PrefabLibrary, PrefabMount, PrefabNode,
    PrefabNodeData, PrefabUpdateReport,
};
pub use error::RuntimeError;
pub use game::{
    EmitterRequest, GameFeedback, GamePlugin, HudColorRole, HudMeter, HudModel, HudPanel, HudSlot,
    HudToast, PlayerSnapshot, SoundRequest,
};

use std::collections::HashSet;
use std::fs;
use std::time::Instant;

use asset_runtime::{ReloadOutcome, RuntimeAssets};
use camera_controller::CameraController;
use debug::{DebugCommand, DebugInspector};
pub use engine_assets::{
    AssetId, AssetIdError, AssetKey, AssetMetadata, AssetPathError, AssetPayload, AssetRegistry,
    AssetRequest, AssetRoot, AssetRootSource, AssetServer, AssetServerConfig, AssetState,
    AssetStats, AssetUploader, CacheMaintenanceReport, CollisionCookMode, CollisionStatus,
    CommitBudget, CommitReport, CookAssetKind, CookCachePolicy, Decoded, DevelopmentCookStats,
    DevelopmentWatchConfig, DevelopmentWatchStats, Handle, LoadContext, MeshCollisionData,
    ModelGraph, ModelGraphError, ModelInstance, ModelNode, ModelVertex, RegistryError, ReloadState,
    ResidentAsset, ServerError, StaticModel, TextureData, TexturedMesh, TriangleGeometry,
    UploadAllowance, UploadStep, VirtualAssetPath, WeakHandle, load_static_gltf,
    load_static_gltf_from_root,
};
use engine_audio::AudioOutput;
pub use engine_audio::streaming::{
    AudioStreamInfo, AudioStreamSettings, AudioStreamSource, AudioStreamState, AudioStreamStats,
    StreamAsset, StreamError,
};
pub use engine_audio::{
    AudioBus, AudioDeviceState, AudioDeviceStats, AudioListener, AudioMixError, AudioMixSettings,
    AudioMixStats, AudioOutputInfo, AudioOutputPolicy, AudioOutputSettings,
    AudioOutputSettingsError, DistanceRolloff, DuckingSettings, OfflineVoiceMixer, SoundId,
    SoundPolicy, SpatialError, SpatialSettings, VoiceEnd, VoiceError, VoiceHandle, VoiceLimits,
    VoiceLimitsError, VoiceSettings, VoiceStats,
};
pub use engine_audio::{AudioClip, AudioPlaybackStats, PlaybackTicket};
pub use engine_audio::{StreamLimits, StreamLimitsError};
use engine_core::FrameStats;
use engine_platform::{EventHandler, LoopControl, PlatformEvent, WindowConfig};
use engine_render::Renderer;
use movement_audio::FootstepCadence;
use simulation::Simulation;
use tracing::{info, warn};

/// Runs an application until its native event loop exits.
pub fn run(mut config: AppConfig) -> Result<(), RuntimeError> {
    config.validate_ui_scale()?;
    config.validate_settings()?;
    config
        .initialize_user_data()
        .map_err(RuntimeError::user_data)?;
    config.restore_startup_settings()?;
    let character =
        ValidatedCharacterConfig::try_from(config.character()).map_err(RuntimeError::character)?;
    let input = input::InputSystem::new(config.take_input_map()).map_err(RuntimeError::input)?;
    info!(
        engine = ENGINE_NAME,
        short_name = ENGINE_SHORT_NAME,
        release = RELEASE_VERSION,
        title = config.title(),
        camera_mode = ?config.camera_mode(),
        "starting engine runtime"
    );

    let mut asset_root = config
        .resolve_asset_root()
        .map_err(RuntimeError::asset_path)?;
    let live = live_runtime::prepare(&mut config, &mut asset_root)?;
    info!(root=%asset_root.path().display(),source=?asset_root.source(),available=asset_root.is_packed()||asset_root.path().is_dir(),"asset root selected");
    let asset_registry = if asset_root.is_packed() || asset_root.path().is_dir() {
        AssetRegistry::scan_legacy(&asset_root).map_err(RuntimeError::registry)?
    } else {
        AssetRegistry::default()
    };
    info!(
        registered = asset_registry.len(),
        missing_metadata = asset_registry.missing_metadata().len(),
        "asset registry scanned (legacy paths allowed)"
    );
    let font = ui::load_asset_font(&asset_root, config.ui_font())?;
    let camera_settings = engine_core::ValidatedCameraConfig::try_from(config.camera_config())
        .map_err(RuntimeError::settings)?;
    let mut assets = RuntimeAssets::new(
        asset_root.clone(),
        asset_registry,
        config.asset_server_config().clone(),
    )
    .map_err(RuntimeError::asset_server)?;
    assets
        .server
        .register_prefab_loader(config.component_registry().clone());
    let mut application = EngineApplication::new(
        config,
        character,
        input,
        camera_settings,
        asset_root,
        assets,
        font,
    )?;
    application.live = live;
    let platform_result = engine_platform::run_event_loop(
        WindowConfig::new(application.config.title())
            .with_settings(application.config.window_settings()),
        &mut application,
    );

    let mut final_error = application
        .error
        .take()
        .or_else(|| platform_result.err().map(RuntimeError::platform));
    if let Some(session) = &mut application.live {
        let passed = session
            .finish(final_error.as_ref().map(|e| format!("{e:?}")))
            .map_err(RuntimeError::playtest)?;
        if !passed && final_error.is_none() {
            final_error = Some(RuntimeError::playtest(playtest::invalid(
                "live playtest did not complete successfully",
            )));
        }
    }
    if let Some(error) = final_error {
        tracing::error!(cause = ?error, "engine runtime stopped with an error");
        return Err(error);
    }
    info!("engine runtime stopped");
    Ok(())
}

struct EngineApplication {
    focused: bool,
    live: Option<playtest::live::Session>,
    config: AppConfig,
    asset_root: AssetRoot,
    assets: RuntimeAssets,
    input: input::InputSystem,
    gamepads: Option<input::gamepad::Backend>,
    character: ValidatedCharacterConfig,
    window: Option<engine_platform::NativeWindow>,
    renderer: Option<Renderer>,
    camera_controller: CameraController,
    simulation: Option<Simulation>,
    physics: Option<engine_physics::PhysicsWorld>,
    audio: Option<AudioOutput>,
    sounds: audio_runtime::RuntimeAudio,
    footsteps: FootstepCadence,
    debug: DebugInspector,
    settings_menu: Option<settings_menu::SettingsMenu>,
    game_hud: game_hud::GameHudPresenter,
    ui: ui::UiContext,
    game_plugin: Option<Box<dyn GamePlugin>>,
    gameplay_services: gameplay_context::GameplayServices,
    saves: Option<save_control::SaveCoordinator>,
    invalid_models: HashSet<Entity>,
    last_frame: Option<Instant>,
    frame_stats: FrameStats,
    error: Option<RuntimeError>,
}
impl Drop for EngineApplication {
    fn drop(&mut self) {
        self.saves.take();
    }
}

impl EngineApplication {
    fn new(
        mut config: AppConfig,
        character: ValidatedCharacterConfig,
        input: input::InputSystem,
        camera_settings: engine_core::ValidatedCameraConfig,
        asset_root: AssetRoot,
        assets: RuntimeAssets,
        font: Option<Vec<u8>>,
    ) -> Result<Self, RuntimeError> {
        let mut assets = assets;
        assets.set_pose_limit(config.model_pose_cache_bytes());
        let sounds = audio_runtime::RuntimeAudio::new(&config, &mut assets.server)?;
        let mut camera_controller =
            CameraController::with_character(config.camera_mode(), character);
        camera_controller.set_pointer(input.pointer_settings());
        camera_controller.set_camera_config(camera_settings);
        if let Some((position, [yaw, pitch])) = config.player_start {
            camera_controller.respawn(position);
            camera_controller.set_playtest_look(yaw, pitch);
        }
        let saves = save_control::SaveCoordinator::from_config(&mut config, asset_root.clone())
            .map_err(|e| RuntimeError::asset_settings(&e))?;
        let game_plugin = config.take_game_plugin();
        let ui = ui::UiContext::with_scale_and_font(config.ui_scale(), font);
        Ok(Self {
            focused: false,
            live: None,
            config,
            asset_root,
            assets,
            input,
            gamepads: None,
            character,
            window: None,
            renderer: None,
            camera_controller,
            simulation: None,
            physics: None,
            audio: None,
            sounds,
            footsteps: FootstepCadence::default(),
            debug: DebugInspector::default(),
            settings_menu: None,
            game_hud: game_hud::GameHudPresenter::default(),
            ui,
            game_plugin,
            gameplay_services: Default::default(),
            saves,
            invalid_models: HashSet::new(),
            last_frame: None,
            frame_stats: FrameStats::default(),
            error: None,
        })
    }

    fn fail(&mut self, error: RuntimeError) -> LoopControl {
        self.error = Some(error);
        LoopControl::Exit
    }

    fn sync_physics(&mut self) {
        if let (Some(simulation), Some(physics)) = (&mut self.simulation, &mut self.physics) {
            player_step::sync(simulation.scene_mut(), physics, &mut self.camera_controller);
        }
    }

    fn reset_menu_input(&mut self) -> LoopControl {
        if let Some(pads) = &mut self.gamepads {
            pads.focus(false, &mut self.input);
            pads.focus(self.focused, &mut self.input);
        }
        self.input.clear_physical_history();
        self.camera_controller.clear_input();
        self.last_frame = Some(Instant::now());
        match self.update_cursor() {
            Ok(()) => LoopControl::Continue,
            Err(error) => self.fail(error),
        }
    }
    fn handle_settings_action(&mut self, action: settings_menu::MenuAction) -> LoopControl {
        use settings_menu::MenuAction;
        match action {
            MenuAction::Stay => return LoopControl::Continue,
            MenuAction::Cancel => info!("game settings cancelled"),
            MenuAction::Apply => {
                let Some(menu) = &mut self.settings_menu else {
                    return LoopControl::Continue;
                };
                let previous_window = self.config.window_settings();
                {
                    let present = match self
                        .renderer
                        .as_mut()
                        .filter(|r| {
                            r.presentation_status().requested != menu.draft.render.present_mode
                        })
                        .map(|r| r.prepare_present_preference(menu.draft.render.present_mode))
                        .transpose()
                    {
                        Ok(change) => change,
                        Err(error) => {
                            menu.error = Some(error.to_string());
                            return LoopControl::Continue;
                        }
                    };
                    if let Err(error) = self.config.save_settings_preferences(&menu.draft) {
                        warn!(%error,"game settings save failed");
                        menu.error = Some(error);
                        return LoopControl::Continue;
                    }
                    if let Some(apply) = present {
                        apply();
                    }
                }
                if let Some(renderer) = &mut self.renderer {
                    let requested = menu.draft.render.anti_aliasing;
                    let active = renderer.set_anti_aliasing(requested);
                    info!(?requested, ?active, "anti-aliasing applied");
                }
                if let Some(window) = &self.window {
                    window.apply_window_settings(previous_window, menu.draft.window);
                }
                self.input
                    .adopt_settings_map(self.config.settings_input_map().clone());
                if let Some(audio) = &self.audio
                    && let Err(error) = audio.set_mix(self.config.audio_output_settings().mix)
                {
                    warn!(%error,"saved volume settings could not reach audio output");
                }
                info!(
                    invert_y = self.input.pointer_settings().invert_y,
                    "game settings applied"
                );
            }
        }
        self.settings_menu = None;
        self.reset_menu_input()
    }
    fn after_input_event(&mut self) -> Result<(), RuntimeError> {
        if self
            .input
            .event_pressed_in(input::contexts::GAMEPLAY, input::actions::BACK)
        {
            self.input.cancel_engine_controls();
            self.camera_controller.clear_input();
        }
        self.update_cursor()
    }

    fn update_cursor(&mut self) -> Result<(), RuntimeError> {
        let active = self.focused
            && self.settings_menu.is_none()
            && !self
                .live
                .as_ref()
                .is_some_and(playtest::live::Session::is_replay)
            && self.input.cursor_policy() == input::CursorPolicy::HoldToLook
            && self
                .input
                .held_in(input::contexts::GAMEPLAY, input::actions::LOOK);
        self.camera_controller.set_mouse_look(active);
        self.camera_controller
            .set_pointer(self.input.pointer_settings());
        if let Some(window) = &self.window
            && window.cursor_captured() != active
        {
            window
                .set_cursor_captured(active)
                .map_err(RuntimeError::platform)?;
        }
        Ok(())
    }

    fn advance_gameplay(
        &mut self,
        elapsed: std::time::Duration,
    ) -> Result<engine_core::StepOutcome, RuntimeError> {
        let outcome = gameplay_step::advance(
            self.simulation.as_mut().ok_or_else(|| {
                RuntimeError::asset_settings("gameplay simulation is not initialized")
            })?,
            self.live.as_mut(),
            gameplay_step::World {
                viewport_aspect: self.renderer.as_ref().map_or_else(
                    || gameplay_step::configured_aspect(&self.config),
                    Renderer::aspect_ratio,
                ),
                layers: self.config.collision_layers(),
                physics: self.physics.as_mut().ok_or_else(|| {
                    RuntimeError::asset_settings("gameplay physics is not initialized")
                })?,
                camera: &mut self.camera_controller,
                input: &mut self.input,
                plugin: &mut self.game_plugin,
                services: &mut self.gameplay_services,
                audio: &self.audio,
                sounds: &mut self.sounds,
                assets: &mut self.assets,
                footsteps: &mut self.footsteps,
                seed: self.config.simulation_seed(),
                scripted: None,
                saves: self.saves.as_mut(),
            },
            elapsed,
        )
        .map_err(RuntimeError::playtest)?;
        // Retain external-edit synchronization even on frames with zero fixed ticks.
        self.sync_physics();
        Ok(outcome)
    }

    #[cfg_attr(
        feature = "profiling",
        tracing::instrument(level = "trace", target = "ube::frame", name = "frame", skip_all)
    )]
    fn render_frame(&mut self) -> Result<(), RuntimeError> {
        self.poll_scene_reload();
        self.poll_saves();
        self.poll_editor_prefab();
        if let Some(gamepads) = &mut self.gamepads
            && let Some(button) = gamepads.poll(&mut self.input)
            && let Some(menu) = &mut self.settings_menu
        {
            menu.gamepad_pressed(button);
        }
        let mut presentation_elapsed = std::time::Duration::ZERO;
        let now = Instant::now();
        if let Some(last_frame) = self.last_frame.replace(now)
            && self.settings_menu.is_none()
        {
            let elapsed = now.duration_since(last_frame);
            presentation_elapsed = elapsed;
            if !self
                .live
                .as_ref()
                .is_some_and(playtest::live::Session::is_replay)
            {
                self.camera_controller.handle_gamepad_look(
                    self.input
                        .value_in(input::contexts::GAMEPLAY, input::actions::LOOK_X),
                    self.input
                        .value_in(input::contexts::GAMEPLAY, input::actions::LOOK_Y),
                    elapsed.as_secs_f32().min(0.1),
                    self.input.gamepad_settings().look_radians_per_second,
                );
            }
            let simulation_outcome = self.advance_gameplay(elapsed)?;
            self.camera_controller.update_presentation(elapsed);
            self.update_cursor()?;
            if !simulation_outcome.dropped.is_zero() {
                tracing::debug!(
                    dropped_ms = simulation_outcome.dropped.as_secs_f64() * 1_000.0,
                    "simulation catch-up steps dropped"
                );
            }
            if let Some(statistics) = self.frame_stats.record(elapsed) {
                self.debug.timing = self.frame_stats.latest_distribution();
                tracing::debug!(
                    frames = statistics.frames,
                    fps = statistics.frames_per_second,
                    average_frame_ms = statistics.average_frame_ms,
                    maximum_frame_ms = statistics.maximum_frame_ms,
                    "frame statistics"
                );
            }
        }

        if let (Some(renderer), Some(simulation)) = (&mut self.renderer, &mut self.simulation) {
            renderer.set_gpu_profiling(self.debug.visible());
            self.debug.gpu_sample = renderer.gpu_pass_sample();
            self.assets
                .live
                .sync(simulation.scene(), &mut self.assets.server);
            if let Some(audio) = &self.audio {
                audio.maintain_voices();
            }
            self.sounds.reap();
            self.sounds.update_emitters(simulation.scene());
            let report = self.assets.server.commit(
                self.config.asset_commit_budget(),
                &mut audio_runtime::RuntimeUploader { renderer },
            );
            match if self.saves.as_ref().is_some_and(|s| s.loading()) {
                None
            } else {
                self.assets.poll_watched(simulation.scene())
            } {
                Some(asset_runtime::WatchedOutcome::Ready(scene)) => {
                    simulation.apply_watched_scene(scene);
                    self.camera_controller.reset_interpolation();
                    if let Some(physics) = &mut self.physics {
                        player_step::sync(
                            simulation.scene_mut(),
                            physics,
                            &mut self.camera_controller,
                        );
                    }
                    self.invalid_models.clear();
                    self.debug.set_status("Watched world updated");
                }
                Some(asset_runtime::WatchedOutcome::Rejected(error)) => {
                    warn!(%error,"watched world update rejected; retaining working scene");
                    self.debug.set_status(format!("Watch rejected: {error}"));
                }
                None => {}
            }
            self.assets.refresh_live_poses(simulation.scene());
            self.assets.refresh_live_materials(simulation.scene());
            self.assets.refresh_live_meshes(simulation.scene_mut());
            let stats = self.assets.server.stats();
            self.debug.set_asset_stats(stats, report);
            let audio_stats = self.sounds.stats(&self.assets.server, &self.audio);
            self.debug.set_audio_stats(audio_stats);
            if self.live.is_none()
                && let Some(plugin) = &mut self.game_plugin
            {
                plugin.on_asset_stats(stats, report);
                plugin.on_audio_stats(audio_stats);
                plugin.on_model_pose_stats(self.assets.live.pose_stats());
                plugin.on_material_stats(self.assets.live.material_stats(&self.assets.server));
            }
        }
        if let (Some(session), Some(simulation), Some(renderer)) =
            (&mut self.live, &self.simulation, &mut self.renderer)
            && screenshot_runtime::process(
                session,
                simulation.scene(),
                camera_mode::subject_owner(simulation.scene(), self.physics.as_ref()),
                &mut self.assets,
                renderer,
            )
            .map_err(RuntimeError::playtest)?
        {
            // Readback/PNG work is a diagnostic barrier, not elapsed game time.
            self.last_frame = Some(Instant::now());
        }
        let hud = self.gameplay_services.hud.clone().or_else(|| {
            self.game_plugin
                .as_ref()
                .map(|plugin| plugin.hud_with_input(self.input.map()))
        });
        if let Some(hud) = &hud {
            self.game_hud.update(hud, self.ui.time());
        }
        if let (Some(renderer), Some(simulation)) = (&mut self.renderer, &mut self.simulation) {
            self.assets
                .present_characters(
                    simulation.scene(),
                    simulation.interpolation_alpha(),
                    renderer,
                    false,
                )
                .map_err(|e| RuntimeError::asset_settings(&e))?;
            let mut camera_ready = self.camera_controller.player_snapshot().camera_mode
                != CameraMode::ThirdPerson
                || (!simulation.scene().physics_changes_pending()
                    && simulation.scene().mesh_colliders_resolved());
            let camera = if camera_ready {
                match self.camera_controller.render_camera_obstructed(
                    self.physics.as_ref().expect("initialized physics"),
                    simulation.interpolation_alpha(),
                    renderer.aspect_ratio(),
                    presentation_elapsed,
                ) {
                    Ok(camera) => camera,
                    Err(error) => {
                        camera_ready = false;
                        self.debug
                            .set_status(format!("Camera view unavailable: {error}"));
                        self.camera_controller
                            .render_camera(simulation.interpolation_alpha())
                    }
                }
            } else {
                self.debug
                    .set_status("Camera waiting for synchronized collision");
                self.camera_controller
                    .render_camera(simulation.interpolation_alpha())
            };
            let debug_output = self
                .window
                .as_ref()
                .filter(|_| {
                    self.settings_menu.is_some()
                        || self.debug.visible()
                        || self.game_plugin.is_some()
                })
                .map(|window| {
                    let size = window.size();
                    self.ui.frame(
                        size.width,
                        size.height,
                        window.scale_factor() as f32,
                        |context| {
                            if let Some(menu) = &mut self.settings_menu {
                                menu.draw(context);
                            } else if self.debug.visible() {
                                if camera_ready {
                                    self.debug.show_handles(
                                        context,
                                        simulation.scene(),
                                        &camera,
                                        [size.width, size.height],
                                    );
                                } else {
                                    self.debug.interrupt_drag();
                                }
                                self.debug.draw(
                                    context,
                                    simulation.scene(),
                                    self.assets.registry(),
                                );
                            } else if let Some(hud) = &hud {
                                self.game_hud.draw(context, hud);
                            }
                        },
                    )
                });
            let pixel = self.debug.pending_pick.take();
            let mut pick_entities = Vec::new();
            let mut items = Vec::new();
            let subject_owner =
                camera_mode::subject_owner(simulation.scene(), self.physics.as_ref());
            let frame_index = self.assets.frame_model_indices();
            let mut visible =
                simulation.render_model_transforms(subject_owner, camera.subject_fade());
            self.debug.preview_drag(&mut visible);
            for item in self.assets.attached_models(visible) {
                if item.transform.iter().flatten().any(|n| !n.is_finite()) {
                    if self.invalid_models.insert(item.entity) {
                        warn!(path = item.model_path, "non-finite model transform skipped");
                    }
                    continue;
                }
                let model_index = frame_index(item.entity);
                if pixel.is_some() {
                    pick_entities.push(item.entity);
                }
                items.push((
                    engine_render::RenderItem {
                        material_override: self.assets.live.material_binding(
                            item.entity,
                            &self.assets.server,
                            renderer,
                        ),
                        pose: self.assets.live.pose(item.entity, &self.assets.server),
                        model_index,
                        transform: item.transform,
                    },
                    item.coverage,
                ));
            }

            let navigation = match self.gameplay_services.navigation.debug_geometry(
                simulation.scene(),
                self.physics.as_ref().expect("initialized physics"),
                self.debug.navigation_options(),
            ) {
                Ok(geometry) => geometry,
                Err(error) => {
                    self.debug.set_status(format!("Navigation debug: {error}"));
                    NavigationDebugGeometry::default()
                }
            };
            if camera_ready {
                self.sounds.update_listener(&camera, &self.audio);
            }
            self.debug.set_navigation_stats(navigation.stats);
            renderer.set_scene_lighting(&simulation.render_lighting(&camera));
            let items =
                engine_render::RenderItems::WithCoverage(if camera_ready { &items } else { &[] });
            let lines = if camera_ready {
                navigation.lines.as_slice()
            } else {
                &[]
            };
            if let Some((pixel, toggle)) = pixel.filter(|_| camera_ready) {
                match renderer.render_and_pick(&camera, items, lines, debug_output, pixel) {
                    Ok(index) => self.debug.apply_viewport_pick(
                        simulation.scene(),
                        index.and_then(|i| pick_entities.get(i).copied()),
                        toggle,
                    ),
                    Err(engine_render::RenderError::Selection(reason)) => self
                        .debug
                        .set_status(format!("Selection unavailable: {reason}")),
                    Err(error) => return Err(RuntimeError::render(error)),
                }
            } else {
                renderer
                    .render_items(&camera, items, lines, debug_output)
                    .map_err(RuntimeError::render)?;
            }
            self.debug.viewport = self
                .window
                .as_ref()
                .filter(|_| {
                    self.debug.visible() && camera_ready && renderer.frame_draw_stats().presented
                })
                .map(|w| {
                    let size = w.size();
                    [size.width, size.height]
                });
            self.debug.set_render_stats(renderer.frame_draw_stats());
            let memory = self.debug.update_memory(self.config.memory_budgets());
            if self.live.is_none()
                && let Some(plugin) = &mut self.game_plugin
            {
                plugin.on_camera_obstruction(if camera_ready {
                    self.camera_controller.presentation_obstruction()
                } else {
                    None
                });
                if let Some(counters) = memory {
                    plugin.on_memory_counters(counters);
                }
                plugin.on_render_stats(renderer.frame_draw_stats());
            }
        }
        Ok(())
    }

    fn poll_scene_reload(&mut self) {
        match self.assets.poll_reload() {
            Some(ReloadOutcome::Rejected(error)) => {
                if error.contains("asset registry refresh failed") {
                    warn!(%error,"debug asset registry refresh failed");
                } else {
                    warn!(%error,"debug scene load failed");
                }
                self.debug.set_status(format!("Reload rejected: {error}"));
            }
            Some(ReloadOutcome::Ready { scene, path }) => {
                self.gameplay_services.reset();
                self.sounds.cancel_emitters();
                if let Some(simulation) = &mut self.simulation {
                    simulation.replace_scene(scene);
                    self.camera_controller.reset_interpolation();
                    if let Some(plugin) = &mut self.game_plugin {
                        plugin.on_scene_replaced(simulation.scene_mut());
                    }
                    if let Some(physics) = &mut self.physics {
                        physics.replace_scene_collision(simulation.scene());
                        simulation.scene_mut().take_physics_changes();
                        self.camera_controller
                            .apply_physics_correction(physics.position());
                    }
                }
                self.invalid_models.clear();
                self.footsteps = FootstepCadence::default();
                self.debug.scene_replaced();
                self.debug.set_status(format!("Loaded {}", path.display()));
                info!(path=%path.display(),"debug scene loaded");
            }
            None => {}
        }
    }
    fn poll_saves(&mut self) {
        let Some(saves) = self.saves.as_mut() else {
            return;
        };
        let Some(publication) = saves.poll(&mut self.assets) else {
            return;
        };
        let state = match publication.prepared.session() {
            Ok(s) => s,
            Err(e) => {
                saves.reject_publication(publication, e.to_string());
                return;
            }
        };
        let character = match ValidatedCharacterConfig::try_from(state.character) {
            Ok(c) => c,
            Err(e) => {
                saves.reject_publication(publication, e.to_string());
                return;
            }
        };
        let (Some(simulation), Some(physics)) = (&mut self.simulation, &mut self.physics) else {
            saves.reject_publication(publication, "active world is not initialized".into());
            return;
        };
        let mut seed = self.config.simulation_seed();
        if saves.publish(
            publication,
            &mut self.assets,
            save_control::ActiveSession {
                simulation,
                physics,
                camera: &mut self.camera_controller,
                plugin: &mut self.game_plugin,
                seed: &mut seed,
            },
        ) {
            self.gameplay_services.reset();
            self.config.adopt_saved_session(&state);
            self.character = character;
            self.input.reset_for_session();
            self.camera_controller
                .set_pointer(self.input.pointer_settings());
            self.sounds.cancel_session_voices();
            self.footsteps = FootstepCadence::default();
            self.game_hud = game_hud::GameHudPresenter::default();
            self.invalid_models.clear();
            self.debug.scene_replaced();
            self.last_frame = Some(Instant::now());
            self.debug.set_status("Saved game loaded");
            info!(
                completed_tick = state.completed_tick,
                "saved session published"
            );
        }
    }
    fn finish_inspector_edit(&mut self, result: Result<(Entity, Transform), String>) {
        match result {
            Ok((entity, transform)) => {
                self.sync_physics();
                tracing::debug!(
                    entity = entity.index(),
                    generation = entity.generation(),
                    ?transform,
                    "debug entity edited"
                );
            }
            Err(error) => {
                warn!(%error, "debug entity edit failed");
                self.debug.set_status(error);
            }
        }
    }
    fn execute_debug_command(&mut self, command: DebugCommand) -> LoopControl {
        if self.live.is_some() {
            self.debug
                .set_status("Inspector edits and reload are unavailable during a playtest session");
            return LoopControl::Continue;
        }
        self.debug.interrupt_drag();
        match command {
            DebugCommand::PrefabPalette
            | DebugCommand::RemovePrefab
            | DebugCommand::NextPrefab(_)
            | DebugCommand::ErasePrefabFilter
            | DebugCommand::PlacePrefab
            | DebugCommand::ClosePrefab => {
                self.editor_prefab_command(command);
            }
            DebugCommand::History(step) if self.debug.has_prefab_history(step) => {
                self.editor_prefab_command(command);
            }
            DebugCommand::OpenFields => {
                if let Some(sim) = &self.simulation {
                    self.debug.open_fields(sim.scene());
                }
            }
            DebugCommand::CancelDrag => self.debug.set_status("Drag canceled"),
            DebugCommand::MoveHandles | DebugCommand::RotateHandles => {
                self.debug.handle_mode(command)
            }
            DebugCommand::Toggle => {
                self.ui.cancel_pointer();
                let visible = self.debug.toggle();
                self.input.set_inspector_active(visible);
                self.camera_controller.clear_input();
                if let Some(window) = &self.window
                    && let Err(error) = window.set_cursor_captured(false)
                {
                    return self.fail(RuntimeError::platform(error));
                }
                tracing::debug!(visible, "debug inspector visibility changed");
            }
            DebugCommand::SelectNext | DebugCommand::ExtendNext => {
                let selected = self.debug.cycle_selection(
                    self.simulation
                        .as_ref()
                        .expect("debugging requires an initialized simulation")
                        .scene(),
                    command == DebugCommand::ExtendNext,
                );
                tracing::debug!(?selected, "debug entity selection changed");
            }
            DebugCommand::Edit(edit) => {
                let result = self.debug.apply_edit(
                    self.simulation
                        .as_mut()
                        .expect("debugging requires an initialized simulation")
                        .scene_mut(),
                    edit,
                );
                self.finish_inspector_edit(result);
            }
            DebugCommand::History(step) => {
                let scene = self
                    .simulation
                    .as_mut()
                    .expect("debugging requires an initialized simulation")
                    .scene_mut();
                let result = self.debug.apply_history_with_assets(scene, step, |id| {
                    self.assets.registry().path(id).is_some()
                });
                self.finish_inspector_edit(result);
            }
            DebugCommand::PublishDistrict
            | DebugCommand::NewDistrict
            | DebugCommand::ChooseGrid(_)
            | DebugCommand::CreateDistrict
            | DebugCommand::CancelDistrict => self.editor_district_command(command),
            DebugCommand::Save => {
                let path = self.config.workspace_scene_path().to_path_buf();
                let result = (|| {
                    if let Some(parent) = path.parent() {
                        fs::create_dir_all(parent).map_err(|error| {
                            format!(
                                "failed to create scene directory {}: {error}",
                                parent.display()
                            )
                        })?;
                    }
                    let mut saved = self.simulation.as_ref().unwrap().scene().clone();
                    asset_runtime::enrich_scene(&mut saved, self.assets.registry())
                        .map_err(|error| error.to_string())?;
                    save_scene_atomic(&path, &saved).map_err(|error| error.to_string())
                })();
                match result {
                    Ok(()) => {
                        info!(path = %path.display(), "debug scene saved");
                        self.debug.set_status(format!("Saved {}", path.display()));
                    }
                    Err(error) => {
                        warn!(path = %path.display(), %error, "debug scene save failed");
                        self.debug.set_status(error);
                    }
                }
            }
            DebugCommand::Load => {
                if self.saves.as_ref().is_some_and(|s| s.busy()) {
                    self.debug.set_status("Save/load is pending");
                    return LoopControl::Continue;
                }
                let path = self.config.workspace_scene_path().to_path_buf();
                let components = self
                    .simulation
                    .as_ref()
                    .unwrap()
                    .scene()
                    .component_registry()
                    .clone();
                match self.assets.begin_reload_with_registry(
                    self.asset_root.clone(),
                    path,
                    components,
                ) {
                    Ok(()) => self
                        .debug
                        .set_status("Loading scene and assets in background..."),
                    Err(error) => self.debug.set_status(error),
                }
            }
        }
        LoopControl::Continue
    }
}

impl EventHandler for EngineApplication {
    fn on_text_input(&mut self, text: &str) {
        if self.focused && self.live.is_none() && self.settings_menu.is_none() {
            if !self.input.key_down(engine_platform::Key::ControlLeft)
                && !self.input.key_down(engine_platform::Key::ControlRight)
                || self.input.key_down(engine_platform::Key::AltRight)
            {
                self.debug.prefab_filter_text(text);
            }
            self.debug
                .field_text(text, &self.input, self.assets.registry());
        }
    }
    fn on_cursor_position(&mut self, position: Option<[f64; 2]>) {
        if self.debug.visible()
            && self.focused
            && self.live.is_none()
            && self.settings_menu.is_none()
        {
            self.ui.pointer_moved(position);
        }
        if self.debug.dragging() {
            if let Some(p) = position {
                self.debug.move_drag(p);
            } else {
                self.debug.interrupt_drag();
            }
        }
    }
    fn on_mouse_button_at(
        &mut self,
        button: input::InputMouseButton,
        pressed: bool,
        position: Option<[f64; 2]>,
    ) -> LoopControl {
        if let Some(menu) = &mut self.settings_menu {
            if self.focused
                && self.ui.pointer_layout_ready
                && pressed
                && button == input::InputMouseButton::Left
                && let Some(pos) = position
            {
                let action = menu.click(pos);
                return self.handle_settings_action(action);
            }
            return LoopControl::Continue;
        }
        if self.debug.visible()
            && self.focused
            && self.live.is_none()
            && button == input::InputMouseButton::Left
            && !self.debug.dragging()
            && self.ui.primary_button(position, pressed)
        {
            return LoopControl::Continue;
        }
        let picking_field =
            button == input::InputMouseButton::Left && self.debug.picking_field_entity();
        if (self.debug.fields_open() && !picking_field)
            || self.debug.prefabs_active()
            || self.debug.choosing_district()
        {
            return LoopControl::Continue;
        }
        if self.debug.visible() && button == input::InputMouseButton::Left {
            if !pressed && self.debug.dragging() {
                if self.focused
                    && let Some(p) = position
                    && !self.ui.covers_pixel(p)
                    && let Some(sim) = &mut self.simulation
                {
                    self.debug.move_drag(p);
                    match self.debug.finish_drag(sim.scene_mut()) {
                        Ok(Some(edit)) => self.finish_inspector_edit(Ok(edit)),
                        Err(error) => self.finish_inspector_edit(Err(error)),
                        Ok(None) => {}
                    }
                } else {
                    self.debug.interrupt_drag();
                }
                return LoopControl::Continue;
            }
            if self.focused
                && pressed
                && self.live.is_none()
                && let Some(pos) = position
                && !self.ui.covers_pixel(pos)
            {
                let toggle = self.input.key_down(engine_platform::Key::ShiftLeft)
                    || self.input.key_down(engine_platform::Key::ShiftRight);
                if !picking_field
                    && !toggle
                    && let Some(sim) = &self.simulation
                    && self.debug.start_drag(sim.scene(), pos)
                {
                    return LoopControl::Continue;
                }
                self.debug.request_pick(pos, toggle);
                // Publish the selection before subsequent native edit keystrokes.
                if self.debug.pending_pick.is_some() && self.renderer.is_some() {
                    if let Err(error) = self.render_frame() {
                        return self.fail(error);
                    }
                    // Do not charge editor GPU readback latency to the next simulation step.
                    self.last_frame = Some(Instant::now());
                }
            }
            return LoopControl::Continue;
        }
        self.on_event(PlatformEvent::MouseButton { button, pressed })
    }

    fn on_event(&mut self, event: PlatformEvent<'_>) -> LoopControl {
        if self.error.is_some() {
            return LoopControl::Exit;
        }
        if !self.focused
            && matches!(
                &event,
                PlatformEvent::KeyboardInput(_)
                    | PlatformEvent::MouseButton { .. }
                    | PlatformEvent::MouseWheel { .. }
                    | PlatformEvent::MouseMotion { .. }
            )
        {
            tracing::trace!("native input ignored while window is unfocused");
            return LoopControl::Continue;
        }

        if self.settings_menu.is_some()
            && matches!(
                &event,
                PlatformEvent::MouseButton { .. }
                    | PlatformEvent::MouseWheel { .. }
                    | PlatformEvent::MouseMotion { .. }
            )
        {
            return LoopControl::Continue;
        }
        match event {
            PlatformEvent::Resumed(window) => {
                if let Some(session) = &mut self.live {
                    session.note_window();
                }
                self.window = Some(window.clone());
                self.focused = window.has_focus();
                info!(
                    native_scale = window.scale_factor(),
                    ui_scale = self.config.ui_scale(),
                    "UI scale initialized"
                );
                if self.renderer.is_some() {
                    return LoopControl::Continue;
                }

                let mut scene = match live_runtime::initial_scene(
                    &mut self.config,
                    &self.asset_root,
                    self.assets.registry(),
                ) {
                    Ok(scene) => scene,
                    Err(error) => return self.fail(error),
                };
                let physics = engine_physics::PhysicsWorld::with_settings(
                    &scene,
                    self.camera_controller.position(),
                    self.character,
                );
                scene.take_physics_changes();
                self.camera_controller
                    .apply_physics_correction(physics.position());
                let simulation = Simulation::from_scene(scene, self.config.take_scene_update());
                self.assets
                    .live
                    .sync(simulation.scene(), &mut self.assets.server);
                let assets = vec![engine_assets::StaticModel::placeholder()];
                let audio = match self
                    .sounds
                    .open_output(self.config.audio_output_settings(), AudioOutput::start)
                {
                    Ok(output) => output,
                    Err(error) => return self.fail(error),
                };
                let object_capacity = simulation.model_transforms().len();
                self.audio = audio;

                self.physics = Some(physics);
                self.simulation = Some(simulation);
                match Renderer::with_frame_limits(
                    window.clone(),
                    &assets,
                    object_capacity,
                    self.config.render_settings(),
                    self.config.frame_draw_limits(),
                ) {
                    Ok(renderer) => {
                        if self.live.is_none()
                            && let Some(plugin) = &mut self.game_plugin
                        {
                            plugin.on_presentation_ready(renderer.presentation_status());
                        }
                        self.renderer = Some(renderer);
                        self.gamepads = input::gamepad::Backend::new(
                            self.input.gamepad_settings(),
                            self.focused,
                        );
                        LoopControl::Continue
                    }
                    Err(error) => self.fail(RuntimeError::graphics_startup(error)),
                }
            }
            PlatformEvent::ScaleFactorChanged(scale_factor) => {
                self.ui.cancel_pointer();
                self.debug.reset_pointer();
                info!(scale_factor, "UI display scale changed");
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
                LoopControl::Continue
            }
            PlatformEvent::CloseRequested => LoopControl::Exit,
            PlatformEvent::Resized(size) => {
                self.ui.cancel_pointer();
                self.debug.reset_pointer();
                if let Some(renderer) = &mut self.renderer
                    && let Err(error) = renderer.resize(size)
                {
                    return self.fail(RuntimeError::render(error));
                }
                LoopControl::Continue
            }
            PlatformEvent::KeyboardInput(event) => {
                tracing::trace!(key=?event.key,pressed=event.pressed,repeat=event.repeat,"keyboard input received");
                if let Some(menu) = &mut self.settings_menu {
                    if event.pressed && !event.repeat {
                        let action = menu.key(event.key);
                        return self.handle_settings_action(action);
                    }
                    return LoopControl::Continue;
                }
                if Some(event.key) == self.config.settings_menu_key
                    && self.live.is_none()
                    && !self.debug.visible()
                {
                    if event.pressed && !event.repeat {
                        match self
                            .config
                            .settings_preferences()
                            .and_then(|mut preferences| {
                                preferences.input = self.input.preferences()?;
                                Ok(preferences)
                            }) {
                            Ok(preferences) => {
                                info!(
                                    invert_y = preferences.input.pointer.invert_y,
                                    "game settings opened"
                                );
                                self.ui.cancel_pointer();
                                self.settings_menu = Some(settings_menu::SettingsMenu::new(
                                    preferences,
                                    event.key,
                                    self.renderer
                                        .as_ref()
                                        .is_some_and(|r| r.presentation_status().fallback),
                                    self.renderer.as_ref().is_some_and(|r| r.supports_msaa4()),
                                ));
                                return self.reset_menu_input();
                            }
                            Err(error) => warn!(%error, "could not open game settings"),
                        }
                    }
                    return LoopControl::Continue;
                }
                self.input.key(event.key, event.pressed, event.repeat);
                if self.debug.fields_open() && event.key != engine_platform::Key::F3 {
                    if let Some(sim) = &mut self.simulation {
                        self.debug.field_key(
                            event,
                            &self.input,
                            sim.scene_mut(),
                            self.assets.registry(),
                        );
                    }
                    return LoopControl::Continue;
                }
                if let Some(command) = self.debug.command(event, &self.input) {
                    return self.execute_debug_command(command);
                }
                if self.debug.prefabs_active() || self.debug.choosing_district() {
                    return LoopControl::Continue;
                }
                if let Err(error) = self.after_input_event() {
                    return self.fail(error);
                }
                if !event.pressed {
                    tracing::debug!(position=?self.camera_controller.position(),"character position");
                }
                LoopControl::Continue
            }
            PlatformEvent::MouseButton { button, pressed } => {
                self.input.mouse_button(button, pressed);
                if let Err(error) = self.after_input_event() {
                    return self.fail(error);
                }
                LoopControl::Continue
            }
            PlatformEvent::MouseWheel {
                horizontal,
                vertical,
            } => {
                if self.debug.visible()
                    && self.live.is_none()
                    && self.ui.scroll(horizontal, vertical)
                {
                    return LoopControl::Continue;
                }
                self.input.wheel(horizontal, vertical);
                if let Err(error) = self.after_input_event() {
                    return self.fail(error);
                }
                LoopControl::Continue
            }
            PlatformEvent::MouseMotion { delta_x, delta_y } => {
                tracing::trace!(delta_x, delta_y, "mouse motion received");
                if !self.debug.visible() {
                    self.camera_controller.handle_mouse_motion(delta_x, delta_y);
                }
                LoopControl::Continue
            }
            PlatformEvent::Focused(focused) => {
                self.focused = focused;
                tracing::debug!(focused, "window focus changed");
                if let Some(gamepads) = &mut self.gamepads {
                    gamepads.focus(focused, &mut self.input);
                }
                if !focused {
                    self.ui.cancel_pointer();
                    self.debug.reset_pointer();
                    self.input.clear();
                    self.camera_controller.clear_input();
                    if let Some(window) = &self.window
                        && let Err(error) = window.set_cursor_captured(false)
                    {
                        return self.fail(RuntimeError::platform(error));
                    }
                }
                LoopControl::Continue
            }
            PlatformEvent::RedrawRequested => {
                if let Err(error) = self.render_frame() {
                    return self.fail(error);
                }
                if self
                    .live
                    .as_ref()
                    .is_some_and(playtest::live::Session::done)
                {
                    LoopControl::Exit
                } else {
                    LoopControl::Continue
                }
            }
            PlatformEvent::AboutToWait => {
                if let Some(renderer) = &self.renderer {
                    renderer.request_redraw();
                }
                LoopControl::Continue
            }
            PlatformEvent::Exiting => {
                self.gameplay_services.reset();
                self.gamepads.take();
                self.audio.take();
                self.saves.take();
                self.sounds.clear();
                if let Some(renderer) = &mut self.renderer
                    && let Err(error) = self
                        .assets
                        .shutdown(&mut audio_runtime::RuntimeUploader { renderer })
                {
                    tracing::warn!(%error,"native asset shutdown reported an error");
                }
                self.renderer.take();

                LoopControl::Continue
            }
        }
    }
}

pub use engine_assets::{
    AlphaMode, MaterialData, SamplerSettings, TextureBinding, TextureFilter, WrapMode,
};

pub use engine_assets::{
    MaterialAsset, MaterialDocument, ResourceReference, SharedCpuAllocation, TextureAsset,
    TextureColorSpace, TextureSource,
};

pub use engine_scene::{MaterialOverrideError, MaterialReference};

pub use engine_assets::{TextureLevel, TextureMip};

pub use engine_assets::{AssetSnapshotLimits, AssetSnapshotStats, PinnedAssetRoot};

#[cfg(all(test, feature = "resource-churn"))]
mod live_proof;
#[cfg(all(test, feature = "resource-churn"))]
mod replay_prereq_proof;

#[cfg(test)]
mod gameplay_step_tests;
