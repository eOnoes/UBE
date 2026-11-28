//! Sustained wall-clock crossing through the same two file-backed districts.
use super::memory::{MemorySample, memory_plateau};
use super::*;

#[derive(Serialize)]
struct Interval {
    #[serde(flatten)]
    memory: MemorySample,
    tick: u64,
    frames: usize,
    legs: usize,
    transitions: usize,
    west_east: [bool; 2],
    moving_workers: usize,
    tracked_memory: [serde_json::Value; 3],
    frame_ms: serde_json::Value,
    worst_transition_ms: Option<f64>,
}

pub(super) fn measure(
    mut host: GameHost,
    route: crossing::Route,
    workers: &[EntityRef],
    error: &OnceLock<String>,
    out: &Path,
    duration: Duration,
    size: [u32; 2],
) -> Result<(), String> {
    let mut log = fs::File::create(out.join("samples.jsonl")).map_err(string)?;
    let mut trace =
        std::io::BufWriter::new(fs::File::create(out.join("frames.csv")).map_err(string)?);
    writeln!(
        trace,
        "tick,west,east,residency_changed,update_and_load_us,render_and_wait_us"
    )
    .map_err(string)?;
    let mut shadow_draws = lighting::ShadowDraws::default();
    let mut over_p95_budget = 0;
    let mut over_p99_budget = 0;
    let mut late_transitions = 0;
    route.start(&mut host)?;
    let mut present = route.presence(&host);
    let mut east = true;
    let mut legs = 0;
    let mut transitions = 0;
    let mut frames = 0usize;
    let mut frame_times = Vec::new();
    let mut moving = vec![false; workers.len()];
    let mut previous_z: Vec<_> = sample(host.scene(), workers)?
        .iter()
        .map(|s| s.forward)
        .collect();
    let mut worst: Option<f64> = None;
    let mut samples = Vec::new();
    let mut next = Duration::from_secs(10);
    let start = Instant::now();
    loop {
        let before = Instant::now();
        host.wait_ready(Duration::from_secs(30))
            .map_err(|e| format!("{e:?}"))?;
        host.tick().map_err(|e| format!("{e:?}"))?;
        host.wait_ready(Duration::from_secs(30))
            .map_err(|e| format!("{e:?}"))?;
        let split = Instant::now();
        let draws = host
            .render_view([0., 14., 21.], [0., 0., -8.], size[0], size[1])
            .map_err(|e| format!("{e:?}"))?;
        let end = Instant::now();
        shadow_draws.observe(
            draws.sun_shadow.cascade_draw_calls,
            draws.flashlight_shadow.draw_calls,
        );
        let ms = (end - before).as_secs_f64() * 1000.;
        over_p95_budget += usize::from(ms > 16.7);
        over_p99_budget += usize::from(ms > 33.3);
        frame_times.push(ms);
        frames += 1;
        if let Some(error) = error.get() {
            return Err(error.clone());
        }
        if draws.visible_skinned_primitives != workers.len() * WORKER_SKINNED_PRIMITIVES {
            return Err(format!(
                "worker visibility changed at tick {}",
                host.completed_tick()
            ));
        }
        let now = route.presence(&host);
        writeln!(
            trace,
            "{},{},{},{},{},{}",
            host.completed_tick(),
            u8::from(now[0]),
            u8::from(now[1]),
            u8::from(now != present),
            (split - before).as_micros(),
            (end - split).as_micros()
        )
        .map_err(string)?;
        if now != present {
            lighting::verify_resident(host.scene(), now)?;
            late_transitions += usize::from(ms > 50.);
            let expected =
                [[true, true], [false, true], [true, true], [true, false]][transitions % 4];
            if now != expected {
                return Err(format!(
                    "unexpected district change {present:?} -> {now:?}, expected {expected:?}"
                ));
            }
            transitions += 1;
            worst = Some(ms.max(worst.unwrap_or(0.)));
            present = now;
        }
        let x = host.player().position[0];
        if (east && x >= 3.2 && present == [false, true])
            || (!east && x <= -3.2 && present == [true, false])
        {
            let (release, press) = if east {
                (InputKey::D, InputKey::A)
            } else {
                (InputKey::A, InputKey::D)
            };
            host.key(release, false).map_err(|e| format!("{e:?}"))?;
            host.key(press, true).map_err(|e| format!("{e:?}"))?;
            east = !east;
            legs += 1;
        }
        if frames.is_multiple_of(30) {
            for ((moved, last), worker) in moving
                .iter_mut()
                .zip(&mut previous_z)
                .zip(sample(host.scene(), workers)?)
            {
                *moved |= worker.speed > 0.25 && (worker.forward - *last).abs() > 0.1;
                *last = worker.forward;
            }
        }
        let elapsed = start.elapsed();
        if elapsed >= next || elapsed >= duration {
            let row = Interval {
                memory: MemorySample::capture(elapsed.as_secs_f64(), host.asset_stats())?,
                tick: host.completed_tick(),
                frames,
                legs,
                transitions,
                west_east: present,
                moving_workers: moving.iter().filter(|&&v| v).count(),
                tracked_memory: super::memory::tracked_pools(host.memory_counters(&draws)),
                frame_ms: distribution(std::mem::take(&mut frame_times)),
                worst_transition_ms: worst.take(),
            };
            serde_json::to_writer(&mut log, &row).map_err(string)?;
            writeln!(log).map_err(string)?;
            log.flush().map_err(string)?;
            samples.push(row);
            moving.fill(false);
            next += Duration::from_secs(10);
            if elapsed >= duration {
                break;
            }
        }
    }
    trace.flush().map_err(string)?;
    let last = samples.last().unwrap();
    // Only the last, partial ten-second interval may be shorter than a crossing.
    let mut complete_intervals = samples.iter().take((duration.as_secs() / 10) as usize);
    let mut prior = 0;
    let active = complete_intervals.all(|s| {
        let ok = s.moving_workers == workers.len() && s.legs > prior;
        prior = s.legs;
        ok
    });
    let memory: Vec<_> = samples.iter().map(|sample| sample.memory).collect();
    let plateau = memory_plateau(&memory, duration);
    let adapter = host.adapter_name().to_owned();
    let dedicated_video_memory_bytes = host.dedicated_video_memory_bytes();
    let anti_aliasing = format!("{:?}", host.anti_aliasing());
    let final_stats = host.shutdown().map_err(|e| format!("{e:?}"))?;
    let released = final_stats.live == 0
        && final_stats.gpu_bytes == 0
        && final_stats.cpu_bytes == 0
        && final_stats.outstanding_jobs == 0;
    let cadence = samples.len() == duration.as_secs().div_ceil(10) as usize
        && samples.iter().enumerate().all(|(i, s)| {
            let scheduled = ((i as u64 + 1) * 10).min(duration.as_secs()) as f64;
            s.memory.seconds >= scheduled && s.memory.seconds <= scheduled + 1.
        });
    let passed = shadow_draws.complete()
        && cadence
        && active
        && legs >= 2
        && released
        && (duration.as_secs() < 900 || plateau.as_ref().is_some_and(|p| p["passed"] == true));
    let report = serde_json::json!({"peak_shadow_draws":shadow_draws,"adapter":adapter,"dedicated_video_memory_bytes":dedicated_video_memory_bytes,"anti_aliasing_active":anti_aliasing,"passed":passed,"elapsed_seconds":last.memory.seconds,"requested_seconds":duration.as_secs(),"size":size,"workers":workers.len(),
        "samples":samples.len(),"frames":frames,"legs":legs,"transitions":transitions,"all_full_intervals_active":active,
        "frame_budget":{"over_16_7_ms":over_p95_budget,"over_33_3_ms":over_p99_budget,"transitions_over_50_ms":late_transitions,
        "met":over_p95_budget <= frames/20 && over_p99_budget <= frames/100 && late_transitions == 0},
        "sample_cadence_met":cadence,"shutdown_released_assets":released,"memory_plateau":plateau,"full_soak":duration.as_secs()>=900});
    fs::write(
        out.join("report.json"),
        serde_json::to_vec_pretty(&report).map_err(string)?,
    )
    .map_err(string)?;
    println!("{report}");
    if passed {
        Ok(())
    } else {
        Err("district soak failed; see report.json and samples.jsonl".into())
    }
}
