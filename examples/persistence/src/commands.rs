//! A public-facade example of context-first updates and deferred prefab commands.
use engine::*;
use std::sync::Arc;

pub const SPAWN: &str = "commands.spawn";
pub const REMOVE: &str = "commands.remove";
pub fn input_map() -> Result<InputMap, InputError> {
    let mut map = InputMap::default();
    map.bind(SPAWN, InputBinding::Key(InputKey::E))?;
    map.bind(REMOVE, InputBinding::Key(InputKey::R))?;
    Ok(map)
}
pub struct CommandExample {
    blueprint: Arc<PrefabBlueprint>,
    spawned: Vec<EntityRef>,
    pending: Option<CommandTicket>,
    tick: u64,
    last_completed: u64,
    status: String,
}
impl CommandExample {
    pub fn create(root: &AssetRoot) -> Result<(Scene, Self), String> {
        let registry = crate::registry()?;
        let blueprint = load_prefab_blueprint(
            root,
            &ResourceReference {
                path: crate::PREFAB_PATH.into(),
                id: Some(crate::definition().id),
            },
            registry.clone(),
        )?;
        let mut scene = Scene::with_component_registry(registry);
        let floor = scene
            .try_spawn(
                Transform::default()
                    .with_translation([0., -0.1, 0.])
                    .with_scale_xyz([24., 0.2, 24.]),
            )
            .map_err(|e| e.to_string())?;
        scene.set_model(
            floor,
            Some(ModelReference::new("models/BoxTextured.glb").map_err(|e| e.to_string())?),
        );
        scene.set_collider(
            floor,
            Some(BoxCollider::new([0.5; 3]).map_err(|e| e.to_string())?),
        );
        Ok((
            scene,
            Self {
                blueprint: Arc::new(blueprint),
                spawned: Vec::new(),
                pending: None,
                tick: 0,
                last_completed: 0,
                status: "Ready".into(),
            },
        ))
    }
}
impl GamePlugin for CommandExample {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        self.tick = ctx.clock().tick().number();
        if self.pending.is_none() {
            let requested = if ctx.actions().just_pressed(SPAWN) && self.spawned.len() < 8 {
                Some(ctx.instantiate(
                    self.blueprint.clone(),
                    Transform::default().with_translation([
                        self.spawned.len() as f32 * 5. - 7.5,
                        0.,
                        -4.,
                    ]),
                    None,
                ))
            } else if ctx.actions().just_pressed(REMOVE) {
                self.spawned
                    .last()
                    .cloned()
                    .map(|target| ctx.despawn(target))
            } else {
                None
            };
            if let Some(requested) = requested {
                match requested {
                    Ok(ticket) => {
                        self.pending = Some(ticket);
                        self.status = "Requested".into();
                    }
                    Err(error) => self.status = error.to_string(),
                }
            }
        }
        ctx.set_hud(HudModel {
            prompt: "E: place building   R: remove last building".into(),
            panels: vec![HudPanel {
                title: "Deferred commands".into(),
                lines: vec![
                    format!("Buildings: {} / 8", self.spawned.len()),
                    self.status.clone(),
                ],
                ..Default::default()
            }],
            ..Default::default()
        });
        Some(GameFeedback::default())
    }
    fn on_game_event(&mut self, _: &mut GameplayContext<'_>, event: &GameEvent) {
        if let GameEvent::CommandCompleted {
            ticket,
            completed_tick,
            result,
        } = event
        {
            if self.pending != Some(*ticket) {
                return;
            }
            self.pending = None;
            self.last_completed = *completed_tick;
            match result {
                Ok(CommandOutcome::Spawned(target)) => {
                    self.spawned.push(target.clone());
                    self.status = "Placed".into();
                }
                Ok(CommandOutcome::Despawned { target, .. }) => {
                    self.spawned.retain(|r| r.id() != target.id());
                    self.status = "Removed".into();
                }
                Ok(CommandOutcome::ColliderChanged { .. }) => {
                    self.status = "Collider updated".into()
                }
                Ok(CommandOutcome::BodyChanged { .. }) => self.status = "Body updated".into(),
                Ok(CommandOutcome::PlayerSelected { .. }) => {
                    self.status = "Player selection completed".into();
                }
                Ok(CommandOutcome::ActorDriven { .. }) => {
                    self.status = "Actor input accepted".into()
                }
                Err(error) => self.status = error.to_string(),
            }
        }
    }
    fn on_scene_replaced(&mut self, scene: &mut Scene) {
        self.pending = None;
        self.spawned.retain(|r| r.resolved(scene).is_some());
    }
    fn playtest_state(&self) -> Option<String> {
        Some(serde_json::json!({"version":1,"tick":self.tick,"last_completed":self.last_completed,
            "pending":self.pending.is_some(),"spawned":self.spawned.iter().map(EntityRef::id).collect::<Vec<_>>()}).to_string())
    }
}
