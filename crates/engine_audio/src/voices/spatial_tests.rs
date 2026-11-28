use super::*;
use crate::{AudioMixSettings, DistanceRolloff, DuckingSettings, SpatialError};

fn pcm(channels: u16, samples: &[f32]) -> AudioClip {
    AudioClip::from_pcm(
        samples.to_vec(),
        rodio::ChannelCount::new(channels).unwrap(),
        rodio::SampleRate::new(MIX_RATE).unwrap(),
        std::path::Path::new("original-spatial-pcm"),
        usize::MAX,
    )
    .unwrap()
}
fn play(
    m: &OfflineVoiceMixer,
    c: &AudioClip,
    bus: AudioBus,
    spatial: Option<SpatialSettings>,
) -> VoiceHandle {
    m.play(
        c,
        SoundId(bus as u64),
        VoiceSettings {
            bus,
            spatial,
            looping: true,
            ..Default::default()
        },
        Default::default(),
    )
    .unwrap()
}
fn render(m: &OfflineVoiceMixer, frames: usize) -> Vec<f32> {
    let mut data = vec![0.; frames * 2];
    m.render(&mut data).unwrap();
    data
}
fn near(a: f32, b: f32) {
    assert!((a - b).abs() < 1e-6, "{a} != {b}");
}

#[test]
fn all_buses_route_independently_and_master_applies_once() {
    let clip = pcm(1, &[0.25; 16]);
    for bus in [
        AudioBus::Music,
        AudioBus::Sfx,
        AudioBus::Ambient,
        AudioBus::Ui,
        AudioBus::Voice,
    ] {
        let m = OfflineVoiceMixer::new(Default::default()).unwrap();
        let settings = AudioMixSettings::default()
            .with_level(AudioBus::Master, 0.5)
            .unwrap()
            .with_level(bus, 0.4)
            .unwrap();
        m.set_mix(settings).unwrap();
        let h = play(&m, &clip, bus, None);
        for sample in render(&m, 16) {
            near(sample, 0.05);
        }
        m.set_mix(settings.with_level(bus, 0.).unwrap()).unwrap();
        assert_eq!(render(&m, 16), vec![0.; 32]);
        h.set_bus(AudioBus::Ui).unwrap();
        m.set_mix(Default::default()).unwrap();
        assert_eq!(render(&m, 1), vec![0.25; 2]);
        assert!(matches!(h.set_bus(AudioBus::Master), Err(VoiceError::Bus)));
    }
}

#[test]
fn actual_pcm_tracks_crossing_rotation_equal_power_and_declared_distance_curves() {
    let clip = pcm(1, &[0.25; 16]);
    let m = OfflineVoiceMixer::new(Default::default()).unwrap();
    let mut s = SpatialSettings {
        position: [-1., 0., 0.],
        min_distance: 1.,
        max_distance: 11.,
        ..Default::default()
    };
    let h = play(&m, &clip, AudioBus::Sfx, Some(s));
    assert_eq!(render(&m, 2), vec![0.25, 0., 0.25, 0.]);
    s.position = [1., 0., 0.];
    h.set_spatial(Some(s)).unwrap();
    assert_eq!(render(&m, 2), vec![0., 0.25, 0., 0.25]);
    m.set_listener(AudioListener {
        forward: [0., 0., 1.],
        ..Default::default()
    })
    .unwrap();
    assert_eq!(render(&m, 1), vec![0.25, 0.]);
    m.set_listener(Default::default()).unwrap();
    s.position = [0., 0., 0.];
    h.set_spatial(Some(s)).unwrap();
    let center = render(&m, 1);
    near(center[0], 0.25 * std::f32::consts::FRAC_1_SQRT_2);
    near(center[0] * center[0] + center[1] * center[1], 0.0625);
    s.position = [0., 0., -6.];
    h.set_spatial(Some(s)).unwrap();
    for v in render(&m, 1) {
        near(v, 0.125 * std::f32::consts::FRAC_1_SQRT_2);
    }
    s.position = [0., 0., -2.];
    s.max_distance = 4.;
    s.rolloff = DistanceRolloff::InverseSquare;
    h.set_spatial(Some(s)).unwrap();
    for v in render(&m, 1) {
        near(v, 0.05 * std::f32::consts::FRAC_1_SQRT_2);
    }
    s.position = [0., 0., -4.];
    h.set_spatial(Some(s)).unwrap();
    assert_eq!(render(&m, 1), vec![0.; 2]);
    h.set_spatial(None).unwrap();
    assert_eq!(render(&m, 1), vec![0.25; 2]);
    m.shutdown();
    assert_eq!(m.stats().resident_sources, 0);
}

#[test]
fn stereo_spatial_sources_downmix_coherently_and_invalid_updates_preserve_state() {
    assert!(
        AudioMixSettings {
            music: f32::NAN,
            ..Default::default()
        }
        .with_level(AudioBus::Master, 0.5)
        .is_err()
    );
    let clip = pcm(2, &[0.25, 0.75]);
    let m = OfflineVoiceMixer::new(Default::default()).unwrap();
    let h = play(&m, &clip, AudioBus::Ambient, None);
    assert_eq!(render(&m, 1), vec![0.25, 0.75]);
    let s = SpatialSettings {
        position: [-1., 0., 0.],
        ..Default::default()
    };
    h.set_spatial(Some(s)).unwrap();
    assert_eq!(render(&m, 1), vec![0.5, 0.]);
    for bad in [
        SpatialSettings {
            position: [f32::NAN, 0., 0.],
            ..s
        },
        SpatialSettings {
            min_distance: 0.,
            ..s
        },
        SpatialSettings {
            max_distance: 1.,
            ..s
        },
    ] {
        assert!(h.set_spatial(Some(bad)).is_err());
        assert_eq!(h.spatial().unwrap(), Some(s));
    }
    for listener in [
        AudioListener {
            forward: [0.; 3],
            ..Default::default()
        },
        AudioListener {
            forward: [0., 1., 0.],
            ..Default::default()
        },
        AudioListener {
            position: [f32::INFINITY; 3],
            ..Default::default()
        },
    ] {
        assert!(m.set_listener(listener).is_err());
        assert_eq!(m.mix_stats().listener, AudioListener::default());
    }
    assert!(matches!(
        SpatialSettings {
            position: [1e6 + 1., 0., 0.],
            ..s
        }
        .validate(),
        Err(SpatialError::Position)
    ));
    assert!(
        m.set_mix(AudioMixSettings {
            master: f32::NAN,
            ..Default::default()
        })
        .is_err()
    );
    assert_eq!(m.mix_stats().settings, AudioMixSettings::default());
    assert!(
        m.set_mix(AudioMixSettings {
            ducking: DuckingSettings {
                release: Duration::MAX,
                ..Default::default()
            },
            ..Default::default()
        })
        .is_err()
    );
    assert!(
        m.set_mix(AudioMixSettings {
            ducking: DuckingSettings {
                music_gain: -1.,
                ..Default::default()
            },
            ..Default::default()
        })
        .is_err()
    );
    let mut invalid = VoiceSettings {
        bus: AudioBus::Master,
        ..Default::default()
    };
    assert!(invalid.validate().is_err());
    invalid.bus = AudioBus::Sfx;
    invalid.spatial = Some(SpatialSettings {
        min_distance: -1.,
        ..s
    });
    assert!(invalid.validate().is_err());
}

#[test]
fn music_duck_attack_release_and_pause_have_independent_expected_pcm() {
    let music = pcm(2, &[0.5, 0.]);
    let voice = pcm(2, &[0., 0.25]);
    let m = OfflineVoiceMixer::new(Default::default()).unwrap();
    let time = Duration::from_nanos(83333);
    let settings = AudioMixSettings {
        ducking: DuckingSettings {
            music_gain: 0.25,
            attack: time,
            release: time,
            ..Default::default()
        },
        ..Default::default()
    };
    m.set_mix(settings).unwrap();
    play(&m, &music, AudioBus::Music, None);
    let h = play(&m, &voice, AudioBus::Voice, None);
    let data = render(&m, 5);
    for (i, want) in [0.5, 0.40625, 0.3125, 0.21875, 0.125]
        .into_iter()
        .enumerate()
    {
        near(data[i * 2], want);
        near(data[i * 2 + 1], 0.25);
    }
    h.set_paused(true).unwrap();
    let data = render(&m, 5);
    for (i, want) in [0.125, 0.21875, 0.3125, 0.40625, 0.5]
        .into_iter()
        .enumerate()
    {
        near(data[i * 2], want);
        assert_eq!(data[i * 2 + 1], 0.);
    }
    h.set_paused(false).unwrap();
    h.set_gain(0.).unwrap();
    assert_eq!(render(&m, 4), vec![0.5, 0., 0.5, 0., 0.5, 0., 0.5, 0.]);
    h.set_gain(1.).unwrap();
    h.set_spatial(Some(SpatialSettings {
        position: [0., 0., 100.],
        ..Default::default()
    }))
    .unwrap();
    for frame in render(&m, 4).as_chunks::<2>().0 {
        assert_eq!(*frame, [0.5, 0.]);
    }
    h.set_spatial(None).unwrap();
    render(&m, 1);
    m.set_mix(AudioMixSettings {
        ducking: DuckingSettings {
            attack: Duration::ZERO,
            ..settings.ducking
        },
        ..settings
    })
    .unwrap();
    near(render(&m, 1)[0], 0.125);
}

#[test]
fn silent_clock_and_pcm_agree_across_duck_voice_completion_and_fades() {
    let music = pcm(1, &[0.125; 4]);
    let voice = pcm(1, &[0.25; 7]);
    for stop in [None, Some(Duration::from_nanos(83333))] {
        let real = OfflineVoiceMixer::new(Default::default()).unwrap();
        let null = OfflineVoiceMixer::new(Default::default()).unwrap();
        let settings = AudioMixSettings {
            ducking: DuckingSettings {
                music_gain: 0.25,
                attack: Duration::from_nanos(83333),
                release: Duration::from_nanos(83333),
                ..Default::default()
            },
            ..Default::default()
        };
        for m in [&real, &null] {
            m.set_mix(settings).unwrap();
            play(m, &music, AudioBus::Music, None);
            let h = m
                .play(
                    &voice,
                    SoundId(100),
                    VoiceSettings {
                        bus: AudioBus::Voice,
                        ..Default::default()
                    },
                    Default::default(),
                )
                .unwrap();
            if let Some(d) = stop {
                h.stop(d).unwrap();
            }
        }
        render(&real, 9);
        null.advance_silent(9).unwrap();
        near(
            real.mix_stats().music_duck_gain,
            null.mix_stats().music_duck_gain,
        );
        assert_eq!(render(&real, 8), render(&null, 8));
        assert_eq!(real.stats().clock_frames, null.stats().clock_frames);
    }
}

#[test]
fn concurrent_spatial_edits_never_render_a_torn_pose_or_retain_source_data() {
    let clip = pcm(1, &[0.25; 8]);
    let weak = Arc::downgrade(&clip.buffer.data);
    let m = OfflineVoiceMixer::new(Default::default()).unwrap();
    let h = play(
        &m,
        &clip,
        AudioBus::Sfx,
        Some(SpatialSettings {
            position: [-1., 0., 0.],
            ..Default::default()
        }),
    );
    let editor = h.clone();
    let worker = std::thread::spawn(move || {
        for i in 0..10000 {
            editor
                .set_spatial(Some(SpatialSettings {
                    position: [if i % 2 == 0 { -1. } else { 1. }, 0., 0.],
                    ..Default::default()
                }))
                .unwrap();
        }
    });
    for _ in 0..1000 {
        let data = render(&m, 128);
        let expected = if data[0] > 0. { [0.25, 0.] } else { [0., 0.25] };
        assert!(data.as_chunks::<2>().0.iter().all(|f| *f == expected));
    }
    worker.join().unwrap();
    drop(clip);
    assert!(weak.upgrade().is_some());
    m.shutdown();
    assert!(weak.upgrade().is_none());
    assert!(h.set_spatial(None).is_err());
}

#[test]
fn default_spatial_pool_shares_pcm_clips_mix_and_releases_every_retired_source() {
    let clip = pcm(1, &[0.25; 16]);
    let weak = Arc::downgrade(&clip.buffer.data);
    let m = OfflineVoiceMixer::new(Default::default()).unwrap();
    let mut handles = Vec::new();
    for i in 0..65 {
        handles.push(
            m.play(
                &clip,
                SoundId(i),
                VoiceSettings {
                    looping: true,
                    spatial: Some(SpatialSettings {
                        position: [if i % 2 == 0 { -1. } else { 1. }, 0., 0.],
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                Default::default(),
            )
            .unwrap(),
        );
    }
    assert_eq!(handles[0].end_reason(), Some(VoiceEnd::Stolen));
    assert_eq!(m.stats().active, 64);
    {
        let inner = m.mixer.inner.lock().unwrap();
        assert!(
            inner
                .voices
                .iter()
                .flatten()
                .all(|v| Arc::ptr_eq(&v.data, &clip.buffer.data))
        );
    }
    assert_eq!(render(&m, 128), vec![1.; 256]);
    for h in &handles {
        let _ = h.stop(Duration::ZERO);
    }
    assert_eq!(render(&m, 1), vec![0.; 2]);
    drop(clip);
    assert_eq!(m.stats().cancelled, 65);
    assert_eq!(m.stats().resident_sources, 0);
    assert_eq!(m.stats().source_bytes_upper_bound, 0);
    assert!(weak.upgrade().is_none());
}
