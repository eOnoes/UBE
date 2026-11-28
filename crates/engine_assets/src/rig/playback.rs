//! Fixed-step animation sampling in local joint space. World transforms are composed last.
use super::{AnimatedModel, LocalTrs, ModelGraphError, RigPose};
pub use engine_scene::animator::{
    AnimationLayer, AnimationMarker, Animator, AttachToJoint, BlendPoint, ClipRef, Crossfade,
    Motion, Playback, PlaybackMode, QueuedFade,
};

type Locals = Vec<Option<LocalTrs>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimationSlot {
    Base,
    Layer,
}
#[derive(Clone, Debug, PartialEq)]
pub struct AnimationCompletion {
    pub slot: AnimationSlot,
    pub motion: Motion,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AnimationMarkerHit {
    pub slot: AnimationSlot,
    pub name: String,
    pub phase: f64,
    pub offset_seconds: f64,
}

/// Two fixed-step samples. Rendering can use any interpolation fraction without moving the clocks.
pub struct AnimationFrame {
    layout: u64,
    root_node: Option<usize>,
    /// Model-space horizontal displacement over this simulation step, before collision.
    pub root_displacement: Option<[f32; 3]>,
    previous: Locals,
    current: Locals,
    pub completions: Vec<AnimationCompletion>,
    pub markers: Vec<AnimationMarkerHit>,
}
impl AnimationFrame {
    pub fn pose(&self, model: &AnimatedModel, alpha: f32) -> Result<RigPose, ModelGraphError> {
        if model.geometry.graph.layout_id() != self.layout || !(0.0..=1.).contains(&alpha) {
            return Err(ModelGraphError(
                "invalid animation frame model or interpolation fraction".into(),
            ));
        }
        match alpha {
            0. => model.presentation_pose(&self.previous, self.root_node),
            1. => model.presentation_pose(&self.current, self.root_node),
            _ => {
                let mut locals = self.previous.clone();
                mix(&mut locals, &self.current, alpha, |_| true);
                model.presentation_pose(&locals, self.root_node)
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Blend {
    low: usize,
    high: usize,
    t: f32,
}
#[derive(Default)]
struct TrackAdvance {
    completed: bool,
    loops: f64,
    moving_seconds: f64,
}
impl AnimatedModel {
    pub fn resolve_clip(&self, clip: &ClipRef) -> Result<usize, ModelGraphError> {
        match clip {
            ClipRef::Index(i) => self
                .clips
                .get(*i as usize)
                .map(|_| *i as usize)
                .ok_or_else(|| ModelGraphError(format!("unknown animation clip index {i}"))),
            ClipRef::Name(name) => {
                let mut found = self
                    .clips
                    .iter()
                    .enumerate()
                    .filter(|(_, clip)| clip.name.as_ref() == Some(name));
                let index = found
                    .next()
                    .ok_or_else(|| ModelGraphError(format!("unknown animation clip {name:?}")))?
                    .0;
                if found.next().is_some() {
                    return Err(ModelGraphError(format!(
                        "ambiguous animation clip {name:?}"
                    )));
                }
                Ok(index)
            }
        }
    }
    // Validate structural fields before resolving any speed table.
    fn blend(&self, motion: &Motion) -> Result<Blend, ModelGraphError> {
        match motion {
            Motion::Clip { clip } => {
                let i = self.resolve_clip(clip)?;
                Ok(Blend {
                    low: i,
                    high: i,
                    t: 0.,
                })
            }
            Motion::SpeedBlend { points, speed } => {
                let i = points.partition_point(|p| p.speed < *speed);
                let l = i.saturating_sub(1);
                let h = i.min(points.len() - 1);
                let a = &points[l];
                let b = &points[h];
                let t = if l == h {
                    0.
                } else {
                    ((f64::from(*speed) - f64::from(a.speed))
                        / (f64::from(b.speed) - f64::from(a.speed))) as f32
                };
                Ok(Blend {
                    low: self.resolve_clip(&a.clip)?,
                    high: self.resolve_clip(&b.clip)?,
                    t,
                })
            }
        }
    }
    /// Validate all references, including clips waiting in a transition or at a distant speed threshold.
    pub fn validate_animator(&self, state: &Animator) -> Result<(), ModelGraphError> {
        state.validate().map_err(ModelGraphError)?;
        for track in std::iter::once(&state.current)
            .chain(state.fade.iter().map(|f| &f.from))
            .chain(state.queued.iter().map(|q| &q.to))
            .chain(state.layer.iter().map(|l| &l.track))
        {
            match &track.motion {
                Motion::Clip { clip } => {
                    self.resolve_clip(clip)?;
                }
                Motion::SpeedBlend { points, .. } => {
                    for p in points {
                        self.resolve_clip(&p.clip)?;
                    }
                }
            }
        }
        if let Some(layer) = &state.layer {
            self.geometry.graph.node_selected(&layer.root)?;
        }
        if let Some(node) = &state.root_motion {
            self.geometry.graph.node_selected(node)?;
        }
        Ok(())
    }
    fn track_locals(&self, track: &Playback) -> Result<Locals, ModelGraphError> {
        self.track_locals_at(&track.motion, track.phase)
    }
    fn track_locals_at(&self, motion: &Motion, phase: f64) -> Result<Locals, ModelGraphError> {
        let b = self.blend(motion)?;
        let sample = |i: usize| {
            self.sample_locals(
                Some(i),
                (f64::from(self.clips[i].duration_seconds) * phase) as f32,
            )
        };
        if b.t == 1. {
            return sample(b.high);
        }
        let mut pose = sample(b.low)?;
        if b.high != b.low && b.t > 0. {
            mix(&mut pose, &sample(b.high)?, b.t, |_| true);
        }
        Ok(pose)
    }
    fn animator_locals(&self, state: &Animator) -> Result<Locals, ModelGraphError> {
        let mut result = self.track_locals(&state.current)?;
        if let Some(f) = &state.fade {
            let mut from = self.track_locals(&f.from)?;
            mix(&mut from, &result, (f.elapsed / f.duration) as f32, |_| {
                true
            });
            result = from;
        }
        if let Some(layer) = &state.layer
            && layer.weight > 0.
        {
            let graph = &self.geometry.graph;
            let root = graph.node_selected(&layer.root)?;
            let range = graph.order[root]..graph.ends[root];
            mix(
                &mut result,
                &self.track_locals(&layer.track)?,
                layer.weight,
                |i| range.contains(&graph.order[i]),
            );
        }
        Ok(result)
    }
    pub fn animator_pose(&self, state: &Animator) -> Result<RigPose, ModelGraphError> {
        self.validate_animator(state)?;
        self.presentation_pose(&self.animator_locals(state)?, self.root_node(state)?)
    }
    fn root_node(&self, state: &Animator) -> Result<Option<usize>, ModelGraphError> {
        state
            .root_motion
            .as_ref()
            .map(|node| self.geometry.graph.node_selected(node))
            .transpose()
    }
    fn presentation_pose(
        &self,
        locals: &Locals,
        root: Option<usize>,
    ) -> Result<RigPose, ModelGraphError> {
        let mut pose = self.compose_pose(locals)?;
        if let Some(root) = root {
            let graph = &self.geometry.graph;
            let bind = graph
                .node_world(root)
                .ok_or_else(|| ModelGraphError("root motion node is missing".into()))?[3];
            let live = pose.worlds[root].w_axis;
            let correction = glam::Vec4::new(bind[0] - live.x, 0., bind[2] - live.z, 0.);
            let subtree = graph.order[root]..graph.ends[root];
            for (i, world) in pose.worlds.iter_mut().enumerate() {
                if subtree.contains(&graph.order[i]) {
                    world.w_axis += correction;
                    if !world.w_axis.is_finite() {
                        return Err(ModelGraphError("root pose correction overflow".into()));
                    }
                }
            }
        }
        Ok(pose)
    }
    fn track_travel(
        &self,
        node: usize,
        track: &Playback,
        start: f64,
        loops: f64,
    ) -> Result<glam::DVec3, ModelGraphError> {
        if track.phase == start && loops == 0. {
            return Ok(glam::DVec3::ZERO);
        }
        let position = |phase| -> Result<glam::DVec3, ModelGraphError> {
            let pose = self.compose_pose(&self.track_locals_at(&track.motion, phase)?)?;
            Ok(pose.worlds[node].w_axis.truncate().as_dvec3())
        };
        let mut delta = position(track.phase)? - position(start)?;
        if loops > 0. {
            delta += (position(1.)? - position(0.)?) * loops;
        }
        delta.y = 0.;
        Ok(delta)
    }
    fn advance_track(
        &self,
        track: &mut Playback,
        seconds: f64,
        output: Option<(AnimationSlot, f64, &mut Vec<AnimationMarkerHit>)>,
    ) -> Result<TrackAdvance, ModelGraphError> {
        if seconds == 0. || track.rate == 0. || track.phase == 1. {
            return Ok(TrackAdvance::default());
        }
        let b = self.blend(&track.motion)?;
        let lo = f64::from(self.clips[b.low].duration_seconds);
        let hi = f64::from(self.clips[b.high].duration_seconds);
        let t = f64::from(b.t);
        let duration = lo * (1. - t) + hi * t;
        let phase = if duration == 0. {
            1.
        } else {
            track.phase + seconds * f64::from(track.rate) / duration
        };
        if !phase.is_finite() {
            return Err(ModelGraphError("animation clock overflow".into()));
        }
        // A synchronized blend owns one event clock. The dominant clip supplies
        // its cues unless the game authored a replacement track on this actor.
        let markers = if track.markers.is_empty() {
            &self.clips[if b.t < 0.5 { b.low } else { b.high }].markers
        } else {
            &track.markers
        };
        if let Some((slot, offset, hits)) = output
            && !markers.is_empty()
            && duration > 0.
        {
            let end = if track.mode == PlaybackMode::Once {
                phase.min(1.)
            } else {
                phase
            };
            // Bound both enumeration and delivery before publishing the new
            // clock. Large elapsed steps with unmarked tracks stay constant cost.
            const MAX_HITS: usize = 256;
            if end.floor() > (MAX_HITS + 1) as f64 {
                return Err(ModelGraphError("animation marker budget exceeded".into()));
            }
            for cycle in 0..=end.floor() as usize {
                for marker in markers {
                    let at = cycle as f64 + marker.phase;
                    if at > track.phase && at <= end {
                        if hits.len() == MAX_HITS {
                            return Err(ModelGraphError("animation marker budget exceeded".into()));
                        }
                        hits.push(AnimationMarkerHit {
                            slot,
                            name: marker.name.clone(),
                            phase: marker.phase,
                            offset_seconds: offset
                                + ((at - track.phase) * duration / f64::from(track.rate))
                                    .min(seconds),
                        });
                    }
                }
            }
        }
        let moving_seconds = if track.mode == PlaybackMode::Once && phase >= 1. {
            ((1. - track.phase) * duration / f64::from(track.rate)).min(seconds)
        } else {
            seconds
        };
        track.phase = match track.mode {
            PlaybackMode::Loop => phase.fract(),
            PlaybackMode::Once => phase.min(1.),
        };
        Ok(TrackAdvance {
            completed: track.phase == 1.,
            moving_seconds,
            loops: if track.mode == PlaybackMode::Loop && duration > 0. {
                phase.floor()
            } else {
                0.
            },
        })
    }
    /// Advance one simulation step atomically. Only the destination and the
    /// optional overlay emit one-shot completion. The fading source is visual.
    pub fn step_animator(
        &self,
        state: &mut Animator,
        seconds: f64,
    ) -> Result<AnimationFrame, ModelGraphError> {
        self.validate_animator(state)?;
        if !seconds.is_finite() || seconds < 0. {
            return Err(ModelGraphError(
                "animation step must be finite and nonnegative".into(),
            ));
        }
        let previous = self.animator_locals(state)?;
        let root_node = self.root_node(state)?;
        let mut travel = glam::DVec3::ZERO;
        let mut next = state.clone();
        let mut remaining = seconds;
        let mut completions = Vec::new();
        let mut markers = Vec::new();
        while remaining > 0. {
            let slice = next
                .fade
                .as_ref()
                .map_or(remaining, |f| remaining.min(f.duration - f.elapsed));
            let start = next.current.phase;
            let advance = self.advance_track(
                &mut next.current,
                slice,
                Some((AnimationSlot::Base, seconds - remaining, &mut markers)),
            )?;
            if advance.completed {
                completions.push(AnimationCompletion {
                    slot: AnimationSlot::Base,
                    motion: next.current.motion.clone(),
                });
            }
            let mut segment = match root_node {
                Some(node) => self.track_travel(node, &next.current, start, advance.loops)?,
                None => glam::DVec3::ZERO,
            };
            if let Some(fade) = &mut next.fade {
                let start = fade.from.phase;
                let outgoing = self.advance_track(&mut fade.from, slice, None)?;
                if let Some(node) = root_node {
                    let from = self.track_travel(node, &fade.from, start, outgoing.loops)?;
                    // Average each track's fade weight over its moving part of the step.
                    // A one-shot that finishes early contributes no later travel.
                    let weight =
                        |moving_seconds: f64| (fade.elapsed + moving_seconds * 0.5) / fade.duration;
                    segment = from * (1. - weight(outgoing.moving_seconds))
                        + segment * weight(advance.moving_seconds);
                }
                let ends = slice >= fade.duration - fade.elapsed;
                fade.elapsed += slice;
                if ends || fade.elapsed >= fade.duration {
                    next.fade = None;
                    if let Some(q) = next.queued.take() {
                        next.crossfade(q.to, q.duration).map_err(ModelGraphError)?;
                    }
                }
            }
            travel += segment;
            remaining -= slice;
        }
        if let Some(layer) = &mut next.layer
            && self
                .advance_track(
                    &mut layer.track,
                    seconds,
                    Some((AnimationSlot::Layer, 0., &mut markers)),
                )?
                .completed
        {
            completions.push(AnimationCompletion {
                slot: AnimationSlot::Layer,
                motion: layer.track.motion.clone(),
            });
        }
        markers.sort_by(|a, b| a.offset_seconds.total_cmp(&b.offset_seconds));
        let current = self.animator_locals(&next)?;
        // Hierarchy multiplication can overflow even when the sampled locals are finite.
        self.presentation_pose(&current, root_node)?;
        let travel = travel.as_vec3();
        if !travel.is_finite() {
            return Err(ModelGraphError("root motion displacement overflow".into()));
        }
        *state = next;
        Ok(AnimationFrame {
            layout: self.geometry.graph.layout_id(),
            root_node,
            root_displacement: root_node.map(|_| travel.to_array()),
            previous,
            current,
            completions,
            markers,
        })
    }
}

fn mix(
    output: &mut [Option<LocalTrs>],
    target: &[Option<LocalTrs>],
    t: f32,
    include: impl Fn(usize) -> bool,
) {
    if t == 0. {
        return;
    }
    for (i, (src, dst)) in output.iter_mut().zip(target).enumerate() {
        if !include(i) {
            continue;
        }
        if let (Some(a), Some(b)) = (src, dst) {
            if t == 1. {
                *a = *b;
            } else {
                a.translation = a.translation.lerp(b.translation, t);
                a.scale = a.scale.lerp(b.scale, t);
                a.rotation = a.rotation.slerp(b.rotation, t).normalize();
            }
        }
    }
}
