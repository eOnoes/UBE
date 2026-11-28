//! Full ordinary callback -> deferred command -> native solver -> next-tick event.
use super::*;
struct BodyGame {
    target: EntityRef,
    pending: Option<CommandTicket>,
    observations: Rc<RefCell<Vec<serde_json::Value>>>,
}
impl GamePlugin for BodyGame {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        let tick = ctx.clock().tick().number();
        let entity = self.target.resolved(ctx.scene()).unwrap();
        let matrix = ctx.scene().world_matrix(entity).unwrap();
        let old_motion = ctx.scene().body_motion(entity).unwrap();
        let origin = [matrix[3][0], 8., matrix[3][2]];
        let old_hit = ctx
            .physics()
            .raycast(origin, [0., -1., 0.], 10., Default::default())
            .unwrap()
            .unwrap();
        assert_eq!(old_hit.entity, self.target);
        let command = match tick {
            1 => Some(BodyCommand::Impulse {
                vector: [4., 0., 0.],
                point: None,
            }),
            2 => Some(BodyCommand::Force {
                vector: [12., 0., 0.],
                point: None,
            }),
            3 => Some(BodyCommand::Sleep),
            4 => Some(BodyCommand::Wake),
            5 => Some(BodyCommand::Velocity {
                linear: [3., 0., 0.],
                angular: [0.; 3],
            }),
            6 => Some(BodyCommand::Teleport {
                position: [6., 3., -3.],
                rotation: [0., 0., 0., 1.],
                reset_velocity: true,
            }),
            7 => {
                assert!(
                    ctx.request_body_command(
                        self.target.clone(),
                        BodyCommand::Velocity {
                            linear: [f32::NAN, 0., 0.],
                            angular: [0.; 3]
                        }
                    )
                    .is_err()
                );
                Some(BodyCommand::TorqueImpulse([0., 0., 1_000_000.]))
            }
            _ => None,
        };
        if let Some(command) = command {
            assert!(self.pending.is_none());
            self.pending = Some(
                ctx.request_body_command(self.target.clone(), command)
                    .unwrap(),
            );
        }
        // Neither scene motion nor the synchronized query snapshot changes inside
        // the callback simply because a command was admitted.
        assert_eq!(ctx.scene().body_motion(entity), Some(old_motion));
        assert_eq!(ctx.scene().world_matrix(entity).unwrap(), matrix);
        let after = ctx
            .physics()
            .raycast(origin, [0., -1., 0.], 10., Default::default())
            .unwrap()
            .unwrap();
        assert_eq!(after.entity, old_hit.entity);
        assert_eq!(after.distance, old_hit.distance);
        self.observations.borrow_mut().push(serde_json::json!({"kind":"update","tick":tick,"position":matrix[3],"motion":old_motion,"distance":old_hit.distance}));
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
        if *completed_tick == 7 {
            assert!(matches!(result, Err(CommandError::Invalid(_))));
        } else {
            assert!(
                matches!(result,Ok(CommandOutcome::BodyChanged {target}) if *target==self.target)
            );
        }
        self.observations.borrow_mut().push(serde_json::json!({"kind":"event","tick":ctx.clock().tick().number(),"completed_tick":completed_tick,"ok":result.is_ok()}));
    }
}
fn collect(batch: u32) -> Vec<serde_json::Value> {
    let mut h = Harness::new(false, SpawnMode::None);
    let scene = h.app.simulation.as_mut().unwrap().scene_mut();
    let e = scene.spawn(Transform::default().with_translation([3., 3., -3.]));
    scene
        .try_set_collider(e, Some(BoxCollider::new([0.5; 3]).unwrap()))
        .unwrap();
    scene
        .try_set_rigid_body(
            e,
            Some(RigidBody {
                mass: BodyMass::Mass(2.),
                gravity_scale: 0.,
                ..Default::default()
            }),
        )
        .unwrap();
    // Only interpolation math consumes this reference; no fake GPU readiness or
    // asset success is asserted by this ordinary CPU-owner integration check.
    scene.set_model(
        e,
        Some(ModelReference::new("interpolation-probe.glb").unwrap()),
    );
    let target = scene.entity_ref(e).unwrap();
    let observations = Rc::new(RefCell::new(Vec::new()));
    h.app.game_plugin = Some(Box::new(BodyGame {
        target: target.clone(),
        pending: None,
        observations: observations.clone(),
    }));
    for _ in 0..8 / batch {
        assert_eq!(
            h.app
                .advance_gameplay(SIMULATION_STEP * batch)
                .unwrap()
                .steps,
            batch
        );
    }
    let simulation = h.app.simulation.as_mut().unwrap();
    let entity = target.resolved(simulation.scene()).unwrap();
    let world = simulation.scene().world_matrix(entity).unwrap();
    assert!((world[3][0] - 6.).abs() < 0.001);
    assert_eq!(
        simulation
            .scene()
            .body_motion(entity)
            .unwrap()
            .linear_velocity,
        [0.; 3]
    );
    let item = simulation
        .render_model_transforms(None, 0.)
        .into_iter()
        .find(|item| item.entity == entity)
        .unwrap();
    assert!(
        (item.transform[3][0] - 6.).abs() < 0.001,
        "teleported presentation blended from the old location"
    );
    let result = observations.borrow().clone();
    assert_eq!(result.len(), 15);
    result
}
#[test]
fn ordinary_body_commands_keep_callback_queries_stable_and_match_batched_fixed_steps() {
    let single = collect(1);
    for batch in [2, 4] {
        assert_eq!(single, collect(batch));
    }
    let updates = single
        .iter()
        .filter(|v| v["kind"] == "update")
        .collect::<Vec<_>>();
    assert_eq!(updates.len(), 8);
    assert!((updates[1]["motion"]["linear_velocity"][0].as_f64().unwrap() - 2.).abs() < 0.001);
    assert!((updates[2]["motion"]["linear_velocity"][0].as_f64().unwrap() - 2.1).abs() < 0.001);
    assert_eq!(updates[3]["motion"]["sleeping"], true);
    assert_eq!(updates[4]["motion"]["sleeping"], false);
    assert_eq!(
        single
            .iter()
            .filter(|v| v["kind"] == "event" && v["ok"] == false)
            .count(),
        1
    );
}
