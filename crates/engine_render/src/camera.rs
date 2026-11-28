use engine_core::ValidatedCameraConfig;
use glam::Vec3;
use glam::camera::rh::proj::directx::perspective;
use glam::camera::rh::view::look_at_mat4;

/// Camera input consumed by the renderer for one frame.
#[derive(Clone, Copy, Debug)]
pub struct Camera {
    subject_fade: f32,
    position: [f32; 3],
    target: [f32; 3],
    up: [f32; 3],
    settings: ValidatedCameraConfig,
}

impl Camera {
    /// Amount of the camera subject to fade for this exact view, from zero to one.
    pub fn subject_fade(&self) -> f32 {
        self.subject_fade
    }
    pub fn with_subject_fade(mut self, fade: f32) -> Self {
        self.subject_fade = if fade.is_finite() {
            fade.clamp(0., 1.)
        } else {
            0.
        };
        self
    }
    pub fn with_settings(mut self, settings: ValidatedCameraConfig) -> Self {
        self.settings = settings;
        self
    }
    pub fn new(position: [f32; 3], target: [f32; 3]) -> Self {
        Self {
            position,
            target,
            ..Default::default()
        }
    }

    /// Actual projection policy for this view; may be shortened for a safe head fallback.
    pub fn config(&self) -> engine_core::CameraConfig {
        self.settings.config()
    }
    pub fn position(&self) -> [f32; 3] {
        self.position
    }

    pub fn target(&self) -> [f32; 3] {
        self.target
    }
    pub fn up(&self) -> [f32; 3] {
        self.up
    }

    pub(crate) fn settings(&self) -> engine_core::CameraConfig {
        self.settings.config()
    }

    /// Column-major world-to-clip matrix using the same 0..1 depth as the renderer.
    pub fn view_projection(&self, aspect_ratio: f32) -> [[f32; 4]; 4] {
        let view = look_at_mat4(
            Vec3::from(self.position),
            Vec3::from(self.target),
            Vec3::from(self.up),
        );
        let settings = self.settings.config();
        let projection = perspective(
            settings.vertical_fov_degrees.to_radians(),
            aspect_ratio,
            settings.near_plane,
            settings.far_plane,
        );
        (projection * view).to_cols_array_2d()
    }
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: [0.0, 0.91, 6.0],
            subject_fade: 0.,
            target: [0.0, 0.91, 0.0],
            up: [0.0, 1.0, 0.0],
            settings: ValidatedCameraConfig::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_camera_produces_finite_view_projection() {
        let matrix = Camera::default().view_projection(16.0 / 9.0);

        assert!(matrix.iter().flatten().all(|value| value.is_finite()));
        assert_ne!(matrix, [[0.0; 4]; 4]);
    }

    #[test]
    fn aspect_ratio_changes_projection() {
        let camera = Camera::default();

        assert_ne!(camera.view_projection(1.0), camera.view_projection(2.0));
    }
}

#[cfg(test)]
mod configured_projection_tests {
    use super::*;
    use engine_core::CameraConfig;
    #[test]
    fn configured_fov_and_depth_planes_reach_projection() {
        let c = Camera::new([0.0; 3], [0.0, 0.0, -1.0]).with_settings(
            ValidatedCameraConfig::try_from(CameraConfig {
                vertical_fov_degrees: 90.0,
                near_plane: 0.5,
                far_plane: 900.0,
                ..Default::default()
            })
            .unwrap(),
        );
        let m = glam::Mat4::from_cols_array_2d(&c.view_projection(1.0));
        assert!((m.y_axis.y - 1.0).abs() < 0.00001);
        for (z, expected) in [(-0.5, 0.0), (-900.0, 1.0)] {
            let clip = m * glam::Vec4::new(0.0, 0.0, z, 1.0);
            assert!((clip.z / clip.w - expected).abs() < 0.00001);
        }
        let far = m * glam::Vec4::new(0.0, 0.0, -950.0, 1.0);
        assert!(far.z / far.w > 1.0);
    }
}
