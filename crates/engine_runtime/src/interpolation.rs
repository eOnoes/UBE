use glam::{Mat4, Vec3};

pub type WorldMatrix = [[f32; 4]; 4];

/// Presentation only: invalid/degenerated history must not contaminate a draw.
pub fn interpolate_world(previous: WorldMatrix, current: WorldMatrix, alpha: f32) -> WorldMatrix {
    if !alpha.is_finite() {
        return current;
    }
    let start = Mat4::from_cols_array_2d(&previous);
    let end = Mat4::from_cols_array_2d(&current);
    if !start.is_finite()
        || !end.is_finite()
        || !start.determinant().is_normal()
        || !end.determinant().is_normal()
    {
        return current;
    }
    if alpha <= 0.0 {
        return previous;
    }
    if alpha >= 1.0 {
        return current;
    }
    let (s0, q0, t0) = start.to_scale_rotation_translation();
    let (s1, mut q1, t1) = end.to_scale_rotation_translation();
    if !s0.is_finite()
        || !s1.is_finite()
        || !q0.is_finite()
        || !q1.is_finite()
        || s0.min_element() <= 0.0
        || s1.min_element() <= 0.0
    {
        return current;
    }
    // q and -q describe the same orientation. Always use the short arc.
    if q0.dot(q1) < 0.0 {
        q1 = -q1;
    }
    let result = Mat4::from_scale_rotation_translation(
        Vec3::lerp(s0, s1, alpha),
        q0.slerp(q1, alpha).normalize(),
        Vec3::lerp(t0, t1, alpha),
    );
    if result.is_finite() {
        result.to_cols_array_2d()
    } else {
        current
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Quat;

    #[test]
    fn endpoints_and_halfway_translation_scale_are_exact() {
        let a = Mat4::IDENTITY.to_cols_array_2d();
        let b = Mat4::from_scale_rotation_translation(
            Vec3::splat(3.0),
            Quat::IDENTITY,
            Vec3::new(4.0, 2.0, 0.0),
        )
        .to_cols_array_2d();
        assert_eq!(interpolate_world(a, b, 0.0), a);
        assert_eq!(interpolate_world(a, b, 1.0), b);
        let half = Mat4::from_cols_array_2d(&interpolate_world(a, b, 0.5));
        assert_eq!(half.w_axis.truncate(), Vec3::new(2.0, 1.0, 0.0));
        assert_eq!(half.x_axis.x, 2.0);
    }

    #[test]
    fn rotation_uses_shortest_arc_across_wraparound() {
        let a = Mat4::from_rotation_y(350_f32.to_radians()).to_cols_array_2d();
        let b = Mat4::from_rotation_y(10_f32.to_radians()).to_cols_array_2d();
        let half = Mat4::from_cols_array_2d(&interpolate_world(a, b, 0.5));
        assert!(half.abs_diff_eq(Mat4::IDENTITY, 0.00001));
    }

    #[test]
    fn invalid_history_and_nonfinite_alpha_fall_back_to_current() {
        let current = Mat4::IDENTITY.to_cols_array_2d();
        assert_eq!(interpolate_world([[0.0; 4]; 4], current, 0.5), current);
        let mut bad = current;
        bad[0][0] = f32::NAN;
        assert_eq!(interpolate_world(bad, current, 0.5), current);
        assert_eq!(interpolate_world(current, current, f32::NAN), current);
    }
}
