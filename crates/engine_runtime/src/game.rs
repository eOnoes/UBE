use std::time::Duration;

use engine_physics::PlayerStance;
use engine_scene::Scene;

use crate::CameraMode;

/// Read-only player/camera state supplied to gameplay without exposing native input types.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerSnapshot {
    pub position: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub camera_mode: CameraMode,
    pub stance: PlayerStance,
    pub sprint_energy: f32,
    pub sprinting: bool,
    pub grounded: bool,
}

/// Side effects requested by gameplay and applied by the engine at a safe boundary.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GameFeedback {
    /// Compatibility no-op: Scene collider edits synchronize automatically.
    #[deprecated(note = "collider changes synchronize automatically; remove this flag")]
    pub physics_changed: bool,
    /// Applied after this tick's scene update/collision sync, before the next tick.
    /// Invalid positions are rejected without teleporting the actor.
    pub respawn: Option<[f32; 3]>,
    pub sound_effects: Vec<String>,
    pub sound_requests: Vec<SoundRequest>,
    pub emitter_requests: Vec<EmitterRequest>,
    pub audio_mix: Option<engine_audio::AudioMixSettings>,
    pub input_commands: Vec<crate::input::InputCommand>,
}

/// The caller chooses a correlation ID; the engine returns the admission result once.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundRequest {
    pub request_id: u64,
    pub sound: String,
    pub settings: engine_audio::VoiceSettings,
}
/// Optional spatial output follows this generational entity until removal/reload.
#[derive(Clone, Debug, PartialEq)]
pub struct EmitterRequest {
    pub sound: SoundRequest,
    pub entity: engine_scene::Entity,
    pub local_offset: [f32; 3],
}

impl EmitterRequest {
    /// Read the entity's authored settings at trigger time. The caller may set
    /// voice controls such as bus, looping or priority before submitting.
    pub fn from_scene(
        scene: &engine_scene::Scene,
        entity: engine_scene::Entity,
        request_id: u64,
    ) -> Option<Self> {
        let emitter = scene.audio_emitter(entity)?;
        let spatial = emitter.spatial.then_some(engine_audio::SpatialSettings {
            min_distance: emitter.min_distance,
            max_distance: emitter.max_distance,
            rolloff: emitter.rolloff,
            ..Default::default()
        });
        Some(Self {
            sound: SoundRequest {
                request_id,
                sound: emitter.sound.clone(),
                settings: engine_audio::VoiceSettings {
                    gain: emitter.gain,
                    spatial,
                    ..Default::default()
                },
            },
            entity,
            local_offset: [0.0; 3],
        })
    }
}

/// Application-facing gameplay hooks. Native input and rendering stay behind the engine API.
pub trait GamePlugin: 'static {
    /// Context-first path, before commands commit and the player motor moves.
    /// Return Some(feedback) to handle this tick; default None runs the legacy
    /// callback chain exactly once after the player motor, preserving its ordering.
    fn fixed_update_gameplay(
        &mut self,
        _context: &mut crate::GameplayContext<'_>,
    ) -> Option<GameFeedback> {
        None
    }
    /// Previous-tick command outcomes. Tickets/events are ephemeral and are
    /// discarded on successful scene/session replacement; persist EntityRef intent.
    fn on_game_event(
        &mut self,
        _context: &mut crate::GameplayContext<'_>,
        _event: &crate::GameEvent,
    ) {
    }
    /// Immutable, explicitly versioned save payload. The default refuses saving
    /// rather than silently dropping state owned by an arbitrary game plugin.
    fn save_state(&self) -> Result<crate::save_runtime::GameSaveState, String> {
        Err("game plugin has not implemented transactional persistence".into())
    }
    /// Once before scene loading/captured-session identity; errors reject startup.
    /// Register a type through either this hook or the supplied schema, not both.
    fn register_components(
        &mut self,
        _registry: &mut crate::ComponentRegistry,
    ) -> Result<(), crate::ComponentError> {
        Ok(())
    }
    /// Canonical, versioned game-owned replay observation, at most16KiB.
    /// Return Some to opt into live playtests. Must be read-only and stable.
    fn playtest_state(&self) -> Option<String> {
        None
    }
    /// Post-commit per-entity binding counts, including target UV compatibility.
    fn on_material_stats(&mut self, _stats: crate::MaterialBindingStats) {}

    /// Resource-aware hook. The default calls the legacy action-aware path exactly once.
    fn fixed_update_with_context(
        &mut self,
        scene: &mut Scene,
        elapsed: Duration,
        context: &crate::GameContext<'_>,
    ) -> GameFeedback {
        self.fixed_update_with_actions(scene, elapsed, context.player(), context.actions())
    }
    fn on_model_pose_stats(&mut self, _stats: crate::ModelPoseStats) {}

    /// Post-render statistics; skipped presentation frames have presented=false.
    fn on_render_stats(&mut self, _stats: crate::FrameDrawStats) {}
    /// Engine-managed CPU, GPU and audio usage for a successfully presented native frame.
    /// These are the same counters and budgets the inspector displays.
    fn on_memory_counters(&mut self, _counters: [crate::MemoryCounter; 3]) {}

    /// Actual viewport presentation, including fade and shortened-near fallback.
    /// None means no third-person view was available. Presentation-only; not replay state.
    fn on_camera_obstruction(
        &mut self,
        _state: Option<&crate::camera_obstruction::CameraObstruction>,
    ) {
    }

    fn on_audio_stats(&mut self, _stats: crate::AudioStats) {}
    fn on_audio_mix_result(&mut self, _result: Result<(), engine_audio::VoiceError>) {}

    fn on_voice_started(
        &mut self,
        _request_id: u64,
        _result: Result<engine_audio::VoiceHandle, engine_audio::VoiceError>,
    ) {
    }

    /// Once per rendered frame, after owner-thread asset commit. Counters exclude driver overhead.
    fn on_asset_stats(
        &mut self,
        _stats: engine_assets::AssetStats,
        _commit: engine_assets::CommitReport,
    ) {
    }

    /// Reports the supported mode selected at renderer startup.
    fn on_presentation_ready(&mut self, _status: engine_core::PresentationStatus) {}

    /// Called after a debug reload replaces the scene. Rebuild stored handles here;
    /// handles from the prior scene must no longer be used.
    fn on_scene_replaced(&mut self, _scene: &mut Scene) {}

    /// Called once per simulation step. Defaults to the pre-action-map hook.
    fn fixed_update_with_actions(
        &mut self,
        scene: &mut Scene,
        elapsed: Duration,
        player: PlayerSnapshot,
        _actions: &crate::input::ActionState,
    ) -> GameFeedback {
        self.fixed_update(scene, elapsed, player)
    }

    fn fixed_update(
        &mut self,
        _scene: &mut Scene,
        _elapsed: Duration,
        _player: PlayerSnapshot,
    ) -> GameFeedback {
        GameFeedback::default()
    }

    /// Render prompts against the effective bindings, including live rebindings and restored profiles.
    fn hud_with_input(&self, _input: &crate::input::InputMap) -> HudModel {
        self.hud()
    }
    fn hud(&self) -> HudModel {
        HudModel::default()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct HudSlot {
    pub label: String,
    pub detail: String,
    pub selected: bool,
}

/// Renderer-neutral overlay data. Labels and gameplay meanings belong to the application.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudModel {
    pub panels: Vec<HudPanel>,
    pub slots: Vec<HudSlot>,
    pub prompt: String,
    pub crosshair: bool,
    pub toasts: Vec<HudToast>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HudPanel {
    pub title: String,
    pub lines: Vec<String>,
    pub meters: Vec<HudMeter>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HudColorRole {
    #[default]
    Neutral,
    Accent,
    Positive,
    Warning,
    Danger,
}
#[derive(Clone, Debug, PartialEq)]
pub struct HudMeter {
    pub label: String,
    pub value: f32,
    pub maximum: f32,
    pub role: HudColorRole,
}
impl HudMeter {
    /// Invalid data renders empty; negative/over-range values are clamped.
    pub fn fraction(&self) -> f32 {
        if !self.value.is_finite() || !self.maximum.is_finite() || self.maximum <= 0.0 {
            return 0.0;
        }
        (self.value / self.maximum).clamp(0.0, 1.0)
    }
}
/// A stable ID starts its timer on first appearance. Keep it present to avoid replay;
/// remove it and re-add it (or use a new ID) to show another notification.
#[derive(Clone, Debug, PartialEq)]
pub struct HudToast {
    pub id: u64,
    pub text: String,
    pub duration: Duration,
    pub role: HudColorRole,
}
