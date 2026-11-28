use engine::{
    AppConfig, CameraMode, CharacterConfig, GameFeedback, GamePlugin, HudModel, HudPanel,
    PlayerSnapshot, Scene,
};
use std::{error::Error, process::ExitCode, time::Duration};

#[derive(Default)]
struct CourseCheck {
    tick: u64,
    curb: bool,
    stairs: bool,
    airborne_descent: u32,
}
impl GamePlugin for CourseCheck {
    fn hud(&self) -> HudModel {
        HudModel {
            panels: vec![HudPanel {
                title: "UBE movement course".into(),
                lines: vec![
                    "Gold: curb/stairs. Green: ramps. Red: high obstacle.".into(),
                    "WASD move | hold RMB look | V camera | Space jump".into(),
                ],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[allow(deprecated)] // Intentionally exercise the compatibility no-op.
    fn fixed_update(
        &mut self,
        _scene: &mut Scene,
        _step: Duration,
        player: PlayerSnapshot,
    ) -> GameFeedback {
        self.tick += 1;
        if self.tick == 2 {
            eprintln!("STREET legacy-physics-flag");
            return GameFeedback {
                physics_changed: true,
                ..GameFeedback::default()
            };
        }
        let [_, y, z] = player.position;
        if z < 2.8 && y > 1.05 && !self.curb {
            self.curb = true;
            eprintln!("STREET curb-passed");
        }
        if z < 0.8 && y > 1.35 && !self.stairs {
            self.stairs = true;
            eprintln!("STREET stairs-passed");
        }
        if (-3.0..-1.4).contains(&z) && !player.grounded {
            self.airborne_descent += 1;
        }
        if self.tick.is_multiple_of(15) && tracing::enabled!(tracing::Level::DEBUG) {
            eprintln!(
                "STREET_SAMPLE z={z:.4} y={y:.4} grounded={} descent_air={}",
                player.grounded, self.airborne_descent
            );
        }
        GameFeedback::default()
    }
}
fn run() -> Result<(), Box<dyn Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_target(false)
        .init();
    let no_step = std::env::args().any(|arg| arg == "--no-step");
    let character = CharacterConfig {
        walk_speed: 2.5,
        step_height: if no_step { 0.0 } else { 0.3 },
        ..CharacterConfig::default()
    };
    engine::run(
        AppConfig::new(if no_step {
            "UBE Street Blockout - no-step"
        } else {
            "UBE Street Blockout"
        })
        .with_scene_path("assets/scenes/street-blockout.scene.json")
        .with_character(character)
        .with_camera_mode(CameraMode::ThirdPerson)
        .with_game_plugin(CourseCheck::default())
        .with_workspace_scene_path("artifacts/runtime/street.scene.json")
        .without_audio(),
    )?;
    Ok(())
}
fn main() -> ExitCode {
    if let Err(error) = run() {
        eprintln!("error: {error}");
        let mut source = error.source();
        while let Some(error) = source {
            eprintln!("caused by: {error}");
            source = error.source();
        }
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
