mod asset_id;
pub mod audio;
mod fixed_step;
pub use asset_id::{AssetId, AssetIdError};
mod frame_stats;
mod identity;

pub use fixed_step::{FixedStep, StepOutcome};
pub use frame_stats::{
    FRAME_BUDGET_LIMITS_US, FrameStatistics, FrameStats, FrameTimeDistribution, FrameTimeHistogram,
};
pub use identity::{CARGO_PACKAGE_VERSION, ENGINE_NAME, ENGINE_SHORT_NAME, RELEASE_VERSION};

mod settings;
pub use settings::{
    AntiAliasing, CameraCollisionConfig, CameraConfig, PresentPreference, PresentationMode,
    PresentationStatus, RenderSettings, SettingsError, SunShadowSettings, ValidatedCameraConfig,
    WindowMode, WindowSettings,
};

mod model_pose;
pub use model_pose::{
    AffineTransform, MAX_MODEL_POSE_EDITS, ModelNodeSelector, ModelNodeTransform, ModelPose,
    ModelPoseError,
};
