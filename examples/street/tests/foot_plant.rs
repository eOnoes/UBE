#![cfg(feature = "playtest-headless")]

use engine::{headless_game::GameHost, rig, save_control::SaveHandle, *};
use engine_street::{MODEL, START, WORKER};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[derive(Default)]
struct Contact {
    last_phase: Option<f64>,
    samples: Vec<[f32; 3]>,
    intervals: Vec<(f32, f32)>,
}

impl Contact {
    fn observe(&mut self, phase: f64, stance: f64, position: [f32; 3]) {
        let previous = self.last_phase.replace(phase);
        if previous.is_some_and(|p| p > phase) {
            self.samples.clear();
            self.samples.push(position);
        } else if !self.samples.is_empty() {
            if phase < stance {
                self.samples.push(position);
            } else {
                let mut horizontal: f32 = 0.;
                let mut vertical: f32 = 0.;
                for (i, a) in self.samples.iter().enumerate() {
                    for b in &self.samples[i + 1..] {
                        horizontal = horizontal.max((a[0] - b[0]).hypot(a[2] - b[2]));
                        vertical = vertical.max((a[1] - b[1]).abs());
                    }
                }
                assert!(self.samples.len() >= 4);
                self.intervals.push((horizontal, vertical));
                self.samples.clear();
            }
        }
    }
}

fn fixture() -> (PathBuf, PathBuf) {
    let folder = std::env::temp_dir().join(format!("ube-stride-{}", AssetId::random().unwrap()));
    let assets = folder.join("assets");
    let originals = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    fs::create_dir_all(assets.join("models")).unwrap();
    for path in [MODEL, WORKER] {
        for name in [path.to_owned(), format!("{path}.meta")] {
            fs::copy(originals.join(&name), assets.join(&name)).unwrap();
        }
    }
    (folder, assets)
}

#[derive(Clone, Copy, Debug)]
enum GaitRun {
    Player { walk_speed: f32, sprinting: bool },
    NavigatingNpc,
}

fn measure(run: GaitRun, assets: &Path, folder: &Path) -> (f32, f32) {
    let rig = rig::load_animated_gltf(&AssetRoot::discover(Some(assets)).unwrap(), WORKER).unwrap();
    let joints = ["Foot.L", "Foot.R"].map(|name| rig.geometry().graph.node_named(name).unwrap());
    let handle = SaveHandle::new();
    let (mut scene, game) = engine_street::create(handle.clone()).unwrap();
    let (subject, expected) = match run {
        GaitRun::Player {
            walk_speed,
            sprinting,
        } => {
            let body = game.state.player.resolved(&scene).unwrap();
            let mut actor = *scene.actor(body).unwrap();
            actor.character.walk_speed = walk_speed;
            scene.try_set_actor(body, Some(actor)).unwrap();
            (
                game.state.player.clone(),
                walk_speed * if sprinting { 1.7 } else { 1. },
            )
        }
        GaitRun::NavigatingNpc => {
            let body = game.state.npc.resolved(&scene).unwrap();
            // Approach the normal first waypoint from the flat southern street.
            // A straight leg separates foot slip from the planted foot pivoting on a turn.
            let mut start = scene.local_transform(body).unwrap();
            start.translation[0] = engine_street::GOALS[0][0];
            start.translation[2] = 5.5;
            scene.try_set_local_transform(body, start).unwrap();
            let navigation = scene.nav_agent(body).unwrap();
            assert_eq!(navigation.goal, Some(engine_street::GOALS[0]));
            (game.state.npc.clone(), navigation.speed)
        }
    };
    let config = engine_street::config(scene, game, assets, folder, handle).unwrap();
    let mut host = GameHost::new(config, START).unwrap();
    host.wait_ready(Duration::from_secs(45)).unwrap();
    for _ in 0..8 {
        host.tick().unwrap();
    }
    let body = subject.resolved(host.scene()).unwrap();
    let visual = *host
        .scene()
        .children(body)
        .unwrap()
        .iter()
        .find(|&&e| host.scene().animator(e).is_some())
        .unwrap();
    let mut measured = Vec::new();
    let position = |host: &GameHost| match run {
        GaitRun::Player { .. } => host.player().position,
        GaitRun::NavigatingNpc => {
            let [x, y, z, _] = host.scene().world_matrix(body).unwrap()[3];
            [x, y, z]
        }
    };
    if matches!(run, GaitRun::NavigatingNpc) {
        // Asset readiness precedes the asynchronous street navigation bake.
        // Start the fixed-duration measurement only once the motor follows its route.
        let waiting_at = position(&host);
        let deadline = Instant::now() + Duration::from_secs(300);
        while waiting_at[2] - position(&host)[2] < 0.1 {
            assert!(
                Instant::now() < deadline,
                "NPC did not start its navigation leg: start={waiting_at:?}, current={:?}, intent={:?}",
                position(&host),
                host.scene().nav_agent(body)
            );
            host.tick().unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let start = position(&host);
    let mut previous = start;
    if let GaitRun::Player { sprinting, .. } = run {
        host.key(InputKey::S, true).unwrap();
        host.key(InputKey::ShiftLeft, sprinting).unwrap();
    }
    // Keep the straight pass within the flat southern end of the street.
    let ticks = (5.4 * 60. / expected) as usize;
    // During a blend, compare only the support phases shared by both clips.
    let stance = if expected > 3.01 { 0.42 } else { 0.56 };
    let mut contacts = [Contact::default(), Contact::default()];
    for i in 0..ticks {
        host.tick().unwrap();
        let p = position(&host);
        let instantaneous = (p[0] - previous[0]).hypot(p[2] - previous[2]) * 60.;
        previous = p;
        if i > 2 {
            measured.push(instantaneous);
        }
        if i < 3 {
            continue;
        }
        let scene = host.scene();
        let animator = scene.animator(visual).unwrap();
        let pose = rig.animator_pose(animator).unwrap();
        let world = scene.world_matrix(visual).unwrap();
        for (side, contact) in contacts.iter_mut().enumerate() {
            let ankle = pose.node_world(joints[side]).unwrap().w_axis.to_array();
            let point =
                std::array::from_fn(|row| (0..4).map(|col| world[col][row] * ankle[col]).sum());
            contact.observe(
                (animator.current.phase + 0.5 * side as f64).fract(),
                stance,
                point,
            );
        }
    }
    if matches!(run, GaitRun::NavigatingNpc) {
        let distance_toward_waypoint = start[2] - previous[2];
        assert!(
            distance_toward_waypoint > 5.0,
            "NPC moved only {distance_toward_waypoint} m toward its waypoint: {start:?} to {previous:?}"
        );
        println!("NPC advanced {distance_toward_waypoint:.4} m toward its waypoint");
    }
    measured.sort_by(f32::total_cmp);
    let speed = measured[measured.len() / 2];
    println!(
        "motor speed median={speed} min={} max={}",
        measured[0],
        measured[measured.len() - 1]
    );
    assert!(
        (speed - expected).abs() < 0.12,
        "actual {speed}, expected {expected}"
    );
    let mut peak: f32 = 0.;
    let mut rise: f32 = 0.;
    for (side, contact) in contacts.iter().enumerate() {
        assert!(
            !contact.intervals.is_empty(),
            "no complete support interval on side {side}"
        );
        for &(h, v) in &contact.intervals {
            peak = peak.max(h);
            rise = rise.max(v);
        }
        println!(
            "actor={run:?} speed={speed:.4} side={side} support excursions (horizontal, vertical metres) {:?}",
            contact.intervals
        );
    }
    host.shutdown().unwrap();
    (peak, rise)
}

fn check_gaits(assets: &Path, folder: &Path) {
    for (base_speed, sprinting) in [(2., false), (3., false), (4.05, false), (3., true)] {
        let (horizontal, vertical) = measure(
            GaitRun::Player {
                walk_speed: base_speed,
                sprinting,
            },
            assets,
            folder,
        );
        assert!(
            horizontal < 0.05 && vertical < 0.05,
            "planted drift at walk setting {base_speed}, sprint={sprinting}: horizontal {horizontal} m, vertical {vertical} m"
        );
    }
    let (horizontal, vertical) = measure(GaitRun::NavigatingNpc, assets, folder);
    assert!(
        horizontal < 0.05 && vertical < 0.05,
        "navigating NPC planted drift: horizontal {horizontal} m, vertical {vertical} m"
    );
}

#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn planted_street_feet_track_actual_walking_and_sprinting_motors() {
    let (folder, assets) = fixture();
    check_gaits(&assets, &folder);
    fs::remove_dir_all(folder).unwrap();
}

#[cfg(feature = "asset-tools")]
#[test]
#[ignore = "requires a DirectX 12 adapter"]
fn cooked_street_foot_plants_match_motor_trajectories_without_source_files() {
    let (folder, assets) = fixture();
    let root = AssetRoot::discover(Some(&assets)).unwrap();
    let pack = folder.join("street.pak");
    let mut output = fs::File::create_new(&pack).unwrap();
    asset_tools::build_pack_with_registry(
        &root,
        &AssetRegistry::scan(&root).unwrap(),
        &folder.join("cook"),
        &Default::default(),
        engine_street::registry().unwrap(),
        &mut output,
    )
    .unwrap();
    drop(output);
    fs::remove_dir_all(&assets).unwrap();
    check_gaits(&pack, &folder);
    fs::remove_dir_all(folder).unwrap();
}
