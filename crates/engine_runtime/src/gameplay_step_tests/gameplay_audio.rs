use super::*;
use engine_audio::{VoiceError, VoiceHandle};

fn sound(id: u64) -> SoundRequest {
    SoundRequest {
        request_id: id,
        sound: "unregistered".into(),
        settings: Default::default(),
    }
}

type Results = Rc<RefCell<Vec<(u64, u64, VoiceError)>>>;

struct AudioGame {
    results: Results,
    tick: u64,
    legacy: bool,
}

impl GamePlugin for AudioGame {
    fn on_game_event(&mut self, ctx: &mut GameplayContext<'_>, event: &GameEvent) {
        if let GameEvent::CommandCompleted {
            result: Ok(CommandOutcome::Spawned(target)),
            ..
        } = event
        {
            let entity = target.resolved(ctx.scene()).unwrap();
            ctx.play_sound(sound(11)).unwrap();
            ctx.play_emitter(EmitterRequest {
                sound: sound(12),
                entity,
                local_offset: [0.; 3],
            })
            .unwrap();
            ctx.despawn(target.clone()).unwrap();
        }
    }

    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        self.tick = ctx.clock().tick().number();
        match self.tick {
            1 => {
                ctx.spawn(Transform::default()).unwrap();
            }
            2 => {
                ctx.play_sound(sound(13)).unwrap();
            }
            _ => {}
        }
        if self.legacy {
            None
        } else {
            Some(self.feedback())
        }
    }

    fn fixed_update(
        &mut self,
        _: &mut Scene,
        _: std::time::Duration,
        _: PlayerSnapshot,
    ) -> GameFeedback {
        assert!(self.legacy);
        self.feedback()
    }

    fn on_voice_started(&mut self, id: u64, result: Result<VoiceHandle, VoiceError>) {
        self.results.borrow_mut().push((
            self.tick,
            id,
            result.expect_err("intentionally missing sound or emitter"),
        ));
    }
}

impl AudioGame {
    fn feedback(&self) -> GameFeedback {
        let mut feedback = GameFeedback::default();
        if self.tick == 2 {
            feedback.sound_requests.push(sound(14));
        }
        feedback
    }
}

#[test]
fn gameplay_audio_from_events_precedes_feedback_and_resolves_emitters_after_commit() {
    for legacy in [false, true] {
        let mut harness = Harness::new(false, SpawnMode::None);
        let results = Results::default();
        harness.app.game_plugin = Some(Box::new(AudioGame {
            results: results.clone(),
            tick: 0,
            legacy,
        }));
        for _ in 0..4 {
            harness.app.advance_gameplay(SIMULATION_STEP).unwrap();
        }
        assert_eq!(
            *results.borrow(),
            [
                (2, 11, VoiceError::NotReady),
                (2, 12, VoiceError::Attachment),
                (2, 13, VoiceError::NotReady),
                (2, 14, VoiceError::NotReady)
            ]
        );
    }
}

#[test]
fn gameplay_audio_queue_rejects_excess_and_is_fresh_next_tick() {
    struct Burst(Rc<RefCell<Vec<u64>>>);
    impl GamePlugin for Burst {
        fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
            let limit = crate::gameplay_context::MAX_GAMEPLAY_COMMANDS as u64;
            match ctx.clock().tick().number() {
                1 => {
                    for id in 0..limit {
                        ctx.play_sound(sound(id)).unwrap();
                    }
                    let entity = ctx.scene().entities()[0];
                    assert_eq!(
                        ctx.play_emitter(EmitterRequest {
                            sound: sound(limit),
                            entity,
                            local_offset: [0.; 3]
                        }),
                        Err(CommandError::QueueFull)
                    );
                }
                2 => ctx.play_sound(sound(limit + 1)).unwrap(),
                _ => {}
            }
            Some(GameFeedback::default())
        }

        fn on_voice_started(&mut self, id: u64, result: Result<VoiceHandle, VoiceError>) {
            assert!(matches!(result, Err(VoiceError::NotReady)));
            self.0.borrow_mut().push(id);
        }
    }
    let mut harness = Harness::new(false, SpawnMode::None);
    let ids = Rc::new(RefCell::new(Vec::new()));
    harness.app.game_plugin = Some(Box::new(Burst(ids.clone())));
    harness.app.advance_gameplay(SIMULATION_STEP).unwrap();
    harness.app.advance_gameplay(SIMULATION_STEP).unwrap();
    let limit = crate::gameplay_context::MAX_GAMEPLAY_COMMANDS as u64;
    assert_eq!(
        *ids.borrow(),
        (0..limit).chain([limit + 1]).collect::<Vec<_>>()
    );
}
