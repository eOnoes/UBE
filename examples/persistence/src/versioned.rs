//! A game-owned schema upgrade using the ordinary transactional factory contract.
//!
//! Wrap the original demo in VersionedDemo and install VersionedFactory. Version1
//! saves migrate their carried counter into version2's inventory object. The
//! original Demo/Factory remain a separately usable legacy-format example.
use super::{Demo, State, validate_state};
use engine::{
    ActionState, EntityRef, GameFeedback, GamePlugin, HudModel, PlayerSnapshot, Scene,
    save_control::SaveHandle,
    save_runtime::{GameSaveFactory, GameSaveState, SessionState},
};
use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const GAME_SCHEMA_VERSION: u32 = 2;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Inventory {
    carried_supplies: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CurrentState {
    buildings: [EntityRef; 2],
    containers: [EntityRef; 2],
    open: bool,
    inventory: Inventory,
    ticks: u64,
}

impl From<State> for CurrentState {
    fn from(value: State) -> Self {
        Self {
            buildings: value.buildings,
            containers: value.containers,
            open: value.open,
            inventory: Inventory {
                carried_supplies: value.carried,
            },
            ticks: value.ticks,
        }
    }
}

impl From<CurrentState> for State {
    fn from(value: CurrentState) -> Self {
        Self {
            buildings: value.buildings,
            containers: value.containers,
            open: value.open,
            carried: value.inventory.carried_supplies,
            ticks: value.ticks,
        }
    }
}

fn decode(saved: &GameSaveState) -> Result<State, String> {
    match saved.version {
        1 => serde_json::from_slice::<State>(&saved.bytes),
        GAME_SCHEMA_VERSION => {
            serde_json::from_slice::<CurrentState>(&saved.bytes).map(State::from)
        }
        _ => {
            return Err(format!(
                "unsupported versioned demo game schema {}",
                saved.version
            ));
        }
    }
    .map_err(|error| format!("demo game schema {}: {error}", saved.version))
}

/// The same sample gameplay, writing only the current inventory-object schema.
pub struct VersionedDemo {
    inner: Demo,
}
impl VersionedDemo {
    pub fn new(inner: Demo) -> Self {
        Self { inner }
    }
}
impl GamePlugin for VersionedDemo {
    fn save_state(&self) -> Result<GameSaveState, String> {
        Ok(GameSaveState {
            version: GAME_SCHEMA_VERSION,
            bytes: serde_json::to_vec(&CurrentState::from(self.inner.state.clone()))
                .map_err(|error| error.to_string())?,
        })
    }
    fn playtest_state(&self) -> Option<String> {
        serde_json::to_string(&CurrentState::from(self.inner.state.clone())).ok()
    }
    fn fixed_update_with_actions(
        &mut self,
        scene: &mut Scene,
        elapsed: Duration,
        player: PlayerSnapshot,
        actions: &ActionState,
    ) -> GameFeedback {
        self.inner
            .fixed_update_with_actions(scene, elapsed, player, actions)
    }
    fn hud(&self) -> HudModel {
        self.inner.hud()
    }
}

/// Builds an independent current game from either supported schema. Engine
/// bounds/framing precede this hook; game invariants validate after conversion.
pub struct VersionedFactory(pub SaveHandle);
impl GameSaveFactory for VersionedFactory {
    fn prepare(
        &self,
        saved: &GameSaveState,
        scene: &Scene,
        session: &SessionState,
    ) -> Result<Box<dyn GamePlugin>, String> {
        let state = decode(saved)?;
        validate_state(&state, scene, session)?;
        Ok(Box::new(VersionedDemo::new(Demo {
            state,
            handle: self.0.clone(),
            status: format!("Restored game schema {} as version2", saved.version),
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::PrefabLibrary;
    use serde_json::json;

    fn fixture() -> Demo {
        let registry = crate::registry().unwrap();
        let mut library = PrefabLibrary::new(registry.clone());
        library.insert(&crate::definition()).unwrap();
        Demo::create(
            &library.prepare(crate::definition().id).unwrap(),
            registry,
            SaveHandle::new(),
        )
        .unwrap()
        .1
    }

    #[test]
    fn legacy_counter_converts_to_current_inventory_without_changing_game_intent() {
        let legacy = fixture();
        let old = legacy.save_state().unwrap();
        assert_eq!(old.version, 1);
        let expected = serde_json::to_value(&legacy.state).unwrap();
        assert_eq!(
            serde_json::to_value(decode(&old).unwrap()).unwrap(),
            expected
        );
        let current = VersionedDemo::new(legacy).save_state().unwrap();
        assert_eq!(current.version, 2);
        let value: serde_json::Value = serde_json::from_slice(&current.bytes).unwrap();
        assert_eq!(value["inventory"], json!({"carried_supplies": 0}));
        assert!(value.get("carried").is_none());
        assert_eq!(
            serde_json::to_value(decode(&current).unwrap()).unwrap(),
            expected
        );
    }

    #[test]
    fn version_dispatch_rejects_mixed_unknown_missing_and_future_layouts() {
        let legacy = fixture().save_state().unwrap();
        assert!(
            decode(&GameSaveState {
                version: 2,
                bytes: legacy.bytes.clone()
            })
            .is_err()
        );
        let current = VersionedDemo::new(fixture()).save_state().unwrap();
        assert!(
            decode(&GameSaveState {
                version: 1,
                bytes: current.bytes.clone()
            })
            .is_err()
        );
        assert!(
            decode(&GameSaveState {
                version: 99,
                bytes: current.bytes.clone()
            })
            .is_err()
        );
        let original: serde_json::Value = serde_json::from_slice(&current.bytes).unwrap();
        for inventory in [
            json!({}),
            json!({"carried_supplies": -1}),
            json!({"carried_supplies": 0, "unknown": true}),
        ] {
            let mut value = original.clone();
            value["inventory"] = inventory;
            assert!(
                decode(&GameSaveState {
                    version: 2,
                    bytes: serde_json::to_vec(&value).unwrap()
                })
                .is_err()
            );
        }
    }
}
