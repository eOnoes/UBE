use super::*;
use engine_scene::{
    ActorDefinition, BodyKind, CollisionLayers, CollisionProfile, LayerMask, RigidBody,
};
use std::cell::Cell;

struct SelectPlayer {
    target: EntityRef,
    ticket: Option<CommandTicket>,
    receipts: Rc<Cell<usize>>,
    calls: Rc<RefCell<Vec<PlayerSnapshot>>>,
}
impl GamePlugin for SelectPlayer {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        if ctx.clock().tick().number() == 1 {
            assert!(ctx.player_actor().is_none());
            self.ticket = Some(ctx.request_player_actor(Some(self.target.clone())).unwrap());
            assert!(ctx.player_actor().is_none());
        } else {
            assert_eq!(ctx.player_actor(), Some(&self.target));
            let e = self.target.resolved(ctx.scene()).unwrap();
            let m = ctx.scene().world_matrix(e).unwrap();
            assert_eq!(ctx.player().position, [m[3][0], m[3][1], m[3][2]]);
            assert_eq!(
                ctx.player().stance,
                ctx.scene().actor_motor(e).unwrap().stance
            );
        }
        self.calls.borrow_mut().push(ctx.player());
        Some(GameFeedback::default())
    }
    fn on_game_event(&mut self, ctx: &mut GameplayContext<'_>, event: &GameEvent) {
        if let GameEvent::CommandCompleted {
            ticket,
            completed_tick,
            result,
        } = event
        {
            assert_eq!(Some(*ticket), self.ticket.take());
            assert_eq!(ctx.clock().tick().number(), completed_tick + 1);
            assert!(
                matches!(result, Ok(CommandOutcome::PlayerSelected { target: Some(target) }) if target == &self.target)
            );
            self.receipts.set(self.receipts.get() + 1);
        }
    }
}
type Setup = (
    Harness,
    EntityRef,
    Rc<Cell<usize>>,
    Rc<RefCell<Vec<PlayerSnapshot>>>,
);
fn setup() -> Setup {
    let mut h = Harness::new(false, SpawnMode::None);
    let center = h.app.physics.as_ref().unwrap().position();
    let s = h.app.simulation.as_mut().unwrap().scene_mut();
    let e = s.spawn(Transform::default().with_translation(center));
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
    s.set_collision_profile(
        e,
        CollisionProfile {
            layers: CollisionLayers {
                member: LayerMask::PLAYER,
                collides_with: LayerMask::ALL,
            },
            ..Default::default()
        },
    )
    .unwrap();
    s.try_set_actor(e, Some(definition)).unwrap();
    let target = s.entity_ref(e).unwrap();
    let receipts = Rc::new(Cell::new(0));
    let calls = Rc::new(RefCell::new(Vec::new()));
    h.app.game_plugin = Some(Box::new(SelectPlayer {
        target: target.clone(),
        ticket: None,
        receipts: receipts.clone(),
        calls: calls.clone(),
    }));
    (h, target, receipts, calls)
}
fn script(h: &mut Harness, tick: u32) {
    use input::InputKey::*;
    let events = match tick {
        0 => vec![(W, false)],
        40 => vec![(W, true)],
        60 => vec![(D, true)],
        85 => vec![(ShiftLeft, true)],
        115 => vec![(Space, true)],
        116 => vec![(Space, false)],
        140 => vec![(ShiftLeft, false)],
        155 => vec![(ControlLeft, true)],
        156 => vec![(ControlLeft, false)],
        180 => vec![(ControlLeft, true)],
        181 => vec![(ControlLeft, false)],
        195 => vec![(Z, true)],
        196 => vec![(Z, false)],
        220 => vec![(Z, true)],
        221 => vec![(Z, false)],
        240 | 285 | 300 => vec![(V, true)],
        241 | 286 | 301 => vec![(V, false)],
        260 => vec![(W, false)],
        270 => vec![(D, false)],
        320 => vec![(Space, true)],
        321 => vec![(Space, false)],
        350 => vec![(W, true)],
        410 => vec![(W, false)],
        _ => vec![],
    };
    for (key, down) in events {
        h.app.input.key(key, down, false);
    }
}
#[test]
fn selected_player_public_binding_matches_legacy_input_sprint_posture_jump_and_cameras() {
    let mut legacy = Harness::new(false, SpawnMode::None);
    legacy.app.game_plugin = None;
    let (mut modern, target, receipts, _) = setup();
    for tick in 0..450 {
        script(&mut legacy, tick);
        script(&mut modern, tick);
        legacy.app.advance_gameplay(SIMULATION_STEP).unwrap();
        modern.app.advance_gameplay(SIMULATION_STEP).unwrap();
        let a = legacy.app.camera_controller.player_snapshot();
        let b = modern.app.camera_controller.player_snapshot();
        for axis in 0..3 {
            assert!(
                (a.position[axis] - b.position[axis]).abs() < 0.0005,
                "tick {tick} axis {axis}: {a:?} / {b:?}"
            );
        }
        assert_eq!(
            (
                a.stance,
                a.grounded,
                a.camera_mode,
                a.sprinting,
                a.sprint_energy
            ),
            (
                b.stance,
                b.grounded,
                b.camera_mode,
                b.sprinting,
                b.sprint_energy
            ),
            "tick {tick}"
        );
        assert_eq!(
            modern.app.physics.as_ref().unwrap().player_actor(),
            Some(&target)
        );
    }
    assert_eq!(receipts.get(), 1);
}
#[test]
fn selected_player_public_binding_and_input_match_batched_fixed_steps() {
    let (mut single, _, single_receipts, single_calls) = setup();
    let (mut batch, _, batch_receipts, batch_calls) = setup();
    for _ in 0..60 {
        single.app.advance_gameplay(SIMULATION_STEP).unwrap();
    }
    for _ in 0..20 {
        batch.app.advance_gameplay(SIMULATION_STEP * 3).unwrap();
    }
    let a = single_calls.borrow();
    let b = batch_calls.borrow();
    assert_eq!(a.len(), 60);
    assert_eq!(b.len(), 60);
    for (a, b) in a.iter().zip(b.iter()) {
        assert_eq!(a.position, b.position);
        assert_eq!(a.stance, b.stance);
    }
    assert_eq!((single_receipts.get(), batch_receipts.get()), (1, 1));
}

fn compare(a: &Harness, b: &Harness, tick: u32) {
    let x = a.app.camera_controller.player_snapshot();
    let y = b.app.camera_controller.player_snapshot();
    for axis in 0..3 {
        assert!(
            (x.position[axis] - y.position[axis]).abs() < 0.001,
            "terrain tick {tick}: {x:?} / {y:?}"
        );
    }
    assert_eq!(
        (x.stance, x.grounded),
        (y.stance, y.grounded),
        "terrain tick {tick}"
    );
}
fn box_at(h: &mut Harness, position: [f32; 3], half: [f32; 3]) -> engine_scene::Entity {
    let scene = h.app.simulation.as_mut().unwrap().scene_mut();
    let e = scene.spawn(Transform::default().with_translation(position));
    scene
        .try_set_collider(e, Some(engine_scene::BoxCollider::new(half).unwrap()))
        .unwrap();
    e
}
#[test]
fn selected_player_input_climbs_stairs_and_slopes_with_matched_legacy_poses() {
    for slope in [false, true] {
        let mut legacy = Harness::new(false, SpawnMode::None);
        legacy.app.game_plugin = None;
        let (mut modern, _, _, _) = setup();
        for h in [&mut legacy, &mut modern] {
            h.app.input.key(input::InputKey::W, false, false);
            if slope {
                let e = box_at(h, [2., 0.3, 0.], [2., 0.1, 2.]);
                let mut t = Transform::default().with_translation([2., 0.3, 0.]);
                t.rotation = [0., 0., 0.15_f32.sin(), 0.15_f32.cos()];
                h.app
                    .simulation
                    .as_mut()
                    .unwrap()
                    .scene_mut()
                    .try_set_local_transform(e, t)
                    .unwrap();
            } else {
                for i in 0..4 {
                    let height = (i + 1) as f32 * 0.2;
                    box_at(
                        h,
                        [1.3 + i as f32 * 0.6, height / 2., 0.],
                        [0.3, height / 2., 2.],
                    );
                }
                box_at(h, [4.6, 0.4, 0.], [1.2, 0.4, 2.]);
            }
        }
        let mut maximum = 0_f32;
        for tick in 0..130 {
            for h in [&mut legacy, &mut modern] {
                h.app
                    .input
                    .key(input::InputKey::D, (30..110).contains(&tick), false);
                h.app.advance_gameplay(SIMULATION_STEP).unwrap();
            }
            compare(&legacy, &modern, tick);
            maximum = maximum.max(modern.app.camera_controller.position()[1]);
        }
        assert!(maximum > 1.6, "route did not climb: {maximum}");
    }
}
#[test]
fn selected_player_headroom_ceiling_and_dirty_geometry_match_legacy_input() {
    let mut legacy = Harness::new(false, SpawnMode::None);
    legacy.app.game_plugin = None;
    let (mut modern, _, _, _) = setup();
    let mut ceilings = Vec::new();
    for tick in 0..120 {
        if tick == 30 {
            for h in [&mut legacy, &mut modern] {
                ceilings.push(box_at(h, [0., 1.5, 0.], [1., 0.1, 1.]));
            }
        }
        if tick == 50 {
            for (h, e) in [&mut legacy, &mut modern]
                .into_iter()
                .zip(ceilings.drain(..))
            {
                h.app.simulation.as_mut().unwrap().scene_mut().despawn(e);
            }
        }
        if tick == 70 {
            for h in [&mut legacy, &mut modern] {
                box_at(h, [0., 2.1, 0.], [1., 0.1, 1.]);
            }
        }
        for h in [&mut legacy, &mut modern] {
            h.app.input.key(input::InputKey::W, false, false);
            h.app.input.key(
                input::InputKey::ControlLeft,
                [20, 40, 60].contains(&tick),
                false,
            );
            h.app.input.key(input::InputKey::Space, tick == 75, false);
            h.app.advance_gameplay(SIMULATION_STEP).unwrap();
        }
        compare(&legacy, &modern, tick);
        if (41..50).contains(&tick) {
            assert_eq!(
                modern.app.camera_controller.player_snapshot().stance,
                PlayerStance::Crouching
            );
        }
        if tick == 119 {
            assert!(modern.app.camera_controller.player_snapshot().grounded);
        }
    }
}
struct RespawnGame {
    inner: SelectPlayer,
}
impl GamePlugin for RespawnGame {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        let mut feedback = self.inner.fixed_update_gameplay(ctx).unwrap();
        if ctx.clock().tick().number() == 50 {
            feedback.respawn = Some([5., 2., -5.]);
        }
        Some(feedback)
    }
    fn on_game_event(&mut self, ctx: &mut GameplayContext<'_>, event: &GameEvent) {
        self.inner.on_game_event(ctx, event);
    }
}
#[test]
fn selected_player_respawn_publishes_standing_motor_and_camera_coherently() {
    let (mut h, target, receipts, calls) = setup();
    h.app.game_plugin = Some(Box::new(RespawnGame {
        inner: SelectPlayer {
            target: target.clone(),
            ticket: None,
            receipts,
            calls,
        },
    }));
    for tick in 1..=50 {
        h.app
            .input
            .key(input::InputKey::ControlLeft, tick == 20, false);
        h.app.advance_gameplay(SIMULATION_STEP).unwrap();
    }
    let scene = h.app.simulation.as_ref().unwrap().scene();
    let e = target.resolved(scene).unwrap();
    let motor = scene.actor_motor(e).unwrap();
    assert_eq!(motor.stance, PlayerStance::Standing);
    assert_eq!(motor.vertical_velocity, 0.);
    assert!(!motor.grounded);
    let player = h.app.camera_controller.player_snapshot();
    assert_eq!(player.position, [5., 2., -5.]);
    assert_eq!(player.stance, motor.stance);
    let saved = h
        .app
        .camera_controller
        .session_state(h.app.physics.as_ref().unwrap(), 0, 50)
        .unwrap();
    assert_eq!(saved.player_actor, Some(target));
    assert_eq!(saved.motor.position, player.position);
}
