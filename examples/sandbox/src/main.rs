mod audio_lab;
#[cfg(feature = "playtest-headless")]
mod headless;
mod live;
mod playtest;
use std::error::Error;
use std::process::ExitCode;
use tracing_subscriber::prelude::*;

use engine::{AppConfig, ENGINE_NAME, RELEASE_VERSION, Scene};

fn orbit_demo() -> impl FnMut(&mut Scene, std::time::Duration) {
    move |scene, step| {
        let Some(model) = scene
            .entities()
            .into_iter()
            .find(|e| scene.model(*e).is_some())
        else {
            return;
        };
        let root = scene.parent(model).unwrap_or(model);
        if let Some(transform) = scene.local_transform(root) {
            let _ = scene.set_local_transform(root, transform.rotated_y(step.as_secs_f32() * 0.6));
        }
    }
}

fn main() -> ExitCode {
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--playtest")
    {
        return playtest::run();
    }
    let log_capture = std::env::args_os()
        .any(|arg| arg == "--assert-no-errors")
        .then(engine::playtest::logs::LogCapture::new);
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let logging = if let Some(capture) = &log_capture {
        tracing_subscriber::registry()
            .with(capture.layer())
            .with(
                tracing_subscriber::fmt::layer()
                    .with_target(false)
                    .with_filter(filter),
            )
            .try_init()
            .map_err(|error| error.to_string())
    } else {
        tracing_subscriber::fmt()
            .with_env_filter(filter)
            .with_target(false)
            .try_init()
            .map_err(|error| error.to_string())
    };
    if let Err(error) = logging {
        eprintln!("logging setup failed: {error}");
        return ExitCode::FAILURE;
    }
    let mut config = AppConfig::new(format!("{ENGINE_NAME} Sandbox — {RELEASE_VERSION}"))
        .with_scene_update(orbit_demo());
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--headless")
    {
        #[cfg(feature = "playtest-headless")]
        {
            return headless::run(config, log_capture);
        }
        #[cfg(not(feature = "playtest-headless"))]
        {
            eprintln!(
                "headless: rebuild with --features playtest-headless to enable scripted game checks"
            );
            return ExitCode::FAILURE;
        }
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--audio-lab")
    {
        config = match audio_lab::configuration() {
            Ok(config) => config,
            Err(error) => {
                eprintln!("audio lab: {error}");
                return ExitCode::FAILURE;
            }
        };
    } else if std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--record" || arg == "--replay")
    {
        config =
            match live::configuration(config, std::env::args_os().skip(1).collect(), log_capture) {
                Ok(config) => config,
                Err(error) => {
                    eprintln!("live playtest: {error}");
                    return ExitCode::FAILURE;
                }
            };
    } else {
        if let Some(scene_path) = std::env::args_os().nth(1) {
            config = config.with_scene_path(scene_path);
        }
        if let Some(audio_path) = std::env::args_os().nth(2) {
            config = config.with_footstep_sound_path(audio_path);
        }
    }
    if let Err(error) = engine::run(config) {
        eprintln!("error: {error}");
        let mut source = error.source();
        while let Some(error) = source {
            eprintln!("caused by: {error}");
            source = error.source();
        }
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::{ModelReference, Transform};
    use std::time::Duration;

    fn scene(transform: Transform) -> Scene {
        let mut scene = Scene::new();
        let root = scene.spawn(transform);
        scene.set_model(
            root,
            Some(ModelReference::new("assets/models/BoxTextured.glb").unwrap()),
        );
        scene
    }

    #[test]
    fn demo_rotation_preserves_reloaded_root_transform_with_reused_handles() {
        let mut update = orbit_demo();
        let mut original = scene(Transform::default());
        update(&mut original, Duration::from_secs_f32(1.0 / 60.0));
        let loaded = Transform::default()
            .with_translation([3.0, 2.0, 1.0])
            .with_scale(2.0)
            .with_rotation_y(0.7);
        let mut replacement = scene(loaded);
        assert_eq!(original.entities(), replacement.entities());
        let step = Duration::from_secs_f32(1.0 / 60.0);
        update(&mut replacement, step);
        let actual = replacement
            .local_transform(replacement.entities()[0])
            .unwrap();
        assert_eq!(actual.translation, loaded.translation);
        assert_eq!(actual.scale, loaded.scale);
        assert_eq!(
            actual.rotation,
            loaded.rotated_y(step.as_secs_f32() * 0.6).rotation
        );
    }
}
