#![cfg(feature = "playtest-headless")]

use engine::{
    headless_game::GameHost,
    save_control::{SaveHandle, SaveOutcome},
    save_runtime::{GameSaveFactory, GameSaveState, SessionState},
    *,
};
use engine_street::{FOOTSTEP, FOOTSTEP_CLIP, MODEL, START, WORKER};
use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq)]
struct Step {
    tick: u64,
    name: String,
    offset: f64,
    feet: [f32; 3],
}

#[derive(Default)]
struct Trace {
    markers: Vec<Step>,
    sounds: Vec<(u64, SoundRequest)>,
    ready_requests: Vec<u64>,
}
type Shared = Rc<RefCell<Trace>>;
struct Observed(Box<dyn GamePlugin>, Shared);
impl GamePlugin for Observed {
    fn on_game_event(&mut self, ctx: &mut GameplayContext<'_>, event: &GameEvent) {
        if let GameEvent::AnimationMarker {
            entity,
            tick,
            marker,
        } = event
        {
            let scene = ctx.scene();
            let parent = scene.parent(entity.resolved(scene).unwrap()).unwrap();
            if let Some(player) = ctx.player_actor()
                && player.resolved(scene) == Some(parent)
            {
                self.1.borrow_mut().markers.push(Step {
                    tick: *tick,
                    name: marker.name.clone(),
                    offset: marker.offset_seconds,
                    feet: ctx.actor_snapshot(player).unwrap().feet(),
                });
            }
        }
        self.0.on_game_event(ctx, event);
    }
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        let feedback = self.0.fixed_update_gameplay(ctx)?;
        let tick = ctx.clock().tick().number();
        self.1
            .borrow_mut()
            .sounds
            .extend(feedback.sound_requests.iter().cloned().map(|s| (tick, s)));
        Some(feedback)
    }
    fn on_voice_started(&mut self, id: u64, result: Result<VoiceHandle, VoiceError>) {
        // A ready clip reaches device admission. An absent binding or asset fails earlier.
        assert!(
            matches!(result, Err(VoiceError::Unavailable)),
            "cue {id}: {result:?}"
        );
        self.1.borrow_mut().ready_requests.push(id);
        self.0.on_voice_started(id, result);
    }
    fn save_state(&self) -> Result<GameSaveState, String> {
        self.0.save_state()
    }
}
struct ObserverFactory(engine_street::Factory, Shared);
impl GameSaveFactory for ObserverFactory {
    fn prepare(
        &self,
        saved: &GameSaveState,
        scene: &Scene,
        session: &SessionState,
    ) -> Result<Box<dyn GamePlugin>, String> {
        Ok(Box::new(Observed(
            self.0.prepare(saved, scene, session)?,
            self.1.clone(),
        )))
    }
}
fn host(folder: &Path, crate_drop: Option<[f32; 3]>) -> (GameHost, SaveHandle, Shared) {
    let handle = SaveHandle::new();
    let trace = Shared::default();
    let (mut scene, game) = engine_street::create(handle.clone()).unwrap();
    if let Some(position) = crate_drop {
        let entity = game.state.crate_body.resolved(&scene).unwrap();
        let transform = scene
            .local_transform(entity)
            .unwrap()
            .with_translation(position);
        scene.try_set_local_transform(entity, transform).unwrap();
    }
    let config = engine_street::config(
        scene,
        Observed(Box::new(game), trace.clone()),
        &folder.join("assets"),
        &folder.join("saves"),
        handle.clone(),
    )
    .unwrap()
    .with_save_factory(ObserverFactory(
        engine_street::Factory {
            handle: handle.clone(),
        },
        trace.clone(),
    ));
    let mut host = GameHost::new(config, START).unwrap();
    host.wait_ready(Duration::from_secs(60)).unwrap();
    (host, handle, trace)
}
fn outcome(host: &mut GameHost, handle: &SaveHandle, id: u64) -> SaveOutcome {
    host.tick().unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        host.poll().unwrap();
        if let Some(e) = handle
            .poll()
            .unwrap()
            .into_iter()
            .find(|e| e.request_id == id)
        {
            return e.result.unwrap();
        }
        assert!(
            Instant::now() < deadline,
            "street footstep save/load timeout"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn walk(host: &mut GameHost, trace: &Shared) -> (Vec<Step>, SoundRequest) {
    *trace.borrow_mut() = Trace::default();
    host.key(InputKey::S, true).unwrap();
    for _ in 0..42 {
        host.tick().unwrap();
    }
    let trace = trace.borrow();
    assert!(trace.markers.len() >= 2, "observed {:?}", trace.markers);
    assert!(
        trace
            .markers
            .windows(2)
            .all(|w| w[0].name != w[1].name && w[0].tick < w[1].tick)
    );
    assert_eq!(
        trace.ready_requests,
        trace
            .sounds
            .iter()
            .map(|(_, s)| s.request_id)
            .collect::<Vec<_>>()
    );
    let mut sample = None;
    for step in &trace.markers {
        let sounds: Vec<_> = trace
            .sounds
            .iter()
            .filter(|(tick, s)| {
                *tick == step.tick
                    && s.sound == FOOTSTEP
                    && s.settings.spatial.is_some_and(|s| s.position == step.feet)
            })
            .collect();
        assert_eq!(
            sounds.len(),
            1,
            "expected one spatial step at {step:?}; sounds {:?}",
            trace.sounds
        );
        sample = Some(sounds[0].1.clone());
    }
    (trace.markers.clone(), sample.unwrap())
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn street_contacts_resume_at_the_same_tick_and_drive_a_spatial_voice() {
    let folder = std::env::temp_dir().join(format!("ube-footsteps-{}", AssetId::random().unwrap()));
    let assets = stage_assets(&folder);
    let (mut first, handle, trace) = host(&folder, None);
    for _ in 0..35 {
        first.tick().unwrap();
    }
    assert!(trace.borrow().markers.is_empty());
    first.key(InputKey::S, true).unwrap();
    for _ in 0..14 {
        first.tick().unwrap();
    }
    assert!(matches!(
        outcome(&mut first, &handle, handle.save("steps").unwrap()),
        SaveOutcome::Saved { generation: 1, .. }
    ));
    let (expected, sound) = walk(&mut first, &trace);
    first.shutdown().unwrap();
    let (mut fresh, handle, trace) = host(&folder, None);
    assert!(matches!(
        outcome(&mut fresh, &handle, handle.load("steps").unwrap()),
        SaveOutcome::Loaded { generation: 1, .. }
    ));
    let (restored, _) = walk(&mut fresh, &trace);
    assert_eq!(restored, expected);
    fresh.shutdown().unwrap();

    let clip = AudioClip::load(assets.join(FOOTSTEP_CLIP)).unwrap();
    let mixer = OfflineVoiceMixer::new(VoiceLimits::default()).unwrap();
    mixer
        .play(&clip, SoundId(1), sound.settings, SoundPolicy::default())
        .unwrap();
    let mut samples = vec![0.; 8192];
    mixer.render(&mut samples).unwrap();
    assert!(samples.iter().all(|x| x.is_finite()) && samples.iter().any(|x| x.abs() > 0.00001));
    std::fs::remove_dir_all(folder).unwrap();
}

fn stage_assets(folder: &Path) -> PathBuf {
    let originals = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let assets = folder.join("assets");
    std::fs::create_dir_all(assets.join("models")).unwrap();
    std::fs::create_dir_all(assets.join("audio")).unwrap();
    for path in [MODEL, WORKER, FOOTSTEP_CLIP] {
        for name in [path.to_string(), format!("{path}.meta")] {
            std::fs::copy(originals.join(&name), assets.join(&name)).unwrap();
        }
    }
    assets
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn falling_crate_sounds_at_contact_and_pans_to_its_side_of_the_street() {
    let folder = std::env::temp_dir().join(format!("ube-impact-{}", AssetId::random().unwrap()));
    let assets = stage_assets(&folder);
    let clip = AudioClip::load(assets.join(FOOTSTEP_CLIP)).unwrap();
    for x in [-5., 5.] {
        let (mut game, _, trace) = host(&folder, Some([x, 3., 6.]));
        for _ in 0..140 {
            game.tick().unwrap();
        }
        game.shutdown().unwrap();
        let trace = trace.borrow();
        assert_eq!(
            trace.ready_requests,
            trace
                .sounds
                .iter()
                .map(|(_, s)| s.request_id)
                .collect::<Vec<_>>()
        );
        let hits: Vec<_> = trace
            .sounds
            .iter()
            .filter(|(_, s)| s.sound == engine_street::CRATE_IMPACT)
            .collect();
        assert_eq!(hits.len(), 1, "one collision onset per drop: {hits:?}");
        let (tick, sound) = hits[0];
        let position = sound.settings.spatial.unwrap().position;
        assert!((20..100).contains(tick), "unexpected landing tick {tick}");
        assert!(
            (position[0] - x).abs() < 0.05 && position[1] < 0.6 && (position[2] - 6.).abs() < 0.05,
            "{position:?}"
        );
        let mixer = OfflineVoiceMixer::new(VoiceLimits::default()).unwrap();
        mixer
            .play(&clip, SoundId(1), sound.settings, SoundPolicy::default())
            .unwrap();
        let mut samples = vec![0.; 8192];
        mixer.render(&mut samples).unwrap();
        let mut energy = [0f64; 2];
        for pair in samples.as_chunks::<2>().0 {
            for (e, s) in energy.iter_mut().zip(pair) {
                *e += f64::from(*s).powi(2);
            }
        }
        let side = usize::from(x > 0.);
        assert!(
            energy[side] > 0. && energy[side] > 2. * energy[1 - side],
            "{energy:?} for {position:?}"
        );
        println!("impact x={x} tick={tick} position={position:?} stereo_energy={energy:?}");
    }
    std::fs::remove_dir_all(folder).unwrap();
}
