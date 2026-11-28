//! Windowless owner for an unrecorded game, using the normal fixed boundary,
//! saved-world coordinator and production GPU owner. No desktop or audio device.
pub use crate::process_memory::{ProcessMemory, process_memory};
use crate::{
    audio_runtime::RuntimeUploader,
    input::{InputKey, InputMouseButton},
    save_runtime::{SaveSnapshot, SessionState},
    *,
};
pub use engine_render::CapturedFrame;
#[cfg(test)]
mod character_tests;
#[cfg(test)]
mod inspector_tests;
pub struct NavigationCapture {
    pub frame: CapturedFrame,
    pub debug: crate::NavigationDebugStats,
}
use std::time::{Duration, Instant};
#[cfg(all(test, feature = "asset-tools", feature = "resource-churn"))]
#[path = "headless_game/mesh_churn_tests.rs"]
mod mesh_churn_tests;
#[cfg(all(test, feature = "asset-tools", feature = "resource-churn"))]
#[path = "headless_game/mesh_lifecycle_tests.rs"]
mod mesh_lifecycle_tests;
#[cfg(all(test, feature = "asset-tools", feature = "development-watch"))]
#[path = "headless_game/mesh_reload_tests.rs"]
mod mesh_reload_tests;
#[cfg(all(test, feature = "asset-tools", feature = "resource-churn"))]
#[path = "headless_game/mesh_worker_scale_tests.rs"]
mod mesh_worker_scale_tests;
/// Calls run on the creating thread. This host does not implement trace replay;
/// use playtest::headless for recorded deterministic sessions.
pub struct GameHost {
    app: EngineApplication,
    gpu: engine_render::HeadlessAssetHost,
    closed: bool,
}
fn invalid(reason: &str) -> RuntimeError {
    RuntimeError::asset_settings(reason)
}
impl GameHost {
    /// Starts at an explicit test position, preserving the configured view direction.
    pub fn new(config: AppConfig, start: [f32; 3]) -> Result<Self, RuntimeError> {
        if !start
            .iter()
            .all(|v| v.is_finite() && v.abs() <= MAX_COORDINATE)
        {
            return Err(invalid("invalid GameHost start position"));
        }
        Self::open(config, Some(start))
    }

    /// Starts with the same player position and direction as the windowed game.
    pub fn from_config(config: AppConfig) -> Result<Self, RuntimeError> {
        Self::open(config, None)
    }

    fn open(mut config: AppConfig, start: Option<[f32; 3]>) -> Result<Self, RuntimeError> {
        if config.playtest_report_path().is_some() {
            return Err(invalid(
                "GameHost is unrecorded; use playtest::headless for recorded sessions",
            ));
        }
        if config.audio_output_settings().policy != engine_audio::AudioOutputPolicy::Disabled {
            return Err(invalid(
                "GameHost requires explicitly disabled physical audio",
            ));
        }
        config.validate_ui_scale()?;
        config.validate_settings()?;
        config
            .initialize_user_data()
            .map_err(RuntimeError::user_data)?;
        config.restore_startup_settings()?;
        config
            .prepare_component_registry()
            .map_err(RuntimeError::component)?;
        let root = config
            .resolve_asset_root()
            .map_err(RuntimeError::asset_path)?;
        let registry = AssetRegistry::scan_legacy(&root).map_err(RuntimeError::registry)?;
        let mut scene = live_runtime::initial_scene(&mut config, &root, &registry)?;
        let mut assets =
            RuntimeAssets::new(root.clone(), registry, config.asset_server_config().clone())
                .map_err(RuntimeError::asset_server)?;
        assets
            .server
            .register_prefab_loader(config.component_registry().clone());
        let character = config
            .character()
            .try_into()
            .map_err(RuntimeError::character)?;
        let camera = config
            .camera_config()
            .try_into()
            .map_err(RuntimeError::settings)?;
        let input =
            input::InputSystem::new(config.take_input_map()).map_err(RuntimeError::input)?;
        let gpu = engine_render::HeadlessAssetHost::with_render_settings(
            config.frame_draw_limits(),
            config.render_settings(),
        )
        .map_err(|e| invalid(&e))?;
        let mut app = EngineApplication::new(config, character, input, camera, root, assets, None)?;
        if let Some(position) = start {
            app.camera_controller.respawn(position);
        }
        app.physics = Some(engine_physics::PhysicsWorld::with_settings(
            &scene,
            app.camera_controller.position(),
            character,
        ));
        app.camera_controller.apply_physics_correction(
            app.physics
                .as_ref()
                .expect("initialized physics")
                .position(),
        );
        scene.take_physics_changes();
        app.simulation = Some(Simulation::from_scene(
            scene,
            app.config.take_scene_update(),
        ));
        Ok(Self {
            app,
            gpu,
            closed: false,
        })
    }
    pub fn scene(&self) -> &Scene {
        self.app
            .simulation
            .as_ref()
            .expect("initialized simulation")
            .scene()
    }
    /// Current asset-server counts and logical CPU/GPU asset residency.
    pub fn asset_stats(&self) -> AssetStats {
        self.app.assets.server.stats()
    }
    /// Compare the latest offscreen view and current resource ownership to this game's budgets.
    pub fn memory_counters(
        &self,
        frame: &engine_render::SceneFrameStats,
    ) -> [crate::MemoryCounter; 3] {
        self.app.config.memory_budgets().measure(
            self.asset_stats(),
            frame.memory,
            self.app
                .sounds
                .stats(&self.app.assets.server, &self.app.audio),
        )
    }
    pub fn player(&self) -> PlayerSnapshot {
        self.app.camera_controller.player_snapshot()
    }
    pub fn session(&self) -> Result<SessionState, RuntimeError> {
        self.app
            .camera_controller
            .session_state(
                self.app.physics.as_ref().expect("initialized physics"),
                self.app.config.simulation_seed(),
                self.completed_tick(),
            )
            .map_err(|e| invalid(&e.to_string()))
    }
    pub fn completed_tick(&self) -> u64 {
        self.app
            .simulation
            .as_ref()
            .expect("initialized simulation")
            .completed_tick()
    }
    pub fn snapshot(&self) -> Result<SaveSnapshot, RuntimeError> {
        SaveSnapshot::capture(
            self.scene(),
            self.session()?,
            self.app.game_plugin.as_deref(),
        )
        .map_err(|e| invalid(&e.to_string()))
    }
    /// Set the fixed-step look direction in radians, as a scripted replay does.
    pub fn set_look(&mut self, yaw: f32, pitch: f32) -> Result<(), RuntimeError> {
        if self.app.camera_controller.set_playtest_look(yaw, pitch) {
            Ok(())
        } else {
            Err(invalid("invalid scripted camera direction"))
        }
    }
    pub fn key(&mut self, key: InputKey, pressed: bool) -> Result<(), RuntimeError> {
        self.app.input.key(key, pressed, false);
        self.app.after_input_event()
    }
    pub fn mouse_button(
        &mut self,
        button: InputMouseButton,
        pressed: bool,
    ) -> Result<(), RuntimeError> {
        self.app.input.mouse_button(button, pressed);
        self.app.after_input_event()
    }
    /// Pump IO/uploads and single saved-world publication without advancing time.
    /// A true result means every active model/material/pose/prefab is ready.
    pub fn poll(&mut self) -> Result<bool, RuntimeError> {
        self.app.poll_saves();
        self.app.poll_editor_prefab();
        let simulation = self
            .app
            .simulation
            .as_mut()
            .expect("initialized simulation");
        self.app
            .assets
            .live
            .sync(simulation.scene(), &mut self.app.assets.server);
        self.app.assets.server.commit(
            self.app.config.asset_commit_budget(),
            &mut RuntimeUploader {
                renderer: &mut self.gpu,
            },
        );
        if !self.app.saves.as_ref().is_some_and(|s| s.loading()) {
            match self.app.assets.poll_watched(simulation.scene()) {
                Some(asset_runtime::WatchedOutcome::Ready(scene)) => {
                    simulation.apply_watched_scene(scene);
                    player_step::sync(
                        simulation.scene_mut(),
                        self.app.physics.as_mut().expect("initialized physics"),
                        &mut self.app.camera_controller,
                    );
                    self.app.camera_controller.reset_interpolation();
                }
                Some(asset_runtime::WatchedOutcome::Rejected(reason)) => {
                    tracing::warn!(%reason,"windowless watched world rejected")
                }
                None => {}
            }
        }
        self.app.assets.refresh_live_poses(simulation.scene());
        self.app.assets.refresh_live_materials(simulation.scene());
        self.app.assets.refresh_live_meshes(simulation.scene_mut());
        self.app.sounds.reap();
        self.app.sounds.update_emitters(simulation.scene());
        self.app.sounds.update_listener(
            &self.app.camera_controller.authoritative_camera(),
            &self.app.audio,
        );
        if !self
            .app
            .assets
            .stream_cells(
                simulation.scene_mut(),
                self.app.camera_controller.position(),
                false,
                false,
            )
            .map_err(|e| invalid(&e))?
        {
            return Ok(false);
        }
        AssetView::read(&self.app.assets.live, &self.app.assets.server)
            .scene_ready(simulation.scene())
            .map_err(|e| invalid(&e))
    }
    /// Cooperative wait; native driver/worker teardown cannot be preempted.
    pub fn wait_ready(&mut self, timeout: Duration) -> Result<(), RuntimeError> {
        if timeout.is_zero() || timeout > Duration::from_secs(120) {
            return Err(invalid(
                "readiness timeout must be positive and at most120seconds",
            ));
        }
        let deadline = Instant::now()
            .checked_add(timeout)
            .ok_or_else(|| invalid("invalid readiness deadline"))?;
        loop {
            if self.poll()? {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(invalid("GameHost resources timed out"));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    /// Exactly one ordinary fixed game/physics boundary. Held and edge input use
    /// the production InputSystem. Save requests capture after this boundary.
    pub fn tick(&mut self) -> Result<u64, RuntimeError> {
        if !self.poll()? {
            return Err(invalid(
                "GameHost resources are pending; poll or wait_ready before ticking",
            ));
        }
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let outcome = self.app.advance_gameplay(simulation::SIMULATION_STEP)?;
            if outcome.steps == 1 {
                break;
            }
            // A streamed cell may introduce a cooked collider at this boundary.
            // No input or tick was consumed. Pump the real mesh workers, then retry.
            if outcome.steps != 0
                || self.scene().world_cells().is_none()
                || self.scene().mesh_colliders_resolved()
            {
                return Err(invalid(
                    "GameHost did not complete exactly one fixed boundary",
                ));
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(invalid("streamed collision timed out"));
            }
            self.wait_ready(remaining)?;
        }
        self.app
            .camera_controller
            .update_presentation(simulation::SIMULATION_STEP);
        Ok(self.completed_tick())
    }
    pub fn capture(&mut self, width: u32, height: u32) -> Result<CapturedFrame, RuntimeError> {
        self.capture_ready()?;
        if self.app.camera_controller.player_snapshot().camera_mode
            == crate::CameraMode::ThirdPerson
            && (self.scene().physics_changes_pending() || !self.scene().mesh_colliders_resolved())
        {
            return Err(invalid(
                "third-person capture requires a synchronized physics boundary",
            ));
        }
        let camera = self
            .app
            .camera_controller
            .authoritative_camera_obstructed(
                self.app.physics.as_ref().expect("initialized physics"),
                width as f32 / height.max(1) as f32,
            )
            .map_err(RuntimeError::camera_obstruction)?;
        let owner = crate::camera_mode::subject_owner(self.scene(), self.app.physics.as_ref());
        self.capture_camera_with_lines(&camera, width, height, &[], owner)
    }
    /// Graphics adapter selected for this offscreen session.
    pub fn adapter_name(&self) -> &str {
        self.gpu.adapter_name()
    }
    /// Dedicated capacity of the graphics adapter selected by this session.
    pub fn dedicated_video_memory_bytes(&self) -> Option<u64> {
        self.gpu.dedicated_video_memory_bytes()
    }
    pub fn anti_aliasing(&self) -> engine_core::AntiAliasing {
        self.gpu.anti_aliasing()
    }
    /// Switch display quality between captured frames while retaining the running scene.
    pub fn set_anti_aliasing(
        &mut self,
        request: engine_core::AntiAliasing,
    ) -> Result<engine_core::AntiAliasing, RuntimeError> {
        self.gpu.set_anti_aliasing(request).map_err(|e| invalid(&e))
    }
    /// An inspection camera does not alter the saved player's view/state.
    pub fn capture_view(
        &mut self,
        position: [f32; 3],
        target: [f32; 3],
        width: u32,
        height: u32,
    ) -> Result<CapturedFrame, RuntimeError> {
        let camera = self.inspection_camera(position, target)?;
        self.capture_camera_with_lines(&camera, width, height, &[], None)
    }
    /// Resolve the closest rendered entity at a physical inspection-view pixel.
    pub fn pick_view(
        &mut self,
        position: [f32; 3],
        target: [f32; 3],
        size: [u32; 2],
        pixel: [u32; 2],
    ) -> Result<Option<engine_scene::Entity>, RuntimeError> {
        let camera = self.inspection_camera(position, target)?;
        self.with_camera_items(&camera, None, |gpu, items, owners, _| {
            Ok(gpu
                .pick_item(&camera, items, size, pixel)?
                .map(|index| owners[index].entity))
        })
    }
    pub fn capture_navigation_view(
        &mut self,
        position: [f32; 3],
        target: [f32; 3],
        width: u32,
        height: u32,
        options: crate::NavigationDebugOptions,
    ) -> Result<NavigationCapture, RuntimeError> {
        let camera = self.inspection_camera(position, target)?;
        let geometry = self
            .app
            .gameplay_services
            .navigation
            .debug_geometry(
                self.scene(),
                self.app.physics.as_ref().expect("initialized physics"),
                options,
            )
            .map_err(|e| invalid(&e))?;
        let frame =
            self.capture_camera_with_lines(&camera, width, height, &geometry.lines, None)?;
        Ok(NavigationCapture {
            frame,
            debug: geometry.stats,
        })
    }
    /// Render an inspection view to reusable attachments and wait for the GPU without reading pixels.
    pub fn render_view(
        &mut self,
        position: [f32; 3],
        target: [f32; 3],
        width: u32,
        height: u32,
    ) -> Result<engine_render::SceneFrameStats, RuntimeError> {
        let camera = self.inspection_camera(position, target)?;
        self.with_camera_items(&camera, None, |gpu, items, _, clear| {
            gpu.render_items(&camera, items, width, height, clear)
        })
    }
    fn inspection_camera(
        &mut self,
        position: [f32; 3],
        target: [f32; 3],
    ) -> Result<engine_render::Camera, RuntimeError> {
        if !position
            .iter()
            .chain(target.iter())
            .all(|v| v.is_finite() && v.abs() <= MAX_COORDINATE)
            || position
                .into_iter()
                .zip(target)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f32>()
                < 1e-8
        {
            return Err(invalid("invalid inspection camera"));
        }
        if (position[0] - target[0]).powi(2) + (position[2] - target[2]).powi(2) < 1e-8 {
            return Err(invalid(
                "inspection camera must not be parallel to its up direction",
            ));
        }
        self.capture_ready()?;
        let camera = engine_render::Camera::new(position, target).with_settings(
            self.app
                .config
                .camera_config()
                .try_into()
                .map_err(RuntimeError::settings)?,
        );
        Ok(camera)
    }
    fn capture_ready(&mut self) -> Result<(), RuntimeError> {
        if self.poll()? {
            Ok(())
        } else {
            Err(invalid("GameHost capture requires ready resources"))
        }
    }
    fn capture_camera_with_lines(
        &mut self,
        camera: &engine_render::Camera,
        width: u32,
        height: u32,
        lines: &[engine_render::DebugLine],
        subject_owner: Option<engine_scene::Entity>,
    ) -> Result<CapturedFrame, RuntimeError> {
        self.with_camera_items(camera, subject_owner, |gpu, items, _, clear| {
            gpu.capture_items(camera, items, width, height, clear, lines)
        })
    }

    fn with_camera_items<T>(
        &mut self,
        camera: &engine_render::Camera,
        subject_owner: Option<engine_scene::Entity>,
        render: impl FnOnce(
            &mut engine_render::HeadlessAssetHost,
            engine_render::RenderItems<'_>,
            &[crate::simulation::SceneModel<'_>],
            [f64; 4],
        ) -> Result<T, String>,
    ) -> Result<T, RuntimeError> {
        // Owner publication already completed before choosing this camera.
        let simulation = self
            .app
            .simulation
            .as_mut()
            .expect("initialized simulation");
        self.app
            .assets
            .present_characters(simulation.scene(), 1., &mut self.gpu, true)
            .map_err(|e| invalid(&e))?;
        self.gpu
            .set_scene_lighting(&engine_render::SceneLighting::from_scene(
                simulation.scene(),
                camera,
            ));
        self.app.debug.refresh_drag(simulation.scene());
        let mut visible = simulation.exact_view_models(subject_owner, camera.subject_fade());
        self.app.debug.preview_drag(&mut visible);
        let model_index = self.app.assets.frame_model_indices();
        let owners = self.app.assets.attached_models(visible);
        let items = owners
            .iter()
            .map(|item| {
                (
                    engine_render::RenderItem {
                        model_index: model_index(item.entity),
                        material_override: self
                            .app
                            .assets
                            .live
                            .material_handle(item.entity)
                            .and_then(|h| self.gpu.material_binding(h.key())),
                        pose: self
                            .app
                            .assets
                            .live
                            .pose(item.entity, &self.app.assets.server),
                        transform: item.transform,
                    },
                    item.coverage,
                )
            })
            .collect::<Vec<_>>();
        render(
            &mut self.gpu,
            engine_render::RenderItems::WithCoverage(&items),
            &owners,
            self.app.config.render_settings().clear_color,
        )
        .map_err(|e| invalid(&e))
    }
    fn close(&mut self) -> Result<AssetStats, RuntimeError> {
        self.app.saves.take();
        self.app.gameplay_services.reset();
        self.app.sounds.clear();
        self.app
            .assets
            .shutdown(&mut RuntimeUploader {
                renderer: &mut self.gpu,
            })
            .map_err(|e| invalid(&e))?;
        self.closed = true;
        self.gpu.wait().map_err(|e| invalid(&e))?;
        Ok(self.app.assets.server.stats())
    }
    pub fn shutdown(mut self) -> Result<AssetStats, RuntimeError> {
        self.close()
    }
}
impl Drop for GameHost {
    fn drop(&mut self) {
        if !self.closed
            && let Err(error) = self.close()
        {
            tracing::warn!(%error,"windowless host cleanup failed");
        }
    }
}
