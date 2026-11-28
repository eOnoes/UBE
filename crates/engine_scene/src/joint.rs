//! Persistent constraint intent. Native constraint handles never enter scene data.
use crate::{
    BodyKind, Component, Entity, EntityRef, MAX_COORDINATE, Scene, SceneDataError,
    SceneMutationError, Transform,
};
use serde::{Deserialize, Serialize};
use std::any::TypeId;
pub const MAX_PHYSICS_JOINTS: usize = 4096;

/// Body-local metres and orientation, independent of the model's visual scale.
/// The frame's X axis is the hinge axis. Quaternion order is x/y/z/w.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JointFrame {
    pub anchor: [f32; 3],
    pub rotation: [f32; 4],
}
impl Default for JointFrame {
    fn default() -> Self {
        Self {
            anchor: [0.; 3],
            rotation: [0., 0., 0., 1.],
        }
    }
}
impl JointFrame {
    pub fn validate(&self) -> Result<(), String> {
        if self
            .anchor
            .iter()
            .any(|v| !v.is_finite() || v.abs() > MAX_COORDINATE)
        {
            return Err("joint anchor must be finite and inside coordinate bounds".into());
        }
        let norm = self.rotation.iter().map(|v| v * v).sum::<f32>();
        if !norm.is_finite() || (norm - 1.).abs() > 0.001 {
            return Err("joint frame rotation must be a finite unit quaternion".into());
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HingeMotor {
    pub target_angle: f32,
    pub target_velocity: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub max_torque: f32,
}
impl Default for HingeMotor {
    fn default() -> Self {
        Self {
            target_angle: 0.,
            target_velocity: 0.,
            stiffness: 20.,
            damping: 4.,
            max_torque: 10.,
        }
    }
}
impl HingeMotor {
    pub fn validate(&self) -> Result<(), String> {
        if !self.target_angle.is_finite()
            || self.target_angle.abs() > std::f32::consts::PI
            || !self.target_velocity.is_finite()
            || self.target_velocity.abs() > 10_000.
            || [self.stiffness, self.damping, self.max_torque]
                .iter()
                .any(|v| !v.is_finite() || !(0. ..=1_000_000.).contains(v))
        {
            return Err(
                "hinge motor requires bounded finite angle, velocity, gains and torque".into(),
            );
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum JointKind {
    Fixed,
    Hinge {
        limits: Option<[f32; 2]>,
        motor: Option<HingeMotor>,
    },
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JointDefinition {
    pub body_a: EntityRef,
    pub body_b: EntityRef,
    pub frame_a: JointFrame,
    pub frame_b: JointFrame,
    pub kind: JointKind,
    pub contacts_enabled: bool,
}
impl Component for JointDefinition {
    const TYPE_NAME: &'static str = "engine.joint.v1";
}
impl JointDefinition {
    pub fn fixed(body_a: EntityRef, body_b: EntityRef) -> Self {
        Self {
            body_a,
            body_b,
            frame_a: JointFrame::default(),
            frame_b: JointFrame::default(),
            kind: JointKind::Fixed,
            contacts_enabled: false,
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.body_a == self.body_b {
            return Err("joint endpoints must reference different bodies".into());
        }
        self.frame_a.validate()?;
        self.frame_b.validate()?;
        if let JointKind::Hinge { limits, motor } = self.kind {
            if let Some([min, max]) = limits
                && (!min.is_finite()
                    || !max.is_finite()
                    || min > max
                    || min < -std::f32::consts::PI
                    || max > std::f32::consts::PI)
            {
                return Err("hinge limits must be ordered finite radians in -PI..=PI".into());
            }
            if let Some(motor) = motor {
                motor.validate()?;
                if limits
                    .is_some_and(|[min, max]| motor.target_angle < min || motor.target_angle > max)
                {
                    return Err("hinge motor target lies outside its limits".into());
                }
            }
        }
        Ok(())
    }
    /// Live authoring requires two available explicit rigid bodies, at least one
    /// Dynamic. Imported/saved intent may remain suspended after a target goes away.
    pub fn validate_targets(&self, scene: &Scene) -> Result<(), String> {
        self.validate()?;
        let mut dynamic = false;
        for (reference, frame) in [(&self.body_a, &self.frame_a), (&self.body_b, &self.frame_b)] {
            let e = reference
                .resolved(scene)
                .ok_or("joint endpoint is missing or stale")?;
            let body = scene
                .rigid_body(e)
                .ok_or("joint endpoint requires an explicit rigid body")?;
            if scene.collider_shape(e).is_none() {
                return Err("joint endpoint requires a collider".into());
            }
            let pose = Transform::from_trs_matrix(glam::Mat4::from_cols_array_2d(
                &scene
                    .world_matrix(e)
                    .ok_or("joint endpoint world pose unavailable")?,
            ))
            .map_err(|_| "joint endpoint requires representable positive-scale world TRS")?;
            let (_, rotation, translation) = pose.matrix().to_scale_rotation_translation();
            let anchor = translation + rotation * glam::Vec3::from(frame.anchor);
            if !anchor.is_finite() || anchor.abs().max_element() > MAX_COORDINATE {
                return Err("derived joint anchor is outside world bounds".into());
            }
            dynamic |= body.kind == BodyKind::Dynamic;
        }
        if !dynamic {
            return Err("joint requires at least one dynamic body".into());
        }
        Ok(())
    }
}
fn invalid(reason: impl Into<String>) -> SceneMutationError {
    SceneDataError::Invalid(reason.into()).into()
}
impl Scene {
    pub fn joint(&self, owner: Entity) -> Option<&JointDefinition> {
        self.runtime_component(owner)
    }
    pub fn joint_definitions(&self) -> impl Iterator<Item = (Entity, &JointDefinition)> {
        self.runtime_components
            .store::<JointDefinition>()
            .into_iter()
            .flat_map(|store| {
                store
                    .entities
                    .iter()
                    .filter_map(move |&e| store.get(e).map(|joint| (e, joint)))
            })
    }
    /// A separate joint entity allows several constraints to share either body.
    /// Removing an endpoint later suspends saved intent without retargeting it.
    pub fn try_set_joint(
        &mut self,
        owner: Entity,
        joint: Option<JointDefinition>,
    ) -> Result<(), SceneMutationError> {
        if !self.contains(owner) {
            return Err(SceneMutationError::MissingEntity);
        }
        if let Some(value) = &joint {
            value.validate_targets(self).map_err(invalid)?;
            if self.joint(owner).is_none() && self.joint_definitions().count() >= MAX_PHYSICS_JOINTS
            {
                return Err(invalid("physics joint definition limit reached"));
            }
        }
        if self.joint(owner) != joint.as_ref() {
            match joint {
                Some(value) => {
                    self.runtime_components
                        .insert(owner, value)
                        .map_err(|e| invalid(e.to_string()))?;
                }
                None => {
                    self.runtime_components
                        .remove_type(TypeId::of::<JointDefinition>(), owner);
                }
            }
            self.physics_dirty.insert(owner);
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests;
