use super::*;
use crate::streaming::{AudioStreamSource, AudioStreamState};
use std::path::Path;
fn wait(mut predicate: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !predicate() {
        assert!(Instant::now() < end, "managed stream timeout");
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn source() -> StreamAsset {
    StreamAsset::prepare(
        AudioStreamSource::file(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/audio/footstep.wav"),
        ),
        Default::default(),
    )
    .unwrap()
}
fn ready(h: &VoiceHandle) {
    wait(|| {
        matches!(
            h.stream_stats().unwrap().state,
            AudioStreamState::Ready | AudioStreamState::Ended
        )
    });
}
fn render(m: &OfflineVoiceMixer, count: usize) -> Vec<f32> {
    let mut v = vec![0.; count * 2];
    m.render(&mut v).unwrap();
    v
}

#[test]
fn actual_streams_match_independent_clip_resampling_gain_pitch_and_spatial_bus_output() {
    for path in [
        "../../assets/audio/footstep.wav",
        "tests/fixtures/stream-footstep.ogg",
    ] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
        let asset =
            StreamAsset::prepare(AudioStreamSource::file(&path), Default::default()).unwrap();
        let clip = AudioClip::load(&path).unwrap();
        assert_eq!(asset.info().total_frames, Some(clip.frames() as u64));
        for pitch in [0.5, 1., 2., 4.] {
            let reference = OfflineVoiceMixer::new(Default::default()).unwrap();
            let streamed = OfflineVoiceMixer::new(Default::default()).unwrap();
            let settings = VoiceSettings {
                pitch,
                gain: 0.5,
                bus: AudioBus::Ambient,
                spatial: Some(SpatialSettings {
                    position: [1., 0., 0.],
                    ..Default::default()
                }),
                ..Default::default()
            };
            for m in [&reference, &streamed] {
                m.set_mix(AudioMixSettings {
                    master: 0.8,
                    ambient: 0.6,
                    ..Default::default()
                })
                .unwrap();
            }
            reference
                .play(&clip, SoundId(1), settings, Default::default())
                .unwrap();
            // The offline comparison consumes the entire clip in one call. Wait for
            // EOF so an asynchronously scheduled decoder cannot introduce an underflow.
            let stream_settings = AudioStreamSettings {
                prefill_frames: clip.frames() + 1,
                ..Default::default()
            };
            let h = streamed
                .play_stream(
                    &asset,
                    stream_settings,
                    SoundId(1),
                    settings,
                    Default::default(),
                )
                .unwrap();
            ready(&h);
            assert_eq!(h.stream_stats().unwrap().buffered_frames, clip.frames());
            let count =
                (clip.frames() as f64 * 48000. / f64::from(clip.sample_rate()) / f64::from(pitch))
                    .ceil() as usize
                    + 128;
            let expected = render(&reference, count);
            let actual = render(&streamed, count);
            let max = expected
                .iter()
                .zip(&actual)
                .map(|(a, b)| (a - b).abs())
                .fold(0f32, f32::max);
            assert!(max < 1e-6, "pitch{pitch} error{max}");
            assert_eq!(h.end_reason(), Some(VoiceEnd::Completed));
            wait(|| streamed.stats().resident_streams == 0);
            assert_eq!(streamed.stats().stream_reserved_bytes, 0);
        }
    }
}

#[test]
fn managed_pause_seek_stop_stale_handles_and_retiring_stream_limits_are_real() {
    let asset = source();
    let m = OfflineVoiceMixer::with_stream_limits(
        Default::default(),
        StreamLimits {
            max_streams: 1,
            ..Default::default()
        },
    )
    .unwrap();
    let h = m
        .play_stream(
            &asset,
            Default::default(),
            SoundId(1),
            VoiceSettings {
                looping: true,
                ..Default::default()
            },
            Default::default(),
        )
        .unwrap();
    ready(&h);
    assert!(matches!(
        m.play_stream(
            &asset,
            Default::default(),
            SoundId(2),
            Default::default(),
            Default::default()
        ),
        Err(VoiceError::Streams)
    ));
    assert!(!h.is_finished());
    assert!(render(&m, 128).iter().any(|v| *v != 0.));
    h.set_paused(true).unwrap();
    assert_eq!(render(&m, 128), vec![0.; 256]);
    h.set_paused(false).unwrap();
    let epoch = h.seek(Duration::from_millis(50)).unwrap();
    wait(|| {
        let s = h.stream_stats().unwrap();
        s.applied_epoch == epoch && s.state == AudioStreamState::Ready
    });
    assert!(render(&m, 128).iter().any(|v| *v != 0.));
    h.set_gain(0.).unwrap();
    assert_eq!(render(&m, 128), vec![0.; 256]);
    h.set_gain(1.).unwrap();
    h.stop(Duration::from_millis(1)).unwrap();
    render(&m, 48);
    assert_eq!(h.end_reason(), Some(VoiceEnd::Stopped));
    assert!(h.seek(Duration::ZERO).is_err());
    wait(|| m.stats().resident_streams == 0);
    let next = m
        .play_stream(
            &asset,
            Default::default(),
            SoundId(2),
            Default::default(),
            Default::default(),
        )
        .unwrap();
    assert_ne!(h.id(), next.id());
    assert!(h.set_gain(0.).is_err());
    m.shutdown();
    wait(|| m.stats().resident_streams == 0);
    assert_eq!(next.end_reason(), Some(VoiceEnd::Shutdown));
}

#[test]
fn silent_stream_clocks_advance_without_seek_churn_and_stream_byte_limits_reject() {
    let asset = source();
    let m = OfflineVoiceMixer::new(Default::default()).unwrap();
    let h = m
        .play_stream(
            &asset,
            Default::default(),
            SoundId(1),
            VoiceSettings {
                looping: true,
                ..Default::default()
            },
            Default::default(),
        )
        .unwrap();
    ready(&h);
    for _ in 0..100 {
        m.advance_silent(480).unwrap();
    }
    assert_eq!(h.stream_stats().unwrap().requested_epoch, 0);
    assert!(!h.is_finished());
    assert_eq!(m.stats().mixed_source_samples, 0);
    h.stop(Duration::ZERO).unwrap();
    m.advance_silent(0).unwrap();
    assert!(h.is_finished());
    wait(|| m.stats().resident_streams == 0);
    let small = OfflineVoiceMixer::with_stream_limits(
        Default::default(),
        StreamLimits {
            max_reserved_bytes: 1,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(matches!(
        small.play_stream(
            &asset,
            Default::default(),
            SoundId(1),
            Default::default(),
            Default::default()
        ),
        Err(VoiceError::Memory)
    ));
    assert_eq!(small.stats().resident_streams, 0);
}

#[test]
fn blocked_decoder_cleanup_keeps_budget_and_never_joins_on_the_frame_owner() {
    use std::io::{Read, Seek, SeekFrom};
    use std::sync::{atomic::AtomicBool, mpsc};
    struct Gated {
        data: std::io::Cursor<Vec<u8>>,
        block: Arc<AtomicBool>,
        entered: mpsc::Sender<()>,
        release: mpsc::Receiver<()>,
    }
    impl Read for Gated {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            if self.block.swap(false, Ordering::AcqRel) {
                assert_eq!(std::thread::current().name(), Some("ube-audio-stream"));
                self.entered.send(()).unwrap();
                self.release.recv_timeout(Duration::from_secs(5)).unwrap();
            }
            self.data.read(out)
        }
    }
    impl Seek for Gated {
        fn seek(&mut self, p: SeekFrom) -> std::io::Result<u64> {
            self.data.seek(p)
        }
    }
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/audio/footstep.wav"),
    )
    .unwrap();
    let size = bytes.len() as u64;
    let block = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let asset = StreamAsset::prepare(
        AudioStreamSource::accounted_reader(
            Gated {
                data: std::io::Cursor::new(bytes),
                block: block.clone(),
                entered: tx,
                release: release_rx,
            },
            size,
        ),
        Default::default(),
    )
    .unwrap();
    let m = OfflineVoiceMixer::with_stream_limits(
        Default::default(),
        StreamLimits {
            max_streams: 1,
            ..Default::default()
        },
    )
    .unwrap();
    block.store(true, Ordering::Release);
    let h = m
        .play_stream(
            &asset,
            Default::default(),
            SoundId(1),
            Default::default(),
            Default::default(),
        )
        .unwrap();
    rx.recv_timeout(Duration::from_secs(3)).unwrap();
    h.stop(Duration::ZERO).unwrap();
    m.render(&mut [0.; 2]).unwrap();
    assert_eq!(h.end_reason(), Some(VoiceEnd::Stopped));
    assert_eq!(m.stats().resident_streams, 1);
    assert!(matches!(
        m.play_stream(
            &asset,
            Default::default(),
            SoundId(2),
            Default::default(),
            Default::default()
        ),
        Err(VoiceError::Streams)
    ));
    let clip = AudioClip::from_pcm(
        vec![0.25; 64],
        rodio::ChannelCount::new(1).unwrap(),
        rodio::SampleRate::new(48000).unwrap(),
        Path::new("cleanup-isolation"),
        usize::MAX,
    )
    .unwrap();
    m.play(
        &clip,
        SoundId(3),
        VoiceSettings {
            looping: true,
            ..Default::default()
        },
        Default::default(),
    )
    .unwrap();
    assert_eq!(render(&m, 128), vec![0.25; 256]);
    assert!(m.stats().stream_reserved_bytes > 0);
    release_tx.send(()).unwrap();
    wait(|| m.stats().resident_streams == 0);
    assert_eq!(m.stats().stream_reserved_bytes, 0);
}

#[test]
fn streamed_voice_ducks_music_and_priority_stealing_preserves_other_audio() {
    let asset = source();
    let music = AudioClip::from_pcm(
        vec![0.5; 64],
        rodio::ChannelCount::new(1).unwrap(),
        rodio::SampleRate::new(48000).unwrap(),
        Path::new("independent-music"),
        usize::MAX,
    )
    .unwrap();
    let m = OfflineVoiceMixer::new(Default::default()).unwrap();
    m.set_mix(AudioMixSettings {
        ducking: crate::DuckingSettings {
            music_gain: 0.25,
            attack: Duration::ZERO,
            release: Duration::ZERO,
            ..Default::default()
        },
        ..Default::default()
    })
    .unwrap();
    m.play(
        &music,
        SoundId(1),
        VoiceSettings {
            bus: AudioBus::Music,
            looping: true,
            ..Default::default()
        },
        Default::default(),
    )
    .unwrap();
    let h = m
        .play_stream(
            &asset,
            Default::default(),
            SoundId(2),
            VoiceSettings {
                bus: AudioBus::Voice,
                looping: true,
                spatial: Some(SpatialSettings {
                    position: [1., 0., 0.],
                    ..Default::default()
                }),
                ..Default::default()
            },
            Default::default(),
        )
        .unwrap();
    ready(&h);
    assert!(
        render(&m, 128)
            .as_chunks::<2>()
            .0
            .iter()
            .all(|f| f[0] == 0.125)
    );
    h.set_paused(true).unwrap();
    assert_eq!(render(&m, 8), vec![0.5; 16]);
    h.set_paused(false).unwrap();
    h.stop(Duration::ZERO).unwrap();
    assert_eq!(render(&m, 8), vec![0.5; 16]);
    let one = OfflineVoiceMixer::new(VoiceLimits {
        max_voices: 1,
        ..Default::default()
    })
    .unwrap();
    let old = one
        .play_stream(
            &asset,
            Default::default(),
            SoundId(1),
            VoiceSettings {
                looping: true,
                ..Default::default()
            },
            Default::default(),
        )
        .unwrap();
    one.play(
        &music,
        SoundId(2),
        VoiceSettings {
            priority: 1,
            looping: true,
            ..Default::default()
        },
        Default::default(),
    )
    .unwrap();
    assert_eq!(old.end_reason(), Some(VoiceEnd::Stolen));
    assert_eq!(render(&one, 8), vec![0.5; 16]);
    wait(|| one.stats().resident_streams == 0);
}

#[test]
fn paused_source_failure_isolated_from_other_voices_retains_a_bounded_error() {
    let mut bytes = Vec::new();
    let frames = 4096u32;
    bytes.extend(b"RIFF");
    bytes.extend((36 + frames * 4).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(3u16.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(48000u32.to_le_bytes());
    bytes.extend(192000u32.to_le_bytes());
    bytes.extend(4u16.to_le_bytes());
    bytes.extend(32u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend((frames * 4).to_le_bytes());
    for _ in 0..frames - 1 {
        bytes.extend(0.25f32.to_le_bytes());
    }
    bytes.extend(f32::NAN.to_le_bytes());
    let asset = StreamAsset::prepare(AudioStreamSource::shared(bytes), Default::default()).unwrap();
    let m = OfflineVoiceMixer::new(Default::default()).unwrap();
    let clip = AudioClip::from_pcm(
        vec![0.125; 64],
        rodio::ChannelCount::new(1).unwrap(),
        rodio::SampleRate::new(48000).unwrap(),
        Path::new("failure-isolation"),
        usize::MAX,
    )
    .unwrap();
    m.play(
        &clip,
        SoundId(2),
        VoiceSettings {
            looping: true,
            ..Default::default()
        },
        Default::default(),
    )
    .unwrap();
    let h = m
        .play_stream(
            &asset,
            AudioStreamSettings {
                ring_frames: 1024,
                prefill_frames: 256,
                ..Default::default()
            },
            SoundId(1),
            Default::default(),
            Default::default(),
        )
        .unwrap();
    ready(&h);
    wait(|| {
        if h.is_finished() {
            true
        } else {
            if let Ok(s) = h.stream_stats()
                && s.state == AudioStreamState::Failed
            {
                h.set_paused(true).unwrap();
            }
            render(&m, 256);
            false
        }
    });
    assert_eq!(h.end_reason(), Some(VoiceEnd::SourceFailed));
    assert!(h.last_stream_error().unwrap().contains("nonfinite"));
    assert_eq!(render(&m, 8), vec![0.125; 16]);
    wait(|| m.stats().resident_streams == 0);
}
