//! Measures intervals between successful presentations in the normal window loop.
use super::memory::{MemorySample, memory_plateau_with_bounds};
use super::*;
use std::{cell::RefCell, path::PathBuf, rc::Rc};

#[path = "native_trace.rs"]
mod trace;
use trace::NativeTrace;

#[path = "native_asset_trace.rs"]
mod asset_trace;
use asset_trace::AssetTrace;

struct Frame {
    tick: u64,
    elapsed: Duration,
    resident: [bool; 2],
    changes: usize,
    draws: usize,
    triangles: u64,
    skinned: usize,
}

struct WindowRoute {
    crowd: Crowd,
    markers: [EntityRef; 2],
    output: PathBuf,
    duration: Duration,
    result: Rc<RefCell<Option<Result<(), String>>>>,
    start: Option<Instant>,
    last_leg: Option<Instant>,
    last_sample: Option<Instant>,
    interval_movement: Vec<bool>,
    movement_windows: usize,
    input_retries: usize,
    last: Option<Instant>,
    trace: NativeTrace,
    memory_log: std::io::BufWriter<fs::File>,
    memory_samples: Vec<MemorySample>,
    presented_memory: Option<(u64, [engine::MemoryCounter; 3])>,
    asset_trace: AssetTrace,
    tick: u64,
    resident: [bool; 2],
    changes: usize,
    previous_changes: usize,
    legs: usize,
    skipped: usize,
    previous_z: Vec<f32>,
    moved: Vec<bool>,
    mode: Option<PresentationStatus>,
    started_player: bool,
    shadow_draws: lighting::ShadowDraws,
}

impl WindowRoute {
    fn finish(&mut self, result: Result<(), String>) {
        *self.result.borrow_mut() = Some(result);
        println!("NATIVE_ROUTE CLOSE");
    }

    fn sample_memory(&mut self, seconds: f64, stats: engine::AssetStats) -> Result<(), String> {
        #[derive(Serialize)]
        struct Measurement {
            #[serde(flatten)]
            usage: MemorySample,
            presented_tick: u64,
            tracked_memory: [serde_json::Value; 3],
            tick: u64,
            legs: usize,
            resident: [bool; 2],
        }
        let (presented_tick, counters) = self
            .presented_memory
            .ok_or("no presented frame has supplied memory counters")?;
        let usage = MemorySample::capture(seconds, stats)?;
        let row = Measurement {
            usage,
            presented_tick,
            tracked_memory: super::memory::tracked_pools(counters),
            tick: self.tick,
            legs: self.legs,
            resident: self.resident,
        };
        serde_json::to_writer(&mut self.memory_log, &row).map_err(string)?;
        writeln!(self.memory_log).map_err(string)?;
        self.memory_log.flush().map_err(string)?;
        self.memory_samples.push(usage);
        Ok(())
    }

    fn observe(&mut self, ctx: &GameplayContext<'_>) -> Result<(), String> {
        self.tick = ctx.clock().tick().number();
        if let Some(err) = self.crowd.error.get() {
            return Err(err.clone());
        }
        let resident = self
            .markers
            .each_ref()
            .map(|m| m.resolved(ctx.scene()).is_some());
        if self.start.is_none() {
            if self.tick < 30
                || self.crowd.ready.get().is_none()
                || resident != [true, false]
                || self.mode.is_none()
                || self.last.is_none()
            {
                return Ok(());
            }
            lighting::verify_resident(ctx.scene(), resident)?;
            let workers = sample(ctx.scene(), &self.crowd.workers)?;
            if workers.iter().any(|w| w.speed <= 0.25) {
                return Ok(());
            }
            self.previous_z = workers.iter().map(|w| w.forward).collect();
            let now = Instant::now();
            self.start = Some(now);
            self.last_leg = Some(now);
            self.last_sample = Some(now);
            self.last = None; // First presented frame anchors the interval series.
            self.resident = resident;
            println!("NATIVE_ROUTE D");
            return Ok(());
        }
        if self.tick.is_multiple_of(30) {
            let samples = sample(ctx.scene(), &self.crowd.workers)?;
            for (i, sample) in samples.iter().enumerate() {
                let progressed = (sample.forward - self.previous_z[i]).abs() > 0.01;
                self.moved[i] |= progressed;
                self.interval_movement[i] |= progressed;
                self.previous_z[i] = sample.forward;
            }
        }
        if self.resident != resident {
            lighting::verify_resident(ctx.scene(), resident)?;
            let expected =
                [[true, true], [false, true], [true, true], [true, false]][self.changes % 4];
            if resident != expected {
                return Err(format!(
                    "unexpected district transition {:?} -> {resident:?}, expected {expected:?}",
                    self.resident
                ));
            }
            self.changes += 1;
            self.resident = resident;
        }
        let player = ctx.player();
        let controls = ctx.actions().in_context("gameplay");
        let now = Instant::now();
        if let Some(start) = self.start {
            let seconds = now.duration_since(start).as_secs_f64();
            let stats = ctx.assets().stats();
            self.asset_trace
                .observe(
                    self.tick,
                    seconds,
                    self.duration.as_secs_f64(),
                    self.changes,
                    &stats,
                )
                .map_err(string)?;
            if seconds >= (10 * self.memory_samples.len()) as f64 {
                self.sample_memory(seconds, stats)?;
            }
        }
        if self
            .last_sample
            .is_some_and(|t| now - t >= Duration::from_secs(10))
        {
            if self.interval_movement.iter().any(|v| !v) {
                // Keep the failing worker and its neighbors available for diagnosing
                // a blocked patrol. Collect this detail only after a failed sample.
                for (index, worker) in self.crowd.workers.iter().enumerate() {
                    let scene = ctx.scene();
                    let body = worker.resolved(scene).ok_or("missing patrol worker")?;
                    let pose = scene.world_matrix(body).ok_or("missing patrol transform")?[3];
                    let goal = scene.nav_agent(body).and_then(|agent| agent.goal);
                    println!(
                        "NATIVE_WORKER index={index} moved={} xyz={:?} goal={goal:?} nav={:?} path_points={}",
                        self.interval_movement[index],
                        &pose[..3],
                        ctx.navigation_agent_status(worker),
                        ctx.navigation_path(worker).map_or(0, <[_]>::len),
                    );
                }
                return Err(format!(
                    "worker movement stalled during a ten-second sample at tick {}",
                    self.tick
                ));
            }
            self.movement_windows += 1;
            println!(
                "NATIVE_SAMPLE tick={} legs={} position={:?} moving={} resident={resident:?}",
                self.tick,
                self.legs,
                player.position,
                self.interval_movement.len()
            );
            self.interval_movement.fill(false);
            self.last_sample = Some(now);
        }
        let x = player.position[0];
        let east = self.legs.is_multiple_of(2);
        if (east && x >= 3.2 && resident == [false, true])
            || (!east && x <= -3.2 && resident == [true, false])
        {
            self.legs += 1;
            self.last_leg = Some(now);
            println!("NATIVE_ROUTE {}", if east { "A" } else { "D" });
        } else if self.tick.is_multiple_of(30)
            && !controls.held(if east {
                engine::input::actions::RIGHT
            } else {
                engine::input::actions::LEFT
            })
        {
            // Native focus changes can release held input. Ask the window driver
            // for the intended key again without bypassing the input system.
            self.input_retries += 1;
            println!("NATIVE_ROUTE {}", if east { "D" } else { "A" });
        }
        Ok(())
    }

    fn save(&mut self, failure: Option<&str>) -> Result<(), String> {
        let (intervals, crossing) = self.trace.intervals().map_err(string)?;
        let moved = self.moved.iter().filter(|v| **v).count();
        let min_skinned = self.trace.min_skinned.unwrap_or(0);
        let ok = failure.is_none()
            && (self.moved.is_empty() || min_skinned > 0)
            && self.legs >= 2
            && !crossing.is_empty()
            && moved == self.moved.len()
            && self.trace.complete_geometry
            && self.shadow_draws.complete();
        self.asset_trace.finish().map_err(string)?;
        let plateau = memory_plateau_with_bounds(
            &self.memory_samples,
            self.duration,
            Some(self.asset_trace.bounds()),
        );
        let cadence = self.memory_samples.len() >= self.duration.as_secs().div_ceil(10) as usize
            && self.memory_samples.iter().enumerate().all(|(i, sample)| {
                let scheduled = (10 * i) as f64;
                sample.seconds >= scheduled && sample.seconds <= scheduled + 1.
            });
        let memory_met = (self.duration.as_secs() >= 900).then(|| {
            cadence
                && plateau
                    .as_ref()
                    .is_some_and(|result| result["passed"] == true)
        });
        let report = serde_json::json!({
            "memory_schema": 2,
            "asset_ticks": self.asset_trace.ticks(), "memory_samples": self.memory_samples.len(), "memory_cadence_met": cadence,
            "memory_plateau": plateau, "memory_met": memory_met,
            "peak_shadow_draws":self.shadow_draws,
            "route_passed":ok, "failure":failure, "moving_worker_windows":self.movement_windows,
            "input_retries":self.input_retries, "seconds_requested":self.duration.as_secs(), "legs":self.legs,
            "residency_changes":self.changes, "moving_workers":moved, "workers":self.moved.len(),
            "skipped_presentations":self.skipped, "present_mode":format!("{:?}",self.mode.unwrap().actual),
            "min_visible_skinned_primitives":min_skinned,
            "max_visible_skinned_primitives":self.trace.max_skinned,
            "pacing_met":intervals.iter().filter(|&&ms| ms > 16.7).count() <= intervals.len()/20
                && intervals.iter().filter(|&&ms| ms > 33.3).count() <= intervals.len()/100
                && crossing.iter().all(|v| *v <= 50.),
            "intervals":distribution(intervals),
            "crossing_intervals":(!crossing.is_empty()).then(|| distribution(crossing)),
        });
        fs::write(
            self.output.join("native.json"),
            serde_json::to_vec_pretty(&report).map_err(string)?,
        )
        .map_err(string)?;
        if ok && (!cadence || memory_met == Some(false)) {
            Err("native memory cadence or plateau failed; see native-memory.jsonl".into())
        } else if ok {
            Ok(())
        } else {
            Err(failure
                .unwrap_or("incomplete native traversal or empty draws; see native.json")
                .to_owned())
        }
    }
}

impl GamePlugin for WindowRoute {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        let mut feedback = self.crowd.fixed_update_gameplay(ctx).unwrap_or_default();
        if !self.started_player {
            self.started_player = true;
            feedback.respawn = Some(crossing::PLAYER_START);
        } else if self.result.borrow().is_none()
            && let Err(error) = self.observe(ctx)
        {
            let result = if self.trace.frames == 0 {
                Err(error)
            } else {
                self.save(Some(&error))
            };
            self.finish(result);
        }
        Some(feedback)
    }

    fn on_presentation_ready(&mut self, status: PresentationStatus) {
        self.mode = Some(status);
    }

    fn on_memory_counters(&mut self, counters: [engine::MemoryCounter; 3]) {
        self.presented_memory = Some((self.tick, counters));
    }

    fn on_render_stats(&mut self, stats: FrameDrawStats) {
        let now = Instant::now();
        if self.result.borrow().is_some() {
            return;
        }
        if !stats.presented {
            self.skipped += usize::from(self.start.is_some());
            return;
        }
        let previous = self.last.replace(now);
        let (Some(start), Some(previous)) = (self.start, previous) else {
            return;
        };
        if stats.truncated
            || stats.allocation_failed
            || stats.sun_shadow.truncated
            || stats.flashlight_shadow.truncated
        {
            self.finish(Err("incomplete native draw submission".into()));
            return;
        }
        self.shadow_draws.observe(
            stats.sun_shadow.cascade_draw_calls,
            stats.flashlight_shadow.draw_calls,
        );
        if let Err(error) = self.trace.record(Frame {
            tick: self.tick,
            elapsed: now - previous,
            resident: self.resident,
            changes: self.changes - self.previous_changes,
            draws: stats.draw_calls,
            triangles: stats.triangles,
            skinned: stats.visible_skinned_primitives,
        }) {
            self.finish(Err(string(error)));
            return;
        }
        self.previous_changes = self.changes;
        let stalled = self
            .last_leg
            .is_some_and(|t| now - t > Duration::from_secs(10));
        if stalled || now.duration_since(start) >= self.duration {
            let result = self.save(stalled.then_some("no completed district leg for ten seconds"));
            self.finish(result);
        }
    }
}

/// Traverse the streamed district with ordinary A/D input. Each route prompt is
/// emitted once. A user or window-specific driver closes the window on CLOSE.
pub fn benchmark_native(
    assets: &Path,
    out: &Path,
    agents: usize,
    props: usize,
    seconds: usize,
    size: [u32; 2],
) -> Result<(), String> {
    if agents > 100
        || props > 20_000
        || !(10..=3600).contains(&seconds)
        || !size.iter().all(|n| (1..=4096).contains(n))
    {
        return Err("invalid native district count, duration or window size".into());
    }
    fs::create_dir(out).map_err(string)?;
    let output = out.canonicalize().map_err(string)?;
    let mut scene = Scene::with_component_registry(registry()?);
    let roots = std::array::from_fn(|_| scene.spawn(Transform::default()));
    let markers = roots.map(|root| scene.entity_ref(root).expect("fresh district root"));
    let mut crowd = neighborhood(&mut scene, agents, props, Some(roots))?;
    crowd.patrol = true;
    let (assets, _) = crossing::prepare(assets, &output, &mut scene, roots)?;
    let result = Rc::new(RefCell::new(None));
    let route = WindowRoute {
        crowd,
        markers,
        output: output.clone(),
        duration: Duration::from_secs(seconds as u64),
        result: result.clone(),
        start: None,
        last_leg: None,
        last_sample: None,
        interval_movement: vec![false; agents],
        movement_windows: 0,
        input_retries: 0,
        last: None,
        trace: NativeTrace::create(&output).map_err(string)?,
        memory_log: std::io::BufWriter::new(
            fs::File::create_new(output.join("native-memory.jsonl")).map_err(string)?,
        ),
        memory_samples: Vec::new(),
        presented_memory: None,
        asset_trace: AssetTrace::create(&output).map_err(string)?,
        tick: 0,
        resident: [false; 2],
        changes: 0,
        previous_changes: 0,
        legs: 0,
        skipped: 0,
        previous_z: Vec::new(),
        moved: vec![false; agents],
        mode: None,
        started_player: false,
        shadow_draws: Default::default(),
    };
    let config = lighting::configure(AppConfig::new("UBE native district benchmark"))
        .with_identity("UBEExamples", "NativeNeighborhood")
        .map_err(string)?
        .with_window_settings(WindowSettings {
            width: size[0],
            height: size[1],
            resizable: false,
            ..Default::default()
        })
        .with_asset_root(assets)
        .with_user_data_base(&output)
        .with_workspace_scene_path(output.join("workspace.scene.json"))
        .with_scene(scene)
        .with_game_plugin(route)
        .without_audio();
    engine::run(config).map_err(string)?;
    result
        .take()
        .unwrap_or_else(|| Err("game closed before completing the native route".into()))
}
