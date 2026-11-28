//! Resident street workload for timing real navigation, motors, animation and rendering.
use super::*;
use engine::{headless_game::GameHost, rig::playback::Motion};
use std::{
    fs,
    io::Write,
    sync::OnceLock,
    time::{Duration, Instant},
};

mod crossing;
mod lighting;
mod memory;
mod native;
pub use native::benchmark_native;
#[cfg(test)]
mod obstacle_test;
mod soak;

// StreetWorker has four skinned mesh nodes with 4, 2, 5 and 2 primitives.
const WORKER_SKINNED_PRIMITIVES: usize = 13;

// Grow the formation away from the player's crossing lane. The established
// five-row layout is also the near edge of the 100-worker overview.
fn extra_crowd_depth(agents: usize) -> f32 {
    agents.div_ceil(10).saturating_sub(5) as f32 * 2.
}

fn worker_lane(index: usize, agents: usize) -> (f32, f32) {
    let x = -8.75 + (index % 10) as f32 * 2.;
    let z = -17.75 - extra_crowd_depth(agents) + (index / 10) as f32 * 2.;
    (x, z)
}

struct Crowd {
    workers: Vec<EntityRef>,
    patrol: bool,
    error: Arc<OnceLock<String>>,
    ready: Arc<OnceLock<()>>,
}

impl GamePlugin for Crowd {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        if self.ready.get().is_none() && ctx.navigation_stats().ready_profiles == 1 {
            let _ = self.ready.set(());
        }
        if self.patrol {
            let tick = ctx.clock().tick().number();
            if tick > 0 && tick.is_multiple_of(300) {
                for (i, worker) in self.workers.iter().enumerate() {
                    let (x, z) = worker_lane(i, self.workers.len());
                    let goal = [
                        x,
                        0.,
                        if (tick / 300).is_multiple_of(2) {
                            z + 20.
                        } else {
                            z
                        },
                    ];
                    if let Err(error) = ctx.set_nav_agent(
                        worker,
                        Some(NavAgent {
                            goal: Some(goal),
                            speed: 2.,
                            ..Default::default()
                        }),
                    ) {
                        let _ = self.error.set(format!("worker patrol goal: {error:?}"));
                    }
                }
            }
        }
        for worker in &self.workers {
            if let Err(error) = avatar::update(ctx, worker, avatar::Role::Npc) {
                let _ = self.error.set(error);
                break;
            }
        }
        Some(GameFeedback::default())
    }
}

fn neighborhood(
    scene: &mut Scene,
    agents: usize,
    props: usize,
    districts: Option<[Entity; 2]>,
) -> Result<Crowd, String> {
    lighting::author(scene, districts)?;
    scene::block(scene, [0., -0.15, 0.], [40., 0.3, 80.])?;
    let building = ModelReference::new("models/ModularBuilding.glb").map_err(string)?;
    for z in [-26., -13., 0., 13., 26.] {
        for side in [-1., 1.] {
            let entity = scene.spawn(Transform::default().with_translation([16. * side, 0., z]));
            scene.set_model(entity, Some(building.clone()));
            if let Some(roots) = districts {
                scene
                    .set_parent(entity, Some(roots[usize::from(side > 0.)]))
                    .map_err(string)?;
            }
        }
    }
    let model = ModelReference::new(MODEL).map_err(string)?;
    for i in 0..props {
        let side = if i % 2 == 0 { -1. } else { 1. };
        let z = ((i / 2) % 120) as f32 * 0.54 - 32.;
        let row = i / 240;
        let at = [
            side * (10. + (row % 10) as f32 * 0.55),
            0.25 + (row / 10) as f32 * 0.5,
            z,
        ];
        let entity = scene.spawn(
            Transform::default()
                .with_translation(at)
                .with_scale_xyz([0.5; 3]),
        );
        scene.set_model(entity, Some(model.clone()));
        if let Some(roots) = districts {
            scene
                .set_parent(entity, Some(roots[usize::from(side > 0.)]))
                .map_err(string)?;
        }
    }
    let nav = scene.spawn(Transform::default());
    let mut world = NavWorldDefinition::default();
    world.settings.bounds = [
        [-10., -1., -22. - extra_crowd_depth(agents)],
        [10., 4., 36.],
    ];
    world.settings.cell_size = 0.5;
    world.mask = LayerMask::WORLD;
    scene.try_set_nav_world(nav, Some(world)).map_err(string)?;
    let mut workers = Vec::with_capacity(agents);
    for i in 0..agents {
        let (x, z) = worker_lane(i, agents);
        let worker = scene::actor(scene, [x, 0., z], LayerMask::NPC, false)?;
        scene
            .try_set_nav_agent(
                worker.resolved(scene).ok_or("worker missing")?,
                Some(NavAgent {
                    goal: Some([x, 0., z + 20.]),
                    speed: 2.,
                    ..Default::default()
                }),
            )
            .map_err(string)?;
        workers.push(worker);
    }
    Ok(Crowd {
        patrol: false,
        workers,
        error: Arc::new(OnceLock::new()),
        ready: Arc::new(OnceLock::new()),
    })
}

struct WorkerSample {
    forward: f32,
    speed: f32,
    phase: f64,
}

fn sample(scene: &Scene, workers: &[EntityRef]) -> Result<Vec<WorkerSample>, String> {
    workers
        .iter()
        .map(|worker| {
            let body = worker.resolved(scene).ok_or("worker removed")?;
            let z = scene.world_matrix(body).ok_or("worker transform missing")?[3][2];
            let track = &scene
                .children(body)
                .into_iter()
                .flatten()
                .find_map(|&v| scene.animator(v))
                .ok_or("worker animator missing")?
                .current;
            let Motion::SpeedBlend { speed, .. } = &track.motion else {
                return Err("worker lost locomotion blend".into());
            };
            Ok(WorkerSample {
                forward: z,
                speed: *speed,
                phase: track.phase,
            })
        })
        .collect()
}

fn distribution(mut ms: Vec<f64>) -> serde_json::Value {
    ms.sort_by(f64::total_cmp);
    let q = |pct: usize| ms[(ms.len() * pct).div_ceil(100) - 1];
    serde_json::json!({"samples":ms.len(),"p50_ms":q(50),"p95_ms":q(95),"p99_ms":q(99),"max_ms":ms.last()})
}

/// Writes one fresh output directory per run. The screenshot and state assertions are outside the timing.
pub fn benchmark(
    assets: &Path,
    out: &Path,
    agents: usize,
    props: usize,
    frames: usize,
    size: [u32; 2],
) -> Result<(), String> {
    run(assets, out, agents, props, frames, size, Scenario::Resident)
}

pub fn benchmark_streamed(
    assets: &Path,
    out: &Path,
    agents: usize,
    props: usize,
    frames: usize,
    size: [u32; 2],
) -> Result<(), String> {
    run(assets, out, agents, props, frames, size, Scenario::Crossing)
}

/// Draw and traverse two real districts repeatedly for the requested wall-clock duration.
pub fn benchmark_soak(
    assets: &Path,
    out: &Path,
    agents: usize,
    props: usize,
    seconds: usize,
    size: [u32; 2],
) -> Result<(), String> {
    run(assets, out, agents, props, seconds, size, Scenario::Soak)
}
#[derive(PartialEq)]
enum Scenario {
    Resident,
    Crossing,
    Soak,
}

fn run(
    assets: &Path,
    out: &Path,
    agents: usize,
    props: usize,
    frames: usize,
    size: [u32; 2],
    scenario: Scenario,
) -> Result<(), String> {
    let streamed = scenario != Scenario::Resident;
    let sustained = scenario == Scenario::Soak;
    if agents > 100
        || props > 20_000
        || (!sustained && !(20..=360).contains(&frames))
        || (sustained && !(10..=3600).contains(&frames))
        || !size.iter().all(|v| (1..=4096).contains(v))
    {
        return Err("expected 0..100 workers, 0..20000 props, 20..360 measured frames (10..3600 seconds for a soak) and 1..4096 pixel dimensions".into());
    }
    if scenario == Scenario::Crossing && frames < 320 {
        return Err("streamed crossings require at least 320 frames".into());
    }
    let mut scene = Scene::with_component_registry(registry()?);
    let roots = streamed.then(|| std::array::from_fn(|_| scene.spawn(Transform::default())));
    let mut crowd = neighborhood(&mut scene, agents, props, roots)?;
    crowd.patrol = sustained;
    let refs = crowd.workers.clone();
    let ready = crowd.ready.clone();
    let error = crowd.error.clone();
    fs::create_dir(out).map_err(string)?;
    let output = out.canonicalize().map_err(string)?;
    let assets = assets.canonicalize().map_err(string)?;
    let (assets, mut route) = if let Some(roots) = roots {
        let (path, route) = crossing::prepare(&assets, &output, &mut scene, roots)?;
        (path, Some(route))
    } else {
        (assets, None)
    };
    let config = lighting::configure(AppConfig::new("UBE neighborhood workload"))
        .with_identity("UBEExamples", "Neighborhood")
        .map_err(string)?
        .with_asset_root(assets)
        .with_user_data_base(&output)
        .with_workspace_scene_path(output.join("workspace.scene.json"))
        .with_scene(scene)
        .with_game_plugin(crowd)
        .without_audio();
    let spawn = if streamed {
        crossing::PLAYER_START
    } else {
        [12., 2., 18.]
    };
    let mut host = GameHost::new(config, spawn).map_err(|e| format!("{e:?}"))?;
    if streamed {
        host.set_look(0., 0.).map_err(|e| format!("{e:?}"))?;
    }
    host.wait_ready(Duration::from_secs(60))
        .map_err(|e| format!("{e:?}"))?;
    let [w, h] = size;
    let mut eye = [0., 14., 21.];
    let target = [0., 0., -8.];
    let mut warmup = 0;
    let startup = Instant::now();
    let deadline = startup + Duration::from_secs(45);
    loop {
        if streamed {
            host.wait_ready(Duration::from_secs(30))
                .map_err(|e| format!("{e:?}"))?;
        }
        host.tick().map_err(|e| format!("{e:?}"))?;
        warmup += 1;
        if warmup >= 15
            && ready.get().is_some()
            && sample(host.scene(), &refs)?.iter().all(|v| v.speed > 0.25)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
        if Instant::now() >= deadline {
            return Err(format!(
                "navigation startup timed out with {} moving workers out of {agents}",
                sample(host.scene(), &refs)?
                    .iter()
                    .filter(|s| s.speed > 0.25)
                    .count()
            ));
        }
    }
    let warmup_seconds = startup.elapsed().as_secs_f64();
    if scenario == Scenario::Crossing {
        eye[0] = host.player().position[0];
    }
    host.render_view(eye, target, w, h)
        .map_err(|e| format!("{e:?}"))?;
    if sustained {
        return soak::measure(
            host,
            route.expect("soak has streamed districts"),
            &refs,
            &error,
            &output,
            Duration::from_secs(frames as u64),
            size,
        );
    }
    let start = sample(host.scene(), &refs)?;
    let mut advanced = vec![false; agents];
    let mut sim = Vec::with_capacity(frames);
    let mut wall = Vec::with_capacity(frames);
    let mut render = Vec::with_capacity(frames);
    let mut shadow_draws = lighting::ShadowDraws::default();
    let mut least_visible = usize::MAX;
    let first_camera_tick = host.completed_tick() + 1;
    let mut camera_x = Vec::new();
    if let Some(route) = &mut route {
        route.start(&mut host)?;
    }
    for _ in 0..frames {
        let before = Instant::now();
        if streamed {
            host.wait_ready(Duration::from_secs(30))
                .map_err(|e| format!("{e:?}"))?;
        }
        host.tick().map_err(|e| format!("{e:?}"))?;
        if streamed {
            host.wait_ready(Duration::from_secs(30))
                .map_err(|e| format!("{e:?}"))?;
        }
        let split = Instant::now();
        if streamed {
            eye[0] = host.player().position[0];
        }
        let stats = host
            .render_view(eye, target, w, h)
            .map_err(|e| format!("{e:?}"))?;
        let end = Instant::now();
        shadow_draws.observe(
            stats.sun_shadow.cascade_draw_calls,
            stats.flashlight_shadow.draw_calls,
        );
        sim.push((split - before).as_secs_f64() * 1000.);
        render.push((end - split).as_secs_f64() * 1000.);
        wall.push((end - before).as_secs_f64() * 1000.);
        if let Some(route) = &mut route {
            camera_x.push(eye[0]);
            route.observe(&mut host, &refs, split - before, end - split)?;
        }
        least_visible = least_visible.min(stats.visible_skinned_primitives);
        if wall.len() == 1 || wall.len() == frames / 2 || wall.len() == frames {
            for ((changed, a), b) in advanced
                .iter_mut()
                .zip(&start)
                .zip(sample(host.scene(), &refs)?)
            {
                *changed |= b.speed > 0.25 && (a.phase - b.phase).abs() > 0.00001;
            }
        }
    }
    if let Some(error) = error.get() {
        return Err(error.clone());
    }
    let end = sample(host.scene(), &refs)?;
    let moved: Vec<_> = start
        .iter()
        .zip(&end)
        .map(|(a, b)| b.forward - a.forward)
        .collect();
    let moving = moved
        .iter()
        .zip(&advanced)
        .filter(|(dist, anim)| **dist > frames as f32 / 60. * 0.5 && **anim)
        .count();
    let stats = host
        .render_view(eye, target, w, h)
        .map_err(|e| format!("{e:?}"))?;
    let shot = host
        .capture_view(eye, target, w, h)
        .map_err(|e| format!("{e:?}"))?;
    if shot.draw_calls != stats.draw_calls || shot.triangles != stats.triangles {
        return Err("capture disagrees with measured draws".into());
    }
    let mut image = std::io::BufWriter::new(
        fs::File::create(out.join("street.ppm")).map_err(|e| format!("{e:?}"))?,
    );
    write!(image, "P6\n{w} {h}\n255\n").map_err(|e| format!("{e:?}"))?;
    for pixel in shot.rgba8.as_chunks::<4>().0 {
        image.write_all(&pixel[..3]).map_err(|e| format!("{e:?}"))?;
    }
    image.flush().map_err(|e| format!("{e:?}"))?;
    let adapter = host.adapter_name().to_owned();
    let dedicated_video_memory_bytes = host.dedicated_video_memory_bytes();
    let anti_aliasing = format!("{:?}", host.anti_aliasing());
    host.shutdown().map_err(|e| format!("{e:?}"))?;
    let crossed = route.as_ref().is_none_or(crossing::Route::finished);
    let passed = shadow_draws.complete()
        && crossed
        && moving == agents
        && least_visible == agents * WORKER_SKINNED_PRIMITIVES;
    let complete = distribution(wall);
    let crossing = route.as_ref().map(crossing::Route::report);
    let camera = route.as_ref().map(|_| {
        serde_json::json!({
            "path": "follow_crossing", "first_tick": first_camera_tick,
            "eye_x": camera_x, "eye_yz": [eye[1], eye[2]], "target": target
        })
    });
    let report = serde_json::json!({
        "camera": camera, "passed": passed, "scenario": if streamed {"file_streamed_neighborhood"} else {"resident_neighborhood"}, "crossing": crossing,
        "pacing_targets_met": route.as_ref().map(|route| complete["p95_ms"].as_f64().unwrap() <= 16.7 && complete["p99_ms"].as_f64().unwrap() <= 33.3 && route.within_transition_budget()), "agents": agents, "props": props,
        "adapter": adapter, "dedicated_video_memory_bytes": dedicated_video_memory_bytes, "anti_aliasing_active": anti_aliasing,
        "size": size, "warmup_ticks": warmup, "navigation_warmup_seconds": warmup_seconds, "frames": frames,
        "forward_metres": moved, "moving_animated_workers": moving, "minimum_visible_skinned_primitives": least_visible,
        "peak_shadow_draws": shadow_draws,
        "triangles_last_frame": stats.triangles, "draws_last_frame": stats.draw_calls,
        "fixed_update": distribution(sim), "render_and_gpu_wait": distribution(render), "complete_frame": complete
    });
    fs::write(
        out.join("report.json"),
        serde_json::to_vec_pretty(&report).map_err(|e| format!("{e:?}"))?,
    )
    .map_err(|e| format!("{e:?}"))?;
    println!("{report}");
    if passed {
        Ok(())
    } else {
        Err(
            "street crossing, crowd motion, animation or visibility proof failed; see report.json"
                .into(),
        )
    }
}
