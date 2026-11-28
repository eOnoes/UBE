//! Exercise a real streamed collider, regional graph rebuild and physical crowd.
use super::*;
use std::sync::Mutex;

const WALL_X: f32 = 3.25;
const WALL_Z: f32 = -5.75;

#[derive(Default, Clone, Serialize)]
struct Observation {
    ready: bool,
    occupied: bool,
    center_walkable: bool,
    path: Vec<[f32; 3]>,
    feet: [f32; 3],
    steered: usize,
}
struct Probe {
    crowd: Crowd,
    wall: EntityRef,
    observation: Arc<Mutex<Observation>>,
}
impl GamePlugin for Probe {
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        let watch = &self.crowd.workers[46];
        let stats = ctx.navigation_stats();
        let ready = stats.ready_profiles == 1;
        *self.observation.lock().unwrap() = Observation {
            ready,
            occupied: self.wall.resolved(ctx.scene()).is_some(),
            center_walkable: ready
                && ctx.navigation_cells(0).any(|p| {
                    (p[0] - WALL_X).abs() < 0.1 && (p[2] - WALL_Z).abs() < 0.1 && p[1] < 0.25
                }),
            path: ctx.navigation_path(watch).unwrap_or_default().to_vec(),
            feet: ctx.actor_snapshot(watch).unwrap().feet(),
            steered: stats.steered_agents,
        };
        self.crowd.fixed_update_gameplay(ctx)
    }
}

#[test]
#[ignore = "render a 50-agent district crossing with a newly arrived physical barricade"]
fn streamed_barricade_reroutes_a_live_crowd_and_reopens_after_eviction() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = repo.join("artifacts/phase-7").join(format!(
        "barricade-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&out).unwrap();
    println!("BARRICADE {}", out.display());
    let mut scene = Scene::with_component_registry(registry().unwrap());
    let roots = std::array::from_fn(|_| scene.spawn(Transform::default()));
    let crowd = neighborhood(&mut scene, 50, 5000, Some(roots)).unwrap();
    let workers = crowd.workers.clone();
    let errors = crowd.error.clone();
    let wall = scene::block(&mut scene, [WALL_X, 1.5, WALL_Z], [2., 3., 0.5]).unwrap();
    scene.set_parent(wall, Some(roots[1])).unwrap();
    let wall = scene.entity_ref(wall).unwrap();
    let (assets, _) = crossing::prepare(&repo.join("assets"), &out, &mut scene, roots).unwrap();
    let observation = Arc::<Mutex<Observation>>::default();
    let cfg = AppConfig::new("Streamed crowd barricade")
        .with_asset_root(assets)
        .with_identity("UBEExamples", "CrowdBarricade")
        .unwrap()
        .with_user_data_base(&out)
        .with_workspace_scene_path(out.join("workspace.scene.json"))
        .with_scene(scene)
        .with_game_plugin(Probe {
            crowd,
            wall,
            observation: observation.clone(),
        })
        .without_audio();
    // Keep the streaming observer on the same street but outside the NPC
    // destination lanes, where a colliding worker could push it into another grid row.
    let mut host = GameHost::new(cfg, crossing::PLAYER_START).unwrap();
    host.set_look(0., 0.).unwrap();

    let deadline = Instant::now() + Duration::from_secs(180);
    let mut phase = 0;
    let mut east_key_released = false;
    let mut clear_path = false;
    let mut detour = false;
    let mut saw_passage = false;
    let mut pending = [0usize; 3];
    let mut recovery = [None; 3];
    let mut started = Vec::with_capacity(3);
    let mut previous_wall = false;
    let mut finished = false;
    let mut initial = None;
    let mut log = Vec::new();
    loop {
        host.wait_ready(Duration::from_secs(30)).unwrap();
        host.tick().unwrap();
        let current = observation.lock().unwrap().clone();
        assert!(errors.get().is_none(), "{:?}", errors.get());
        let [x, _, z] = current.feet;
        if phase != 0 {
            host.wait_ready(Duration::from_secs(30)).unwrap();
            host.render_view([0., 14., 21.], [0., 0., -8.], 1280, 720)
                .unwrap();
            let now = Instant::now();
            if current.occupied != previous_wall {
                started.push(now);
                previous_wall = current.occupied;
            }
            if let Some(index) = started.len().checked_sub(1) {
                if !current.ready {
                    pending[index] += 1;
                    assert!(
                        current.path.is_empty(),
                        "published stale path during rebuild"
                    );
                } else {
                    recovery[index]
                        .get_or_insert_with(|| now.duration_since(started[index]).as_secs_f64());
                    assert_ne!(
                        current.occupied, current.center_walkable,
                        "graph disagrees with district collider"
                    );
                }
            }
            if current.occupied {
                detour |= current
                    .path
                    .iter()
                    .any(|p| (p[2] - WALL_Z).abs() <= 1. && (p[0] - WALL_X).abs() > 1.);
                if (z - WALL_Z).abs() < 0.24 {
                    assert!(
                        (x - WALL_X).abs() > 1.,
                        "motor entered the closed barricade: {x} {z}"
                    );
                    saw_passage = true;
                }
            }
            log.push(serde_json::json!({"tick":host.completed_tick(),"phase":phase,"player":host.player().position,
                "wall":current.occupied,"ready":current.ready,"center_walkable":current.center_walkable,
                "feet":current.feet,"steered":current.steered,"has_path":!current.path.is_empty()}));
        }
        match phase {
            0 if current.ready
                && current.center_walkable
                && !current.path.is_empty()
                && sample(host.scene(), &workers)
                    .unwrap()
                    .iter()
                    .all(|w| w.speed > 0.25) =>
            {
                clear_path = current
                    .path
                    .iter()
                    .filter(|p| (p[2] - WALL_Z).abs() < 1.)
                    .any(|p| (p[0] - WALL_X).abs() < 1.);
                initial = Some(sample(host.scene(), &workers).unwrap());
                host.key(InputKey::D, true).unwrap();
                phase = 1;
            }
            1 => {
                if !east_key_released && host.player().position[0] >= 1. {
                    host.key(InputKey::D, false).unwrap();
                    east_key_released = true;
                }
                if current.occupied && saw_passage && z > WALL_Z + 2. {
                    host.key(InputKey::A, true).unwrap();
                    phase = 2;
                }
            }
            2 if !current.occupied && current.ready && current.center_walkable => {
                host.key(InputKey::A, false).unwrap();
                host.key(InputKey::D, true).unwrap();
                phase = 3;
            }
            3 if current.occupied && current.ready && !current.center_walkable => {
                host.key(InputKey::D, false).unwrap();
                finished = true;
                break;
            }
            _ => {}
        }
        if Instant::now() >= deadline || log.len() > 3200 {
            break;
        }
        if phase == 0 {
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    let final_workers = sample(host.scene(), &workers).unwrap();
    let advanced = initial
        .iter()
        .flatten()
        .zip(&final_workers)
        .filter(|(a, b)| b.forward - a.forward > 1.)
        .count();
    let report = serde_json::json!({"original_route_through_gate":clear_path,"planned_detour":detour,"motor_passed_beside_wall":saw_passage,
        "recovery_seconds":recovery,"building_ticks":pending,"workers_advanced":advanced,"last":observation.lock().unwrap().clone(),"frames":log.len()});
    fs::write(out.join("frames.json"), serde_json::to_vec(&log).unwrap()).unwrap();
    fs::write(
        out.join("report.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
    host.shutdown().unwrap();
    assert!(
        finished
            && clear_path
            && detour
            && saw_passage
            && advanced == 50
            && recovery.iter().all(Option::is_some)
            && pending[1..] == [0, 0],
        "{report}"
    );
}
