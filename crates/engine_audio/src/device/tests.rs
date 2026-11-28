use super::*;
use rodio::{
    ChannelCount, SampleRate,
    mixer::{MixerSource, mixer},
};
use std::sync::{atomic::AtomicU8, mpsc};

struct FakeDevice {
    input: Mixer,
    source: Arc<Mutex<Option<MixerSource>>>,
    route: Arc<AtomicU8>,
    drops: Arc<AtomicUsize>,
}
impl OutputDevice for FakeDevice {
    fn mixer(&self) -> Mixer {
        self.input.clone()
    }
    fn info(&self) -> AudioOutputInfo {
        AudioOutputInfo {
            channels: 2,
            sample_rate: 48000,
        }
    }
    fn selection_changed(&mut self) -> Result<bool, AudioError> {
        match self.route.swap(0, Ordering::AcqRel) {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(AudioError::Output("synthetic route query failed".into())),
        }
    }
}
impl Drop for FakeDevice {
    fn drop(&mut self) {
        let source = self.source.lock().unwrap().take();
        drop(source);
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}
fn fake(route: Arc<AtomicU8>, drops: Arc<AtomicUsize>) -> FakeDevice {
    let (input, source) = mixer(
        ChannelCount::new(2).unwrap(),
        SampleRate::new(48000).unwrap(),
    );
    FakeDevice {
        input,
        source: Arc::new(Mutex::new(Some(source))),
        route,
        drops,
    }
}
fn error() -> AudioError {
    AudioError::Output("synthetic output unavailable".into())
}
fn until(mut test: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !test() {
        assert!(
            Instant::now() < deadline,
            "audio service test transition timed out"
        );
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn settings_and_disabled_output_never_start_device_work() {
    let invalid_streams = AudioOutputSettings {
        stream_limits: StreamLimits {
            max_streams: 0,
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(matches!(
        invalid_streams.validate(),
        Err(AudioOutputSettingsError::Streams(_))
    ));
    assert!(
        AudioOutput::spawn::<FakeDevice, _>(invalid_streams, |_, _, _| panic!(
            "invalid stream limits opened a device"
        ))
        .is_err()
    );
    let invalid = AudioOutputSettings {
        mix: AudioMixSettings {
            master: f32::NAN,
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(matches!(
        invalid.validate(),
        Err(AudioOutputSettingsError::Mix(_))
    ));
    assert!(
        AudioOutput::spawn::<FakeDevice, _>(invalid, |_, _, _| panic!(
            "invalid mix opened a device"
        ))
        .is_err()
    );
    let configured = AudioOutput::spawn::<FakeDevice, _>(
        AudioOutputSettings {
            policy: AudioOutputPolicy::Disabled,
            mix: AudioMixSettings {
                music: 0.3,
                ..Default::default()
            },
            ..Default::default()
        },
        |_, _, _| panic!("disabled mix opened a device"),
    )
    .unwrap();
    assert_eq!(configured.mix_stats().settings.music, 0.3);
    assert!(
        AudioOutputSettings {
            voice_limits: VoiceLimits {
                max_voices: 0,
                ..Default::default()
            },
            ..Default::default()
        }
        .validate()
        .is_err()
    );
    for interval in [
        Duration::ZERO,
        Duration::from_millis(99),
        Duration::from_secs(61),
        Duration::MAX,
    ] {
        assert!(
            AudioOutputSettings {
                retry_interval: interval,
                ..Default::default()
            }
            .validate()
            .is_err()
        );
    }
    for interval in [Duration::from_millis(100), Duration::from_secs(60)] {
        assert!(
            AudioOutputSettings {
                retry_interval: interval,
                ..Default::default()
            }
            .validate()
            .is_ok()
        );
    }
    let mut disabled = AudioOutput::spawn::<FakeDevice, _>(
        AudioOutputSettings {
            policy: AudioOutputPolicy::Disabled,
            ..Default::default()
        },
        |_, _, _| panic!("Disabled must not open any device"),
    )
    .unwrap();
    assert!(disabled.worker.is_none());
    assert_eq!(disabled.device_stats(), AudioDeviceStats::default());
    let clip = AudioClip::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/audio/footstep.wav"),
    )
    .unwrap();
    assert!(matches!(
        disabled.play_voice(&clip, SoundId(0), Default::default(), Default::default()),
        Err(VoiceError::Unavailable)
    ));
    disabled.shutdown();
    disabled.shutdown();
}

#[test]
fn controlled_service_null_clocks_continue_during_a_blocked_open_and_cancel_on_recovery() {
    let (gate_tx, gate_rx) = mpsc::channel();
    let route = Arc::new(AtomicU8::new(0));
    let drops = Arc::new(AtomicUsize::new(0));
    let mut service = AudioOutput::spawn(AudioOutputSettings::default(), move |_, _, _| {
        gate_rx
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| error())?;
        Ok(fake(route.clone(), drops.clone()))
    })
    .unwrap();
    let clip = AudioClip::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/audio/footstep.wav"),
    )
    .unwrap();
    let h = service
        .play_voice(&clip, SoundId(1), Default::default(), Default::default())
        .unwrap();
    until(|| {
        service.maintain_voices();
        h.is_finished()
    });
    assert_eq!(h.end_reason(), Some(crate::VoiceEnd::Completed));
    assert_eq!(service.voice_stats().mixed_source_samples, 0);
    assert_eq!(service.voice_stats().resident_sources, 0);
    let paused = service
        .play_voice(
            &clip,
            SoundId(1),
            VoiceSettings {
                paused: true,
                looping: true,
                ..Default::default()
            },
            Default::default(),
        )
        .unwrap();
    paused.stop(Duration::from_millis(10)).unwrap();
    until(|| {
        service.maintain_voices();
        paused.is_finished()
    });
    assert_eq!(paused.end_reason(), Some(crate::VoiceEnd::Stopped));
    let old = service
        .play_voice(
            &clip,
            SoundId(1),
            VoiceSettings {
                looping: true,
                ..Default::default()
            },
            Default::default(),
        )
        .unwrap();
    gate_tx.send(()).unwrap();
    until(|| service.device_stats().state == AudioDeviceState::Active);
    assert_eq!(old.end_reason(), Some(crate::VoiceEnd::DeviceLost));
    service.shutdown();
    assert_eq!(service.voice_stats().resident_sources, 0);
}

#[test]
fn controlled_service_uses_actual_rodio_pcm_and_releases_sources_across_generations() {
    let (tx, rx) = mpsc::channel();
    let route = Arc::new(AtomicU8::new(0));
    let drops = Arc::new(AtomicUsize::new(0));
    let mut service = AudioOutput::spawn(
        AudioOutputSettings {
            policy: AudioOutputPolicy::Required,
            retry_interval: Duration::from_millis(100),
            ..Default::default()
        },
        move |_, signal, wake| {
            let device = fake(route.clone(), drops.clone());
            tx.send((device.source.clone(), signal, wake)).unwrap();
            Ok(device)
        },
    )
    .unwrap();
    let (source, failed, wake) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let clip = AudioClip::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/audio/footstep.wav"),
    )
    .unwrap();
    let h = service
        .play_voice(
            &clip,
            SoundId(1),
            VoiceSettings {
                gain: 0.5,
                pitch: 2.,
                ..Default::default()
            },
            Default::default(),
        )
        .unwrap();
    let mut expected = vec![0.; 12000];
    let offline = crate::OfflineVoiceMixer::new(Default::default()).unwrap();
    offline
        .play(
            &clip,
            SoundId(1),
            VoiceSettings {
                gain: 0.5,
                pitch: 2.,
                ..Default::default()
            },
            Default::default(),
        )
        .unwrap();
    offline.render(&mut expected).unwrap();
    let actual = thread::spawn(move || {
        source
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .by_ref()
            .take(12000)
            .collect::<Vec<_>>()
    })
    .join()
    .unwrap();
    assert_eq!(actual, expected);
    assert!(actual.iter().any(|v| *v != 0.));
    assert_eq!(h.end_reason(), Some(crate::VoiceEnd::Completed));
    until(|| service.voice_stats().resident_sources == 0);
    let lost = service
        .play_voice(
            &clip,
            SoundId(1),
            VoiceSettings {
                looping: true,
                ..Default::default()
            },
            Default::default(),
        )
        .unwrap();
    failed.store(true, Ordering::Release);
    wake.notify();
    until(|| service.device_stats().state == AudioDeviceState::Silent);
    assert_eq!(lost.end_reason(), Some(crate::VoiceEnd::DeviceLost));
    let stale = service
        .play_voice(
            &clip,
            SoundId(1),
            VoiceSettings {
                paused: true,
                ..Default::default()
            },
            Default::default(),
        )
        .unwrap();
    let (source, _, _) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    until(|| service.device_stats().successful_opens == 2);
    assert!(stale.is_finished());
    let recovered = service
        .play_voice(
            &clip,
            SoundId(1),
            VoiceSettings {
                looping: true,
                ..Default::default()
            },
            Default::default(),
        )
        .unwrap();
    assert!(lost.set_gain(0.).is_err());
    let fresh = source
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .by_ref()
        .take(512)
        .collect::<Vec<_>>();
    assert!(fresh.iter().any(|v| *v != 0.));
    assert!(!recovered.is_finished());
    service.shutdown();
    assert_eq!(recovered.end_reason(), Some(crate::VoiceEnd::Shutdown));
    assert_eq!(service.voice_stats().resident_sources, 0);
    assert!(service.voice_stats().background_nonzero_source_samples > 0);
}

#[test]
fn optional_retries_are_timed_and_stale_generation_errors_do_not_close_recovery() {
    let route = Arc::new(AtomicU8::new(0));
    let drops = Arc::new(AtomicUsize::new(0));
    let mut attempts = 0;
    let mut signals = Vec::new();
    let mut opener = |signal| {
        attempts += 1;
        signals.push(signal);
        if attempts < 3 {
            Err(error())
        } else {
            Ok(fake(route.clone(), drops.clone()))
        }
    };
    let mut controller = Controller::new(AudioOutputSettings::default());
    controller.start(&mut opener).unwrap();
    assert_eq!(controller.stats.state, AudioDeviceState::Silent);
    for ms in 0..2000 {
        controller.poll(Duration::from_millis(ms), &mut opener);
    }
    assert_eq!(controller.stats.attempted_opens, 1);
    controller.poll(Duration::from_secs(2), &mut opener);
    assert_eq!(controller.stats.failed_opens, 2);
    controller.poll(Duration::from_secs(4), &mut opener);
    assert_eq!(controller.stats.state, AudioDeviceState::Active);
    drop(opener);
    signals[2].store(true, Ordering::Release);
    let mut reopened = None;
    let mut recover = |signal| {
        reopened = Some(signal);
        Ok(fake(route.clone(), drops.clone()))
    };
    controller.poll(Duration::from_secs(5), &mut recover);
    assert_eq!(controller.stats.state, AudioDeviceState::Silent);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
    controller.poll(Duration::from_millis(6999), &mut recover);
    assert_eq!(controller.stats.successful_opens, 1);
    controller.poll(Duration::from_secs(7), &mut recover);
    assert_eq!(controller.stats.successful_opens, 2);
    for old in signals {
        old.store(true, Ordering::Release);
    }
    controller.poll(Duration::from_secs(9), &mut recover);
    assert_eq!(controller.stats.stream_losses, 1);
    assert_eq!(controller.stats.state, AudioDeviceState::Active);
    controller.stop();
    assert_eq!(drops.load(Ordering::Relaxed), 2);
}

#[test]
fn required_first_failure_is_contextual_and_worker_is_joined() {
    let owner = Arc::new(());
    let weak = Arc::downgrade(&owner);
    let calls = Arc::new(AtomicUsize::new(0));
    let count = calls.clone();
    let result = AudioOutput::spawn::<FakeDevice, _>(
        AudioOutputSettings {
            policy: AudioOutputPolicy::Required,
            ..Default::default()
        },
        move |_, _, _| {
            let _ = &owner;
            count.fetch_add(1, Ordering::Relaxed);
            Err(error())
        },
    );
    assert!(
        result
            .err()
            .unwrap()
            .to_string()
            .contains("synthetic output unavailable")
    );
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert!(weak.upgrade().is_none());
}

#[test]
fn route_changes_reopen_and_query_errors_preserve_a_usable_device() {
    let route = Arc::new(AtomicU8::new(0));
    let drops = Arc::new(AtomicUsize::new(0));
    let mut open = |_| Ok(fake(route.clone(), drops.clone()));
    let mut controller = Controller::new(AudioOutputSettings::default());
    controller.start(&mut open).unwrap();
    route.store(2, Ordering::Release);
    controller.poll(Duration::from_secs(2), &mut open);
    assert_eq!(controller.stats.selection_errors, 1);
    assert_eq!(controller.stats.state, AudioDeviceState::Active);
    route.store(1, Ordering::Release);
    controller.poll(Duration::from_secs(4), &mut open);
    assert_eq!(controller.stats.default_route_changes, 1);
    assert_eq!(controller.stats.state, AudioDeviceState::Silent);
    controller.poll(Duration::from_secs(3), &mut open); // Regressing test clocks cannot burst retries.
    assert_eq!(controller.stats.attempted_opens, 1);
    controller.poll(Duration::from_secs(6), &mut open);
    assert_eq!(controller.stats.attempted_opens, 2);
    assert_eq!(controller.stats.stream_losses, 0);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
}

#[test]
fn slow_driver_work_rebases_retry_deadlines_to_completion() {
    let mut controller = Controller::<FakeDevice>::new(AudioOutputSettings::default());
    let mut open = |_| Err(error());
    controller.start(&mut open).unwrap();
    assert!(controller.poll(Duration::from_secs(2), &mut open));
    controller.settle(Duration::from_secs(10));
    controller.poll(Duration::from_millis(11999), &mut open);
    assert_eq!(controller.stats.attempted_opens, 2);
    controller.poll(Duration::from_secs(12), &mut open);
    assert_eq!(controller.stats.attempted_opens, 3);
    controller.error = Some(bounded_error("音".repeat(4096)));
    assert_eq!(controller.error.as_ref().unwrap().chars().count(), 1024);
}

#[test]
fn rejected_attempt_faults_do_not_poison_selected_stream_and_early_faults_are_retained() {
    let wake = Arc::new(Wake::default());
    let controller = Arc::new(AtomicBool::new(false));
    let rejected = AttemptSignal::new(wake.clone());
    let selected = AttemptSignal::new(wake.clone());
    rejected.fail();
    selected.activate(controller.clone());
    rejected.fail();
    assert!(!controller.load(Ordering::Acquire));
    selected.fail();
    assert!(controller.load(Ordering::Acquire));
    let early = AttemptSignal::new(wake);
    let target = Arc::new(AtomicBool::new(false));
    early.fail();
    early.activate(target.clone());
    assert!(target.load(Ordering::Acquire));
}

#[test]
fn device_fault_during_open_is_an_initial_required_failure_and_is_closed() {
    let drops = Arc::new(AtomicUsize::new(0));
    let route = Arc::new(AtomicU8::new(0));
    let mut controller = Controller::new(AudioOutputSettings {
        policy: AudioOutputPolicy::Required,
        ..Default::default()
    });
    let mut open = |signal: Arc<AtomicBool>| {
        signal.store(true, Ordering::Release);
        Ok(fake(route.clone(), drops.clone()))
    };
    let error = controller.start(&mut open).unwrap_err();
    assert!(error.to_string().contains("failed during initialization"));
    assert_eq!(controller.stats.successful_opens, 0);
    assert_eq!(controller.stats.failed_opens, 1);
    assert_eq!(controller.stats.state, AudioDeviceState::Silent);
    assert_eq!(drops.load(Ordering::Relaxed), 1);
}

#[test]
fn optional_open_is_background_and_shutdown_releases_actual_mixer_voices() {
    let (gate_tx, gate_rx) = mpsc::channel();
    let (source_tx, source_rx) = mpsc::channel();
    let route = Arc::new(AtomicU8::new(0));
    let drops = Arc::new(AtomicUsize::new(0));
    let drop_count = drops.clone();
    let mut first = true;
    let mut service = AudioOutput::spawn(AudioOutputSettings::default(), move |_, flag, wake| {
        if first {
            first = false;
            gate_rx
                .recv_timeout(Duration::from_secs(2))
                .map_err(|_| error())?;
        }
        assert_eq!(thread::current().name(), Some("ube-audio-output"));
        let device = fake(route.clone(), drops.clone());
        source_tx.send((device.source.clone(), flag, wake)).unwrap();
        Ok(device)
    })
    .unwrap();
    assert_eq!(service.device_stats().state, AudioDeviceState::Starting);
    gate_tx.send(()).unwrap();
    let (source, _, _) = source_rx.recv_timeout(Duration::from_secs(2)).unwrap();
    until(|| service.device_stats().state == AudioDeviceState::Active);
    let clip = AudioClip::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/audio/footstep.wav"),
    )
    .unwrap();
    let ticket = service.play_tracked(&clip).unwrap();
    let rendered = thread::spawn(move || {
        let mut guard = source.lock().unwrap();
        guard.as_mut().unwrap().take(96000).collect::<Vec<_>>()
    })
    .join()
    .unwrap();
    assert!(rendered.iter().any(|s| s.abs() > 0.));
    assert!(rendered.iter().all(|s| s.is_finite()));
    assert!(ticket.is_finished());
    assert_eq!(service.playback_stats().completed_voices, 1);
    assert!(service.playback_stats().background_nonzero_samples > 0);
    let cancelled = service.play_tracked(&clip).unwrap();
    service.shutdown();
    assert!(cancelled.is_finished());
    assert_eq!(service.playback_stats().cancelled_voices, 1);
    assert_eq!(service.playback_stats().active_voices, 0);
    assert_eq!(service.device_stats().state, AudioDeviceState::Disabled);
    assert_eq!(drop_count.load(Ordering::Relaxed), 1);
}

#[test]
fn service_stream_failure_cancels_then_recovery_keeps_cumulative_progress() {
    let (tx, rx) = mpsc::channel();
    let mut attempt = 0;
    let route = Arc::new(AtomicU8::new(0));
    let drops = Arc::new(AtomicUsize::new(0));
    let mut service = AudioOutput::spawn(
        AudioOutputSettings {
            policy: AudioOutputPolicy::Required,
            retry_interval: Duration::from_millis(100),
            ..Default::default()
        },
        move |_, flag, wake| {
            attempt += 1;
            let device = fake(route.clone(), drops.clone());
            tx.send((attempt, device.source.clone(), flag, wake))
                .unwrap();
            Ok(device)
        },
    )
    .unwrap();
    let (_, _, failed, wake) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let clip = AudioClip::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/audio/footstep.wav"),
    )
    .unwrap();
    let old = service.play_tracked(&clip).unwrap();
    failed.store(true, Ordering::Release);
    wake.notify();
    until(|| service.device_stats().state == AudioDeviceState::Silent);
    assert!(old.is_finished());
    assert!(service.play_tracked(&clip).is_none());
    let (attempt, source, _, _) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(attempt, 2);
    until(|| service.device_stats().successful_opens == 2);
    failed.store(true, Ordering::Release);
    wake.notify();
    let ticket = service.play_tracked(&clip).unwrap();
    source
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .by_ref()
        .take(96000)
        .for_each(drop);
    assert!(ticket.is_finished());
    assert_eq!(service.playback_stats().queued_voices, 2);
    assert_eq!(service.playback_stats().completed_voices, 1);
    assert_eq!(service.playback_stats().cancelled_voices, 1);
    service.shutdown();
    assert_eq!(service.device_stats().stream_losses, 1);
}

#[test]
#[ignore = "explicit CPU/Rodio mixer proof; UBE_AUDIO_CLIP and fresh UBE_AUDIO_OUT required; no hardware"]
fn offline_device_service_pcm_proof() {
    let input =
        std::path::PathBuf::from(std::env::var_os("UBE_AUDIO_CLIP").expect("clip proof input"));
    let out =
        std::path::PathBuf::from(std::env::var_os("UBE_AUDIO_OUT").expect("fresh proof output"));
    std::fs::create_dir(&out).unwrap();
    let clip = AudioClip::load_limited(&input, 16 * 1024 * 1024).unwrap();
    let (tx, rx) = mpsc::channel();
    let route = Arc::new(AtomicU8::new(0));
    let drops = Arc::new(AtomicUsize::new(0));
    let dropped = drops.clone();
    let mut service = AudioOutput::spawn(
        AudioOutputSettings {
            policy: AudioOutputPolicy::Required,
            retry_interval: Duration::from_millis(100),
            ..Default::default()
        },
        move |_, flag, wake| {
            assert_eq!(thread::current().name(), Some("ube-audio-output"));
            let device = fake(route.clone(), drops.clone());
            tx.send((device.source.clone(), flag, wake)).unwrap();
            Ok(device)
        },
    )
    .unwrap();
    let (source, failed, wake) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let max_samples = (clip.duration().as_secs_f64() * 48000.).ceil() as usize * 2 + 256;
    assert!(max_samples <= 2 * 48000 * 60);
    let finished = service.play_tracked(&clip).unwrap();
    let pcm = thread::spawn(move || {
        source
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .by_ref()
            .take(max_samples)
            .collect::<Vec<_>>()
    })
    .join()
    .unwrap();
    assert!(finished.is_finished());
    assert!(pcm.len().is_multiple_of(2));
    assert!(pcm.iter().all(|s| s.is_finite()));
    let peak = pcm.iter().map(|s| s.abs()).fold(0f32, f32::max);
    let energy = pcm.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>();
    assert!(peak > 0. && energy > 0.);
    assert_eq!(
        service.playback_stats().consumed_samples,
        clip.sample_count()
    );
    let cancelled = service.play_tracked(&clip).unwrap();
    failed.store(true, Ordering::Release);
    wake.notify();
    until(|| service.device_stats().state == AudioDeviceState::Silent);
    assert!(cancelled.is_finished());
    assert!(service.play_tracked(&clip).is_none());
    let (source, _, _) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    until(|| service.device_stats().successful_opens == 2);
    let recovered = service.play_tracked(&clip).unwrap();
    let again = thread::spawn(move || {
        source
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .by_ref()
            .take(max_samples)
            .collect::<Vec<_>>()
    })
    .join()
    .unwrap();
    assert!(recovered.is_finished());
    assert_eq!(pcm, again);
    service.shutdown();
    let playback = service.playback_stats();
    let device = service.device_stats();
    assert_eq!(playback.completed_voices, 2);
    assert_eq!(playback.cancelled_voices, 1);
    assert_eq!(playback.active_voices, 0);
    assert_eq!(device.stream_losses, 1);
    assert_eq!(dropped.load(Ordering::Relaxed), 2);
    write_wave(&out, &pcm);
    std::fs::write(out.join("report.json"), serde_json::to_vec_pretty(&serde_json::json!({
        "passed":true,"input":input,"frames":clip.frames(),"input_channels":clip.channels(),
        "input_rate":clip.sample_rate(),"output_rate":48000,"output_channels":2,"mixed_samples":pcm.len(),
        "peak":peak,"energy":energy,"queued":playback.queued_voices,"completed":playback.completed_voices,
        "cancelled":playback.cancelled_voices,"active":playback.active_voices,
        "consumed_samples":playback.consumed_samples,"background_nonzero_samples":playback.background_nonzero_samples,
        "opens":device.successful_opens,"stream_losses":device.stream_losses,"device_drops":dropped.load(Ordering::Relaxed),
        "decoded_clip_samples":clip.sample_count(),"recovered_pcm_identical":true,"service_worker_joined":true,
        "simulated_transport":true,"window_created":false,"output_device_opened":false,
        "physical_device_and_listening_acceptance":"NOT RUN"})).unwrap()).unwrap();
    println!(
        "AUDIO_DEVICE_PCM_PASS frames={} rate={} opens=2 completed=2 cancelled=1 hardware=false",
        clip.frames(),
        clip.sample_rate()
    );
}

fn write_wave(out: &std::path::Path, pcm: &[f32]) {
    let mut wave = Vec::new();
    let bytes = (pcm.len() * 2) as u32;
    wave.extend(b"RIFF");
    wave.extend((36 + bytes).to_le_bytes());
    wave.extend(b"WAVEfmt ");
    wave.extend(16u32.to_le_bytes());
    wave.extend(1u16.to_le_bytes());
    wave.extend(2u16.to_le_bytes());
    wave.extend(48000u32.to_le_bytes());
    wave.extend(192000u32.to_le_bytes());
    wave.extend(4u16.to_le_bytes());
    wave.extend(16u16.to_le_bytes());
    wave.extend(b"data");
    wave.extend(bytes.to_le_bytes());
    // Integer PCM conversion below is explicit; no native audio output is opened.
    let mut samples = Vec::with_capacity(pcm.len() * 2);
    for value in pcm {
        samples.extend(((value.clamp(-1., 1.) * 32767.).round() as i16).to_le_bytes());
    }
    wave.extend(samples);
    std::fs::write(out.join("mixed.wav"), &wave).unwrap();
}

#[test]
#[ignore = "explicit controlled mixer WAV/Ogg PCM proof; fresh UBE_AUDIO_CLIP/OUT; no hardware"]
fn offline_controlled_service_pcm_proof() {
    let input =
        std::path::PathBuf::from(std::env::var_os("UBE_AUDIO_CLIP").expect("clip proof input"));
    let out =
        std::path::PathBuf::from(std::env::var_os("UBE_AUDIO_OUT").expect("fresh proof output"));
    std::fs::create_dir(&out).unwrap();
    let clip = AudioClip::load_limited(&input, 16 * 1024 * 1024).unwrap();
    let (tx, rx) = mpsc::channel();
    let drops = Arc::new(AtomicUsize::new(0));
    let dropped = drops.clone();
    let route = Arc::new(AtomicU8::new(0));
    let mut service = AudioOutput::spawn(
        AudioOutputSettings {
            policy: AudioOutputPolicy::Required,
            retry_interval: Duration::from_millis(100),
            ..Default::default()
        },
        move |_, signal, wake| {
            let device = fake(route.clone(), drops.clone());
            tx.send((device.source.clone(), signal, wake)).unwrap();
            Ok(device)
        },
    )
    .unwrap();
    let count =
        (clip.frames() as f64 * 48000. / f64::from(clip.sample_rate())).ceil() as usize * 2 + 256;
    assert!(count <= 2 * 48000 * 60);
    let spatial = std::env::var("UBE_AUDIO_SPATIAL").as_deref() == Ok("1");
    let mix = if spatial {
        crate::AudioMixSettings {
            master: 0.8,
            ambient: 0.6,
            ..Default::default()
        }
    } else {
        Default::default()
    };
    let listener = if spatial {
        crate::AudioListener {
            forward: [0., 0., 1.],
            ..Default::default()
        }
    } else {
        Default::default()
    };
    service.set_mix(mix).unwrap();
    service.set_listener(listener).unwrap();
    let settings = VoiceSettings {
        gain: 0.5,
        bus: if spatial {
            crate::AudioBus::Ambient
        } else {
            crate::AudioBus::Sfx
        },
        spatial: spatial.then_some(crate::SpatialSettings {
            position: [1., 0., 0.],
            ..Default::default()
        }),
        ..Default::default()
    };
    let pull = |source: Arc<Mutex<Option<MixerSource>>>| {
        thread::spawn(move || {
            source
                .lock()
                .unwrap()
                .as_mut()
                .unwrap()
                .by_ref()
                .take(count)
                .collect::<Vec<_>>()
        })
        .join()
        .unwrap()
    };
    let (source, failed, wake) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let h = service
        .play_voice(&clip, SoundId(1), settings, Default::default())
        .unwrap();
    let pcm = pull(source);
    assert_eq!(h.end_reason(), Some(crate::VoiceEnd::Completed));
    let offline = crate::OfflineVoiceMixer::new(Default::default()).unwrap();
    offline.set_mix(mix).unwrap();
    offline.set_listener(listener).unwrap();
    offline
        .play(&clip, SoundId(1), settings, Default::default())
        .unwrap();
    let mut expected = vec![0.; count];
    offline.render(&mut expected).unwrap();
    assert_eq!(pcm, expected);
    let lost = service
        .play_voice(
            &clip,
            SoundId(1),
            VoiceSettings {
                looping: true,
                ..Default::default()
            },
            Default::default(),
        )
        .unwrap();
    failed.store(true, Ordering::Release);
    wake.notify();
    until(|| service.device_stats().state == AudioDeviceState::Silent);
    assert_eq!(lost.end_reason(), Some(crate::VoiceEnd::DeviceLost));
    let (source, _, _) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    until(|| service.device_stats().successful_opens == 2);
    let h = service
        .play_voice(&clip, SoundId(1), settings, Default::default())
        .unwrap();
    let again = pull(source);
    assert_eq!(h.end_reason(), Some(crate::VoiceEnd::Completed));
    assert_eq!(pcm, again);
    service.shutdown();
    let voices = service.voice_stats();
    let playback = service.playback_stats();
    let device = service.device_stats();
    assert_eq!(
        (
            voices.queued,
            voices.completed,
            voices.cancelled,
            voices.active
        ),
        (3, 2, 1, 0)
    );
    assert_eq!(
        (voices.resident_sources, voices.source_bytes_upper_bound),
        (0, 0)
    );
    assert!(pcm.iter().all(|s| s.is_finite()));
    let peak = pcm.iter().map(|s| s.abs()).fold(0f32, f32::max);
    let energy = pcm.iter().map(|s| f64::from(*s).powi(2)).sum::<f64>();
    assert!(peak > 0. && energy > 0.);
    let left_energy = pcm
        .as_chunks::<2>()
        .0
        .iter()
        .map(|f| f64::from(f[0]).powi(2))
        .sum::<f64>();
    let right_energy = pcm
        .as_chunks::<2>()
        .0
        .iter()
        .map(|f| f64::from(f[1]).powi(2))
        .sum::<f64>();
    if spatial {
        assert!(left_energy > 0.);
        assert_eq!(right_energy, 0.);
    }

    write_wave(&out, &pcm);
    std::fs::write(out.join("report.json"), serde_json::to_vec_pretty(&serde_json::json!({
        "passed":true,"input":input,"frames":clip.frames(),"input_channels":clip.channels(),
        "input_rate":clip.sample_rate(),"output_rate":48000,"output_channels":2,"mixed_samples":pcm.len(),
        "peak":peak,"energy":energy,"queued":playback.queued_voices,"completed":playback.completed_voices,
        "cancelled":playback.cancelled_voices,"active":playback.active_voices,
        "consumed_samples":playback.consumed_samples,"background_nonzero_samples":playback.background_nonzero_samples,
        "opens":device.successful_opens,"stream_losses":device.stream_losses,"device_drops":dropped.load(Ordering::Relaxed),
        "decoded_clip_samples":clip.sample_count(),"recovered_pcm_identical":true,"service_worker_joined":true,
        "simulated_transport":true,"window_created":false,"output_device_opened":false,
        "controlled":true,"spatial":spatial,"left_energy":left_energy,"right_energy":right_energy,"retained_sources":voices.resident_sources,"retained_source_bytes":voices.source_bytes_upper_bound,
        "physical_device_and_listening_acceptance":"NOT RUN"})).unwrap()).unwrap();
    println!(
        "AUDIO_DEVICE_PCM_PASS frames={} rate={} opens=2 completed=2 cancelled=1 hardware=false",
        clip.frames(),
        clip.sample_rate()
    );
}

#[test]
#[ignore = "explicit managed stream/service actual file PCM proof; UBE_STREAM_INPUT/SECONDS/OUT; synthetic transport"]
fn offline_managed_stream_service_pcm_proof() {
    use crate::{
        AudioBus, SpatialSettings, VoiceEnd,
        streaming::{AudioStreamSettings, AudioStreamSource, AudioStreamState, StreamAsset},
    };
    let input = std::path::PathBuf::from(std::env::var_os("UBE_STREAM_INPUT").expect("input"));
    let seconds: u64 = std::env::var("UBE_STREAM_SECONDS")
        .unwrap()
        .parse()
        .unwrap();
    assert!([1, 120].contains(&seconds));
    let out = std::path::PathBuf::from(std::env::var_os("UBE_STREAM_OUT").expect("fresh output"));
    std::fs::create_dir(&out).unwrap();
    let asset = StreamAsset::prepare(AudioStreamSource::file(&input), Default::default()).unwrap();
    assert_eq!(asset.info().sample_rate, 48000);
    assert_eq!(asset.info().total_frames, Some(seconds * 48000));
    let (tx, rx) = mpsc::channel();
    let route = Arc::new(AtomicU8::new(0));
    let drops = Arc::new(AtomicUsize::new(0));
    let dropped = drops.clone();
    let mut service = AudioOutput::spawn(
        AudioOutputSettings {
            policy: AudioOutputPolicy::Required,
            retry_interval: Duration::from_millis(100),
            ..Default::default()
        },
        move |_, signal, wake| {
            let device = fake(route.clone(), drops.clone());
            tx.send((device.source.clone(), signal, wake)).unwrap();
            Ok(device)
        },
    )
    .unwrap();
    service
        .set_mix(crate::AudioMixSettings {
            master: 0.8,
            ambient: 0.6,
            ..Default::default()
        })
        .unwrap();
    service
        .set_listener(crate::AudioListener {
            forward: [0., 0., 1.],
            ..Default::default()
        })
        .unwrap();
    let settings = VoiceSettings {
        gain: 0.5,
        bus: AudioBus::Ambient,
        spatial: Some(SpatialSettings {
            position: [1., 0., 0.],
            ..Default::default()
        }),
        ..Default::default()
    };
    let config = AudioStreamSettings {
        ring_frames: 2048,
        prefill_frames: 512,
        ..Default::default()
    };
    let pull = |source: &Arc<Mutex<Option<MixerSource>>>, h: &VoiceHandle| {
        let mut samples = Vec::new();
        for _ in 0..32 {
            until(|| {
                let s = h.stream_stats().unwrap();
                assert_ne!(s.state, AudioStreamState::Failed);
                s.state == AudioStreamState::Ready && s.buffered_frames >= 512
            });
            samples.extend(source.lock().unwrap().as_mut().unwrap().by_ref().take(256));
        }
        samples
    };
    let (source, failed, wake) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    let h = service
        .play_stream(&asset, config, SoundId(1), settings, Default::default())
        .unwrap();
    let pcm = pull(&source, &h);
    assert_eq!(pcm.len(), 8192);
    assert!(pcm.as_chunks::<2>().0.iter().all(|f| f[1] == 0.));
    assert!(pcm.iter().any(|s| *s != 0.));
    let target = if seconds == 1 {
        Duration::from_millis(500)
    } else {
        Duration::from_secs(100)
    };
    let epoch = h.seek(target).unwrap();
    until(|| {
        let s = h.stream_stats().unwrap();
        s.applied_epoch == epoch && s.state == AudioStreamState::Ready
    });
    let after = pull(&source, &h);
    let start = (target.as_secs_f64() * 48000.) as u64;
    let rms = (after
        .as_chunks::<2>()
        .0
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let expected =
                0.048 * (std::f64::consts::TAU * 440. * (start + i as u64) as f64 / 48000.).sin();
            (f64::from(f[0]) - expected).powi(2)
        })
        .sum::<f64>()
        / 4096.)
        .sqrt();
    assert!(rms < 0.005, "managed seek RMS{rms}");
    let stream_stats = h.stream_stats().unwrap();
    assert!(stream_stats.peak_buffered_frames <= 2048);
    assert_eq!(stream_stats.underflow_frames, 0);
    failed.store(true, Ordering::Release);
    wake.notify();
    until(|| service.device_stats().state == AudioDeviceState::Silent);
    assert_eq!(h.end_reason(), Some(VoiceEnd::DeviceLost));
    until(|| service.voice_stats().resident_streams == 0);
    assert!(h.seek(Duration::ZERO).is_err());
    let (source, _, _) = rx.recv_timeout(Duration::from_secs(2)).unwrap();
    until(|| service.device_stats().successful_opens == 2);
    let fresh = service
        .play_stream(&asset, config, SoundId(1), settings, Default::default())
        .unwrap();
    let recovered = pull(&source, &fresh);
    assert_eq!(pcm, recovered);
    fresh.stop(Duration::ZERO).unwrap();
    source
        .lock()
        .unwrap()
        .as_mut()
        .unwrap()
        .by_ref()
        .take(256)
        .for_each(drop);
    until(|| service.voice_stats().resident_streams == 0);
    assert_eq!(fresh.end_reason(), Some(VoiceEnd::Stopped));
    let voices = service.voice_stats();
    assert_eq!((voices.queued, voices.cancelled, voices.active), (2, 2, 0));
    assert_eq!(voices.stream_reserved_bytes, 0);
    assert_eq!(voices.stream_cleanup_failures, 0);
    service.shutdown();
    assert_eq!(dropped.load(Ordering::Relaxed), 2);
    write_wave(&out, &pcm);
    std::fs::write(
        out.join("prefix.wav"),
        std::fs::read(out.join("mixed.wav")).unwrap(),
    )
    .unwrap();
    let peak = pcm.iter().map(|s| s.abs()).fold(0f32, f32::max);
    std::fs::write(out.join("report.json"),serde_json::to_vec_pretty(&serde_json::json!({
        "passed":true,"seconds":seconds,"sample_rate":asset.info().sample_rate,"input_channels":asset.info().channels,
        "ring_capacity_frames":stream_stats.ring_capacity_frames,"ring_capacity_bytes":stream_stats.ring_capacity_bytes,"peak_buffered_frames":stream_stats.peak_buffered_frames,
        "resident_input_bytes":stream_stats.shared_input_bytes,"reader_memory_untracked":stream_stats.reader_memory_untracked,"io_buffer_bytes":stream_stats.io_buffer_bytes,
        "codec_working_reservation":stream_stats.codec_working_reservation,"peak_decoded_packet_bytes":stream_stats.peak_decoded_packet_bytes,
        "underflow_frames":stream_stats.underflow_frames,"prefix_frames":4096,"seek_waveform_rms":rms,"peak":peak,
        "queued":voices.queued,"cancelled":voices.cancelled,"active":voices.active,"resident_streams":voices.resident_streams,"stream_reserved_bytes":voices.stream_reserved_bytes,
        "worker_joined":true,"recovery_pcm_identical":true,"managed_mixer_and_device_service":true,"scoped_game_binding":"NOT YET IMPLEMENTED",
        "window_created":false,"output_device_opened":false,"physical_and_listening_acceptance":"NOT RUN"
    })).unwrap()).unwrap();
    println!(
        "MANAGED_STREAM_SERVICE_PASS seconds={seconds} peak={peak} seek_rms={rms} recovery_identical=true workers_joined=true hardware=false"
    );
}

#[cfg(target_os = "windows")]
mod measurement;
