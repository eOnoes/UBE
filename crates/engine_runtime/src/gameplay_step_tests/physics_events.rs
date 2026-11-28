use super::*;
struct EventGame {
    body: EntityRef,
    trigger: EntityRef,
    observations: Rc<RefCell<Vec<String>>>,
}
impl GamePlugin for EventGame {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        let tick = ctx.clock().tick().number();
        self.observations
            .borrow_mut()
            .push(format!("update:{tick}"));
        if tick == 1 || tick == 3 {
            ctx.request_body_command(
                self.body.clone(),
                BodyCommand::Teleport {
                    position: [if tick == 1 { 4. } else { 8. }, 3., -3.],
                    rotation: [0., 0., 0., 1.],
                    reset_velocity: true,
                },
            )
            .unwrap();
        }
        Some(GameFeedback::default())
    }
    fn on_game_event(&mut self, ctx: &mut GameplayContext<'_>, event: &GameEvent) {
        let tick = ctx.clock().tick().number();
        let (completed, name) = match event {
            GameEvent::AnimationCompleted { .. } | GameEvent::AnimationMarker { .. } => {
                panic!("scene has no animated actor")
            }
            GameEvent::Navigation { .. } => panic!("unauthored navigation emitted an event"),
            GameEvent::CommandCompleted {
                completed_tick,
                result,
                ..
            } => {
                assert!(result.is_ok());
                (*completed_tick, "command")
            }
            GameEvent::Physics {
                completed_tick,
                event,
            } => {
                assert_eq!(event.pair.a, self.trigger);
                assert_eq!(event.pair.b, self.body);
                (
                    *completed_tick,
                    match event.kind {
                        PhysicsEventKind::TriggerEntered => "enter",
                        PhysicsEventKind::TriggerExited => "exit",
                        _ => panic!("unexpected {event:?}"),
                    },
                )
            }
        };
        assert_eq!(tick, completed + 1);
        self.observations
            .borrow_mut()
            .push(format!("{name}:{tick}"));
    }
}
fn collect(batch: u32) -> Vec<String> {
    let mut h = Harness::new(false, SpawnMode::None);
    let s = h.app.simulation.as_mut().unwrap().scene_mut();
    let trigger = s.spawn(Transform::default().with_translation([4., 3., -3.]));
    let body = s.spawn(Transform::default().with_translation([8., 3., -3.]));
    for e in [trigger, body] {
        s.try_set_collider(e, Some(BoxCollider::new([0.5; 3]).unwrap()))
            .unwrap();
    }
    s.set_collision_profile(
        trigger,
        CollisionProfile {
            sensor: true,
            ..Default::default()
        },
    )
    .unwrap();
    s.try_set_rigid_body(
        body,
        Some(RigidBody {
            gravity_scale: 0.,
            ..Default::default()
        }),
    )
    .unwrap();
    let observations = Rc::new(RefCell::new(Vec::new()));
    h.app.game_plugin = Some(Box::new(EventGame {
        body: s.entity_ref(body).unwrap(),
        trigger: s.entity_ref(trigger).unwrap(),
        observations: observations.clone(),
    }));
    for _ in 0..5 / batch {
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
fn ordinary_callbacks_deliver_receipts_then_previous_step_events_before_update_for_single_and_batched_ticks()
 {
    let expected = vec![
        "update:1",
        "command:2",
        "enter:2",
        "update:2",
        "update:3",
        "command:4",
        "exit:4",
        "update:4",
        "update:5",
    ];
    assert_eq!(collect(1), expected);
    assert_eq!(collect(5), expected);
}
