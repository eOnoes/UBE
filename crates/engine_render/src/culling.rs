//! Conservative transformed AABB/frustum tests in the renderer's 0..w depth space.
use glam::{DVec3, DVec4, Mat4};
#[derive(Clone, Copy, Debug)]
pub(crate) struct LocalAabb {
    pub min: [f32; 3],
    pub max: [f32; 3],
}
impl LocalAabb {
    pub fn from_vertices(vertices: &[engine_assets::ModelVertex]) -> Option<Self> {
        let mut bounds = Self {
            min: [f32::INFINITY; 3],
            max: [f32::NEG_INFINITY; 3],
        };
        if vertices.is_empty() {
            return None;
        }
        for v in vertices {
            for i in 0..3 {
                if !v.position[i].is_finite() {
                    return None;
                }
                bounds.min[i] = bounds.min[i].min(v.position[i]);
                bounds.max[i] = bounds.max[i].max(v.position[i]);
            }
        }
        Some(bounds)
    }
    pub fn center(self) -> DVec3 {
        (DVec3::from_array(self.min.map(f64::from)) + DVec3::from_array(self.max.map(f64::from)))
            * 0.5
    }
    pub fn world(self, world: Mat4) -> (DVec3, DVec3) {
        let m = world.as_dmat4();
        let extent = (DVec3::from_array(self.max.map(f64::from))
            - DVec3::from_array(self.min.map(f64::from)))
            * 0.5;
        (
            m.transform_point3(self.center()),
            m.x_axis.truncate().abs() * extent.x
                + m.y_axis.truncate().abs() * extent.y
                + m.z_axis.truncate().abs() * extent.z,
        )
    }
}
pub(crate) struct Frustum {
    planes: [DVec4; 6],
    valid: bool,
}
impl Frustum {
    pub fn new(view_projection: Mat4) -> Self {
        let rows = view_projection.as_dmat4().transpose();
        let (x, y, z, w) = (rows.x_axis, rows.y_axis, rows.z_axis, rows.w_axis);
        let planes = [w + x, w - x, w + y, w - y, z, w - z];
        Self {
            valid: planes.iter().all(|p| p.is_finite()),
            planes,
        }
    }
    pub fn visible(&self, bounds: LocalAabb, world: Mat4) -> bool {
        let (center, extent) = bounds.world(world);
        if !self.valid || !center.is_finite() || !extent.is_finite() {
            return true;
        }
        self.planes.iter().all(|p| {
            let n = p.truncate();
            let radius = n.abs().dot(extent);
            let distance = n.dot(center) + p.w;
            let tolerance = 1e-6 * (n.abs().dot(center.abs()) + radius + p.w.abs() + 1.);
            distance + radius >= -tolerance
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn frustum() -> Frustum {
        Frustum::new(glam::camera::rh::proj::directx::perspective(
            std::f32::consts::FRAC_PI_2,
            1.,
            1.,
            10.,
        ))
    }
    fn bounds() -> LocalAabb {
        LocalAabb {
            min: [-0.1; 3],
            max: [0.1; 3],
        }
    }
    #[test]
    fn all_six_planes_reject_outside_objects_and_keep_inside() {
        let f = frustum();
        assert!(f.visible(
            bounds(),
            Mat4::from_translation(glam::Vec3::new(0., 0., -3.))
        ));
        for p in [
            [10., 0., -3.],
            [-10., 0., -3.],
            [0., 10., -3.],
            [0., -10., -3.],
            [0., 0., -0.2],
            [0., 0., -12.],
            [0., 0., 2.],
        ] {
            assert!(
                !f.visible(bounds(), Mat4::from_translation(p.into())),
                "{p:?}"
            );
        }
    }
    #[test]
    fn rounding_margin_keeps_points_just_beyond_each_clip_plane() {
        let f = Frustum::new(Mat4::IDENTITY);
        let point = LocalAabb {
            min: [0.; 3],
            max: [0.; 3],
        };
        for (origin, direction) in [
            (glam::Vec3::X, glam::Vec3::X),
            (glam::Vec3::NEG_X, glam::Vec3::NEG_X),
            (glam::Vec3::Y, glam::Vec3::Y),
            (glam::Vec3::NEG_Y, glam::Vec3::NEG_Y),
            (glam::Vec3::ZERO, glam::Vec3::NEG_Z),
            (glam::Vec3::Z, glam::Vec3::Z),
        ] {
            let visible_at =
                |offset| f.visible(point, Mat4::from_translation(origin + direction * offset));
            assert!(visible_at(5e-7));
            assert!(!visible_at(1e-4));
        }
    }

    #[test]
    fn straddlers_and_a_box_enclosing_the_camera_are_conservative() {
        let f = frustum();
        let b = LocalAabb {
            min: [-0.5; 3],
            max: [0.5; 3],
        };
        for p in [[0., 0., -1.], [3., 0., -3.], [0., 0., -10.]] {
            assert!(f.visible(b, Mat4::from_translation(p.into())));
        }
        assert!(f.visible(
            LocalAabb {
                min: [-50.; 3],
                max: [50.; 3]
            },
            Mat4::IDENTITY
        ));
    }
    #[test]
    fn mirrored_rotated_nonuniform_sheared_bounds_enclose_every_transformed_corner() {
        let b = LocalAabb {
            min: [-0.5; 3],
            max: [0.5; 3],
        };
        let mut m = Mat4::from_scale_rotation_translation(
            glam::Vec3::new(-2., 3., 0.5),
            glam::Quat::from_rotation_y(0.7),
            glam::Vec3::new(1., -1., -4.),
        );
        m.y_axis.x += 0.7;
        let (c, e) = b.world(m);
        for i in 0..8 {
            let p = DVec3::new(
                if i & 1 == 0 { -0.5 } else { 0.5 },
                if i & 2 == 0 { -0.5 } else { 0.5 },
                if i & 4 == 0 { -0.5 } else { 0.5 },
            );
            let p = m.as_dmat4().transform_point3(p);
            assert!((p - c).abs().cmple(e + DVec3::splat(1e-9)).all());
        }
        let d = crate::frame_draws::Draw::new(0, 0, m.to_cols_array_2d()).unwrap();
        let n = Mat4::from_cols_array_2d(&d.normal).transform_vector3(glam::Vec3::Z);
        assert!(n.dot(m.transform_vector3(glam::Vec3::X)).abs() < 1e-5);
        assert!(n.dot(m.transform_vector3(glam::Vec3::Y)).abs() < 1e-5);
        assert!(d.mirrored);
    }
    #[test]
    fn any_corner_inside_gpu_clip_space_prevents_a_cpu_rejection() {
        let vp = glam::camera::rh::proj::directx::perspective(1.2, 1.7, 0.5, 30.);
        let f = Frustum::new(vp);
        let b = LocalAabb {
            min: [-1.; 3],
            max: [1.; 3],
        };
        for i in 0..1000 {
            let m = Mat4::from_scale_rotation_translation(
                glam::Vec3::new(if i % 2 == 0 { -0.7 } else { 0.9 }, 0.4, 1.2),
                glam::Quat::from_rotation_y(i as f32 * 0.17),
                glam::Vec3::new(
                    (i % 31) as f32 - 15.,
                    (i % 17) as f32 - 8.,
                    -(i % 40) as f32,
                ),
            );
            let inside = (0..8).any(|j| {
                let p = vp
                    * m
                    * glam::Vec4::new(
                        if j & 1 == 0 { -1. } else { 1. },
                        if j & 2 == 0 { -1. } else { 1. },
                        if j & 4 == 0 { -1. } else { 1. },
                        1.,
                    );
                p.w > 0. && p.x.abs() <= p.w && p.y.abs() <= p.w && p.z >= 0. && p.z <= p.w
            });
            if inside {
                assert!(f.visible(b, m));
            }
        }
    }
}
