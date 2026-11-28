use super::*;
use engine::playtest::{
    ReplayInput,
    headless::{self, HeadlessOptions, HeadlessScript},
    live::LiveSessionConfig,
    logs::LogCapture,
    scene_assertions::{SceneAssertion, SceneCheck},
    screenshots::{ImageTolerance, ScreenshotRequest},
};
use tracing_subscriber::prelude::*;

const CHILD: &str = "UBE_DEPOT_SURVIVAL_REPLAY";
const LAP: u64 = 900;
const EAST: u64 = 360;
const WEST: u64 = EAST + 410;

fn route_inputs(ticks: u64) -> Vec<ReplayInput> {
    let mut input = InputSystem::new(input_map().unwrap()).unwrap();
    let mut previous = [false; 3];
    (1..=ticks)
        .map(|tick| {
            let westbound = tick > EAST && (tick - EAST - 1) % LAP < WEST - EAST;
            let loot = tick == 1 || tick == WEST || tick == WEST + 30 * LAP;
            let down = [westbound, !westbound, loot];
            for ((key, pressed), before) in [InputKey::A, InputKey::D, InputKey::E]
                .into_iter()
                .zip(down)
                .zip(previous)
            {
                if pressed != before {
                    input.key(key, pressed, false);
                }
            }
            previous = down;
            ReplayInput::capture(&input.consume(), [0., 0.]).unwrap()
        })
        .collect()
}

fn run_child(out: &Path, mode: &str, ticks: u64, checkpoint: u64) {
    let game: Authored =
        serde_json::from_slice(&fs::read(out.join("route.json")).unwrap()).unwrap();
    let root = AssetRoot::discover(Some(&out.join("assets.pak"))).unwrap();
    let trace = out.join("route.jsonl");
    let report_file = out.join(format!("{mode}.json"));
    let record = mode == "record";
    let broken = mode == "broken";
    let mut checks = vec![];
    let mut entity = |tick, label: &str, id, exists| {
        checks.push(SceneAssertion {
            label: label.into(),
            tick,
            check: SceneCheck::Entity { id, exists },
        })
    };
    entity(1, "western door available", game.game.door.id(), true);
    entity(
        EAST,
        "eastern wall stops the crossing",
        game.wall.id(),
        true,
    );
    entity(
        EAST,
        "west evicted at eastern stop",
        game.game.door.id(),
        false,
    );
    entity(
        checkpoint + 1,
        "eastern wall after save and restore",
        game.wall.id(),
        true,
    );
    if broken {
        entity(3, "deliberately wrong eastern wall", game.wall.id(), true);
    }
    for (tick, supplies) in [(1, 9), (WEST, 8), (WEST + 30 * LAP, 7)] {
        if tick > ticks {
            continue;
        }
        checks.push(SceneAssertion {
            label: format!("remaining supplies at {tick}"),
            tick,
            check: SceneCheck::Component {
                owner: game.game.supplies.id(),
                type_name: Container::TYPE_NAME.into(),
                present: true,
                expected: json!({"partner":"5","supplies":supplies}),
            },
        });
    }
    let shot_ticks = [1, EAST, checkpoint + 1, ticks];
    let shots = shot_ticks
        .into_iter()
        .map(|tick| {
            let shot =
                ScreenshotRequest::new(tick, out.join(format!("{mode}-{tick}.png")), 320, 240);
            if record || broken {
                shot
            } else {
                shot.compare_to(
                    out.join(format!("record-{tick}.png")),
                    ImageTolerance::default(),
                )
            }
        })
        .collect();
    let capture = LogCapture::new();
    tracing_subscriber::registry()
        .with(capture.layer())
        .try_init()
        .unwrap();
    let session = if record {
        LiveSessionConfig::record(&trace, &report_file, ticks as usize)
    } else {
        LiveSessionConfig::replay(&trace, &report_file)
    };
    let config = game
        .config(&root, out, SaveHandle::new())
        .with_simulation_seed(7301)
        .with_playtest_session(
            session
                .with_scene_assertions(checks)
                .with_screenshots(shots)
                .with_log_assertions(capture),
        );
    let inputs = if record { route_inputs(ticks) } else { vec![] };
    let report = headless::run_with_checkpoint(
        config,
        HeadlessScript::new([-4., 1., 0.5], inputs),
        HeadlessOptions {
            max_wall_time: Duration::from_secs(3600),
        },
        if mode == "wrong-boundary" {
            checkpoint + 1
        } else {
            checkpoint
        },
    );
    if mode == "wrong-boundary" {
        let error = report.unwrap_err();
        assert!(
            format!("{error:?}").contains("identity mismatch"),
            "{error:?}"
        );
        return;
    }
    let report = report.unwrap();
    if broken {
        assert!(report.checkpoint.is_none());
        assert!(!report.passed);
        assert_eq!(report.completed_ticks, 3, "{:?}", report.error);
        assert!(
            report
                .scene_assertions
                .iter()
                .any(|a| a.tick == 3 && a.checked && !a.passed)
        );
    } else {
        assert!(
            report.passed,
            "{:?} {:?}",
            report.error, report.first_divergence
        );
        assert_eq!(report.completed_ticks, ticks);
        let receipt = report.checkpoint.unwrap();
        assert_eq!(receipt.completed_tick, checkpoint);
        assert_eq!(receipt.generation, 1);
        assert_eq!(receipt.snapshot_sha256.len(), 64);
        assert_eq!(report.screenshots.len(), 4);
        assert!(report.log_assertion.unwrap().passed);
    }
}

fn verify_route(trace: &Path, ticks: u64) {
    use std::io::{BufRead, BufReader};
    let mut arrivals = 0;
    for (index, line) in BufReader::new(fs::File::open(trace).unwrap())
        .lines()
        .enumerate()
    {
        let line = line.unwrap();
        let tick = index as u64;
        if tick == 0 || tick > ticks {
            continue;
        }
        let east = tick >= EAST && (tick - EAST).is_multiple_of(LAP);
        let west = tick >= WEST && (tick - WEST).is_multiple_of(LAP);
        if !(west || east || tick == 1 || tick == ticks) {
            continue;
        }
        let frame: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(frame["data"]["tick"], tick);
        let after = &frame["data"]["after"];
        let x = after["player"]["position"][0].as_f64().unwrap();
        if west || east {
            let expected = if west { -13.0..-6.0 } else { 10.5..11.8 };
            assert!(
                expected.contains(&x),
                "tick {tick}: x={x}, expected {expected:?}"
            );
            arrivals += 1;
        }
        let inventory: LootDoor =
            serde_json::from_str(after["game_state"].as_str().unwrap()).unwrap();
        let expected = 1 + u32::from(tick >= WEST) + u32::from(tick >= WEST + 30 * LAP);
        assert_eq!(
            inventory.carried_supplies, expected,
            "inventory at tick {tick}"
        );
    }
    assert_eq!(
        arrivals,
        (ticks - EAST) / LAP + 1 + (ticks - WEST) / LAP + 1
    );
}
fn exercise(test: &str, ticks: u64, checkpoint: u64) {
    if let Ok(out) = std::env::var(CHILD) {
        run_child(
            Path::new(&out),
            &std::env::var("UBE_DEPOT_REPLAY_MODE").unwrap(),
            ticks,
            checkpoint,
        );
        return;
    }
    let out = output();
    let root = source_with_prop(&out);
    let authored = author(&root, &out);
    fs::write(
        out.join("route.json"),
        serde_json::to_vec(&authored).unwrap(),
    )
    .unwrap();
    let pack = out.join("assets.pak");
    asset_tools::build_pack_with_registry(
        &root,
        &AssetRegistry::scan(&root).unwrap(),
        &out.join("cook"),
        &Default::default(),
        registry().unwrap(),
        &mut fs::File::create_new(&pack).unwrap(),
    )
    .unwrap();
    drop(root);
    fs::rename(out.join("source"), out.join("source-offline")).unwrap();
    println!("DEPOT_SURVIVAL {}", out.display());
    for mode in ["record", "replay", "broken", "wrong-boundary"] {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                test.split_once("::").unwrap().1,
                "--ignored",
                "--nocapture",
            ])
            .env(CHILD, &out)
            .env("UBE_DEPOT_REPLAY_MODE", mode)
            .output()
            .unwrap();
        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains("1 passed"),
            "{mode} {} {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    verify_route(&out.join("route.jsonl"), ticks);
}
#[test]
#[ignore = "packed survival-route checkpoint, short regression"]
fn short_survival_route_checkpoint() {
    exercise(
        concat!(module_path!(), "::short_survival_route_checkpoint"),
        1350,
        EAST,
    );
}
#[test]
#[ignore = "15 simulated minutes of repeated supply runs, disk checkpoint and cold-process replay"]
fn fifteen_minute_survival_route_checkpoint() {
    exercise(
        concat!(module_path!(), "::fifteen_minute_survival_route_checkpoint"),
        54_000,
        EAST + 30 * LAP,
    );
}
