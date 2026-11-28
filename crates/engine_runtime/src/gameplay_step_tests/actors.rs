use super::*;
struct ActorGame {
    target: EntityRef,
    pending: Option<CommandTicket>,
    observations: Rc<RefCell<Vec<serde_json::Value>>>,
}
impl GamePlugin for ActorGame {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        let tick = ctx.clock().tick().number();
        let e = self.target.resolved(ctx.scene()).unwrap();
        if tick > 1 {
            assert_eq!(ctx.actor_status(&self.target), Some(ActorStatus::Active));
            assert_eq!(ctx.actor_stats().active, 1);
        }
        let world = ctx.scene().world_matrix(e).unwrap();
        let motor = ctx.scene().actor_motor(e).unwrap();
        let origin = [world[3][0], 8., world[3][2]];
        let hit = ctx
            .physics()
            .raycast(origin, [0., -1., 0.], 10., Default::default())
            .unwrap()
            .unwrap();
        assert_eq!(hit.entity, self.target);
        let drive = match tick {
            1 => Some(ActorDrive {
                horizontal_velocity: [3., 0., 0.],
                ..Default::default()
            }),
            2 => Some(ActorDrive {
                horizontal_velocity: [-3., 0., 0.],
                ..Default::default()
            }),
            4 => Some(ActorDrive {
                stance: Some(PlayerStance::Crouching),
                ..Default::default()
            }),
            5 => Some(ActorDrive {
                stance: Some(PlayerStance::Standing),
                ..Default::default()
            }),
            _ => None,
        };
        assert!(
            ctx.request_actor_drive(
                self.target.clone(),
                ActorDrive {
                    horizontal_velocity: [0., 1., 0.],
                    ..Default::default()
                }
            )
            .is_err()
        );
        if let Some(drive) = drive {
            assert!(self.pending.is_none());
            self.pending = Some(ctx.request_actor_drive(self.target.clone(), drive).unwrap());
        }
        assert_eq!(ctx.scene().world_matrix(e).unwrap(), world);
        assert_eq!(ctx.scene().actor_motor(e).unwrap(), motor);
        assert_eq!(
            ctx.physics()
                .raycast(origin, [0., -1., 0.], 10., Default::default())
                .unwrap()
                .unwrap()
                .distance,
            hit.distance
        );
        self.observations.borrow_mut().push(serde_json::json!({"kind":"update","tick":tick,"world":world,"motor":motor,"distance":hit.distance}));
        Some(GameFeedback::default())
    }
    fn on_game_event(&mut self, ctx: &mut GameplayContext<'_>, event: &GameEvent) {
        let GameEvent::CommandCompleted {
            ticket,
            completed_tick,
            result,
        } = event
        else {
            return;
        };
        assert_eq!(self.pending.take(), Some(*ticket));
        assert_eq!(ctx.clock().tick().number(), completed_tick + 1);
        assert!(matches!(result,Ok(CommandOutcome::ActorDriven {target}) if *target==self.target));
        self.observations.borrow_mut().push(serde_json::json!({"kind":"event","tick":ctx.clock().tick().number(),"completed_tick":completed_tick}));
    }
}
fn collect(batch: u32) -> Vec<serde_json::Value> {
    let mut h = Harness::new(false, SpawnMode::None);
    let s = h.app.simulation.as_mut().unwrap().scene_mut();
    let e = s.spawn(Transform::default().with_translation([3., 3., -3.]));
    let definition = ActorDefinition::default();
    s.try_set_collider_shape(e, Some(definition.collider(PlayerStance::Standing)))
        .unwrap();
    s.try_set_rigid_body(
        e,
        Some(RigidBody {
            kind: BodyKind::KinematicPosition,
            gravity_scale: 0.,
            ..Default::default()
        }),
    )
    .unwrap();
    s.try_set_actor(e, Some(definition)).unwrap();
    let observations = Rc::new(RefCell::new(Vec::new()));
    h.app.game_plugin = Some(Box::new(ActorGame {
        target: s.entity_ref(e).unwrap(),
        pending: None,
        observations: observations.clone(),
    }));
    for _ in 0..6 / batch {
        assert_eq!(
            h.app
                .advance_gameplay(SIMULATION_STEP * batch)
                .unwrap()
                .steps,
            batch
        );
    }
    observations.borrow().clone()
}
#[test]
fn public_actor_drives_keep_callback_queries_stable_and_match_batched_steps() {
    let single = collect(1);
    assert_eq!(single, collect(2));
    assert_eq!(single, collect(3));
    let updates = single
        .iter()
        .filter(|v| v["kind"] == "update")
        .collect::<Vec<_>>();
    assert_eq!(updates.len(), 6);
    assert!((updates[1]["world"][3][0].as_f64().unwrap() - 3.05).abs() < 0.001);
    assert!((updates[2]["world"][3][0].as_f64().unwrap() - 3.).abs() < 0.001);
    assert_eq!(updates[4]["motor"]["stance"], "Crouching");
    assert_eq!(updates[5]["motor"]["stance"], "Standing");
    assert_eq!(single.iter().filter(|v| v["kind"] == "event").count(), 4);
}
