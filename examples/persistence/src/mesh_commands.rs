//! A game-owned pending/error/recovery UI using public collider command services.
use engine::*;

pub const APPLY: &str = "mesh.apply";
pub const REJECT: &str = "mesh.reject";
pub const RESET: &str = "mesh.reset";
pub fn input_map() -> Result<InputMap, InputError> {
    let mut map = InputMap::default();
    for (action, key) in [
        (APPLY, InputKey::T),
        (REJECT, InputKey::B),
        (RESET, InputKey::R),
    ] {
        map.bind(action, InputBinding::Key(key))?;
    }
    Ok(map)
}
pub struct MeshCommandExample {
    target: EntityRef,
    source: String,
    node: u32,
    pending: Option<(CommandTicket, &'static str)>,
    status: String,
    active: &'static str,
    last_error: Option<String>,
    requests: usize,
    receipts: usize,
    query_distance: Option<f32>,
    tick: u64,
}
impl MeshCommandExample {
    pub fn create(source: &str, node: u32) -> Result<(Scene, Self), String> {
        // Validate the intent before opening a window, not only after input.
        MeshColliderReference::new(
            source,
            MeshColliderSelection {
                node: ModelNodeSelector::SourceIndex(node),
                primitive: 0,
                kind: CookedMeshKind::TriangleMesh,
            },
        )
        .map_err(|e| e.to_string())?;
        let mut scene = Scene::new();
        let floor = scene.spawn(
            Transform::default()
                .with_translation([0., -0.1, 0.])
                .with_scale_xyz([24., 0.2, 24.]),
        );
        scene.set_model(
            floor,
            Some(ModelReference::new("models/BoxTextured.glb").map_err(|e| e.to_string())?),
        );
        scene
            .try_set_collider(
                floor,
                Some(BoxCollider::new([0.5; 3]).map_err(|e| e.to_string())?),
            )
            .map_err(|e| e.to_string())?;
        let target = scene.spawn(Transform::default().with_translation([0., 1., -4.]));
        scene.set_model(
            target,
            Some(ModelReference::new("models/BoxTextured.glb").map_err(|e| e.to_string())?),
        );
        scene
            .try_set_collider(
                target,
                Some(BoxCollider::new([0.25; 3]).map_err(|e| e.to_string())?),
            )
            .map_err(|e| e.to_string())?;
        let target = scene.entity_ref(target).unwrap();
        Ok((
            scene,
            Self {
                target,
                source: source.into(),
                node,
                pending: None,
                status: "Ready".into(),
                active: "Original collider",
                last_error: None,
                requests: 0,
                receipts: 0,
                query_distance: None,
                tick: 0,
            },
        ))
    }
    fn model(&self) -> HudModel {
        HudModel {
            prompt: "T: apply cooked collision   B: try invalid selection   R: restore original"
                .into(),
            panels: vec![HudPanel {
                title: "Collision updates".into(),
                lines: vec![
                    self.status.clone(),
                    self.active.into(),
                    "Old collision stays active.".into(),
                    if self.last_error.is_some() {
                        "Rejected; old collider kept.".into()
                    } else {
                        "You can move while it loads.".into()
                    },
                ],
                ..Default::default()
            }],
            ..Default::default()
        }
    }
    fn trace(&self) {
        if std::env::var_os("UBE_MESH_COMMAND_TRACE").is_some() {
            eprintln!("MESH_COMMAND_STATE {}", self.playtest_state().unwrap());
        }
    }
}
impl GamePlugin for MeshCommandExample {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        self.tick = ctx.clock().tick().number();
        self.query_distance = ctx
            .physics()
            .raycast([0.125, 10., -3.875], [0., -1., 0.], 20., Default::default())
            .ok()
            .flatten()
            .filter(|h| h.entity == self.target)
            .map(|h| h.distance);
        if self.pending.is_none() {
            let choice = if ctx.actions().just_pressed(APPLY) {
                Some((false, "Cooked mesh"))
            } else if ctx.actions().just_pressed(REJECT) {
                Some((true, "Invalid selection"))
            } else {
                None
            };
            let requested = if let Some((invalid, label)) = choice {
                let source = MeshColliderReference::new(
                    &self.source,
                    MeshColliderSelection {
                        node: ModelNodeSelector::SourceIndex(self.node),
                        primitive: if invalid { 999_999 } else { 0 },
                        kind: CookedMeshKind::TriangleMesh,
                    },
                );
                Some(
                    source
                        .map_err(|e| e.to_string())
                        .and_then(|source| {
                            ctx.request_collider_shape(
                                self.target.clone(),
                                Some(ColliderShape::CookedMesh { source }),
                            )
                            .map_err(|e| e.to_string())
                        })
                        .map(|ticket| (ticket, label)),
                )
            } else if ctx.actions().just_pressed(RESET) {
                Some(
                    ctx.request_collider_shape(
                        self.target.clone(),
                        Some(BoxCollider::new([0.25; 3]).unwrap().into()),
                    )
                    .map(|ticket| (ticket, "Original collider"))
                    .map_err(|e| e.to_string()),
                )
            } else {
                None
            };
            if let Some(result) = requested {
                self.last_error = None;
                match result {
                    Ok(pending) => {
                        self.pending = Some(pending);
                        self.requests += 1;
                        self.status = "Preparing update...".into();
                    }
                    Err(error) => {
                        self.status = "Could not start update".into();
                        self.last_error = Some(error);
                    }
                }
                self.trace();
            }
        }
        ctx.set_hud(self.model());
        Some(GameFeedback::default())
    }
    fn on_game_event(&mut self, ctx: &mut GameplayContext<'_>, event: &GameEvent) {
        let GameEvent::CommandCompleted { ticket, result, .. } = event else {
            return;
        };
        let Some((expected, label)) = self.pending else {
            return;
        };
        if expected != *ticket {
            return;
        }
        self.pending = None;
        self.receipts += 1;
        match result {
            Ok(CommandOutcome::ColliderChanged { target }) if *target == self.target => {
                self.active = label;
                self.status = "Update ready".into();
                self.last_error = None;
            }
            Ok(_) => {
                self.status = "Unexpected update result".into();
                self.last_error = Some("Unexpected command outcome".into());
            }
            Err(error) => {
                self.status = "Update rejected".into();
                self.last_error = Some(error.to_string());
            }
        }
        ctx.set_hud(self.model());
        self.trace();
    }
    fn on_scene_replaced(&mut self, scene: &mut Scene) {
        self.pending = None;
        self.active = if self
            .target
            .resolved(scene)
            .and_then(|e| scene.collider_shape(e))
            .is_some_and(|s| matches!(s, ColliderShape::CookedMesh { .. }))
        {
            "Cooked mesh"
        } else {
            "Original collider"
        };
        self.last_error = None;
        self.status = "Scene replaced".into();
    }
    fn playtest_state(&self) -> Option<String> {
        Some(serde_json::json!({"version":1,"tick":self.tick,"pending":self.pending.is_some(),"status":self.status,"active":self.active,"error":self.last_error,"requests":self.requests,"receipts":self.receipts,"query_distance":self.query_distance}).to_string())
    }
    fn hud(&self) -> HudModel {
        self.model()
    }
}
