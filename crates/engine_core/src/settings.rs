//! Backend-neutral startup configuration and validation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SettingsError {
    pub field: &'static str,
    pub reason: &'static str,
}
impl std::fmt::Display for SettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "invalid {}: {}", self.field, self.reason)
    }
}
impl std::error::Error for SettingsError {}
fn invalid(field: &'static str, reason: &'static str) -> SettingsError {
    SettingsError { field, reason }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum WindowMode {
    #[default]
    Windowed,
    Maximized,
    BorderlessFullscreen,
}
/// Startup client size in logical pixels (native display scaling applies).
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowSettings {
    pub width: u32,
    pub height: u32,
    pub resizable: bool,
    pub mode: WindowMode,
}
impl Default for WindowSettings {
    fn default() -> Self {
        Self {
            width: 800,
            height: 600,
            resizable: true,
            mode: WindowMode::Windowed,
        }
    }
}
impl WindowSettings {
    pub fn validate(self) -> Result<(), SettingsError> {
        if !(1..=8192).contains(&self.width) || !(1..=8192).contains(&self.height) {
            return Err(invalid(
                "window size",
                "logical width and height must be in 1..=8192",
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub enum PresentPreference {
    #[default]
    Vsync,
    Uncapped,
    Mailbox,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PresentationMode {
    Fifo,
    FifoRelaxed,
    Immediate,
    Mailbox,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PresentationStatus {
    pub requested: PresentPreference,
    pub actual: PresentationMode,
    pub fallback: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SunShadowSettings {
    /// Use three overlapping distance ranges, each with its own 2048-square depth map.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cascades: bool,
    /// Maximum receiver distance from the camera in metres.
    pub distance: f32,
    /// Depth comparison offset in normalized light-space depth (0..=0.01).
    pub depth_bias: f32,
    /// Offset along the surface normal in metres at grazing light angles.
    pub normal_bias: f32,
}
impl SunShadowSettings {
    pub fn map_count(self) -> usize {
        if self.cascades { 3 } else { 1 }
    }
}
impl Default for SunShadowSettings {
    fn default() -> Self {
        Self {
            cascades: false,
            distance: 32.,
            depth_bias: 0.00015,
            normal_bias: 0.025,
        }
    }
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum AntiAliasing {
    #[default]
    Off,
    /// Four-sample HDR rendering, with FXAA on adapters lacking the required attachments.
    Msaa4,
    Fxaa,
}
impl AntiAliasing {
    fn is_off(&self) -> bool {
        *self == Self::Off
    }
    pub fn sample_count(self) -> u32 {
        if self == Self::Msaa4 { 4 } else { 1 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RenderSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sun_shadow: Option<SunShadowSettings>,
    /// Shadow the first active camera-mounted spotlight with a 1024-square map.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flashlight_shadow: bool,
    /// Draw the environment gradient and directional sun into the HDR background.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gradient_sky: bool,
    #[serde(default, skip_serializing_if = "AntiAliasing::is_off")]
    pub anti_aliasing: AntiAliasing,
    pub present_mode: PresentPreference,
    /// Manual exposure compensation in stops. Zero preserves scene exposure.
    #[serde(default)]
    pub exposure_ev: f32,
    /// Zero selects smooth Lambert lighting. Values 2 through 8 select diffuse levels.
    #[serde(default, skip_serializing_if = "smooth_diffuse")]
    pub diffuse_bands: u8,
    /// Linear RGBA, each component finite in 0..=1.
    pub clear_color: [f64; 4],
}
fn smooth_diffuse(bands: &u8) -> bool {
    *bands == 0
}
impl Default for RenderSettings {
    fn default() -> Self {
        Self {
            present_mode: PresentPreference::Vsync,
            exposure_ev: 0.,
            diffuse_bands: 0,
            sun_shadow: None,
            flashlight_shadow: false,
            gradient_sky: false,
            anti_aliasing: AntiAliasing::Off,
            clear_color: [0.05, 0.15, 0.30, 1.0],
        }
    }
}
impl RenderSettings {
    pub fn shadow_map_count(self) -> usize {
        self.sun_shadow.map_or(0, SunShadowSettings::map_count)
            + usize::from(self.flashlight_shadow)
    }
    pub fn validate(self) -> Result<(), SettingsError> {
        if let Some(s) = self.sun_shadow
            && (!(1.0..=256.0).contains(&s.distance)
                || !(0.0..=0.01).contains(&s.depth_bias)
                || !(0.0..=0.5).contains(&s.normal_bias))
        {
            return Err(invalid(
                "sun shadow",
                "distance must be 1..=256 metres, depth bias 0..=0.01 and normal bias 0..=0.5 metres",
            ));
        }
        if !matches!(self.diffuse_bands, 0 | 2..=8) {
            return Err(invalid(
                "diffuse bands",
                "use 0 for smooth shading or 2..=8 levels",
            ));
        }
        if !(-16.0..=16.0).contains(&self.exposure_ev) {
            return Err(invalid(
                "manual exposure",
                "must be finite within -16..=16 stops",
            ));
        }
        if !self
            .clear_color
            .iter()
            .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
        {
            return Err(invalid(
                "clear color",
                "linear RGBA components must be finite in 0..=1",
            ));
        }
        Ok(())
    }
}
/// Third-person safety and recovery policy. Mask bits share the stable scene
/// collision catalog; defaults select World and Prop, with sensors excluded.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraCollisionConfig {
    pub enabled: bool,
    pub radius: f32,
    pub margin: f32,
    pub recovery_seconds: f32,
    pub fade_start: f32,
    pub fade_end: f32,
    pub mask: u32,
}
impl Default for CameraCollisionConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            radius: 0.15,
            margin: 0.2,
            recovery_seconds: 0.35,
            fade_start: 1.,
            fade_end: 0.25,
            mask: 1 | (1 << 3),
        }
    }
}
impl CameraCollisionConfig {
    pub fn validate(self) -> Result<(), SettingsError> {
        if !self.radius.is_finite()
            || !(0.001..=10.).contains(&self.radius)
            || !self.margin.is_finite()
            || !(0.0..=10.).contains(&self.margin)
            || !self.recovery_seconds.is_finite()
            || !(0.001..=10.).contains(&self.recovery_seconds)
            || !self.fade_start.is_finite()
            || !self.fade_end.is_finite()
            || self.fade_end < 0.
            || self.fade_start <= self.fade_end
            || self.fade_start > 100.
            || self.mask & !((1 << 23) - 1) != 0
        {
            return Err(invalid(
                "camera collision",
                "finite positive radius/recovery, nonnegative margin, ordered fade thresholds and supported layer mask required",
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraConfig {
    /// Older camera payloads explicitly migrate to the default safety policy.
    #[serde(default)]
    pub collision: CameraCollisionConfig,
    pub vertical_fov_degrees: f32,
    pub near_plane: f32,
    pub far_plane: f32,
    pub third_person_distance: f32,
    /// Player-yaw-local right/up/forward target offset, measured from feet.
    pub third_person_target_offset: [f32; 3],
    pub top_down_height: f32,
}
impl Default for CameraConfig {
    fn default() -> Self {
        Self {
            collision: CameraCollisionConfig::default(),
            vertical_fov_degrees: 45.0,
            near_plane: 0.1,
            far_plane: 500.0,
            third_person_distance: 4.5,
            third_person_target_offset: [0.0, 1.25, 0.0],
            top_down_height: 14.0,
        }
    }
}
impl CameraConfig {
    pub fn validate(self) -> Result<(), SettingsError> {
        self.collision.validate()?;
        if !self.vertical_fov_degrees.is_finite()
            || !(1.0..=170.0).contains(&self.vertical_fov_degrees)
        {
            return Err(invalid(
                "camera FOV",
                "vertical degrees must be finite in 1..=170",
            ));
        }
        if !self.near_plane.is_finite()
            || !self.far_plane.is_finite()
            || self.near_plane < 0.001
            || self.far_plane <= self.near_plane
            || self.far_plane > 100_000.0
        {
            return Err(invalid(
                "camera clip planes",
                "0.001 <= near < far <= 100000, both finite",
            ));
        }
        if !self.third_person_distance.is_finite()
            || !(0.05..=10_000.0).contains(&self.third_person_distance)
            || !self.top_down_height.is_finite()
            || !(0.1..=10_000.0).contains(&self.top_down_height)
            || !self
                .third_person_target_offset
                .iter()
                .all(|v| v.is_finite() && v.abs() <= 10_000.0)
        {
            return Err(invalid(
                "camera offsets",
                "finite distance 0.05..=10000, height 0.1..=10000, offset components within +/-10000",
            ));
        }
        Ok(())
    }
}
/// Internal cross-crate proof that startup camera values were validated once.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct ValidatedCameraConfig(CameraConfig);
impl TryFrom<CameraConfig> for ValidatedCameraConfig {
    type Error = SettingsError;
    fn try_from(value: CameraConfig) -> Result<Self, Self::Error> {
        value.validate()?;
        Ok(Self(value))
    }
}
impl ValidatedCameraConfig {
    pub fn config(self) -> CameraConfig {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_are_valid_and_keep_vsync_with_a_500_meter_far_plane() {
        assert!(WindowSettings::default().validate().is_ok());
        assert!(RenderSettings::default().validate().is_ok());
        assert!(CameraConfig::default().validate().is_ok());
        assert_eq!(
            RenderSettings::default().present_mode,
            PresentPreference::Vsync
        );
        assert_eq!(CameraConfig::default().far_plane, 500.0);
    }
    #[test]
    fn windows_and_clear_colors_reject_invalid_values() {
        for width in [0, 8193, u32::MAX] {
            assert!(
                WindowSettings {
                    width,
                    ..Default::default()
                }
                .validate()
                .is_err()
            );
        }
        for v in [f64::NAN, f64::INFINITY, -0.01, 1.01] {
            assert!(
                RenderSettings {
                    clear_color: [v, 0.0, 0.0, 1.0],
                    ..Default::default()
                }
                .validate()
                .is_err()
            );
        }
    }
    #[test]
    fn sun_shadow_is_opt_in_and_rejects_invalid_distance_or_bias() {
        let settings = RenderSettings::default();
        let old = serde_json::to_value(settings).unwrap();
        assert!(old.get("sun_shadow").is_none());
        assert!(old.get("flashlight_shadow").is_none());
        assert!(old.get("gradient_sky").is_none());
        assert!(old.get("anti_aliasing").is_none());
        for mode in [AntiAliasing::Off, AntiAliasing::Msaa4, AntiAliasing::Fxaa] {
            let settings = RenderSettings {
                anti_aliasing: mode,
                ..settings
            };
            assert_eq!(
                serde_json::from_value::<RenderSettings>(serde_json::to_value(settings).unwrap())
                    .unwrap(),
                settings
            );
        }
        assert!(
            !serde_json::from_value::<RenderSettings>(old.clone())
                .unwrap()
                .flashlight_shadow
        );
        let both = RenderSettings {
            flashlight_shadow: true,
            sun_shadow: Some(SunShadowSettings {
                cascades: true,
                ..Default::default()
            }),
            ..settings
        };
        assert_eq!(both.shadow_map_count(), 4);
        assert_eq!(
            serde_json::from_value::<RenderSettings>(serde_json::to_value(both).unwrap()).unwrap(),
            both
        );
        assert!(
            serde_json::from_value::<RenderSettings>(old)
                .unwrap()
                .sun_shadow
                .is_none()
        );
        let check = |shadow| {
            RenderSettings {
                sun_shadow: Some(shadow),
                ..settings
            }
            .validate()
        };
        let valid = SunShadowSettings::default();
        assert!(check(valid).is_ok());
        let legacy = serde_json::to_value(valid).unwrap();
        assert!(legacy.get("cascades").is_none());
        assert_eq!(
            serde_json::from_value::<SunShadowSettings>(legacy)
                .unwrap()
                .map_count(),
            1
        );
        let split = SunShadowSettings {
            cascades: true,
            ..valid
        };
        assert_eq!(
            serde_json::from_value::<SunShadowSettings>(serde_json::to_value(split).unwrap())
                .unwrap()
                .map_count(),
            3
        );
        for distance in [f32::NAN, 0., 257.] {
            assert!(check(SunShadowSettings { distance, ..valid }).is_err());
        }
        for depth_bias in [-0.1, 0.1, f32::NAN] {
            assert!(
                check(SunShadowSettings {
                    depth_bias,
                    ..valid
                })
                .is_err()
            );
        }
        for normal_bias in [-0.1, 0.6, f32::NAN] {
            assert!(
                check(SunShadowSettings {
                    normal_bias,
                    ..valid
                })
                .is_err()
            );
        }
    }
    #[test]
    fn diffuse_bands_preserve_old_settings_and_validate_explicit_choices() {
        let old = serde_json::to_value(RenderSettings::default()).unwrap();
        assert!(old.get("diffuse_bands").is_none());
        let mut settings: RenderSettings = serde_json::from_value(old).unwrap();
        assert_eq!(settings.diffuse_bands, 0);
        for bands in 0..=u8::MAX {
            settings.diffuse_bands = bands;
            assert_eq!(settings.validate().is_ok(), matches!(bands, 0 | 2..=8));
        }
        settings.diffuse_bands = 4;
        let json = serde_json::to_value(settings).unwrap();
        assert_eq!(json["diffuse_bands"], 4);
        assert_eq!(
            serde_json::from_value::<RenderSettings>(json).unwrap(),
            settings
        );
    }
    #[test]
    fn old_render_settings_default_to_zero_ev_and_exposure_is_bounded() {
        let mut json = serde_json::to_value(RenderSettings::default()).unwrap();
        json.as_object_mut().unwrap().remove("exposure_ev");
        let mut settings: RenderSettings = serde_json::from_value(json).unwrap();
        assert_eq!(settings.exposure_ev, 0.);
        for ev in [-16., 0., 16.] {
            settings.exposure_ev = ev;
            assert!(settings.validate().is_ok());
        }
        for ev in [-16.01, 16.01, f32::NAN, f32::INFINITY] {
            settings.exposure_ev = ev;
            assert!(settings.validate().is_err());
        }
    }
    #[test]
    fn invalid_camera_projection_and_offsets_never_validate() {
        for v in [f32::NAN, f32::INFINITY, 0.0, 171.0] {
            assert!(
                CameraConfig {
                    vertical_fov_degrees: v,
                    ..Default::default()
                }
                .validate()
                .is_err()
            );
        }
        for v in [f32::NAN, f32::INFINITY, -1.0, 0.0, 500.0] {
            assert!(
                CameraConfig {
                    near_plane: v,
                    ..Default::default()
                }
                .validate()
                .is_err()
            );
        }
        for v in [f32::NAN, f32::INFINITY, 0.0, 0.1, 100001.0] {
            assert!(
                CameraConfig {
                    far_plane: v,
                    ..Default::default()
                }
                .validate()
                .is_err()
            );
        }
        for v in [f32::NAN, f32::INFINITY, -1.0, 0.0, 10001.0] {
            assert!(
                CameraConfig {
                    third_person_distance: v,
                    ..Default::default()
                }
                .validate()
                .is_err()
            );
            assert!(
                CameraConfig {
                    top_down_height: v,
                    ..Default::default()
                }
                .validate()
                .is_err()
            );
            if v != 0.0 && v != -1.0 {
                assert!(
                    CameraConfig {
                        third_person_target_offset: [v, 0.0, 0.0],
                        ..Default::default()
                    }
                    .validate()
                    .is_err()
                );
            }
        }
    }
}
