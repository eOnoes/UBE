/// Persistent posture, shared by scene authoring and the native controller.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum PlayerStance {
    #[default]
    Standing,
    Crouching,
    Prone,
}
impl PlayerStance {
    pub fn label(self) -> &'static str {
        match self {
            Self::Standing => "Standing",
            Self::Crouching => "Crouching",
            Self::Prone => "Prone",
        }
    }
}

use thiserror::Error;

/// Character dimensions in metres, speeds in metres/second and slopes in degrees.
/// Public builders are checked before a runtime window or physics world is created.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CharacterConfig {
    pub capsule_radius: f32,
    pub standing_half_height: f32,
    pub crouching_half_height: f32,
    pub prone_half_height: f32,
    pub walk_speed: f32,
    pub sprint_multiplier: f32,
    pub crouch_multiplier: f32,
    pub prone_multiplier: f32,
    pub jump_speed: f32,
    pub gravity: f32,
    pub max_fall_speed: f32,
    pub sprint_energy_capacity: f32,
    pub sprint_energy_drain: f32,
    pub sprint_energy_recovery: f32,
    /// Zero disables automatic step-up.
    pub step_height: f32,
    pub step_min_width: f32,
    pub max_climb_angle_degrees: f32,
    pub min_slide_angle_degrees: f32,
    /// Zero disables ground snapping.
    pub snap_distance: f32,
    pub standing_eye_height: f32,
    pub crouching_eye_height: f32,
    pub prone_eye_height: f32,
}

impl Default for CharacterConfig {
    fn default() -> Self {
        Self {
            capsule_radius: 0.3,
            standing_half_height: 0.6,
            crouching_half_height: 0.35,
            prone_half_height: 0.05,
            walk_speed: 3.0,
            sprint_multiplier: 1.7,
            crouch_multiplier: 0.5,
            prone_multiplier: 0.25,
            jump_speed: 7.0,
            gravity: -20.0,
            max_fall_speed: 40.0,
            sprint_energy_capacity: 100.0,
            sprint_energy_drain: 22.0,
            sprint_energy_recovery: 16.0,
            step_height: 0.3,
            step_min_width: 0.15,
            max_climb_angle_degrees: 45.0,
            min_slide_angle_degrees: 30.0,
            snap_distance: 0.3,
            standing_eye_height: 1.62,
            crouching_eye_height: 1.10,
            prone_eye_height: 0.45,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
#[error("invalid character setting {field}: {reason}")]
pub struct CharacterConfigError {
    pub field: &'static str,
    pub reason: &'static str,
}

impl CharacterConfig {
    /// Physical capsule centre above the feet, for a validated configuration.
    pub fn capsule_center_height(self, stance: PlayerStance) -> f32 {
        self.capsule_radius
            + match stance {
                PlayerStance::Standing => self.standing_half_height,
                PlayerStance::Crouching => self.crouching_half_height,
                PlayerStance::Prone => self.prone_half_height,
            }
    }

    /// Desired first-person eye position above the feet.
    pub fn eye_height(self, stance: PlayerStance) -> f32 {
        match stance {
            PlayerStance::Standing => self.standing_eye_height,
            PlayerStance::Crouching => self.crouching_eye_height,
            PlayerStance::Prone => self.prone_eye_height,
        }
    }

    pub fn validate(&self) -> Result<(), CharacterConfigError> {
        let range = |field, value: f32, min, max| {
            if value.is_finite() && value >= min && value <= max {
                Ok(())
            } else {
                Err(CharacterConfigError {
                    field,
                    reason: "value must be finite and inside the documented physical range",
                })
            }
        };
        range("capsule_radius", self.capsule_radius, 0.001, 10.0)?;
        for (field, value) in [
            ("standing_half_height", self.standing_half_height),
            ("crouching_half_height", self.crouching_half_height),
            ("prone_half_height", self.prone_half_height),
        ] {
            range(field, value, 0.0, 100.0)?;
        }
        if self.standing_half_height < self.crouching_half_height
            || self.crouching_half_height < self.prone_half_height
        {
            return Err(CharacterConfigError {
                field: "stance heights",
                reason: "standing must be at least crouching, and crouching at least prone",
            });
        }
        for (field, value, max) in [
            ("walk_speed", self.walk_speed, 1000.0),
            ("sprint_multiplier", self.sprint_multiplier, 100.0),
            ("crouch_multiplier", self.crouch_multiplier, 100.0),
            ("prone_multiplier", self.prone_multiplier, 100.0),
            ("jump_speed", self.jump_speed, 1000.0),
            ("max_fall_speed", self.max_fall_speed, 1000.0),
            ("sprint_energy_capacity", self.sprint_energy_capacity, 1.0e6),
            ("sprint_energy_drain", self.sprint_energy_drain, 1.0e6),
            ("sprint_energy_recovery", self.sprint_energy_recovery, 1.0e6),
            ("step_min_width", self.step_min_width, 100.0),
            (
                "max_climb_angle_degrees",
                self.max_climb_angle_degrees,
                89.9,
            ),
            (
                "min_slide_angle_degrees",
                self.min_slide_angle_degrees,
                90.0,
            ),
            ("snap_distance", self.snap_distance, 100.0),
        ] {
            range(field, value, 0.0, max)?;
        }
        range("gravity", self.gravity, -1000.0, -0.001)?;
        range(
            "step_height",
            self.step_height,
            0.0,
            2.0 * (self.capsule_radius + self.standing_half_height),
        )?;
        if self.step_height > 0.0 && self.step_min_width <= 0.0 {
            return Err(CharacterConfigError {
                field: "step_min_width",
                reason: "must be positive when autostep is enabled",
            });
        }
        for (field, eye, half) in [
            (
                "standing_eye_height",
                self.standing_eye_height,
                self.standing_half_height,
            ),
            (
                "crouching_eye_height",
                self.crouching_eye_height,
                self.crouching_half_height,
            ),
            (
                "prone_eye_height",
                self.prone_eye_height,
                self.prone_half_height,
            ),
        ] {
            range(field, eye, 0.0, 2.0 * (self.capsule_radius + half))?;
        }
        if self.standing_eye_height < self.crouching_eye_height
            || self.crouching_eye_height < self.prone_eye_height
        {
            return Err(CharacterConfigError {
                field: "eye heights",
                reason: "standing must be at least crouching, and crouching at least prone",
            });
        }
        Ok(())
    }
}

/// Internal cross-crate proof: immutable settings checked before runtime startup.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ValidatedCharacterConfig(CharacterConfig);
impl TryFrom<CharacterConfig> for ValidatedCharacterConfig {
    type Error = CharacterConfigError;
    fn try_from(config: CharacterConfig) -> Result<Self, Self::Error> {
        config.validate()?;
        Ok(Self(config))
    }
}
impl ValidatedCharacterConfig {
    pub fn config(self) -> CharacterConfig {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_and_explicitly_disabled_features_validate() {
        CharacterConfig::default().validate().unwrap();
        CharacterConfig {
            step_height: 0.0,
            step_min_width: 0.0,
            snap_distance: 0.0,
            jump_speed: 0.0,
            walk_speed: 0.0,
            sprint_energy_capacity: 0.0,
            ..CharacterConfig::default()
        }
        .validate()
        .unwrap();
    }
    #[test]
    fn bad_values_report_the_field_without_constructing_physics() {
        for bad in [f32::NAN, f32::INFINITY, -1.0, 0.0] {
            assert_eq!(
                CharacterConfig {
                    capsule_radius: bad,
                    ..CharacterConfig::default()
                }
                .validate()
                .unwrap_err()
                .field,
                "capsule_radius"
            );
        }
        assert!(
            CharacterConfig {
                gravity: 1.0,
                ..CharacterConfig::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            CharacterConfig {
                prone_half_height: 2.0,
                ..CharacterConfig::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            CharacterConfig {
                standing_eye_height: 20.0,
                ..CharacterConfig::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            CharacterConfig {
                max_climb_angle_degrees: 90.0,
                ..CharacterConfig::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            CharacterConfig {
                step_min_width: 0.0,
                ..CharacterConfig::default()
            }
            .validate()
            .is_err()
        );
    }
}
