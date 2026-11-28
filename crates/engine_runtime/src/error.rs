use std::error::Error;

use engine_audio::AudioError;
use engine_platform::PlatformError;
use engine_render::RenderError;
use engine_scene::SceneFileError;
use thiserror::Error;

/// A fatal error that prevented the runtime from completing normally.
#[derive(Debug, Error)]
#[error("engine runtime failed")]
pub struct RuntimeError {
    #[source]
    source: Box<dyn Error + Send + Sync + 'static>,
}

#[derive(Debug, Error)]
#[error("graphics startup failed: {0}")]
struct GraphicsStartupFailure(#[source] RenderError);

impl RuntimeError {
    pub(crate) fn graphics_startup(error: RenderError) -> Self {
        match error {
            RenderError::Adapter(_)
            | RenderError::Device(_)
            | RenderError::SurfaceCreation(_)
            | RenderError::UnsupportedSurface => Self {
                source: Box::new(GraphicsStartupFailure(error)),
            },
            other => Self::render(other),
        }
    }

    pub(crate) fn graphics_startup_cause(&self) -> Option<&RenderError> {
        self.source
            .downcast_ref::<GraphicsStartupFailure>()
            .map(|failure| &failure.0)
    }
    #[cfg(feature = "playtest-headless")]
    pub(crate) fn camera_obstruction(error: engine_physics::PhysicsQueryError) -> Self {
        Self {
            source: Box::new(error),
        }
    }
    pub(crate) fn user_data(error: crate::user_data::UserDataError) -> Self {
        Self {
            source: Box::new(error),
        }
    }
    pub(crate) fn component(error: crate::ComponentError) -> Self {
        Self {
            source: Box::new(error),
        }
    }
    pub(crate) fn playtest(error: crate::playtest::PlaytestError) -> Self {
        Self {
            source: Box::new(error),
        }
    }
    pub(crate) fn asset_server(error: engine_assets::ServerError) -> Self {
        Self {
            source: Box::new(error),
        }
    }
    pub(crate) fn asset_settings(message: &str) -> Self {
        Self {
            source: Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                message.to_owned(),
            )),
        }
    }
    pub(crate) fn registry(error: engine_assets::RegistryError) -> Self {
        Self {
            source: Box::new(error),
        }
    }
    pub(crate) fn font(message: String) -> Self {
        Self {
            source: Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                message,
            )),
        }
    }

    pub(crate) fn asset_path(error: engine_assets::AssetPathError) -> Self {
        Self {
            source: Box::new(error),
        }
    }

    pub(crate) fn settings(error: engine_core::SettingsError) -> Self {
        Self {
            source: Box::new(error),
        }
    }

    pub(crate) fn ui_scale() -> Self {
        Self {
            source: Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "UI scale must be finite in 0.5..=3.0",
            )),
        }
    }

    pub(crate) fn input(error: crate::input::InputError) -> Self {
        Self {
            source: Box::new(error),
        }
    }

    pub(crate) fn character(error: engine_physics::CharacterConfigError) -> Self {
        Self {
            source: Box::new(error),
        }
    }

    pub(crate) fn platform(error: PlatformError) -> Self {
        Self {
            source: Box::new(error),
        }
    }

    pub(crate) fn scene(error: SceneFileError) -> Self {
        Self {
            source: Box::new(error),
        }
    }

    pub(crate) fn audio_settings(error: engine_audio::AudioOutputSettingsError) -> Self {
        Self {
            source: Box::new(error),
        }
    }

    pub(crate) fn audio(error: AudioError) -> Self {
        Self {
            source: Box::new(error),
        }
    }

    pub(crate) fn render(error: RenderError) -> Self {
        Self {
            source: Box::new(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn graphics_notice_distinguishes_initialization_from_bad_content_or_later_failures() {
        for error in [
            RenderError::Adapter("no compatible adapter".into()),
            RenderError::Device("device unavailable".into()),
            RenderError::SurfaceCreation("no display".into()),
            RenderError::UnsupportedSurface,
        ] {
            let detail = error.to_string();
            let error = RuntimeError::graphics_startup(error);
            assert_eq!(error.graphics_startup_cause().unwrap().to_string(), detail);
        }
        for error in [
            RuntimeError::graphics_startup(RenderError::TextureTooLarge {
                mesh: "oversize".into(),
                width: 8192,
                height: 8192,
                limit: 4096,
            }),
            RuntimeError::render(RenderError::Gpu("lost during play".into())),
            RuntimeError::asset_settings("invalid game asset"),
        ] {
            assert!(error.graphics_startup_cause().is_none());
        }
    }
}
