use super::*;
use engine_audio::{OfflineVoiceMixer, VoiceEnd, streaming::AudioStreamState};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

fn wait(mut p: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(8);
    while !p() {
        assert!(Instant::now() < end, "scoped streaming timeout");
        std::thread::sleep(Duration::from_millis(1));
    }
}
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../artifacts")
            .canonicalize()
            .unwrap();
        let p = base.join(format!(
            "scoped-stream-test-{}",
            engine_core::AssetId::random().unwrap()
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let base = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../artifacts")
            .canonicalize()
            .unwrap();
        let path = self.0.canonicalize().unwrap();
        assert_eq!(path.parent(), Some(base.as_path()));
        assert!(
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("scoped-stream-test-")
        );
        fs::remove_dir_all(path).unwrap();
    }
}
struct NoGpu;
impl AssetUploader for NoGpu {
    fn step(
        &mut self,
        _: AssetKey,
        _: &AssetPayload,
        _: UploadAllowance,
    ) -> Result<UploadStep, String> {
        Err("CPU audio unexpectedly reached the GPU uploader".into())
    }
    fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {}
}
struct Cpu;
impl AssetUploader for Cpu {
    fn step(
        &mut self,
        key: AssetKey,
        p: &AssetPayload,
        allowance: UploadAllowance,
    ) -> Result<UploadStep, String> {
        let mut gpu = NoGpu;
        RuntimeUploader { renderer: &mut gpu }.step(key, p, allowance)
    }
    fn discard(&mut self, _: AssetKey, _: Option<ResidentAsset>) {}
}
fn server(path: &Path) -> AssetServer {
    server_with_limit(path, 32 * 1024 * 1024)
}
fn server_with_limit(path: &Path, limit: usize) -> AssetServer {
    let root = engine_assets::AssetRoot::select(Some(path), None, path, path).unwrap();
    let registry = engine_assets::AssetRegistry::scan(&root).unwrap();
    let mut server = AssetServer::new(
        root,
        registry,
        engine_assets::AssetServerConfig {
            cache_bytes: 0,
            max_decoded_bytes: limit,
            ..Default::default()
        },
    )
    .unwrap();
    register_sound_loader(&mut server);
    server
}
fn finish(s: &mut AssetServer) {
    wait(|| {
        s.commit(Default::default(), &mut Cpu);
        s.stats().outstanding_jobs == 0 && s.stats().pending == 0
    });
    s.commit(Default::default(), &mut Cpu);
}
fn ready(h: &VoiceHandle) {
    wait(|| {
        matches!(
            h.stream_stats().unwrap().state,
            AudioStreamState::Ready | AudioStreamState::Ended
        )
    });
}
fn wav(value: i16, frames: usize) -> Vec<u8> {
    let data = (frames * 2) as u32;
    let mut out = Vec::new();
    out.extend(b"RIFF");
    out.extend((36 + data).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(48000u32.to_le_bytes());
    out.extend(96000u32.to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    for _ in 0..frames {
        out.extend(value.to_le_bytes());
    }
    out
}
fn meta() -> engine_assets::AssetMetadata {
    engine_assets::AssetMetadata {
        id: engine_core::AssetId::random().unwrap(),
        importer: "audio".into(),
        settings: Default::default(),
    }
}
fn loose(path: &Path, bytes: &[u8]) -> engine_assets::AssetMetadata {
    fs::create_dir_all(path.join("audio")).unwrap();
    fs::write(path.join("audio/clip.wav"), bytes).unwrap();
    let m = meta();
    fs::write(
        path.join("audio/clip.wav.meta"),
        serde_json::to_vec(&m).unwrap(),
    )
    .unwrap();
    m
}
fn pack(
    path: &Path,
    bytes: &[u8],
    kind: engine_assets::pack::PackKind,
    mut m: engine_assets::AssetMetadata,
) {
    if kind == engine_assets::pack::PackKind::Font {
        m.importer = "font".into();
    }
    let mut out = fs::File::create(path).unwrap();
    let mut inputs = vec![
        engine_assets::pack::PackInput {
            path: "audio/clip.wav".into(),
            kind,
            metadata: m,
            bytes: bytes.to_vec(),
        },
        engine_assets::pack::PackInput {
            path: "fonts/padding.ttf".into(),
            kind: engine_assets::pack::PackKind::Font,
            metadata: engine_assets::AssetMetadata {
                importer: "font".into(),
                ..meta()
            },
            bytes: vec![0xA5; 2 * 1024 * 1024],
        },
    ];
    inputs.sort_by_key(|input| input.metadata.id);
    engine_assets::pack::write_pack(&mut out, inputs.into_iter().map(Ok)).unwrap();
}
fn config() -> AppConfig {
    AppConfig::new("scoped stream")
        .without_audio()
        .with_streaming_sound("music", "audio/clip.wav")
        .with_streaming_sound("alias", "assets/audio/clip.wav")
}
#[derive(Default)]
struct Game {
    results: Vec<(u64, Result<VoiceHandle, VoiceError>)>,
}
impl crate::GamePlugin for Game {
    fn on_voice_started(&mut self, id: u64, r: Result<VoiceHandle, VoiceError>) {
        self.results.push((id, r));
    }
}
fn request(id: u64, name: &str) -> crate::SoundRequest {
    crate::SoundRequest {
        request_id: id,
        sound: name.into(),
        settings: VoiceSettings {
            looping: true,
            ..Default::default()
        },
    }
}

#[test]
fn streaming_binding_preflight_covers_names_policies_limits_and_disabled_builders() {
    let c = config().with_sound_policy(
        "music",
        SoundPolicy {
            max_instances: 1,
            ..Default::default()
        },
    );
    assert!(c.validate_settings().is_ok());
    assert_eq!(
        c.audio_output_settings().policy,
        engine_audio::AudioOutputPolicy::Optional
    );
    assert!(
        config()
            .with_sound_effect("music", "audio/clip.wav")
            .validate_settings()
            .is_err()
    );
    assert!(
        config()
            .with_streaming_sound("music", "audio/clip.wav")
            .validate_settings()
            .is_err()
    );
    assert!(
        config()
            .with_streaming_sound("", "audio/clip.wav")
            .validate_settings()
            .is_err()
    );
    assert!(
        config()
            .with_streaming_sound_settings(
                "bad",
                "audio/clip.wav",
                AudioStreamSettings {
                    ring_frames: 1,
                    ..Default::default()
                }
            )
            .validate_settings()
            .is_err()
    );
    let c = config().without_audio();
    assert!(c.streaming_sounds().is_empty());
    assert_eq!(
        c.with_audio_output(engine_audio::AudioOutputSettings {
            policy: engine_audio::AudioOutputPolicy::Disabled,
            ..Default::default()
        })
        .with_streaming_sound("music", "audio/clip.wav")
        .audio_output_settings()
        .policy,
        engine_audio::AudioOutputPolicy::Disabled
    );
}

#[test]
fn scoped_stream_aliases_public_feedback_controls_emitters_and_leases_reach_pcm() {
    let f = Fixture::new();
    let m = loose(&f.0, &wav(8192, 12000));
    let mut s = server(&f.0);
    let c = config()
        .with_sound_policy(
            "music",
            SoundPolicy {
                max_instances: 1,
                ..Default::default()
            },
        )
        .with_sound_policy(
            "alias",
            SoundPolicy {
                max_instances: 1,
                ..Default::default()
            },
        );
    let mut audio = RuntimeAudio::new(&c, &mut s).unwrap();
    finish(&mut s);
    let canonical = s.load::<StreamAsset>(engine_assets::AssetRequest::Id {
        id: m.id,
        path_hint: "old.wav".into(),
    });
    assert_eq!(canonical, audio.streams["music"].0);
    assert_eq!(canonical, audio.streams["alias"].0);
    assert_ne!(
        s.decode_thread(&canonical),
        Some(std::thread::current().id())
    );
    let weak = canonical.downgrade();
    drop(canonical);
    let mix = OfflineVoiceMixer::new(Default::default()).unwrap();
    let mut game = Game::default();
    let feedback = crate::GameFeedback {
        sound_requests: vec![
            request(1, "music"),
            request(2, "alias"),
            request(3, "absent"),
        ],
        ..Default::default()
    };
    audio.apply_requests_on(feedback.sound_requests, &s, Some(&mix), &mut game);
    assert_eq!(
        game.results.iter().map(|r| r.0).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    assert!(matches!(game.results[1].1, Err(VoiceError::Instances)));
    assert!(matches!(game.results[2].1, Err(VoiceError::NotReady)));
    let h = game.results[0].1.as_ref().unwrap();
    ready(h);
    let mut pcm = [0.; 256];
    mix.render(&mut pcm).unwrap();
    assert_eq!(pcm, [0.25; 256]);
    h.set_paused(true).unwrap();
    mix.render(&mut pcm).unwrap();
    assert_eq!(pcm, [0.; 256]);
    h.set_paused(false).unwrap();
    h.set_gain(0.5).unwrap();
    let epoch = h.seek(Duration::from_millis(50)).unwrap();
    wait(|| {
        let stats = h.stream_stats().unwrap();
        // Applying a seek discards the old ring before decoder refill. The
        // acknowledged epoch alone does not promise renderable audio yet.
        stats.applied_epoch == epoch
            && stats.state == AudioStreamState::Ready
            && stats.buffered_frames >= 128
    });
    mix.render(&mut pcm).unwrap();
    assert_eq!(pcm, [0.125; 256]);
    h.stop(Duration::ZERO).unwrap();
    mix.render(&mut pcm).unwrap();
    audio.reap();
    wait(|| mix.stats().resident_streams == 0);
    let mut scene = crate::Scene::new();
    let entity = scene.spawn(crate::Transform::default().with_translation([-1., 0., 0.]));
    let mut sound = request(4, "music");
    sound.settings.spatial = Some(SpatialSettings::default());
    let h = audio
        .request_emitter_on(
            crate::EmitterRequest {
                sound,
                entity,
                local_offset: [0.; 3],
            },
            &scene,
            &s,
            Some(&mix),
        )
        .unwrap();
    ready(&h);
    mix.render(&mut pcm).unwrap();
    assert!(
        pcm.as_chunks::<2>()
            .0
            .iter()
            .all(|p| p[0] == 0.25 && p[1] == 0.)
    );
    scene
        .try_set_local_transform(
            entity,
            crate::Transform::default().with_translation([1., 0., 0.]),
        )
        .unwrap();
    audio.update_emitters(&scene);
    mix.render(&mut pcm).unwrap();
    assert!(
        pcm.as_chunks::<2>()
            .0
            .iter()
            .all(|p| p[0] == 0. && p[1] == 0.25)
    );
    audio.streams.clear();
    s.commit(Default::default(), &mut Cpu);
    assert!(weak.upgrade().is_some());
    assert!(s.stats().cpu_bytes > 0);
    scene.despawn(entity);
    audio.update_emitters(&scene);
    mix.render(&mut pcm).unwrap();
    audio.reap();
    s.commit(Default::default(), &mut Cpu);
    wait(|| mix.stats().resident_streams == 0);
    assert_eq!(h.end_reason(), Some(VoiceEnd::Stopped));
    assert!(weak.upgrade().is_none());
    assert_eq!(s.stats().cpu_bytes, 0);
}

#[test]
fn loose_atomic_replacement_reload_pins_existing_stream_version() {
    let f = Fixture::new();
    loose(&f.0, &wav(8192, 12000));
    let mut s = server(&f.0);
    let mut audio = RuntimeAudio::new(&config(), &mut s).unwrap();
    finish(&mut s);
    let mix = OfflineVoiceMixer::new(Default::default()).unwrap();
    let first = audio
        .request_on("music", request(0, "music").settings, &s, Some(&mix))
        .unwrap();
    ready(&first);
    let mut pcm = [0.; 32];
    mix.render(&mut pcm).unwrap();
    assert_eq!(pcm, [0.25; 32]);
    fs::write(f.0.join("replacement.wav"), wav(16384, 12000)).unwrap();
    fs::rename(f.0.join("replacement.wav"), f.0.join("audio/clip.wav")).unwrap();
    let handle = audio.streams["music"].0.clone();
    s.reload(&handle).unwrap();
    finish(&mut s);
    mix.render(&mut pcm).unwrap();
    assert_eq!(pcm, [0.25; 32]);
    let second = audio
        .request_on("alias", request(0, "alias").settings, &s, Some(&mix))
        .unwrap();
    ready(&second);
    mix.render(&mut pcm).unwrap();
    assert_eq!(pcm, [0.75; 32]);
    first.stop(Duration::ZERO).unwrap();
    mix.render(&mut pcm).unwrap();
    assert_eq!(pcm, [0.5; 32]);
    fs::write(f.0.join("broken.wav"), b"broken source").unwrap();
    fs::rename(f.0.join("broken.wav"), f.0.join("audio/clip.wav")).unwrap();
    s.reload(&handle).unwrap();
    finish(&mut s);
    assert_eq!(s.state(&handle), Some(AssetState::Ready));
    assert!(format!("{:?}", s.reload_state(&handle)).contains("Failed"));
    mix.render(&mut pcm).unwrap();
    assert_eq!(pcm, [0.5; 32]);
    let third = audio
        .request_on("music", request(0, "music").settings, &s, Some(&mix))
        .unwrap();
    ready(&third);
    mix.render(&mut pcm).unwrap();
    assert_eq!(pcm, [1.; 32]);
    audio.clear();
    mix.render(&mut pcm).unwrap();
    wait(|| mix.stats().resident_streams == 0);
}

#[test]
fn scoped_loader_rejects_escape_wrong_pack_kind_and_accounts_full_immutable_mapping() {
    let f = Fixture::new();
    let bytes = wav(8192, 12000);
    pack(
        &f.0.join("audio.pak"),
        &bytes,
        engine_assets::pack::PackKind::Audio,
        meta(),
    );
    let mut s = server(&f.0.join("audio.pak"));
    let h = s.load::<StreamAsset>("audio/clip.wav");
    let escape = s.load::<StreamAsset>("../outside.wav");
    finish(&mut s);
    assert_eq!(s.state(&h), Some(AssetState::Ready));
    assert!(matches!(s.state(&escape), Some(AssetState::Failed(_))));
    assert!(
        s.with_ready(&h, StreamAsset::retained_bytes).unwrap()
            >= s.stats().pack_mapped_bytes as usize
    );
    assert!(s.stats().cpu_bytes > 2 * 1024 * 1024);
    let mut limited = server_with_limit(&f.0.join("audio.pak"), 1024 * 1024);
    let rejected = limited.load::<StreamAsset>("audio/clip.wav");
    finish(&mut limited);
    assert!(matches!(
        limited.state(&rejected),
        Some(AssetState::Failed(_))
    ));
    assert_eq!(limited.stats().cpu_bytes, 0);
    pack(
        &f.0.join("wrong.pak"),
        &bytes,
        engine_assets::pack::PackKind::Font,
        meta(),
    );
    let mut bad = server(&f.0.join("wrong.pak"));
    let h = bad.load::<StreamAsset>("audio/clip.wav");
    finish(&mut bad);
    assert!(matches!(bad.state(&h), Some(AssetState::Failed(_))));
    assert!(AudioStreamSource::shared_accounted(vec![0; 100], 99).is_err());
}

#[test]
#[ignore = "explicit scoped AppConfig/GameFeedback WAV/Ogg/packed PCM proof; UBE_STREAM_INPUT/SECONDS/OUT and UBE_SCOPED_PACKED"]
fn scoped_stream_game_feedback_pcm_proof() {
    let input = PathBuf::from(std::env::var_os("UBE_STREAM_INPUT").unwrap());
    let out = PathBuf::from(std::env::var_os("UBE_STREAM_OUT").unwrap());
    fs::create_dir(&out).unwrap();
    let seconds: u64 = std::env::var("UBE_STREAM_SECONDS")
        .unwrap()
        .parse()
        .unwrap();
    assert!([1, 120].contains(&seconds));
    let packed = std::env::var("UBE_SCOPED_PACKED").unwrap() == "1";
    let bytes = fs::read(&input).unwrap();
    let source = out.join("loose");
    fs::create_dir(&source).unwrap();
    let metadata = loose(&source, &bytes);
    let pack_path = out.join("audio.pak");
    if packed {
        pack(
            &pack_path,
            &bytes,
            engine_assets::pack::PackKind::Audio,
            metadata.clone(),
        );
        fs::remove_file(source.join("audio/clip.wav")).unwrap();
        fs::remove_file(source.join("audio/clip.wav.meta")).unwrap();
    }
    let mut s = server(if packed { &pack_path } else { &source });
    let mut audio = RuntimeAudio::new(&config(), &mut s).unwrap();
    finish(&mut s);
    let h = s.load::<StreamAsset>(engine_assets::AssetRequest::Id {
        id: metadata.id,
        path_hint: "moved.wav".into(),
    });
    assert_eq!(h, audio.streams["music"].0);
    assert_eq!(h, audio.streams["alias"].0);
    assert_eq!(s.state(&h), Some(AssetState::Ready));
    assert_ne!(s.decode_thread(&h), Some(std::thread::current().id()));
    let retained = s.with_ready(&h, StreamAsset::retained_bytes).unwrap();
    let mapped = s.stats().pack_mapped_bytes;
    assert!(retained >= mapped as usize);
    assert_eq!(
        s.with_ready(&h, |a| a.info().total_frames),
        Some(Some(seconds * 48000))
    );
    let weak = h.downgrade();
    drop(h);
    let mix = OfflineVoiceMixer::new(Default::default()).unwrap();
    mix.set_mix(engine_audio::AudioMixSettings {
        master: 0.8,
        ambient: 0.6,
        ..Default::default()
    })
    .unwrap();
    let mut game = Game::default();
    let mut req = request(101, "music");
    req.settings.looping = false;
    req.settings.gain = 0.5;
    req.settings.bus = engine_audio::AudioBus::Ambient;
    let feedback = crate::GameFeedback {
        sound_requests: vec![req],
        ..Default::default()
    };
    audio.apply_requests_on(feedback.sound_requests, &s, Some(&mix), &mut game);
    assert_eq!(game.results.len(), 1);
    assert_eq!(game.results[0].0, 101);
    let voice = game.results[0].1.as_ref().unwrap();
    ready(voice);
    let pull = || {
        let mut pcm = Vec::new();
        for _ in 0..32 {
            wait(|| {
                let st = voice.stream_stats().unwrap();
                assert_ne!(st.state, AudioStreamState::Failed);
                st.buffered_frames >= 512
            });
            let mut block = [0.; 256];
            mix.render(&mut block).unwrap();
            pcm.extend(block);
        }
        pcm
    };
    let pcm = pull();
    assert_eq!(pcm.len(), 8192);
    assert!(pcm.iter().any(|s| *s != 0.));
    let target = if seconds == 1 {
        Duration::from_millis(500)
    } else {
        Duration::from_secs(100)
    };
    let epoch = voice.seek(target).unwrap();
    wait(|| {
        let st = voice.stream_stats().unwrap();
        st.applied_epoch == epoch && st.state == AudioStreamState::Ready
    });
    let after = pull();
    let start = (target.as_secs_f64() * 48000.) as u64;
    let rms = (after
        .as_chunks::<2>()
        .0
        .iter()
        .enumerate()
        .map(|(i, f)| {
            assert_eq!(f[0], f[1]);
            let want =
                0.048 * (std::f64::consts::TAU * 440. * (start + i as u64) as f64 / 48000.).sin();
            (f64::from(f[0]) - want).powi(2)
        })
        .sum::<f64>()
        / 4096.)
        .sqrt();
    assert!(rms < 0.005, "seek RMS{rms}");
    let stats = voice.stream_stats().unwrap();
    assert_eq!(stats.underflow_frames, 0);
    assert!(stats.ring_capacity_frames <= 16384);
    audio.streams.clear();
    s.commit(Default::default(), &mut Cpu);
    assert!(weak.upgrade().is_some());
    assert!(s.stats().cpu_bytes >= retained);
    audio.clear();
    let mut block = [0.; 256];
    mix.render(&mut block).unwrap();
    audio.reap();
    s.commit(Default::default(), &mut Cpu);
    wait(|| mix.stats().resident_streams == 0);
    assert!(weak.upgrade().is_none());
    assert_eq!(s.stats().cpu_bytes, 0);
    assert_eq!(mix.stats().stream_reserved_bytes, 0);
    assert_eq!(mix.stats().stream_cleanup_failures, 0);
    let peak = pcm.iter().map(|v| v.abs()).fold(0f32, f32::max);
    let mut wav = Vec::new();
    let n = (pcm.len() * 2) as u32;
    wav.extend(b"RIFF");
    wav.extend((n + 36).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(48000u32.to_le_bytes());
    wav.extend(192000u32.to_le_bytes());
    wav.extend(4u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(n.to_le_bytes());
    for sample in pcm {
        wav.extend(((sample * 32767.).round() as i16).to_le_bytes());
    }
    fs::write(out.join("prefix.wav"), wav).unwrap();
    fs::write(out.join("report.json"),serde_json::to_vec_pretty(&serde_json::json!({"passed":true,"packed":packed,"seconds":seconds,"frames":4096,"seek_waveform_rms":rms,"peak":peak,"input_bytes":bytes.len(),"asset_retained_bytes":retained,"pack_mapped_bytes":mapped,"worker_decode":true,"canonical_id_aliases":true,"public_feedback_and_result":true,"production_runtime_uploader":true,"ring_capacity_frames":stats.ring_capacity_frames,"ring_capacity_bytes":stats.ring_capacity_bytes,"underflow_frames":stats.underflow_frames,"retained_only_by_voice":true,"source_free_pack":packed,"final_asset_cpu_bytes":0,"final_resident_streams":0,"final_stream_reserved_bytes":0,"window_created":false,"output_device_opened":false,"physical_acceptance":"NOT RUN"})).unwrap()).unwrap();
    println!(
        "SCOPED_GAME_STREAM_PASS packed={packed} seconds={seconds} seek_rms={rms} retained={retained} mapped={mapped}"
    );
}

#[cfg(all(feature = "resource-churn", target_os = "windows"))]
mod measurements;
