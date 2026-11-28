//! Production Rodio callback measurement with synthetic device ownership, no driver/window.
use super::*;
use crate::{
    streaming::{AudioStreamSource, AudioStreamState, StreamAsset},
    test_alloc::{Counts, tracked},
};
#[test]
#[ignore = "explicit actual Rodio callback 64-voice/4-stream paced measurement; UBE_AUDIO_MEASURE_INPUT/OUT"]
fn production_audio_callback_resource_measurement() {
    let input = std::path::PathBuf::from(std::env::var_os("UBE_AUDIO_MEASURE_INPUT").unwrap());
    let out = std::path::PathBuf::from(std::env::var_os("UBE_AUDIO_MEASURE_OUT").unwrap());
    std::fs::create_dir(&out).unwrap();
    let asset = StreamAsset::prepare(AudioStreamSource::file(input), Default::default()).unwrap();
    let source_frames = asset.info().total_frames.unwrap();
    let clip = AudioClip::load(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/audio/footstep.wav"),
    )
    .unwrap();
    let (tx, rx) = mpsc::channel();
    let drops = Arc::new(AtomicUsize::new(0));
    let dropped = drops.clone();
    let mut service = AudioOutput::spawn(
        AudioOutputSettings {
            policy: AudioOutputPolicy::Required,
            ..Default::default()
        },
        move |_, _, _| {
            let device = fake(Arc::new(AtomicU8::new(0)), drops.clone());
            tx.send(device.source.clone()).unwrap();
            Ok(device)
        },
    )
    .unwrap();
    let source = rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let mut voices = Vec::new();
    for _ in 0..4 {
        voices.push(
            service
                .play_stream(
                    &asset,
                    Default::default(),
                    SoundId(1),
                    VoiceSettings {
                        looping: true,
                        gain: 0.05,
                        priority: 10,
                        ..Default::default()
                    },
                    SoundPolicy {
                        max_instances: 4,
                        ..Default::default()
                    },
                )
                .unwrap(),
        );
    }
    for _ in 0..60 {
        voices.push(
            service
                .play_voice(
                    &clip,
                    SoundId(2),
                    VoiceSettings {
                        looping: true,
                        gain: 0.005,
                        ..Default::default()
                    },
                    SoundPolicy {
                        max_instances: 64,
                        ..Default::default()
                    },
                )
                .unwrap(),
        );
    }
    for h in &voices[..4] {
        until(|| {
            let st = h.stream_stats().unwrap();
            st.state == AudioStreamState::Ready && st.buffered_frames >= 4096
        });
    }
    let mut block = [0.; 256];
    let pull = |block: &mut [f32; 256]| {
        let mut source = source.lock().unwrap();
        let source = source.as_mut().unwrap();
        for value in block {
            *value = source.next().unwrap();
        }
    };
    for _ in 0..16 {
        pull(&mut block);
    }
    for h in &voices[..4] {
        until(|| h.stream_stats().unwrap().buffered_frames >= 4096);
    }
    let mut times = Vec::with_capacity(3750);
    let mut counts = Counts::default();
    let mut finite = true;
    let mut energy = 0f64;
    let period = Duration::from_nanos(128_000_000_000 / 48000);
    let start = Instant::now();
    let mut next = start;
    let mut late = 0;
    for frame in 0..3750 {
        if frame % 375 == 0 {
            service
                .set_listener(crate::AudioListener {
                    position: [(frame as f32 / 375.).sin(), 0., 0.],
                    ..Default::default()
                })
                .unwrap();
        }
        if Instant::now() > next + period {
            late += 1;
        }
        let tick = Instant::now();
        let (_, c) = tracked(|| pull(&mut block));
        times.push(tick.elapsed().as_nanos() as u64);
        counts.allocations += c.allocations;
        counts.deallocations += c.deallocations;
        counts.reallocations += c.reallocations;
        counts.bytes += c.bytes;
        for value in block {
            finite &= value.is_finite();
            energy += f64::from(value).powi(2);
        }
        next += period;
        let remaining = next.saturating_duration_since(Instant::now());
        if !remaining.is_zero() {
            thread::sleep(remaining);
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    times.sort_unstable();
    let p99 = times[(times.len() - 1) * 99 / 100];
    let underflow: u64 = voices[..4]
        .iter()
        .map(|h| h.stream_stats().unwrap().underflow_frames)
        .sum();
    let consumed_frames: Vec<_> = voices[..4]
        .iter()
        .map(|h| h.stream_stats().unwrap().consumed_frames)
        .collect();
    assert!(consumed_frames.iter().all(|n| *n >= 480000));
    for h in &voices {
        h.stop(Duration::ZERO).unwrap();
    }
    let (_, stop) = tracked(|| pull(&mut block));
    until(|| service.voice_stats().resident_streams == 0);
    let stats = service.voice_stats();
    assert_eq!(stats.active, 0);
    assert_eq!(stats.stream_reserved_bytes, 0);
    assert_eq!(stats.stream_cleanup_failures, 0);
    service.shutdown();
    assert_eq!(dropped.load(Ordering::Relaxed), 1);
    let passed = finite
        && energy > 0.
        && counts.allocations == 0
        && counts.deallocations == 0
        && stop.allocations == 0
        && stop.deallocations == 0;
    let mut report = serde_json::json!({"passed":passed,"measurement_scope":"production Rodio callback with synthetic device ownership","voices":64,"streams":4,"frames":3750,"frame_size":128,"sample_rate":48000,"source_frames":source_frames,"elapsed_seconds":elapsed,"callback_ns_p99":p99,"callback_ns_max":times.last().unwrap(),"callback_deadline_ns":period.as_nanos(),"callbacks_over_deadline":times.iter().filter(|n|**n>period.as_nanos() as u64).count(),"late_starts_over_one_block":late,"callback_allocations":counts.allocations,"callback_allocation_bytes":counts.bytes,"callback_reallocations":counts.reallocations,"callback_deallocations":counts.deallocations,"stop_callback_allocations":stop.allocations,"stop_callback_deallocations":stop.deallocations,"underflow_frames":underflow,"finite_pcm":finite,"energy":energy,"final_active":0,"final_streams":0,"final_reserved_bytes":0,"workers_joined":true,"physical_device":false,"window_created":false});
    report.as_object_mut().unwrap().insert(
        "stream_consumed_frames".into(),
        serde_json::to_value(consumed_frames).unwrap(),
    );
    std::fs::write(
        out.join("report.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    assert!(
        passed,
        "actual callback heap operations or invalid PCM; see report"
    );
    println!(
        "AUDIO_CALLBACK_RESOURCE_PASS p99={p99}ns underflow={underflow} stop_allocations={} stop_deallocations={}",
        stop.allocations, stop.deallocations
    );
}
