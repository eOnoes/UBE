//! Spatial audio parameters shared by authored scenes and the mixer.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DistanceRolloff {
    #[default]
    Linear,
    InverseSquare,
}

pub fn valid_distance_range(min: f32, max: f32) -> bool {
    min > 0.0 && min < max && max <= 1e6
}

pub fn valid_voice_gain(gain: f32) -> bool {
    (0.0..=4.0).contains(&gain)
}
