//! Integrated public-facade gameplay example. All survival rules stay game-owned.
use engine::{
    save_control::SaveHandle,
    save_runtime::{GameSaveFactory, GameSaveState, SessionState},
    *,
};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::Arc};
mod avatar;
pub use avatar::{COOKED_WORKER, FOOTSTEP, WORKER};
mod gameplay;
#[cfg(feature = "playtest-headless")]
pub mod neighborhood;
mod scene;
pub use scene::{SHELL_PATH, create, create_from_assets, create_with_geometry};
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GeometryMode {
    Primitives,
    CookedMeshes,
}

pub const STUDIO_ID: &str = "UBEExamples";
pub const GAME_ID: &str = "IntegratedStreet";
pub const FOOTSTEP_CLIP: &str = "audio/footstep.wav";
pub const CRATE_IMPACT: &str = "street.crate-impact";
pub const MODEL: &str = "models/BoxTextured.glb";
pub const START: [f32; 3] = [4., 1., 4.];
pub const GOALS: [[f32; 3]; 3] = [[0., 0., -1.], [-4., 2.4, -4.5], [-5.25, 0., -1.]];
pub const DOOR: &str = "street.door";
pub const LOOT: &str = "street.loot";
pub const FOLLOW: &str = "street.follow";
pub const WAYPOINT: &str = "street.waypoint";
pub const ATTACK: &str = "street.attack";
pub const TOGGLE_NPC_DOWN: &str = "street.toggle-npc-down";
pub const SAVE: &str = "street.save";
pub const LOAD: &str = "street.load";
/// Game-owned personal space; the player and follower each have a real capsule.
pub const FOLLOW_DISTANCE: f32 = 1.1;
pub(crate) fn string(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Storage {
    pub supplies: u32,
}
impl Component for Storage {
    const TYPE_NAME: &'static str = "street.storage.v1";
}
pub fn registry() -> Result<Arc<ComponentRegistry>, String> {
    let mut registry = ComponentRegistry::new();
    avatar::register(&mut registry)?;
    registry
        .register_serde::<Storage>(Default::default(), |value| {
            if value.supplies <= 20 {
                Ok(())
            } else {
                Err("storage exceeds20".into())
            }
        })
        .map_err(string)?;
    Ok(Arc::new(registry))
}
pub fn input_map() -> Result<InputMap, InputError> {
    let mut map = InputMap::default();
    for (name, key) in [
        (DOOR, InputKey::E),
        (LOOT, InputKey::R),
        (FOLLOW, InputKey::F),
        (WAYPOINT, InputKey::N),
        (ATTACK, InputKey::J),
        (TOGGLE_NPC_DOWN, InputKey::K),
        (SAVE, InputKey::F6),
        (LOAD, InputKey::F7),
    ] {
        map.bind(name, InputBinding::Key(key))?;
    }
    Ok(map)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct State {
    pub player: EntityRef,
    pub npc: EntityRef,
    pub door: EntityRef,
    pub joint: EntityRef,
    pub blocker: EntityRef,
    pub crate_body: EntityRef,
    pub trigger: EntityRef,
    pub storage: EntityRef,
    pub ticks: u64,
    pub door_open: bool,
    pub following: bool,
    pub waypoint: usize,
    pub carried: u32,
    pub enters: u32,
    pub exits: u32,
}
impl State {
    pub fn validate(&self, scene: &Scene) -> Result<(), String> {
        self.validate_version(scene, 2)
    }
    fn validate_version(&self, scene: &Scene, version: u32) -> Result<(), String> {
        if !matches!(version, 1 | 2) {
            return Err("unsupported street save version".into());
        }
        if self.waypoint >= GOALS.len() || self.carried > 20 || self.exits > self.enters {
            return Err("invalid street counters".into());
        }
        let mut identities = std::collections::BTreeSet::new();
        for target in [
            &self.player,
            &self.npc,
            &self.door,
            &self.joint,
            &self.blocker,
            &self.crate_body,
            &self.trigger,
            &self.storage,
        ] {
            target.resolved(scene).ok_or("street entity missing")?;
            if !identities.insert(target.id()) {
                return Err("street roles must reference distinct entities".into());
            }
        }
        let entity = |target: &EntityRef| target.resolved(scene).ok_or("street entity missing");
        for target in [&self.player, &self.npc] {
            scene.actor(entity(target)?).ok_or("street actor missing")?;
        }
        let joint = scene
            .joint(entity(&self.joint)?)
            .ok_or("street hinge missing")?;
        joint.validate_targets(scene)?;
        if !matches!(joint.kind, JointKind::Hinge { .. }) || joint.body_b != self.door {
            return Err("street hinge endpoint/type mismatch".into());
        }
        let JointKind::Hinge {
            motor: Some(motor), ..
        } = joint.kind
        else {
            return Err("street door motor missing".into());
        };
        if motor.target_angle != if self.door_open { 1.45 } else { 0. } {
            return Err("street door intent/motor mismatch".into());
        }
        for target in [&self.door, &self.crate_body] {
            if scene
                .rigid_body(entity(target)?)
                .is_none_or(|body| body.kind != BodyKind::Dynamic)
            {
                return Err("street door/crate requires a dynamic body".into());
            }
        }
        let trigger = scene
            .collision_profile(entity(&self.trigger)?)
            .ok_or("street trigger profile missing")?;
        if !trigger.sensor
            || trigger.layers.member != LayerMask::TRIGGER
            || trigger.layers.collides_with != LayerMask::PLAYER
        {
            return Err("street trigger must sense only the player".into());
        }
        let supplies = scene
            .component::<Storage>(entity(&self.storage)?)
            .ok_or("street storage missing")?
            .supplies;
        if supplies.checked_add(self.carried) != Some(20) {
            return Err("street supplies are not conserved".into());
        }
        let obstacle = scene
            .nav_obstacle(entity(&self.blocker)?)
            .ok_or("door blocker missing")?;
        if !self.door_open && !obstacle.enabled {
            return Err("closed street door must block navigation".into());
        }
        let agent = scene
            .nav_agent(entity(&self.npc)?)
            .ok_or("street navigation intent missing")?;
        let expected_radius = if self.following {
            FOLLOW_DISTANCE
        } else {
            NavAgent::default().arrival_radius
        };
        // The original v1 producer kept the default radius while following and
        // could retain its last follow goal after F was toggled off. Admit that
        // known layout without weakening the new v2 intent contract.
        let invalid_navigation = if version == 1 {
            agent.arrival_radius != NavAgent::default().arrival_radius
        } else {
            agent.arrival_radius != expected_radius
                || (!self.following && agent.goal.is_some_and(|goal| goal != GOALS[self.waypoint]))
        };
        if agent.profile != 0 || invalid_navigation {
            return Err("street navigation intent/rules mismatch".into());
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
enum StreetPrompt {
    None,
    Door,
    Collect,
    Empty,
    Full,
}

pub struct Street {
    pending_sounds: Vec<SoundRequest>,
    pub state: State,
    handle: SaveHandle,
    status: String,
    prompt: StreetPrompt,
    selected: bool,
    pub(crate) last_error: Option<String>,
    // Preserve old snapshot bytes until the first published gameplay callback.
    pub(crate) legacy_navigation: bool,
}
pub struct Factory {
    pub handle: SaveHandle,
}
impl GameSaveFactory for Factory {
    fn prepare(
        &self,
        saved: &GameSaveState,
        scene: &Scene,
        session: &SessionState,
    ) -> Result<Box<dyn GamePlugin>, String> {
        let state: State = serde_json::from_slice(&saved.bytes).map_err(string)?;
        state.validate_version(scene, saved.version)?;
        if state.ticks != session.completed_tick
            || session.player_actor.as_ref() != Some(&state.player)
        {
            return Err("street clock/selected actor mismatch".into());
        }
        Ok(Box::new(Street {
            pending_sounds: Vec::new(),
            state,
            handle: self.handle.clone(),
            status: "Street restored".into(),
            prompt: StreetPrompt::None,
            legacy_navigation: saved.version == 1,
            selected: true,
            last_error: None,
        }))
    }
}
pub fn config(
    scene: Scene,
    game: impl GamePlugin,
    assets: &Path,
    data: &Path,
    handle: SaveHandle,
) -> Result<AppConfig, String> {
    std::fs::create_dir_all(data).map_err(string)?;
    Ok(game_config(scene, game, handle)?
        .with_asset_root(assets)
        .with_user_data_base(data)
        .with_workspace_scene_path(data.join("workspace.scene.json")))
}

/// Shared game settings for the installed street and its isolated verification profiles.
pub fn game_config(
    scene: Scene,
    game: impl GamePlugin,
    handle: SaveHandle,
) -> Result<AppConfig, String> {
    Ok(AppConfig::new("UBE integrated street")
        .with_identity(STUDIO_ID, GAME_ID)
        .map_err(string)?
        .with_input_map(input_map().map_err(string)?)
        .with_camera_mode(CameraMode::ThirdPerson)
        .with_camera_config(CameraConfig {
            collision: CameraCollisionConfig {
                radius: 0.18,
                margin: 0.25,
                recovery_seconds: 0.45,
                ..Default::default()
            },
            ..Default::default()
        })
        .with_save_control(handle.clone(), "1")
        .with_save_factory(Factory { handle })
        .with_scene(scene)
        .with_game_plugin(game)
        .without_audio()
        .with_audio_output(AudioOutputSettings {
            policy: AudioOutputPolicy::Disabled,
            ..Default::default()
        })
        .with_sound_effect(FOOTSTEP, FOOTSTEP_CLIP)
        .with_sound_effect(CRATE_IMPACT, FOOTSTEP_CLIP))
}
#[cfg(test)]
mod tests;
