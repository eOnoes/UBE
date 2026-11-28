//! Optional public-facade demo; gameplay state stays out of engine crates.
use engine::input::{ActionState, InputBinding, InputKey, InputMap};
use engine::{
    AppConfig, AudioBus, AudioEmitter, AudioMixSettings, AudioOutputSettings, AudioStats,
    BoxCollider, CameraMode, EmitterRequest, Entity, GameFeedback, GamePlugin, HudModel, HudPanel,
    ModelReference, PersistentId, PlayerSnapshot, Scene, SoundPolicy, SoundRequest,
    SpatialSettings, Transform, VoiceError, VoiceHandle, VoiceLimits, VoiceSettings,
};
use std::{error::Error, time::Duration};
const MUSIC: u64 = 1;
const BEACON: u64 = 2;

pub fn input_map() -> Result<InputMap, engine::InputError> {
    let mut map = InputMap::default();
    for (name, key) in [
        ("lab.pause", InputKey::P),
        ("lab.mute", InputKey::M),
        ("lab.seek", InputKey::K),
        ("lab.beacon", InputKey::G),
        ("lab.spam", InputKey::X),
        ("lab.duck", InputKey::F),
    ] {
        map.bind(name, InputBinding::Key(key))?;
    }
    Ok(map)
}
fn beacon_settings() -> AudioEmitter {
    AudioEmitter {
        gain: 0.65,
        max_distance: 16.,
        ..AudioEmitter::new("beacon")
    }
}

fn beacon(scene: &mut Scene) -> Result<Entity, Box<dyn Error>> {
    let entity = scene.try_spawn(
        Transform::default()
            .with_translation([4., 1.5, 0.])
            .with_scale(0.5),
    )?;
    if !scene.set_model(entity, Some(ModelReference::new("models/BoxTextured.glb")?)) {
        return Err(std::io::Error::other("audio beacon model attachment failed").into());
    }
    scene.try_set_audio_emitter(entity, Some(beacon_settings()))?;
    Ok(entity)
}
pub fn configuration() -> Result<AppConfig, Box<dyn Error>> {
    let mut scene = Scene::new();
    let floor = scene.try_spawn(Transform::default().with_translation([0., -0.1, 0.]))?;
    if !scene.set_collider(floor, Some(BoxCollider::new([18., 0.1, 18.])?)) {
        return Err(std::io::Error::other("audio lab floor attachment failed").into());
    }
    let emitter = beacon(&mut scene)?;
    let id = scene
        .persistent_id(emitter)
        .ok_or("audio beacon identity missing")?;
    Ok(AppConfig::new("UBE Audio Lab")
        .with_scene(scene)
        .with_game_plugin(AudioLab::new(emitter, id))
        .with_input_map(input_map()?)
        .with_camera_mode(CameraMode::ThirdPerson)
        .without_audio()
        .with_streaming_sound("music", "audio/audio-lab.ogg")
        .with_sound_effect("beacon", "audio/audio-lab-probe.wav")
        .with_sound_effect("pulse", "audio/footstep.wav")
        .with_footstep_sound_path("audio/footstep.wav")
        .with_footstep_sound_policy(SoundPolicy {
            max_instances: 64,
            ..Default::default()
        })
        .with_sound_policy(
            "pulse",
            SoundPolicy {
                max_instances: 64,
                ..Default::default()
            },
        )
        .with_audio_output(AudioOutputSettings {
            voice_limits: VoiceLimits {
                max_voices: 16,
                ..Default::default()
            },
            mix: mix(false),
            ..Default::default()
        })
        .with_workspace_scene_path("artifacts/runtime/audio-lab.scene.json"))
}
fn mix(muted: bool) -> AudioMixSettings {
    AudioMixSettings {
        master: 0.65,
        music: if muted { 0. } else { 0.5 },
        ambient: 0.65,
        sfx: 0.5,
        ..Default::default()
    }
}
struct AudioLab {
    emitter: Option<Entity>,
    beacon_id: PersistentId,
    time: f32,
    retry: f32,
    music: Option<VoiceHandle>,
    beacon: Option<VoiceHandle>,
    music_pending: bool,
    beacon_pending: bool,
    want_beacon: bool,
    paused: bool,
    muted: bool,
    stats: AudioStats,
    notice: String,
}
impl AudioLab {
    fn new(emitter: Entity, beacon_id: PersistentId) -> Self {
        Self {
            emitter: Some(emitter),
            beacon_id,
            time: 0.,
            retry: 0.,
            music: None,
            beacon: None,
            music_pending: false,
            beacon_pending: false,
            want_beacon: true,
            paused: false,
            muted: false,
            stats: Default::default(),
            notice: "Loading original demo audio…".into(),
        }
    }
    fn result(&mut self, result: Result<(), VoiceError>) {
        if let Err(error) = result {
            self.notice = error.to_string();
        }
    }
    fn start(&mut self, scene: &Scene, feedback: &mut GameFeedback) {
        if self.music.is_none() && !self.music_pending {
            self.music_pending = true;
            feedback.sound_requests.push(SoundRequest {
                request_id: MUSIC,
                sound: "music".into(),
                settings: VoiceSettings {
                    looping: true,
                    priority: 10,
                    bus: AudioBus::Music,
                    gain: 0.65,
                    ..Default::default()
                },
            });
        }
        if self.want_beacon
            && self.beacon.is_none()
            && !self.beacon_pending
            && let Some(entity) = self.emitter
            && let Some(mut request) = EmitterRequest::from_scene(scene, entity, BEACON)
        {
            self.beacon_pending = true;
            request.sound.settings.looping = true;
            request.sound.settings.priority = 10;
            request.sound.settings.bus = AudioBus::Ambient;
            feedback.emitter_requests.push(request);
        }
    }
}
impl GamePlugin for AudioLab {
    fn fixed_update_with_actions(
        &mut self,
        scene: &mut Scene,
        step: Duration,
        _: PlayerSnapshot,
        actions: &ActionState,
    ) -> GameFeedback {
        self.time = (self.time + step.as_secs_f32() * 0.55).rem_euclid(std::f32::consts::TAU);
        self.retry -= step.as_secs_f32();
        if let Some(entity) = self.emitter {
            let position = [4. * self.time.cos(), 1.5, 4. * self.time.sin()];
            if let Err(error) = scene.try_set_local_transform(
                entity,
                Transform::default()
                    .with_translation(position)
                    .with_scale(0.5),
            ) {
                self.notice = error.to_string();
                self.emitter = None;
            }
        }
        if self.music.as_ref().is_some_and(VoiceHandle::is_finished) {
            self.music = None;
        }
        if self.beacon.as_ref().is_some_and(VoiceHandle::is_finished) {
            self.beacon = None;
        }
        let mut feedback = GameFeedback::default();
        if actions.just_pressed("lab.pause") {
            self.paused = !self.paused;
            if let Some(h) = self.music.clone() {
                self.result(h.set_paused(self.paused));
            }
        }
        if actions.just_pressed("lab.mute") {
            self.muted = !self.muted;
            feedback.audio_mix = Some(mix(self.muted));
        }
        if actions.just_pressed("lab.seek")
            && let Some(h) = self.music.clone()
        {
            match h.seek(Duration::from_secs(45)) {
                Ok(_) => self.notice = "Seek requested at 0:45".into(),
                Err(error) => self.notice = error.to_string(),
            }
        }
        if actions.just_pressed("lab.beacon") {
            self.want_beacon = !self.want_beacon;
            if !self.want_beacon
                && let Some(h) = self.beacon.take()
            {
                self.result(h.stop(Duration::from_millis(200)));
            }
            self.retry = 0.;
        }
        if actions.just_pressed("lab.duck")
            && let Some(entity) = self.emitter
        {
            feedback.emitter_requests.push(EmitterRequest {
                sound: SoundRequest {
                    request_id: 3,
                    sound: "pulse".into(),
                    settings: VoiceSettings {
                        bus: AudioBus::Voice,
                        gain: 0.5,
                        priority: 5,
                        spatial: Some(SpatialSettings {
                            min_distance: 1.,
                            max_distance: 16.,
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                },
                entity,
                local_offset: [0.; 3],
            });
            self.notice = "Voice pulse ducks the music".into();
        }
        if actions.just_pressed("lab.spam") {
            for id in 10..74 {
                feedback.sound_requests.push(SoundRequest {
                    request_id: id,
                    sound: "pulse".into(),
                    settings: VoiceSettings {
                        gain: 0.025,
                        priority: 0,
                        ..Default::default()
                    },
                });
            }
            self.notice = "Requested 64 low-priority pulses".into();
        }
        if self.retry <= 0. && self.stats.ready_bindings >= 4 {
            self.retry = 0.5;
            self.start(scene, &mut feedback);
        }
        feedback
    }
    fn on_voice_started(&mut self, id: u64, result: Result<VoiceHandle, VoiceError>) {
        match id {
            MUSIC => {
                self.music_pending = false;
                match result {
                    Ok(h) => {
                        self.result(h.set_paused(self.paused));
                        self.music = Some(h);
                        self.notice = "Walk around the orbiting beacon".into();
                    }
                    Err(e) => self.notice = e.to_string(),
                }
            }
            BEACON => {
                self.beacon_pending = false;
                match result {
                    Ok(h) => {
                        if self.want_beacon {
                            self.beacon = Some(h);
                        } else {
                            self.result(h.stop(Duration::ZERO));
                        }
                    }
                    Err(e) => self.notice = e.to_string(),
                }
            }
            _ => {
                if let Err(error) = result {
                    self.notice = error.to_string();
                }
            }
        }
    }
    fn on_audio_stats(&mut self, stats: AudioStats) {
        self.stats = stats;
    }
    fn on_audio_mix_result(&mut self, result: Result<(), VoiceError>) {
        self.result(result);
    }
    fn on_scene_replaced(&mut self, scene: &mut Scene) {
        if let Some(h) = self.beacon.take() {
            self.result(h.stop(Duration::ZERO));
        }
        self.beacon_pending = false;
        let restored = scene.find_persistent(self.beacon_id);
        let result = match restored {
            Some(e) if scene.audio_emitter(e).is_some() => Ok(e),
            // Workspaces saved before the beacon had an audio component.
            Some(e)
                if scene
                    .model(e)
                    .is_some_and(|m| m.as_str() == "models/BoxTextured.glb") =>
            {
                scene
                    .try_set_audio_emitter(e, Some(beacon_settings()))
                    .map(|()| e)
                    .map_err(Box::<dyn Error>::from)
            }
            _ => beacon(scene),
        };
        self.emitter = match result.and_then(|e| {
            let id = scene
                .persistent_id(e)
                .ok_or("audio beacon identity missing")?;
            Ok((e, id))
        }) {
            Ok((e, id)) => {
                self.beacon_id = id;
                Some(e)
            }
            Err(e) => {
                self.notice = e.to_string();
                None
            }
        };
        self.retry = 0.;
    }
    fn hud(&self) -> HudModel {
        HudModel {
            panels: vec![
                HudPanel {
                    title: "Audio Lab".into(),
                    lines: vec![
                        format!(
                            "Music {}{}",
                            if self.paused { "paused" } else { "playing" },
                            if self.muted { " · muted" } else { "" },
                        ),
                        format!(
                            "Beacon {} · output {:?}",
                            if self.want_beacon { "on" } else { "off" },
                            self.stats.device.state,
                        ),
                        format!(
                            "Voices {}/16 · streams {}",
                            self.stats.voices.active, self.stats.voices.resident_streams,
                        ),
                        format!(
                            "Rejected {} · stolen {}",
                            self.stats.voices.rejected, self.stats.voices.stolen,
                        ),
                        self.notice.clone(),
                    ],
                    ..Default::default()
                },
                HudPanel {
                    title: "Controls".into(),
                    lines: vec![
                        "P pause · M mute music".into(),
                        "K seek to 0:45 · G beacon".into(),
                        "F duck music · X stress voices".into(),
                    ],
                    ..Default::default()
                },
            ],
            prompt: "WASD move · hold right mouse to look · V change camera".into(),
            crosshair: true,
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn player() -> PlayerSnapshot {
        PlayerSnapshot {
            position: [0.; 3],
            yaw: 0.,
            pitch: 0.,
            camera_mode: CameraMode::ThirdPerson,
            stance: engine::PlayerStance::Standing,
            sprint_energy: 1.,
            sprinting: false,
            grounded: true,
        }
    }
    fn lab() -> (Scene, AudioLab) {
        let mut s = Scene::new();
        let e = beacon(&mut s).unwrap();
        let id = s.persistent_id(e).unwrap();
        (s, AudioLab::new(e, id))
    }
    #[test]
    fn demo_waits_for_ready_audio_then_requests_stream_and_moving_spatial_beacon_once() {
        let (mut scene, mut game) = lab();
        let input = ActionState::default();
        assert!(
            game.fixed_update_with_actions(&mut scene, Duration::from_millis(16), player(), &input)
                .sound_requests
                .is_empty()
        );
        game.stats.ready_bindings = 4;
        let f =
            game.fixed_update_with_actions(&mut scene, Duration::from_millis(16), player(), &input);
        assert_eq!(f.sound_requests[0].sound, "music");
        assert!(f.sound_requests[0].settings.looping);
        assert_eq!(f.emitter_requests[0].sound.settings.bus, AudioBus::Ambient);
        let before = scene
            .local_transform(game.emitter.unwrap())
            .unwrap()
            .translation;
        let f =
            game.fixed_update_with_actions(&mut scene, Duration::from_secs(1), player(), &input);
        assert!(f.sound_requests.is_empty() && f.emitter_requests.is_empty());
        assert_ne!(
            before,
            scene
                .local_transform(game.emitter.unwrap())
                .unwrap()
                .translation
        );
        let c = configuration().unwrap();
        assert_eq!(c.streaming_sounds().len(), 1);
        assert_eq!(c.sound_effects().len(), 2);
        assert_eq!(c.audio_output_settings().voice_limits.max_voices, 16);
    }
    #[test]
    fn restored_beacon_keeps_authored_values_and_older_workspaces_gain_one_emitter() {
        let (mut scene, mut game) = lab();
        let entity = game.emitter.unwrap();
        let mut edited = beacon_settings();
        edited.sound = "pulse".into();
        edited.gain = 0.37;
        scene
            .try_set_audio_emitter(entity, Some(edited.clone()))
            .unwrap();
        let mut restored = Scene::from_document(&scene.to_document().unwrap()).unwrap();
        game.on_scene_replaced(&mut restored);
        assert_eq!(restored.entities().len(), 1);
        assert_eq!(restored.audio_emitter(game.emitter.unwrap()), Some(&edited));
        restored
            .try_set_audio_emitter(game.emitter.unwrap(), None)
            .unwrap();
        let mut old = Scene::from_document(&restored.to_document().unwrap()).unwrap();
        game.on_scene_replaced(&mut old);
        assert_eq!(old.entities().len(), 1);
        assert_eq!(
            old.audio_emitter(game.emitter.unwrap()),
            Some(&beacon_settings())
        );
    }

    #[test]
    fn real_action_map_drives_mute_duck_and_priority_stress_requests() {
        let (mut scene, mut game) = lab();
        let mut input = engine::input::InputSystem::new(input_map().unwrap()).unwrap();
        for key in [InputKey::M, InputKey::F, InputKey::X] {
            input.key(key, true, false);
        }
        let f = game.fixed_update_with_actions(
            &mut scene,
            Duration::from_millis(16),
            player(),
            &input.consume(),
        );
        assert_eq!(f.audio_mix.unwrap().music, 0.);
        assert_eq!(f.sound_requests.len(), 64);
        assert_eq!(f.emitter_requests.len(), 1);
        assert_eq!(f.emitter_requests[0].sound.settings.bus, AudioBus::Voice);
        assert!(
            f.sound_requests[..]
                .iter()
                .all(|r| r.settings.priority == 0)
        );
    }
    #[test]
    fn scene_replacement_stops_old_beacon_and_rebuilds_attachment_without_stopping_music() {
        let (_, mut game) = lab();
        let mixer = engine::OfflineVoiceMixer::new(Default::default()).unwrap();
        let clip = engine::AudioClip::load(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../assets/audio/footstep.wav"),
        )
        .unwrap();
        let settings = VoiceSettings {
            looping: true,
            ..Default::default()
        };
        let old = mixer
            .play(&clip, engine::SoundId(1), settings, Default::default())
            .unwrap();
        let music = mixer
            .play(&clip, engine::SoundId(2), settings, Default::default())
            .unwrap();
        game.beacon = Some(old.clone());
        game.music = Some(music.clone());
        let mut replacement = Scene::new();
        replacement.spawn(Transform::default());
        game.on_scene_replaced(&mut replacement);
        let mut pcm = [0.; 256];
        mixer.render(&mut pcm).unwrap();
        assert!(old.is_finished());
        assert!(!music.is_finished());
        assert_eq!(replacement.entities().len(), 2);
        assert!(replacement.model(game.emitter.unwrap()).is_some());
    }
    #[test]
    fn pause_seek_and_beacon_toggle_control_a_real_stream_through_the_input_map() {
        let (mut scene, mut game) = lab();
        let asset = engine::StreamAsset::prepare(
            engine::AudioStreamSource::file(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../assets/audio/audio-lab.ogg"),
            ),
            Default::default(),
        )
        .unwrap();
        assert_eq!(asset.info().total_frames, Some(90 * 48000));
        let mixer = engine::OfflineVoiceMixer::new(Default::default()).unwrap();
        let h = mixer
            .play_stream(
                &asset,
                Default::default(),
                engine::SoundId(1),
                VoiceSettings {
                    looping: true,
                    ..Default::default()
                },
                Default::default(),
            )
            .unwrap();
        game.on_voice_started(MUSIC, Ok(h.clone()));
        let mut input = engine::input::InputSystem::new(input_map().unwrap()).unwrap();
        input.key(InputKey::P, true, false);
        game.fixed_update_with_actions(
            &mut scene,
            Duration::from_millis(16),
            player(),
            &input.consume(),
        );
        assert!(game.paused);
        let mut pcm = [0.; 256];
        mixer.render(&mut pcm).unwrap();
        assert_eq!(pcm, [0.; 256]);
        input.key(InputKey::P, false, false);
        input.consume();
        input.key(InputKey::P, true, false);
        input.key(InputKey::K, true, false);
        input.key(InputKey::G, true, false);
        game.fixed_update_with_actions(
            &mut scene,
            Duration::from_millis(16),
            player(),
            &input.consume(),
        );
        assert!(!game.paused);
        assert!(!game.want_beacon);
        let end = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let st = h.stream_stats().unwrap();
            if st.requested_epoch > 0
                && st.applied_epoch == st.requested_epoch
                && st.state == engine::AudioStreamState::Ready
            {
                assert_eq!(st.position_frame, 45 * 48000);
                break;
            }
            assert!(std::time::Instant::now() < end);
            std::thread::sleep(Duration::from_millis(1));
        }
        mixer.render(&mut pcm).unwrap();
        assert!(pcm.iter().any(|v| *v != 0.));
    }
}
