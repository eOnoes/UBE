//! Non-windowed CLI for the first engine movement replay stage.
use engine::input::{InputBinding, InputKey, InputMap, InputSystem, actions};
use engine::playtest::{
    PlaytestAssertion, PlaytestError, PlaytestScenario, ReplayInput, record_playtest,
    replay_playtest, write_failure_new, write_json_new,
};
use engine::{BoxCollider, CameraMode, CharacterConfig, PlayerStance, Scene, Transform};
use std::{path::Path, process::ExitCode};
fn invalid(s: impl Into<String>) -> PlaytestError {
    PlaytestError::Invalid(s.into())
}
fn fixture(path: &Path) -> Result<(), PlaytestError> {
    std::fs::create_dir(path)?;
    for custom in [false, true] {
        let mut scene = Scene::new();
        let floor = scene
            .try_spawn(Transform::default().with_translation([0., -0.1, 0.]))
            .map_err(|e| invalid(e.to_string()))?;
        if !scene.set_collider(
            floor,
            Some(BoxCollider::new([20., 0.1, 20.]).map_err(|e| invalid(e.to_string()))?),
        ) {
            return Err(invalid("floor fixture failed"));
        }
        let wall = scene
            .try_spawn(Transform::default().with_translation([0., 1., -2.]))
            .map_err(|e| invalid(e.to_string()))?;
        if !scene.set_collider(
            wall,
            Some(BoxCollider::new([2., 1., 0.15]).map_err(|e| invalid(e.to_string()))?),
        ) {
            return Err(invalid("wall fixture failed"));
        }
        let character = if custom {
            CharacterConfig {
                capsule_radius: 0.35,
                standing_half_height: 0.7,
                crouching_half_height: 0.3,
                walk_speed: 4.,
                gravity: -24.,
                ..Default::default()
            }
        } else {
            Default::default()
        };
        let height = character.capsule_radius + character.standing_half_height;
        let mut map = InputMap::default();
        map.rebind(actions::CROUCH, InputBinding::Key(InputKey::C))
            .map_err(|e| invalid(e.to_string()))?;
        let mut input = InputSystem::new(map).map_err(|e| invalid(e.to_string()))?;
        let mut inputs = Vec::new();
        for tick in 1..=300 {
            for (at, key, held) in [
                (30, InputKey::W, true),
                (180, InputKey::W, false),
                (70, InputKey::Space, true),
                (71, InputKey::Space, false),
                (200, InputKey::C, true),
                (201, InputKey::C, false),
                (240, InputKey::C, true),
                (241, InputKey::C, false),
                (270, InputKey::V, true),
                (271, InputKey::V, false),
            ] {
                if tick == at {
                    input.key(key, held, false);
                }
            }
            inputs.push(ReplayInput::capture(&input.consume(), [0., 0.])?);
        }
        let spec = PlaytestScenario {
            version: 1,
            seed: 20261116,
            scene: scene
                .to_document()
                .map_err(|error| invalid(error.to_string()))?,
            start: [0., height + 0.01, 3.],
            character,
            camera: Default::default(),
            camera_mode: if custom {
                CameraMode::ThirdPerson
            } else {
                CameraMode::FirstPerson
            },
            inputs,
            assertions: vec![
                PlaytestAssertion::Position {
                    tick: 190,
                    target: [0., height, -1.85 + character.capsule_radius],
                    radius: 0.08,
                },
                PlaytestAssertion::Grounded {
                    tick: 190,
                    expected: true,
                },
                PlaytestAssertion::Stance {
                    tick: 210,
                    expected: PlayerStance::Crouching,
                },
                PlaytestAssertion::Stance {
                    tick: 250,
                    expected: PlayerStance::Standing,
                },
            ],
        };
        spec.save_new(path.join(if custom {
            "custom.json"
        } else {
            "default.json"
        }))?;
    }
    Ok(())
}
pub fn run() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(2).collect();
    if args.len() == 2 && args[0] == "fixture" {
        return match fixture(Path::new(&args[1])) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::FAILURE
            }
        };
    }
    if args.len() != 4 || (args[0] != "record" && args[0] != "replay") {
        eprintln!(
            "usage: --playtest fixture NEW_DIR | --playtest record|replay SCENARIO TRACE NEW_REPORT"
        );
        return ExitCode::FAILURE;
    }
    let report = Path::new(&args[3]);
    let result = PlaytestScenario::load(Path::new(&args[1])).and_then(|spec| {
        if args[0] == "record" {
            record_playtest(&spec, Path::new(&args[2]))
        } else {
            replay_playtest(&spec, Path::new(&args[2]))
        }
    });
    match result {
        Ok(result) => {
            if let Err(error) = write_json_new(report, &result) {
                eprintln!("{error}");
                return ExitCode::FAILURE;
            }
            println!(
                "PLAYTEST_RESULT passed={} ticks={} report={}",
                result.passed,
                result.completed_ticks,
                report.display()
            );
            if result.passed {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            }
        }
        Err(error) => {
            if let Err(write_error) = write_failure_new(report, &error) {
                eprintln!("{write_error}");
            }
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
