//! Real query-backed camera safety. Integration owns timing and stable exclusions.
use engine_core::CameraCollisionConfig;
use engine_physics::{
    PhysicsQueries, PhysicsQueryError, PhysicsQueryFilter, QueryPose, QueryShape,
};
use engine_scene::{EntityRef, LayerMask, MAX_COORDINATE};
use std::time::Duration;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraProbe {
    pub head: [f32; 3],
    pub desired: [f32; 3],
    pub near_plane: f32,
    pub vertical_fov_degrees: f32,
    pub aspect_ratio: f32,
}
#[derive(Clone, Debug, PartialEq)]
pub struct CameraObstruction {
    pub head: [f32; 3],
    pub desired: [f32; 3],
    pub position: [f32; 3],
    pub desired_distance: f32,
    pub clear_distance: f32,
    pub distance: f32,
    pub probe_radius: f32,
    pub near_plane: f32,
    /// The chosen view retracts to the head with a shorter near plane.
    pub projection_fallback: bool,
    /// Zero means opaque; one means fully hidden. No avatar is modified here.
    pub player_fade: f32,
    pub obstructed: bool,
    /// An overlapping head has no proven safe boom origin; callers must handle it.
    pub initial_overlap: bool,
    pub resolved: bool,
    pub recovering: bool,
    pub hit: Option<EntityRef>,
}
fn invalid(message: &'static str) -> PhysicsQueryError {
    PhysicsQueryError::Invalid(message)
}
impl CameraProbe {
    pub fn validate(self) -> Result<(), PhysicsQueryError> {
        if self
            .head
            .iter()
            .chain(self.desired.iter())
            .any(|v| !v.is_finite() || v.abs() > MAX_COORDINATE)
            || !self.near_plane.is_finite()
            || !(0.001..=100000.).contains(&self.near_plane)
            || !self.vertical_fov_degrees.is_finite()
            || !(1.0..=170.).contains(&self.vertical_fov_degrees)
            || !self.aspect_ratio.is_finite()
            || !(1.0 / 4096.0..=4096.0).contains(&self.aspect_ratio)
        {
            return Err(invalid(
                "camera probe coordinates/projection outside finite bounds",
            ));
        }
        Ok(())
    }
    pub fn safety_radius(self, settings: CameraCollisionConfig) -> Result<f32, PhysicsQueryError> {
        self.validate()?;
        settings
            .validate()
            .map_err(|_| invalid("invalid camera collision settings"))?;
        let tangent = (self.vertical_fov_degrees.to_radians() * 0.5).tan();
        let near_radius = self.near_plane
            * (1. + tangent * tangent * (1. + self.aspect_ratio * self.aspect_ratio)).sqrt();
        let radius = settings.radius.max(near_radius);
        if !radius.is_finite() || radius > MAX_COORDINATE {
            return Err(invalid(
                "camera near-plane safety radius exceeds world bounds",
            ));
        }
        Ok(radius)
    }
}
/// Sweeps a sphere enclosing every near-plane corner from the actual head.
/// Sensors are always excluded. `excluded` must include the selected actor.
/// Errors never turn into an untested desired position; initial overlap is explicit.
pub fn resolve(
    queries: &PhysicsQueries<'_>,
    probe: CameraProbe,
    settings: CameraCollisionConfig,
    excluded: &[EntityRef],
) -> Result<CameraObstruction, PhysicsQueryError> {
    probe.validate()?;
    settings
        .validate()
        .map_err(|_| invalid("invalid camera collision settings"))?;
    let radius = if settings.enabled {
        probe.safety_radius(settings)?
    } else {
        0.
    };
    let delta = std::array::from_fn::<_, 3, _>(|i| probe.desired[i] - probe.head[i]);
    let distance = delta.iter().map(|v| v * v).sum::<f32>().sqrt();
    let hit = if settings.enabled {
        queries.shape_cast(
            QueryShape::Sphere { radius },
            QueryPose::at(probe.head),
            probe.desired,
            PhysicsQueryFilter {
                mask: LayerMask::try_from(settings.mask)
                    .map_err(|_| invalid("invalid camera layer mask"))?,
                excluded,
                ..Default::default()
            },
        )?
    } else {
        None
    };
    let initial = hit.as_ref().is_some_and(|h| h.initial_overlap);
    let clear = if initial {
        0.
    } else {
        hit.as_ref().map_or(distance, |h| {
            (h.distance - settings.margin).clamp(0., distance)
        })
    };
    let mut out = CameraObstruction {
        head: probe.head,
        desired: probe.desired,
        position: probe.desired,
        desired_distance: distance,
        clear_distance: clear,
        distance: clear,
        probe_radius: radius,
        near_plane: probe.near_plane,
        projection_fallback: false,
        player_fade: 0.,
        obstructed: hit.is_some(),
        initial_overlap: initial,
        resolved: !initial,
        recovering: false,
        hit: hit.map(|h| h.entity),
    };
    out.place(clear, settings);
    Ok(out)
}
impl CameraObstruction {
    pub(crate) fn place(&mut self, distance: f32, settings: CameraCollisionConfig) {
        self.distance = distance.clamp(0., self.clear_distance);
        let factor = if self.desired_distance > 0. {
            self.distance / self.desired_distance
        } else {
            0.
        };
        self.position =
            std::array::from_fn(|i| self.head[i] + (self.desired[i] - self.head[i]) * factor);
        self.player_fade = ((settings.fade_start - self.distance)
            / (settings.fade_start - settings.fade_end))
            .clamp(0., 1.);
        self.recovering = self.distance + 0.00001 < self.clear_distance;
    }
}
/// Fixed-time recovery history; a fresh query must still clip every final view.
#[derive(Clone, Debug, Default)]
pub struct CameraBoom {
    distance: Option<f32>,
}
impl CameraBoom {
    pub fn reset(&mut self) {
        self.distance = None;
    }
    pub fn update(
        &mut self,
        mut safe: CameraObstruction,
        elapsed: Duration,
        settings: CameraCollisionConfig,
    ) -> Result<CameraObstruction, PhysicsQueryError> {
        settings
            .validate()
            .map_err(|_| invalid("invalid camera collision settings"))?;
        if safe
            .head
            .iter()
            .chain(safe.desired.iter())
            .any(|v| !v.is_finite() || v.abs() > MAX_COORDINATE)
            || !safe.desired_distance.is_finite()
            || safe.desired_distance < 0.
            || !safe.clear_distance.is_finite()
            || !(0.0..=safe.desired_distance).contains(&safe.clear_distance)
        {
            return Err(invalid("invalid camera obstruction result"));
        }
        let expected = safe
            .head
            .iter()
            .zip(safe.desired)
            .map(|(a, b)| (b - a).powi(2))
            .sum::<f32>()
            .sqrt();
        if (expected - safe.desired_distance).abs() > 0.00001_f32.max(expected * 0.000001) {
            return Err(invalid("camera boom distance does not match endpoints"));
        }
        let next = match self.distance {
            Some(old) if old < safe.clear_distance => {
                old + (safe.clear_distance - old)
                    * (1. - (-elapsed.as_secs_f32() / settings.recovery_seconds).exp())
            }
            _ => safe.clear_distance,
        };
        safe.place(next, settings);
        self.distance = Some(safe.distance);
        Ok(safe)
    }
}
#[cfg(test)]
mod tests;
