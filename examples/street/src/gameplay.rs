use super::*;
pub(crate) fn hinge(open: bool) -> JointKind {
    JointKind::Hinge {
        limits: Some([-0.05, 1.5]),
        motor: Some(HingeMotor {
            target_angle: if open { 1.45 } else { 0. },
            stiffness: 90.,
            damping: 22.,
            max_torque: 150.,
            ..Default::default()
        }),
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Target {
    Door,
    Storage(u32),
}

impl Street {
    fn interaction_target(&self, ctx: &GameplayContext<'_>) -> Result<Option<Target>, String> {
        let filter = PhysicsQueryFilter {
            excluded: std::slice::from_ref(&self.state.player),
            ..Default::default()
        };
        // A temporarily unsafe camera simply offers no interaction this tick.
        let Some(hit) = ctx
            .camera_raycast(ctx.viewport_aspect(), 32., filter)
            .ok()
            .flatten()
        else {
            return Ok(None);
        };
        let target = if hit.entity == self.state.door {
            Target::Door
        } else if hit.entity == self.state.storage {
            let entity = self
                .state
                .storage
                .resolved(ctx.scene())
                .ok_or("storage missing")?;
            let supplies = ctx
                .scene()
                .component::<Storage>(entity)
                .ok_or("storage missing")?
                .supplies;
            Target::Storage(supplies)
        } else {
            return Ok(None);
        };
        let snapshot = ctx.actor_snapshot(&self.state.player).map_err(string)?;
        let mut eye = snapshot.feet();
        eye[1] += snapshot.character.eye_height(snapshot.state.stance);
        let delta: [f32; 3] = std::array::from_fn(|i| hit.point[i] - eye[i]);
        let distance = delta.iter().map(|x| x * x).sum::<f32>().sqrt();
        if !(0.0001..=2.5).contains(&distance) {
            return Ok(None);
        }
        // A third-person camera can see around a corner. Confirm reach from the actor.
        let reachable = ctx
            .physics()
            .raycast(eye, delta, distance + 0.01, filter)
            .map_err(string)?
            .is_some_and(|h| h.entity == hit.entity);
        Ok(reachable.then_some(target))
    }
    fn update(&mut self, ctx: &mut GameplayContext<'_>) -> Result<(), String> {
        self.state.ticks = ctx.clock().tick().number();
        avatar::update(ctx, &self.state.player, avatar::Role::Player)?;
        let npc_down = avatar::update(ctx, &self.state.npc, avatar::Role::Npc)?;
        if self.state.ticks.is_multiple_of(120) {
            tracing::debug!(profile=?ctx.navigation_profile_status(0),
                agent=?ctx.navigation_agent_status(&self.state.npc),
                stats=?ctx.navigation_stats(),path=?ctx.navigation_path(&self.state.npc),
                "street navigation");
        }
        if !self.selected {
            ctx.request_player_actor(Some(self.state.player.clone()))
                .map_err(string)?;
            self.selected = true;
        }
        for event in self.handle.poll().map_err(string)? {
            self.status = match event.result {
                Ok(outcome) => format!("{outcome:?}"),
                Err(error) => error,
            };
        }
        let target = self.interaction_target(ctx)?;
        self.prompt = match target {
            Some(Target::Door) => StreetPrompt::Door,
            Some(Target::Storage(0)) => StreetPrompt::Empty,
            Some(Target::Storage(_)) if self.state.carried < 20 => StreetPrompt::Collect,
            Some(Target::Storage(_)) => StreetPrompt::Full,
            None => StreetPrompt::None,
        };
        let interact = ctx.actions().just_pressed(DOOR);
        if interact && target == Some(Target::Door) {
            let entity = self
                .state
                .joint
                .resolved(ctx.scene())
                .ok_or("hinge missing")?;
            let mut joint = ctx.scene().joint(entity).ok_or("hinge missing")?.clone();
            joint.kind = hinge(!self.state.door_open);
            ctx.set_joint(&self.state.joint, Some(joint))
                .map_err(string)?;
            self.state.door_open = !self.state.door_open;
        }
        // Keep conservative logical passability on a stable anchor; dynamic hinge
        // jitter must not invalidate a navigation build every simulation tick.
        let door = self
            .state
            .door
            .resolved(ctx.scene())
            .ok_or("door missing")?;
        let matrix = ctx
            .scene()
            .world_matrix(door)
            .ok_or("door matrix missing")?;
        let open_enough = matrix[2][0].atan2(matrix[2][2]).abs() > 1.25;
        let blocker = self
            .state
            .blocker
            .resolved(ctx.scene())
            .ok_or("blocker missing")?;
        let mut obstacle = *ctx.scene().nav_obstacle(blocker).ok_or("blocker missing")?;
        let enabled = !(self.state.door_open && open_enough);
        if obstacle.enabled != enabled {
            obstacle.enabled = enabled;
            ctx.set_nav_obstacle(&self.state.blocker, Some(obstacle))
                .map_err(string)?;
        }
        if matches!(target, Some(Target::Storage(1..)))
            && self.state.carried < 20
            && (interact || ctx.actions().just_pressed(LOOT))
        {
            ctx.edit_component::<Storage>(&self.state.storage, |v| v.supplies -= 1)
                .map_err(string)?;
            self.state.carried += 1;
        }
        self.update_navigation(ctx, npc_down)?;
        for (action, load) in [(SAVE, false), (LOAD, true)] {
            if ctx.actions().just_pressed(action) {
                if load {
                    self.handle.load("1")
                } else {
                    self.handle.save("1")
                }
                .map_err(string)?;
            }
        }
        Ok(())
    }

    fn update_navigation(
        &mut self,
        ctx: &mut GameplayContext<'_>,
        npc_down: bool,
    ) -> Result<(), String> {
        if npc_down {
            let e = self.state.npc.resolved(ctx.scene()).ok_or("NPC missing")?;
            let mut intent = *ctx
                .scene()
                .nav_agent(e)
                .ok_or("navigation intent missing")?;
            let radius = NavAgent::default().arrival_radius;
            if intent.goal.is_some() || intent.arrival_radius != radius {
                intent.goal = None;
                intent.arrival_radius = radius;
                ctx.set_nav_agent(&self.state.npc, Some(intent))
                    .map_err(string)?;
            }
            self.state.following = false;
            self.legacy_navigation = false;
            return Ok(());
        }
        if self.legacy_navigation {
            let e = self.state.npc.resolved(ctx.scene()).ok_or("NPC missing")?;
            let mut intent = *ctx
                .scene()
                .nav_agent(e)
                .ok_or("navigation intent missing")?;
            intent.arrival_radius = if self.state.following {
                FOLLOW_DISTANCE
            } else {
                NavAgent::default().arrival_radius
            };
            if self.state.following {
                intent.goal = Some(
                    ctx.actor_snapshot(&self.state.player)
                        .map_err(string)?
                        .feet(),
                );
            } else if intent.goal != Some(GOALS[self.state.waypoint]) {
                // A stopped legacy follower must not continue chasing an old
                // player position. Keep legitimate fixed-waypoint intent.
                intent.goal = None;
            }
            ctx.set_nav_agent(&self.state.npc, Some(intent))
                .map_err(string)?;
            self.legacy_navigation = false;
        }
        let follow_toggled = ctx.actions().just_pressed(FOLLOW);
        if follow_toggled {
            self.state.following = !self.state.following;
        }
        let waypoint = ctx.actions().just_pressed(WAYPOINT);
        if waypoint {
            self.state.waypoint = (self.state.waypoint + 1) % GOALS.len();
            self.state.following = false;
        }
        if waypoint
            || follow_toggled
            || (self.state.following && self.state.ticks.is_multiple_of(30))
        {
            let e = self.state.npc.resolved(ctx.scene()).ok_or("NPC missing")?;
            let mut intent = *ctx
                .scene()
                .nav_agent(e)
                .ok_or("navigation intent missing")?;
            let goal = if follow_toggled && !self.state.following && !waypoint {
                None
            } else if self.state.following {
                Some(
                    ctx.actor_snapshot(&self.state.player)
                        .map_err(string)?
                        .feet(),
                )
            } else {
                Some(GOALS[self.state.waypoint])
            };
            let moved = match (intent.goal, goal) {
                (Some(old), Some(goal)) => {
                    old.into_iter()
                        .zip(goal)
                        .map(|(a, b)| (a - b).powi(2))
                        .sum::<f32>()
                        > 0.5625
                }
                (a, b) => a != b,
            };
            if waypoint || follow_toggled || moved {
                intent.goal = goal;
                intent.arrival_radius = if self.state.following {
                    FOLLOW_DISTANCE
                } else {
                    NavAgent::default().arrival_radius
                };
                ctx.set_nav_agent(&self.state.npc, Some(intent))
                    .map_err(string)?;
            }
        }
        Ok(())
    }
}
impl GamePlugin for Street {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        if let Err(error) = self.update(ctx) {
            self.status = error.clone();
            self.last_error = Some(error);
        }
        Some(GameFeedback {
            sound_requests: std::mem::take(&mut self.pending_sounds),
            ..Default::default()
        })
    }
    fn on_game_event(&mut self, ctx: &mut GameplayContext<'_>, event: &GameEvent) {
        if let Some(spatial) = avatar::footstep(ctx, event) {
            self.pending_sounds.push(SoundRequest {
                request_id: self.pending_sounds.len() as u64 + 1,
                sound: FOOTSTEP.into(),
                settings: VoiceSettings {
                    spatial: Some(spatial),
                    ..Default::default()
                },
            });
        }
        if let GameEvent::Physics { event, .. } = event {
            let pair = &event.pair;
            if matches!(event.kind, PhysicsEventKind::CollisionStarted)
                && (pair.a == self.state.crate_body || pair.b == self.state.crate_body)
                && let Some(body) = self.state.crate_body.resolved(ctx.scene())
                && let Some(world) = ctx.scene().world_matrix(body)
            {
                self.pending_sounds.push(SoundRequest {
                    request_id: self.pending_sounds.len() as u64 + 1,
                    sound: CRATE_IMPACT.into(),
                    settings: VoiceSettings {
                        pitch: 0.65,
                        spatial: Some(SpatialSettings {
                            position: [world[3][0], world[3][1], world[3][2]],
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                });
            }
            if (pair.a == self.state.player && pair.b == self.state.trigger)
                || (pair.b == self.state.player && pair.a == self.state.trigger)
            {
                match event.kind {
                    PhysicsEventKind::TriggerEntered => {
                        self.state.enters = self.state.enters.saturating_add(1)
                    }
                    PhysicsEventKind::TriggerExited => {
                        self.state.exits = self.state.exits.saturating_add(1)
                    }
                    _ => {}
                }
            }
        }
        if let GameEvent::CommandCompleted {
            result: Err(error), ..
        } = event
        {
            self.status = error.to_string();
            self.last_error = Some(self.status.clone());
        }
    }
    fn save_state(&self) -> Result<GameSaveState, String> {
        if let Some(error) = &self.last_error {
            return Err(format!("street update failed: {error}"));
        }
        Ok(GameSaveState {
            version: if self.legacy_navigation { 1 } else { 2 },
            bytes: serde_json::to_vec(&self.state).map_err(string)?,
        })
    }
    fn playtest_state(&self) -> Option<String> {
        if self.last_error.is_some() {
            return None;
        }
        serde_json::to_string(&self.state).ok()
    }
    fn hud(&self) -> HudModel {
        static DEFAULTS: std::sync::OnceLock<InputMap> = std::sync::OnceLock::new();
        self.hud_with_input(DEFAULTS.get_or_init(|| input_map().expect("built-in street bindings")))
    }

    fn hud_with_input(&self, map: &InputMap) -> HudModel {
        use engine::input::{actions, contexts};
        let first = |action| {
            map.bindings_for(contexts::GAMEPLAY, action)
                .first()
                .copied()
        };
        let label = |binding: Option<InputBinding>| match binding {
            Some(InputBinding::MouseButton(InputMouseButton::Right)) => "RMB".into(),
            Some(InputBinding::Key(InputKey::ShiftLeft)) => "L Shift".into(),
            Some(value) => value.label(),
            None => "Unbound".into(),
        };
        let key = |action| label(first(action));
        let move_keys = [
            actions::FORWARD,
            actions::LEFT,
            actions::BACKWARD,
            actions::RIGHT,
        ]
        .map(key);
        let movement = if move_keys.iter().all(|s| s.len() == 1) {
            move_keys.concat()
        } else {
            move_keys.join("/")
        };
        let prompt = match self.prompt {
            StreetPrompt::Door => format!(
                "{}: {} door",
                key(DOOR),
                if self.state.door_open {
                    "Close"
                } else {
                    "Open"
                }
            ),
            StreetPrompt::Collect => format!(
                "{}: Collect supply",
                label(first(DOOR).or_else(|| first(LOOT)))
            ),
            StreetPrompt::Empty => "Storage empty".into(),
            StreetPrompt::Full => "Inventory full".into(),
            StreetPrompt::None => String::new(),
        };
        HudModel {
            prompt,
            crosshair: true,
            panels: vec![HudPanel {
                title: "UBE integrated street".into(),
                lines: vec![
                    format!(
                        "{movement} move | {} look | {} view | {} attack",
                        key(actions::LOOK),
                        key(actions::CYCLE_CAMERA),
                        key(ATTACK)
                    ),
                    format!(
                        "{} jump | {} sprint | {} NPC down/up",
                        key(actions::JUMP),
                        key(actions::SPRINT),
                        key(TOGGLE_NPC_DOWN)
                    ),
                    format!(
                        "{} interact | {} loot | {} follow | {} route",
                        key(DOOR),
                        key(LOOT),
                        key(FOLLOW),
                        key(WAYPOINT)
                    ),
                    format!(
                        "{} save | {} load | F2 menu | F3 inspector",
                        key(SAVE),
                        key(LOAD)
                    ),
                    format!(
                        "Supplies {}/20 | trigger enter/exit {}/{}",
                        self.state.carried, self.state.enters, self.state.exits
                    ),
                    self.status.clone(),
                ],
                ..Default::default()
            }],
            ..Default::default()
        }
    }
}
