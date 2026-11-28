//! Public command services, real dynamics, observations and exact GPU replay.
use super::*;
use engine::{BodyCommand, BodyMass, CommandOutcome, CommandTicket, GameEvent};
struct Commands {
    target: EntityRef,
    ticket: Option<CommandTicket>,
    completed: Vec<(u64, bool)>,
    observation: serde_json::Value,
}
impl GamePlugin for Commands {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        let tick = ctx.clock().tick().number();
        let entity = self.target.resolved(ctx.scene()).unwrap();
        let world = ctx.scene().world_matrix(entity).unwrap();
        let motion = ctx.scene().body_motion(entity).unwrap();
        let hit = ctx
            .physics()
            .raycast(
                [world[3][0], 8., world[3][2]],
                [0., -1., 0.],
                10.,
                Default::default(),
            )
            .unwrap()
            .unwrap();
        assert_eq!(hit.entity, self.target);
        let command = match tick {
            1 => Some(BodyCommand::Impulse {
                vector: [4., 0., 0.],
                point: None,
            }),
            5 => Some(BodyCommand::Force {
                vector: [12., 0., 0.],
                point: None,
            }),
            10 => Some(BodyCommand::Velocity {
                linear: [-2., 0., 0.],
                angular: [0.; 3],
            }),
            15 => Some(BodyCommand::Sleep),
            20 => Some(BodyCommand::Wake),
            25 => Some(BodyCommand::TorqueImpulse([0., 1., 0.])),
            30 => Some(BodyCommand::Torque([0., 1., 0.])),
            35 => Some(BodyCommand::Teleport {
                position: [3., 4., 0.],
                rotation: [0., 0., 0., 1.],
                reset_velocity: true,
            }),
            40 => Some(BodyCommand::TorqueImpulse([0., 1_000_000., 0.])),
            45 => Some(BodyCommand::Impulse {
                vector: [-2., 0., 0.],
                point: None,
            }),
            _ => None,
        };
        if let Some(command) = command {
            assert!(self.ticket.is_none());
            self.ticket = Some(
                ctx.request_body_command(self.target.clone(), command)
                    .unwrap(),
            );
        }
        assert_eq!(ctx.scene().body_motion(entity), Some(motion));
        assert_eq!(ctx.scene().world_matrix(entity).unwrap(), world);
        if tick == 60 {
            assert_eq!(self.completed.len(), 10);
            assert_eq!(self.completed.iter().filter(|v| !v.1).count(), 1);
        }
        self.observation =
            serde_json::json!({"tick":tick,"world":world,"motion":motion,"distance":hit.distance});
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
        assert_eq!(self.ticket.take(), Some(*ticket));
        assert_eq!(ctx.clock().tick().number(), completed_tick + 1);
        if *completed_tick == 40 {
            assert!(result.is_err());
        } else {
            assert!(
                matches!(result,Ok(CommandOutcome::BodyChanged {target}) if *target==self.target)
            );
        }
        self.completed.push((*completed_tick, result.is_ok()));
    }
    fn playtest_state(&self) -> Option<String> {
        Some(
            serde_json::json!({"version":1,"body":self.observation,"completed":self.completed})
                .to_string(),
        )
    }
}
#[test]
#[ignore = "explicit public body force/impulse/velocity/sleep/teleport commands and exact rendered replay"]
fn body_commands_record_real_motion_rejections_and_exact_rendered_replay() {
    use engine::playtest::{
        ReplayInput,
        headless::{self, HeadlessScript},
        live::LiveSessionConfig,
        screenshots::{ImageTolerance, ScreenshotRequest},
    };
    let out = output();
    let root = source(&out);
    let trace = out.join("body-commands.jsonl");
    let mut input = InputSystem::new(InputMap::default()).unwrap();
    let idle = ReplayInput::capture(&input.consume(), [0., 0.]).unwrap();
    for replay in [false, true] {
        let label = if replay { "replay" } else { "record" };
        let (mut scene, target) = fixture();
        let e = target.resolved(&scene).unwrap();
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
        let shots = [1, 15, 35, 60]
            .into_iter()
            .map(|tick| {
                let shot =
                    ScreenshotRequest::new(tick, out.join(format!("{label}-{tick}.png")), 384, 256);
                if replay {
                    shot.compare_to(
                        out.join(format!("record-{tick}.png")),
                        ImageTolerance::default(),
                    )
                } else {
                    shot
                }
            })
            .collect();
        let session = if replay {
            LiveSessionConfig::replay(&trace, out.join("replay-report.json"))
        } else {
            LiveSessionConfig::record(&trace, out.join("record-report.json"), 60)
        }
        .with_screenshots(shots);
        let config = config(&root, &out, scene, target.clone())
            .with_game_plugin(Commands {
                target,
                ticket: None,
                completed: vec![],
                observation: serde_json::Value::Null,
            })
            .with_playtest_session(session);
        let report = headless::run(
            config,
            HeadlessScript::new(
                [0., 1., 6.],
                if replay {
                    vec![]
                } else {
                    vec![idle.clone(); 60]
                },
            ),
        )
        .unwrap();
        assert!(report.passed);
        assert_eq!(report.completed_ticks, 60);
        assert_eq!(report.screenshots.len(), 4);
        assert!(report.screenshots.iter().all(|v| v.passed));
    }
    let first = image::open(out.join("record-1.png")).unwrap().to_rgba8();
    let teleported = image::open(out.join("record-35.png")).unwrap().to_rgba8();
    assert_ne!(first, teleported);
    fs::write(out.join("body-commands-report.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"ticks":60,"commands":10,"successful_commands":9,"rejected_commands":1,"exact_png_pairs":4,"real_queries_and_body_motion":true,"callback_scene_unchanged_until_commit":true,"once_only_next_tick_results":true,"window_created":false,"physical_audio_opened":false,"complete_game_save_schema_certified":false})).unwrap()).unwrap();
    println!("BODY_COMMANDS_GPU_ACCEPTANCE {}", out.display());
}
