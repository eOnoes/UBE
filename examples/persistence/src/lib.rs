//! A small game owns containers, interactions and save schema; only public engine APIs.
use engine::{
    save_control::{SaveHandle, SaveOutcome},
    save_runtime::{GameSaveFactory, GameSaveState, SessionState},
    *,
};
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Duration};
pub mod commands;
mod diagnostics;
pub mod district;
pub mod mesh_commands;
pub mod versioned;
pub const PREFAB_PATH: &str = "prefabs/persistence-building.prefab.json";
pub const INTERACT: &str = "demo.doors";
pub const LOOT: &str = "demo.loot";
pub const SAVE: &str = "demo.save";
pub const LOAD: &str = "demo.load";
pub fn input_map() -> Result<InputMap, InputError> {
    let mut input = InputMap::default();
    for (action, key) in [
        (INTERACT, InputKey::E),
        (LOOT, InputKey::R),
        (SAVE, InputKey::F6),
        (LOAD, InputKey::F7),
    ] {
        input.bind(action, InputBinding::Key(key))?;
    }
    Ok(input)
}
#[cfg(all(test, feature = "playtest-headless"))]
mod acceptance;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Container {
    pub supplies: u32,
    pub partner: EntityRef,
}
impl Component for Container {
    const TYPE_NAME: &'static str = "persistence-demo.container.v1";
}
pub fn registry() -> Result<Arc<ComponentRegistry>, String> {
    let mut r = ComponentRegistry::new();
    r.register_serde::<Container>(Default::default(), |value| {
        if value.supplies <= 99 {
            Ok(())
        } else {
            Err("container supplies exceed99".into())
        }
    })
    .map_err(|e| e.to_string())?;
    Ok(Arc::new(r))
}
pub fn definition() -> PrefabDocument {
    let shapes = [
        ("rear", [0., 1., -1.5], [4., 2., 0.2]),
        ("left", [-2., 1., 0.], [0.2, 2., 3.]),
        ("right", [2., 1., 0.], [0.2, 2., 3.]),
        ("roof", [0., 2.1, 0.], [4.2, 0.2, 3.2]),
        ("front-left", [-1.5, 1., 1.5], [1., 2., 0.2]),
        ("front-right", [1.5, 1., 1.5], [1., 2., 0.2]),
        ("door", [0., 1., 1.5], [1.8, 2., 0.15]),
    ];
    PrefabDocument {
        version: PREFAB_FORMAT_VERSION,
        id: "00000000000000000000000000000841"
            .parse()
            .expect("fixed ID"),
        nodes: shapes
            .into_iter()
            .map(|(key, position, scale)| PrefabNode {
                key: key.into(),
                name: key.into(),
                parent: None,
                data: PrefabNodeData {
                    transform: Transform::default()
                        .with_translation(position)
                        .with_scale_xyz(scale),
                    model: Some("models/BoxTextured.glb".into()),
                    collider: Some(BoxCollider::new([0.5; 3]).expect("valid box")),
                    ..Default::default()
                },
            })
            .collect(),
        mounts: vec![],
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct State {
    buildings: [EntityRef; 2],
    containers: [EntityRef; 2],
    open: bool,
    carried: u32,
    ticks: u64,
}
pub struct Demo {
    state: State,
    handle: SaveHandle,
    status: String,
}
impl Demo {
    pub fn create(
        tree: &PrefabBlueprint,
        registry: Arc<ComponentRegistry>,
        handle: SaveHandle,
    ) -> Result<(Scene, Self), String> {
        let mut scene = Scene::with_component_registry(registry);
        let floor = scene.spawn(
            Transform::default()
                .with_translation([0., -0.1, 0.])
                .with_scale_xyz([24., 0.2, 24.]),
        );
        scene.set_model(
            floor,
            Some(ModelReference::new("models/BoxTextured.glb").map_err(|e| e.to_string())?),
        );
        scene.set_collider(
            floor,
            Some(BoxCollider::new([0.5; 3]).map_err(|e| e.to_string())?),
        );
        let mut buildings = Vec::new();
        let mut containers = Vec::new();
        for x in [-4., 4.] {
            let b = scene
                .instantiate_prefab(
                    tree,
                    Transform::default().with_translation([x, 0., -4.]),
                    None,
                )
                .map_err(|e| e.to_string())?;
            buildings.push(scene.entity_ref(b).ok_or("missing building identity")?);
            let c = scene.spawn(
                Transform::default()
                    .with_translation([x, 0.4, -4.])
                    .with_scale_xyz([0.8; 3]),
            );
            scene.set_model(
                c,
                Some(ModelReference::new("models/BoxTextured.glb").map_err(|e| e.to_string())?),
            );
            scene.set_collider(
                c,
                Some(BoxCollider::new([0.5; 3]).map_err(|e| e.to_string())?),
            );
            containers.push(scene.entity_ref(c).ok_or("missing container identity")?);
        }
        for i in 0..2 {
            let entity = containers[i].resolved(&scene).ok_or("missing container")?;
            scene
                .insert_component(
                    entity,
                    Container {
                        supplies: 10,
                        partner: containers[1 - i].clone(),
                    },
                )
                .map_err(|e| e.to_string())?;
        }
        let state = State {
            buildings: buildings.try_into().map_err(|_| "two buildings required")?,
            containers: containers
                .try_into()
                .map_err(|_| "two containers required")?,
            open: false,
            carried: 0,
            ticks: 0,
        };
        Ok((
            scene,
            Self {
                state,
                handle,
                status: "Ready".into(),
            },
        ))
    }
    pub fn toggle_doors(&mut self, scene: &mut Scene) -> Result<(), String> {
        let mut next = scene.clone();
        let open = !self.state.open;
        for root in &self.state.buildings {
            let root = root.resolved(&next).ok_or("missing building")?;
            let door = next
                .prefab_member(root, "nodes/door")
                .ok_or("missing door")?
                .resolved(&next)
                .ok_or("missing door entity")?;
            let transform = next
                .local_transform(door)
                .ok_or("missing door transform")?
                .with_rotation_y(if open {
                    std::f32::consts::FRAC_PI_2
                } else {
                    0.
                });
            next.try_set_local_transform(door, transform)
                .map_err(|e| e.to_string())?;
        }
        *scene = next;
        self.state.open = open;
        Ok(())
    }
    fn loot(&mut self, scene: &mut Scene, player: PlayerSnapshot) -> Result<(), String> {
        for target in &self.state.containers {
            let entity = target.resolved(scene).ok_or("missing container")?;
            let position = scene.world_matrix(entity).ok_or("missing position")?[3];
            if (position[0] - player.position[0]).powi(2)
                + (position[2] - player.position[2]).powi(2)
                > 6.25
            {
                continue;
            }
            let container = scene
                .component_mut::<Container>(entity)
                .ok_or("missing supplies")?;
            if container.supplies > 0 && self.state.carried < 20 {
                container.supplies -= 1;
                self.state.carried += 1;
            }
            return Ok(());
        }
        Err("Move closer to a storage crate".into())
    }
}
impl GamePlugin for Demo {
    fn save_state(&self) -> Result<GameSaveState, String> {
        Ok(GameSaveState {
            version: 1,
            bytes: serde_json::to_vec(&self.state).map_err(|e| e.to_string())?,
        })
    }
    fn playtest_state(&self) -> Option<String> {
        serde_json::to_string(&self.state).ok()
    }
    fn fixed_update_with_actions(
        &mut self,
        scene: &mut Scene,
        _: Duration,
        player: PlayerSnapshot,
        actions: &ActionState,
    ) -> GameFeedback {
        self.state.ticks = self.state.ticks.saturating_add(1);
        diagnostics::frame(self.state.ticks, player, actions);
        if let Ok(events) = self.handle.poll() {
            for event in events {
                diagnostics::event(self.state.ticks, &event);
                self.status = match event.result {
                    Ok(SaveOutcome::Saved { generation, .. }) => {
                        format!("Saved generation {generation}")
                    }
                    Ok(SaveOutcome::Loaded {
                        generation, source, ..
                    }) => format!("Loaded generation {generation} ({source:?})"),
                    Err(e) => e,
                };
            }
        }
        if actions.just_pressed(INTERACT) {
            self.status = self
                .toggle_doors(scene)
                .map(|_| "Doors changed".into())
                .unwrap_or_else(|e| e);
        }
        if actions.just_pressed(LOOT) {
            self.status = self
                .loot(scene, player)
                .map(|_| "Collected one supply".into())
                .unwrap_or_else(|e| e);
        }
        for (action, load) in [(SAVE, false), (LOAD, true)] {
            if actions.just_pressed(action) {
                let requested = if load {
                    self.handle.load("demo")
                } else {
                    self.handle.save("demo")
                };
                diagnostics::request(self.state.ticks, action, &requested);
                self.status = requested
                    .map(|id| format!("Request {id} queued"))
                    .unwrap_or_else(|e| e);
            }
        }
        GameFeedback::default()
    }
    fn hud(&self) -> HudModel {
        static DEFAULTS: std::sync::OnceLock<InputMap> = std::sync::OnceLock::new();
        self.hud_with_input(
            DEFAULTS.get_or_init(|| input_map().expect("built-in Depot Row inputs")),
        )
    }
    fn hud_with_input(&self, map: &InputMap) -> HudModel {
        let [movement, interactions] = control_hints(map);
        HudModel {
            panels: vec![HudPanel {
                title: "UBE persistence example".into(),
                lines: vec![
                    movement,
                    interactions,
                    format!("Carried supplies: {}", self.state.carried),
                    self.status.clone(),
                ],
                ..Default::default()
            }],
            ..Default::default()
        }
    }
}
fn control_hints(map: &InputMap) -> [String; 2] {
    use engine::input::{actions, contexts};
    let key = |action| {
        map.bindings_for(contexts::GAMEPLAY, action)
            .first()
            .copied()
            .map(InputBinding::label)
            .unwrap_or_else(|| "Unbound".into())
    };
    let movement = [
        actions::FORWARD,
        actions::LEFT,
        actions::BACKWARD,
        actions::RIGHT,
    ]
    .map(key)
    .join("/");
    [
        format!(
            "{} move | {} look | {} camera | {} doors",
            movement,
            key(actions::LOOK),
            key(actions::CYCLE_CAMERA),
            key(INTERACT)
        ),
        format!(
            "{} collect | F2 settings | {} save | {} load",
            key(LOOT),
            key(SAVE),
            key(LOAD)
        ),
    ]
}

fn validate_state(state: &State, scene: &Scene, session: &SessionState) -> Result<(), String> {
    if state.ticks != session.completed_tick || state.carried > 20 {
        return Err("incoherent demo game/clock".into());
    }
    let ids = state
        .buildings
        .iter()
        .chain(state.containers.iter())
        .map(EntityRef::id)
        .collect::<std::collections::BTreeSet<_>>();
    if ids.len() != 4 {
        return Err("saved demo references must be distinct".into());
    }
    let mut supplies = state.carried;
    let expected = Transform::default()
        .with_rotation_y(if state.open {
            std::f32::consts::FRAC_PI_2
        } else {
            0.
        })
        .rotation;
    for i in 0..2 {
        let root = state.buildings[i]
            .resolved(scene)
            .ok_or("missing saved building")?;
        let door = scene
            .prefab_member(root, "nodes/door")
            .and_then(|r| r.resolved(scene))
            .ok_or("missing saved door")?;
        let rotation = scene
            .local_transform(door)
            .ok_or("missing saved door transform")?
            .rotation;
        let dot = rotation
            .into_iter()
            .zip(expected)
            .map(|(a, b)| a * b)
            .sum::<f32>()
            .abs();
        if (dot - 1.).abs() > 1e-5 {
            return Err("saved door flag disagrees with the scene override".into());
        }
        let c = state.containers[i]
            .resolved(scene)
            .ok_or("missing saved container")?;
        let c = scene
            .component::<Container>(c)
            .ok_or("missing saved supplies")?;
        if c.partner.id() != state.containers[1 - i].id() || c.partner.resolved(scene).is_none() {
            return Err("broken saved container link".into());
        }
        supplies = supplies
            .checked_add(c.supplies)
            .ok_or("saved supply overflow")?;
    }
    if supplies != 20 {
        return Err("saved supplies are not conserved".into());
    }
    Ok(())
}
pub struct Factory(pub SaveHandle);
impl GameSaveFactory for Factory {
    fn prepare(
        &self,
        saved: &GameSaveState,
        scene: &Scene,
        session: &SessionState,
    ) -> Result<Box<dyn GamePlugin>, String> {
        if saved.version != 1 {
            return Err("unsupported demo game schema".into());
        }
        let state: State = serde_json::from_slice(&saved.bytes).map_err(|e| e.to_string())?;
        validate_state(&state, scene, session)?;
        Ok(Box::new(Demo {
            state,
            handle: self.0.clone(),
            status: "Saved game restored".into(),
        }))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn player_hud_labels_follow_current_keyboard_pad_and_unbound_actions() {
        let mut map = input_map().unwrap();
        assert!(control_hints(&map)[1].contains("F6 save"));
        map.rebind(SAVE, InputBinding::Key(InputKey::P)).unwrap();
        map.rebind(
            LOAD,
            InputBinding::GamepadButton(engine::input::GamepadButton::West),
        )
        .unwrap();
        map.rebind_in(engine::input::contexts::GAMEPLAY, LOOT, vec![])
            .unwrap();
        let hints = control_hints(&map);
        assert!(hints[1].contains("P save | Pad West load"));
        assert!(hints[1].contains("Unbound collect"));
    }

    #[test]
    fn public_demo_definition_and_linked_instances_validate() {
        let registry = registry().unwrap();
        let document = definition();
        let mut library = PrefabLibrary::new(registry.clone());
        library.insert(&document).unwrap();
        let tree = library.prepare(document.id).unwrap();
        let (mut scene, mut game) =
            Demo::create(&tree, registry.clone(), SaveHandle::new()).unwrap();
        assert_eq!(scene.prefab_assets().count(), 2);
        game.toggle_doors(&mut scene).unwrap();
        let document = scene.to_document().unwrap();
        assert_eq!(document.prefabs.len(), 2);
        assert!(document.prefabs.iter().all(|p| !p.overrides.is_empty()));
        for reference in &game.state.containers {
            let entity = reference.resolved(&scene).unwrap();
            assert!(
                scene
                    .component::<Container>(entity)
                    .unwrap()
                    .partner
                    .resolved(&scene)
                    .is_some()
            );
        }
        let session = SessionState {
            physics_events: Default::default(),
            player_actor: None,
            seed: 7,
            completed_tick: 0,
            rng_version: SimulationTick::ALGORITHM_VERSION,
            fixed_step_nanos: 16_666_667,
            character: CharacterConfig::default(),
            motor: CharacterState {
                position: [0., 1., 4.],
                stance: PlayerStance::Standing,
                vertical_velocity: 0.,
                grounded: false,
            },
            camera: CameraConfig::default(),
            view: save_runtime::ViewState {
                yaw: 0.,
                pitch: 0.,
                mode: CameraMode::ThirdPerson,
                sprint_energy: 30.,
                sprinting: false,
            },
        };
        let snapshot =
            save_runtime::SaveSnapshot::capture(&scene, session.clone(), Some(&game)).unwrap();
        let prepared = snapshot
            .prepare(registry, &library, Some(&Factory(SaveHandle::new())))
            .unwrap();
        assert_eq!(prepared.scene().to_document().unwrap(), document);
        assert_eq!(prepared.session().unwrap(), session);
        assert_eq!(
            prepared.game().unwrap().playtest_state(),
            game.playtest_state()
        );
        println!(
            "PERSISTENCE_PREFAB_JSON {}",
            serde_json::to_string(&definition()).unwrap()
        );
    }
}

#[cfg(test)]
mod source_fixture_tests {
    use super::*;
    #[test]
    fn committed_prefab_loads_through_the_public_root_aware_loader() {
        let workspace = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let root = AssetRoot::discover(Some(&workspace.join("assets"))).unwrap();
        let components = registry().unwrap();
        let tree = load_prefab_blueprint(
            &root,
            &ResourceReference {
                path: PREFAB_PATH.into(),
                id: Some(definition().id),
            },
            components.clone(),
        )
        .unwrap();
        let (scene, _) = Demo::create(&tree, components, SaveHandle::new()).unwrap();
        assert_eq!(scene.prefab_assets().count(), 2);
        assert_eq!(scene.entities().len(), 19);
    }
}

#[cfg(test)]
mod saved_state_guards {
    use super::*;
    #[test]
    fn factory_rejects_incoherent_flags_inventory_links_and_clock_without_changing_scene() {
        let registry = registry().unwrap();
        let mut library = PrefabLibrary::new(registry.clone());
        let doc = definition();
        library.insert(&doc).unwrap();
        let tree = library.prepare(doc.id).unwrap();
        let (mut scene, game) = Demo::create(&tree, registry, SaveHandle::new()).unwrap();
        let session = SessionState {
            physics_events: Default::default(),
            player_actor: None,
            seed: 7,
            completed_tick: 0,
            rng_version: SimulationTick::ALGORITHM_VERSION,
            fixed_step_nanos: 16_666_667,
            character: CharacterConfig::default(),
            motor: CharacterState {
                position: [0., 1., 4.],
                stance: PlayerStance::Standing,
                vertical_velocity: 0.,
                grounded: false,
            },
            camera: CameraConfig::default(),
            view: save_runtime::ViewState {
                yaw: 0.,
                pitch: 0.,
                mode: CameraMode::ThirdPerson,
                sprint_energy: 30.,
                sprinting: false,
            },
        };
        let before = scene.to_document().unwrap();
        let mut cases = Vec::new();
        let mut state = game.state.clone();
        state.open = true;
        cases.push(state);
        let mut state = game.state.clone();
        state.ticks = 1;
        cases.push(state);
        let mut state = game.state.clone();
        state.carried = 1;
        cases.push(state);
        let mut state = game.state.clone();
        state.buildings[1] = state.buildings[0].clone();
        cases.push(state);
        let mut state = game.state.clone();
        state.containers[1] = state.containers[0].clone();
        cases.push(state);
        for state in cases {
            let saved = GameSaveState {
                version: 1,
                bytes: serde_json::to_vec(&state).unwrap(),
            };
            assert!(
                Factory(SaveHandle::new())
                    .prepare(&saved, &scene, &session)
                    .is_err()
            );
            assert_eq!(scene.to_document().unwrap(), before);
        }
        let mut saved = game.save_state().unwrap();
        saved.version = 2;
        assert!(
            Factory(SaveHandle::new())
                .prepare(&saved, &scene, &session)
                .is_err()
        );
        let container = game.state.containers[0].resolved(&scene).unwrap();
        scene.component_mut::<Container>(container).unwrap().partner =
            game.state.containers[0].clone();
        assert!(
            Factory(SaveHandle::new())
                .prepare(&game.save_state().unwrap(), &scene, &session)
                .is_err()
        );
    }
}
