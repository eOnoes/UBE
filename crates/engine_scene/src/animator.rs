//! Persistent animation clocks. Clip and joint references resolve against the entity's model.
use crate::{Component, Entity, ModelNodeSelector, Scene, SceneDataError, SceneMutationError};
use serde::{Deserialize, Serialize};
use std::any::TypeId;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ClipRef {
    Name(String),
    /// Selected-scene clip index. Prefer a unique name for assets that will be re-exported.
    Index(u32),
}
impl From<&str> for ClipRef {
    fn from(s: &str) -> Self {
        Self::Name(s.to_owned())
    }
}
impl ClipRef {
    fn validate(&self) -> Result<(), String> {
        if let Self::Name(s) = self
            && (s.trim().is_empty() || s.len() > 4096)
        {
            return Err("invalid animation clip name".into());
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlendPoint {
    pub speed: f32,
    pub clip: ClipRef,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Motion {
    Clip {
        clip: ClipRef,
    },
    /// Synchronized normalized cycle with a threshold for each authored speed.
    SpeedBlend {
        points: Vec<BlendPoint>,
        speed: f32,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackMode {
    Loop,
    Once,
}
/// An event crossed at a normalized phase in (0, 1]. Phase one is the
/// end of a one-shot or the boundary between two loop cycles.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnimationMarker {
    pub phase: f64,
    pub name: String,
}
impl AnimationMarker {
    pub const MAX_PER_TRACK: usize = 64;

    pub fn validate_track(markers: &[Self]) -> Result<(), String> {
        if markers.len() > Self::MAX_PER_TRACK {
            return Err("an animation track supports at most 64 markers".into());
        }
        for (i, marker) in markers.iter().enumerate() {
            if !(0. < marker.phase && marker.phase <= 1.)
                || marker.name.trim().is_empty()
                || marker.name.len() > 128
                || i > 0 && markers[i - 1].phase > marker.phase
                || markers[..i]
                    .iter()
                    .rev()
                    .take_while(|m| m.phase == marker.phase)
                    .any(|m| m.name == marker.name)
            {
                return Err("animation markers need ordered phases in (0, 1] and distinct names at each phase".into());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Playback {
    pub motion: Motion,
    pub mode: PlaybackMode,
    /// Normalized cycle position. One-shot completion holds exactly at one.
    pub phase: f64,
    pub rate: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<AnimationMarker>,
}
impl Playback {
    pub fn clip(clip: impl Into<ClipRef>, mode: PlaybackMode) -> Self {
        Self {
            motion: Motion::Clip { clip: clip.into() },
            mode,
            phase: 0.,
            rate: 1.,
            markers: Vec::new(),
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        AnimationMarker::validate_track(&self.markers)?;
        if !self.rate.is_finite()
            || self.rate < 0.
            || !(0.0..=1.).contains(&self.phase)
            || (self.mode == PlaybackMode::Loop && self.phase == 1.)
        {
            return Err("invalid animation phase or playback rate".into());
        }
        match &self.motion {
            Motion::Clip { clip } => clip.validate(),
            Motion::SpeedBlend { points, speed } => {
                if !speed.is_finite()
                    || points.is_empty()
                    || points.len() > 64
                    || points.iter().any(|p| !p.speed.is_finite())
                    || points.windows(2).any(|w| w[0].speed >= w[1].speed)
                {
                    return Err("speed blend requires 1 to 64 sorted, distinct finite thresholds and finite speed".into());
                }
                for point in points {
                    point.clip.validate()?;
                }
                Ok(())
            }
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Crossfade {
    pub from: Playback,
    pub elapsed: f64,
    pub duration: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueuedFade {
    pub to: Playback,
    pub duration: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnimationLayer {
    pub root: ModelNodeSelector,
    pub track: Playback,
    pub weight: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Animator {
    pub current: Playback,
    /// Extract horizontal model-space travel from this node for the owning capsule motor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_motion: Option<ModelNodeSelector>,
    /// Hide this mesh in its owning player's first-person view and fade it when that
    /// player's third-person camera is obstructed. Its animation clock keeps advancing.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hide_in_owner_first_person: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fade: Option<Crossfade>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queued: Option<QueuedFade>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<AnimationLayer>,
}
impl Component for Animator {
    const TYPE_NAME: &'static str = "engine.animator.v1";
}

/// Place this entity's visible model at an animated joint. Spatial queries and
/// physics continue to use the entity's own scene transform.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttachToJoint {
    pub entity: crate::EntityRef,
    pub joint: ModelNodeSelector,
    pub offset: crate::AffineTransform,
}
impl Component for AttachToJoint {
    const TYPE_NAME: &'static str = "engine.attach_to_joint.v1";
}
impl AttachToJoint {
    pub(crate) fn validate(&self) -> Result<(), String> {
        self.joint.validate().map_err(|e| e.to_string())
    }
}
impl Animator {
    pub fn new(current: Playback) -> Self {
        Self {
            current,
            root_motion: None,
            hide_in_owner_first_person: false,
            fade: None,
            queued: None,
            layer: None,
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        self.current.validate()?;
        if let Some(node) = &self.root_motion {
            node.validate().map_err(|e| e.to_string())?;
        }
        if let Some(f) = &self.fade {
            f.from.validate()?;
            if !f.duration.is_finite() || !(0.0..f.duration).contains(&f.elapsed) {
                return Err("invalid crossfade clock".into());
            }
        }
        if let Some(q) = &self.queued {
            q.to.validate()?;
            if self.fade.is_none() || !q.duration.is_finite() || q.duration <= 0. {
                return Err("invalid queued crossfade".into());
            }
        }
        if let Some(layer) = &self.layer {
            layer.root.validate().map_err(|e| e.to_string())?;
            layer.track.validate()?;
            if !(0.0..=1.).contains(&layer.weight) {
                return Err("invalid joint layer weight".into());
            }
        }
        Ok(())
    }
    /// A zero duration interrupts immediately. During a fade, the latest request
    /// waits for its endpoint so changing clips cannot snap to an unmixed pose.
    pub fn crossfade(&mut self, to: Playback, duration: f64) -> Result<(), String> {
        self.validate()?;
        to.validate()?;
        if !duration.is_finite() || duration < 0. {
            return Err("invalid crossfade duration".into());
        }
        if duration == 0. {
            self.current = to;
            self.fade = None;
            self.queued = None;
        } else if self.fade.is_some() {
            self.queued = Some(QueuedFade { to, duration });
        } else {
            self.fade = Some(Crossfade {
                from: std::mem::replace(&mut self.current, to),
                elapsed: 0.,
                duration,
            });
        }
        Ok(())
    }
}
impl Scene {
    pub fn joint_attachments(&self) -> impl Iterator<Item = (Entity, &AttachToJoint)> {
        self.runtime_components
            .store::<AttachToJoint>()
            .into_iter()
            .flat_map(|store| {
                store
                    .entities
                    .iter()
                    .filter_map(move |&entity| store.get(entity).map(|binding| (entity, binding)))
            })
    }
    pub fn try_set_joint_attachment(
        &mut self,
        prop: Entity,
        binding: Option<AttachToJoint>,
    ) -> Result<(), SceneMutationError> {
        if !self.contains(prop) {
            return Err(SceneMutationError::MissingEntity);
        }
        if let Some(binding) = binding {
            binding.validate().map_err(SceneDataError::Invalid)?;
            if binding.entity.resolved(self) == Some(prop) {
                return Err(
                    SceneDataError::Invalid("a prop cannot attach to itself".into()).into(),
                );
            }
            self.runtime_components
                .insert(prop, binding)
                .map_err(|e| SceneDataError::Invalid(e.to_string()))?;
        } else {
            self.runtime_components
                .remove_type(TypeId::of::<AttachToJoint>(), prop);
        }
        Ok(())
    }
    pub fn animator(&self, entity: Entity) -> Option<&Animator> {
        self.runtime_component(entity)
    }
    pub fn animators(&self) -> impl Iterator<Item = (Entity, &Animator)> {
        self.runtime_components
            .store::<Animator>()
            .into_iter()
            .flat_map(|store| {
                store
                    .entities
                    .iter()
                    .filter_map(move |&e| store.get(e).map(|v| (e, v)))
            })
    }
    pub fn try_set_animator(
        &mut self,
        entity: Entity,
        value: Option<Animator>,
    ) -> Result<(), SceneMutationError> {
        if !self.contains(entity) {
            return Err(SceneMutationError::MissingEntity);
        }
        if let Some(state) = value {
            state.validate().map_err(SceneDataError::Invalid)?;
            self.runtime_components
                .insert(entity, state)
                .map_err(|e| SceneDataError::Invalid(e.to_string()))?;
        } else {
            self.runtime_components
                .remove_type(TypeId::of::<Animator>(), entity);
        }
        Ok(())
    }
}
