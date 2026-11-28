//! Explicit real-paced measurement; no output device/window, no universal timing claim.
use super::*;
include!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../engine_audio/src/test_alloc.rs"
));
fn memory() -> (usize, usize) {
    use windows_sys::Win32::System::{
        ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        },
        Threading::GetCurrentProcess,
    };
    let mut m = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // Own-process pseudo handle and correctly-sized repr(C) buffer, no access changes.
    assert_ne!(
        unsafe {
            GetProcessMemoryInfo(
                GetCurrentProcess(),
                &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS,
                m.cb,
            )
        },
        0
    );
    (m.PrivateUsage, m.WorkingSetSize)
}

#[test]
#[ignore = "explicit real-paced 64-voice/4-stream allocation/resource/timing proof; UBE_AUDIO_MEASURE_INPUT/OUT"]
fn integrated_audio_owner_resource_measurement() {
    let input = PathBuf::from(std::env::var_os("UBE_AUDIO_MEASURE_INPUT").unwrap());
    let out = PathBuf::from(std::env::var_os("UBE_AUDIO_MEASURE_OUT").unwrap());
    fs::create_dir(&out).unwrap();
    let initial = memory();
    let source = out.join("assets");
    fs::create_dir_all(source.join("audio")).unwrap();
    fs::copy(&input, source.join("audio/clip.wav")).unwrap();
    fs::write(
        source.join("audio/clip.wav.meta"),
        serde_json::to_vec(&meta()).unwrap(),
    )
    .unwrap();
    let clip = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/audio/footstep.wav");
    fs::copy(clip, source.join("audio/pulse.wav")).unwrap();
    fs::write(
        source.join("audio/pulse.wav.meta"),
        serde_json::to_vec(&meta()).unwrap(),
    )
    .unwrap();
    let mut s = server(&source);
    let mut config = AppConfig::new("audio resource measurement")
        .without_audio()
        .with_sound_effect("pulse", "audio/pulse.wav")
        .with_sound_policy(
            "pulse",
            SoundPolicy {
                max_instances: 64,
                ..Default::default()
            },
        );
    for i in 0..4 {
        config = config
            .with_streaming_sound(format!("stream{i}"), "audio/clip.wav")
            .with_sound_policy(
                format!("stream{i}"),
                SoundPolicy {
                    max_instances: 4,
                    ..Default::default()
                },
            );
    }
    let mut audio = RuntimeAudio::new(&config, &mut s).unwrap();
    finish(&mut s);
    let source_frames = s
        .with_ready(&audio.streams["stream0"].0, |a| {
            a.info().total_frames.unwrap()
        })
        .unwrap();
    assert!(source_frames >= 10 * 48000);
    assert_eq!(audio.stats(&s, &None).ready_bindings, 5);
    let mix = OfflineVoiceMixer::new(Default::default()).unwrap();
    let mut voices = Vec::new();
    let mut scene = crate::Scene::new();
    for i in 0..4 {
        let entity =
            scene.spawn(crate::Transform::default().with_translation([i as f32 - 1.5, 1., 0.]));
        let sound = crate::SoundRequest {
            request_id: i,
            sound: format!("stream{i}"),
            settings: VoiceSettings {
                looping: true,
                priority: 10,
                gain: 0.05,
                bus: engine_audio::AudioBus::Ambient,
                spatial: Some(SpatialSettings {
                    min_distance: 1.,
                    max_distance: 16.,
                    ..Default::default()
                }),
                ..Default::default()
            },
        };
        voices.push(
            audio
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
                .unwrap(),
        );
    }
    for _ in 0..60 {
        voices.push(
            audio
                .request_on(
                    "pulse",
                    VoiceSettings {
                        looping: true,
                        gain: 0.005,
                        ..Default::default()
                    },
                    &s,
                    Some(&mix),
                )
                .unwrap(),
        );
    }
    for h in &voices[..4] {
        wait(|| {
            let v = h.stream_stats().unwrap();
            v.state == AudioStreamState::Ready && v.buffered_frames >= 4096
        });
    }
    let mut block = [0.; 256];
    for _ in 0..16 {
        mix.render(&mut block).unwrap();
    }
    for h in &voices[..4] {
        wait(|| h.stream_stats().unwrap().buffered_frames >= 4096);
    }
    assert_eq!(mix.stats().active, 64);
    assert_eq!(mix.stats().resident_streams, 4);
    let reserved = mix.stats().stream_reserved_bytes;
    let asset_bytes = s.stats().cpu_bytes;
    let mut times = Vec::with_capacity(3750);
    let mut memories = Vec::with_capacity(12);
    let mut counts = Counts::default();
    let mut finite = true;
    let mut energy = 0f64;
    let mut late_starts = 0u64;
    let mut control_changes = 0;
    let start = Instant::now();
    let period = Duration::from_nanos(128_000_000_000 / 48000);
    let mut next = start;
    for frame in 0..3750 {
        if frame % 375 == 0 {
            let phase = frame as f32 / 375.;
            mix.set_listener(engine_audio::AudioListener {
                position: [phase.sin(), 0., 0.],
                ..Default::default()
            })
            .unwrap();
            for (i, entity) in scene.entities().into_iter().enumerate() {
                scene
                    .try_set_local_transform(
                        entity,
                        crate::Transform::default().with_translation([
                            (phase + i as f32).sin() * 3.,
                            1.,
                            (phase + i as f32).cos() * 3.,
                        ]),
                    )
                    .unwrap();
            }
            audio.update_emitters(&scene);
            memories.push((frame, memory()));
            control_changes += 1;
        }
        let now = Instant::now();
        if now > next + period {
            late_starts += 1;
        }
        let tick = Instant::now();
        let (_, c) = tracked(|| mix.render(&mut block).unwrap());
        times.push(tick.elapsed().as_nanos() as u64);
        counts.allocations += c.allocations;
        counts.bytes += c.bytes;
        counts.reallocations += c.reallocations;
        counts.deallocations += c.deallocations;
        for value in block {
            finite &= value.is_finite();
            energy += f64::from(value).powi(2);
        }
        next += period;
        let remaining = next.saturating_duration_since(Instant::now());
        if !remaining.is_zero() {
            std::thread::sleep(remaining);
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    times.sort_unstable();
    let percentile = |p: usize| times[(times.len() - 1) * p / 100];
    let underflows: u64 = voices[..4]
        .iter()
        .map(|h| h.stream_stats().unwrap().underflow_frames)
        .sum();
    let peak_queues: Vec<_> = voices[..4]
        .iter()
        .map(|h| {
            let st = h.stream_stats().unwrap();
            assert!(st.peak_buffered_frames <= st.ring_capacity_frames);
            (
                st.peak_buffered_frames,
                st.ring_capacity_frames,
                st.ring_capacity_bytes,
            )
        })
        .collect();
    let consumed_frames: Vec<_> = voices[..4]
        .iter()
        .map(|h| h.stream_stats().unwrap().consumed_frames)
        .collect();
    assert!(consumed_frames.iter().all(|n| *n >= 480000));
    for h in &voices {
        h.stop(Duration::ZERO).unwrap();
    }
    let (_, stop_counts) = tracked(|| mix.render(&mut block).unwrap());
    audio.clear();
    audio.reap();
    s.commit(Default::default(), &mut Cpu);
    wait(|| mix.stats().resident_streams == 0);
    let final_stats = mix.stats();
    assert_eq!(final_stats.active, 0);
    assert_eq!(final_stats.stream_reserved_bytes, 0);
    assert_eq!(final_stats.stream_cleanup_failures, 0);
    assert_eq!(s.stats().cpu_bytes, 0);
    drop(audio);
    drop(s);
    drop(mix);
    drop(voices);
    let after = memory();
    let peak_private = memories.iter().map(|(_, m)| m.0).max().unwrap();
    let peak_working = memories.iter().map(|(_, m)| m.1).max().unwrap();
    let mut report = serde_json::json!({"passed":finite&&energy>0.&&counts.allocations==0&&counts.deallocations==0&&stop_counts.allocations==0,"frames":3750,"frame_size":128,"sample_rate":48000,"voices":64,"streams":4,"elapsed_seconds":elapsed,"expected_seconds":10.,"owner_render_ns_p50":percentile(50),"owner_render_ns_p95":percentile(95),"owner_render_ns_p99":percentile(99),"owner_render_ns_max":times.last().unwrap(),"owner_render_deadline_ns":period.as_nanos(),"callbacks_over_deadline":times.iter().filter(|n|**n>period.as_nanos() as u64).count(),"late_starts_over_one_block":late_starts,"owner_render_allocations":counts.allocations,"owner_render_allocation_bytes":counts.bytes,"owner_render_reallocations":counts.reallocations,"owner_render_deallocations":counts.deallocations,"owner_stop_allocations":stop_counts.allocations,"owner_stop_deallocations":stop_counts.deallocations});
    let resources = serde_json::json!({"underflow_frames":underflows,"source_frames":source_frames,"workers_joined":true,"ring_peak_capacity_bytes":peak_queues,"stream_reserved_bytes":reserved,"asset_retained_bytes":asset_bytes,"private_initial":initial.0,"private_peak_sampled":peak_private,"private_after_cleanup":after.0,"working_initial":initial.1,"working_peak_sampled":peak_working,"working_after_cleanup":after.1,"memory_samples":memories,"listener_control_changes":control_changes,"finite_pcm":finite,"energy":energy,"final_active":final_stats.active,"final_streams":final_stats.resident_streams,"final_asset_bytes":0,"final_reserved_bytes":0,"production_runtime_uploader":true,"production_managed_mixer":true,"synthetic_paced_owner_render":true,"measurement_scope":"owner render including automatic maintenance","physical_device":false,"window_created":false,"minimum_hardware_certified":false,"whole_process_memory_bound_certified":false});
    report
        .as_object_mut()
        .unwrap()
        .extend(resources.as_object().unwrap().clone());
    report.as_object_mut().unwrap().insert(
        "stream_consumed_frames".into(),
        serde_json::to_value(consumed_frames).unwrap(),
    );
    fs::write(
        out.join("report.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    assert_eq!(counts.allocations, 0, "callback allocations");
    assert_eq!(stop_counts.allocations, 0, "stop callback allocations");
    assert_eq!(counts.deallocations, 0, "callback deallocations");
    assert!(finite && energy > 0.);
    println!(
        "AUDIO_OWNER_RESOURCE_PASS 64voices 4streams p99={}ns max={}ns underflows={underflows} elapsed={elapsed} sampled_private_peak={peak_private}",
        percentile(99),
        times.last().unwrap()
    );
}
