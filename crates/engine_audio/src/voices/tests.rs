use super::*;
fn clip(samples: &[f32]) -> AudioClip {
    AudioClip::from_pcm(
        samples.to_vec(),
        rodio::ChannelCount::new(1).unwrap(),
        rodio::SampleRate::new(MIX_RATE).unwrap(),
        std::path::Path::new("original-test-pcm"),
        usize::MAX,
    )
    .unwrap()
}
fn policy() -> SoundPolicy {
    SoundPolicy {
        max_instances: 256,
        ..Default::default()
    }
}
fn render(mixer: &OfflineVoiceMixer, frames: usize) -> Vec<f32> {
    let mut out = vec![0.; frames * 2];
    mixer.render(&mut out).unwrap();
    out
}

#[test]
fn actual_pcm_gain_pitch_pause_loop_and_stop_fade_are_independent_of_handles() {
    let audio = clip(&[0., 0.125, 0.25, 0.375, 0.5, 0.625, 0.75, 0.875]);
    let mixer = OfflineVoiceMixer::new(Default::default()).unwrap();
    let h = mixer
        .play(
            &audio,
            SoundId(1),
            VoiceSettings {
                pitch: 2.,
                gain: 0.5,
                ..Default::default()
            },
            policy(),
        )
        .unwrap();
    assert_eq!(
        render(&mixer, 4),
        vec![0., 0., 0.125, 0.125, 0.25, 0.25, 0.375, 0.375]
    );
    assert_eq!(h.end_reason(), Some(VoiceEnd::Completed));
    assert!(h.set_gain(1.).is_err());
    let h = mixer
        .play(
            &audio,
            SoundId(1),
            VoiceSettings {
                looping: true,
                ..Default::default()
            },
            policy(),
        )
        .unwrap();
    let first = render(&mixer, 8);
    assert_eq!(first, render(&mixer, 8));
    h.set_paused(true).unwrap();
    assert_eq!(render(&mixer, 10), vec![0.; 20]);
    h.set_paused(false).unwrap();
    h.set_pitch(2.).unwrap();
    h.set_gain(0.5).unwrap();
    assert_eq!(
        render(&mixer, 4),
        vec![0., 0., 0.125, 0.125, 0.25, 0.25, 0.375, 0.375]
    );
    h.set_looping(false).unwrap();
    render(&mixer, 4);
    assert!(h.is_finished());
    let constant = clip(&[1.; 32]);
    let fade = mixer
        .play(&constant, SoundId(2), Default::default(), policy())
        .unwrap();
    fade.stop(Duration::from_nanos(83333)).unwrap();
    assert_eq!(
        render(&mixer, 4),
        vec![1., 1., 0.75, 0.75, 0.5, 0.5, 0.25, 0.25]
    );
    assert_eq!(fade.end_reason(), Some(VoiceEnd::Stopped));
    let paused = mixer
        .play(
            &constant,
            SoundId(2),
            VoiceSettings {
                paused: true,
                looping: true,
                ..Default::default()
            },
            policy(),
        )
        .unwrap();
    paused.stop(Duration::from_nanos(83333)).unwrap();
    assert_eq!(render(&mixer, 4), vec![0.; 8]);
    assert_eq!(paused.end_reason(), Some(VoiceEnd::Stopped));
}

#[test]
fn invalid_settings_preserve_playback_and_extreme_finite_pcm_never_emits_nan() {
    let audio = clip(&[0.25; 8]);
    let mixer = OfflineVoiceMixer::new(Default::default()).unwrap();
    let h = mixer
        .play(&audio, SoundId(0), Default::default(), policy())
        .unwrap();
    for bad in [f32::NAN, f32::INFINITY, -1., 4.1] {
        assert!(h.set_gain(bad).is_err());
    }
    for bad in [f32::NAN, f32::INFINITY, 0., 0.24, 4.1] {
        assert!(h.set_pitch(bad).is_err());
    }
    assert!(h.stop(Duration::from_secs(61)).is_err());
    assert_eq!(render(&mixer, 1), vec![0.25; 2]);
    h.stop(Duration::ZERO).unwrap();
    render(&mixer, 1);
    let extremes = clip(&[f32::MAX, -f32::MAX, f32::MAX, -f32::MAX]);
    mixer
        .play(
            &extremes,
            SoundId(1),
            VoiceSettings {
                gain: 4.,
                pitch: 0.5,
                ..Default::default()
            },
            policy(),
        )
        .unwrap();
    assert!(
        render(&mixer, 16)
            .iter()
            .all(|v| v.is_finite() && v.abs() <= 1.)
    );
    assert!(mixer.render(&mut [0.; 3]).is_err());
    let paused = mixer
        .play(
            &audio,
            SoundId(2),
            VoiceSettings {
                paused: true,
                looping: true,
                ..Default::default()
            },
            policy(),
        )
        .unwrap();
    mixer.advance_silent(u64::MAX).unwrap();
    assert!(!paused.is_finished());
}

#[test]
fn voice_cap_steals_lowest_priority_then_oldest_without_stale_slot_control() {
    let audio = clip(&[0.1; 16]);
    let mixer = OfflineVoiceMixer::new(VoiceLimits {
        max_voices: 2,
        ..Default::default()
    })
    .unwrap();
    let a = mixer
        .play(
            &audio,
            SoundId(1),
            VoiceSettings {
                looping: true,
                priority: 0,
                ..Default::default()
            },
            policy(),
        )
        .unwrap();
    let b = mixer
        .play(
            &audio,
            SoundId(2),
            VoiceSettings {
                looping: true,
                priority: 1,
                ..Default::default()
            },
            policy(),
        )
        .unwrap();
    assert!(matches!(
        mixer.play(
            &audio,
            SoundId(3),
            VoiceSettings {
                priority: -1,
                ..Default::default()
            },
            policy()
        ),
        Err(VoiceError::Priority)
    ));
    let c = mixer
        .play(
            &audio,
            SoundId(3),
            VoiceSettings {
                looping: true,
                ..Default::default()
            },
            policy(),
        )
        .unwrap();
    assert_eq!(a.end_reason(), Some(VoiceEnd::Stolen));
    assert!(!b.is_finished() && !c.is_finished());
    assert!(a.stop(Duration::ZERO).is_err());
    assert!(a.set_gain(0.).is_err());
    assert_eq!(render(&mixer, 2), vec![0.2; 4]);
    let d = mixer
        .play(
            &audio,
            SoundId(4),
            VoiceSettings {
                looping: true,
                priority: 1,
                ..Default::default()
            },
            policy(),
        )
        .unwrap();
    assert_eq!(c.end_reason(), Some(VoiceEnd::Stolen));
    assert!(!b.is_finished() && !d.is_finished());
    let e = mixer
        .play(
            &audio,
            SoundId(5),
            VoiceSettings {
                looping: true,
                priority: 1,
                ..Default::default()
            },
            policy(),
        )
        .unwrap();
    assert_eq!(b.end_reason(), Some(VoiceEnd::Stolen));
    assert!(!e.is_finished() && !d.is_finished());
    assert_eq!(mixer.stats().active, 2);
    assert_eq!(mixer.stats().stolen, 3);
}

#[test]
fn cooldown_instance_history_and_memory_admission_reject_without_stealing_valid_audio() {
    let audio = clip(&[0.125; 32]);
    let mixer = OfflineVoiceMixer::new(VoiceLimits {
        max_voices: 2,
        max_groups: 2,
        ..Default::default()
    })
    .unwrap();
    let limited = SoundPolicy {
        max_instances: 1,
        cooldown: Duration::from_millis(10),
    };
    let h = mixer
        .play(
            &audio,
            SoundId(1),
            VoiceSettings {
                looping: true,
                ..Default::default()
            },
            limited,
        )
        .unwrap();
    assert!(matches!(
        mixer.play(&audio, SoundId(1), Default::default(), limited),
        Err(VoiceError::Cooldown)
    ));
    render(&mixer, 480);
    assert!(matches!(
        mixer.play(&audio, SoundId(1), Default::default(), limited),
        Err(VoiceError::Instances)
    ));
    mixer
        .play(
            &audio,
            SoundId(2),
            VoiceSettings {
                looping: true,
                ..Default::default()
            },
            policy(),
        )
        .unwrap();
    assert!(matches!(
        mixer.play(&audio, SoundId(3), Default::default(), policy()),
        Err(VoiceError::Groups)
    ));
    assert!(!h.is_finished());
    h.stop(Duration::ZERO).unwrap();
    render(&mixer, 1);
    assert!(
        mixer
            .play(&audio, SoundId(3), Default::default(), policy())
            .is_ok()
    );
    let small = OfflineVoiceMixer::new(VoiceLimits {
        max_source_bytes: 1,
        ..Default::default()
    })
    .unwrap();
    assert!(matches!(
        small.play(&audio, SoundId(1), Default::default(), policy()),
        Err(VoiceError::Memory)
    ));
    assert_eq!(small.stats().active, 0);
}

#[test]
fn null_clock_advance_matches_rendered_voice_lifetime_for_pitch_pause_and_fade() {
    for settings in [
        VoiceSettings::default(),
        VoiceSettings {
            pitch: 2.,
            ..Default::default()
        },
        VoiceSettings {
            pitch: 0.5,
            ..Default::default()
        },
        VoiceSettings {
            paused: true,
            ..Default::default()
        },
        VoiceSettings {
            looping: true,
            ..Default::default()
        },
    ] {
        let audio = clip(&[0.25; 32]);
        let real = OfflineVoiceMixer::new(Default::default()).unwrap();
        let null = OfflineVoiceMixer::new(Default::default()).unwrap();
        let a = real.play(&audio, SoundId(1), settings, policy()).unwrap();
        let b = null.play(&audio, SoundId(1), settings, policy()).unwrap();
        render(&real, 17);
        null.advance_silent(17).unwrap();
        assert_eq!(a.end_reason(), b.end_reason());
        if !a.is_finished() {
            a.stop(Duration::from_millis(1)).unwrap();
            b.stop(Duration::from_millis(1)).unwrap();
        }
        render(&real, 48);
        null.advance_silent(48).unwrap();
        assert_eq!(a.end_reason(), b.end_reason());
        assert_eq!(real.stats().clock_frames, null.stats().clock_frames);
        assert_eq!(real.stats().resident_sources, 0);
        assert_eq!(null.stats().resident_sources, 0);
    }
}

#[test]
fn repeated_play_stop_spam_has_bounded_sources_and_releases_shared_pcm() {
    let audio = clip(&[0.125; 64]);
    let weak = Arc::downgrade(&audio.buffer.data);
    let limits = VoiceLimits {
        max_voices: 8,
        max_groups: 16,
        max_source_bytes: 1024 * 1024,
    };
    let mixer = OfflineVoiceMixer::new(limits).unwrap();
    for i in 0..10000 {
        let h = mixer
            .play(
                &audio,
                SoundId(i % 16),
                VoiceSettings {
                    looping: true,
                    ..Default::default()
                },
                policy(),
            )
            .unwrap();
        if i % 3 == 0 {
            h.stop(Duration::ZERO).unwrap();
        }
        if i % 7 == 0 {
            render(&mixer, 4);
        }
        let stats = mixer.stats();
        assert!(
            stats.active <= 8
                && stats.resident_sources <= 16
                && stats.source_bytes_upper_bound <= limits.max_source_bytes
        );
    }
    drop(audio);
    assert!(weak.upgrade().is_some());
    mixer.shutdown();
    assert!(weak.upgrade().is_none());
    assert_eq!(mixer.stats().active, 0);
    assert_eq!(mixer.stats().resident_sources, 0);
    assert_eq!(mixer.stats().source_bytes_upper_bound, 0);
}
