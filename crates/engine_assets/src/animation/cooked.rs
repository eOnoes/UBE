use super::{AnimationChannel, AnimationClip, AnimationMarker, Interpolation, Property, Vec4};
use crate::{ModelGraph, rig::codec::Input};
use engine_core::ModelNodeSelector;
use std::collections::HashSet;

const MAX_KEYS: usize = 1_000_000;
const STEP: u32 = 4;

#[cfg(feature = "model-cook")]
pub(crate) fn encode(
    out: &mut crate::resource_codec::Writer,
    clips: &[AnimationClip],
    rate: u32,
    has_markers: bool,
) -> Result<(), String> {
    use crate::rig::codec::write_name;
    out.word(clips.len().try_into().map_err(|_| "too many clips")?)?;
    for clip in clips {
        write_name(out, clip.name.as_deref())?;
        out.word(clip.duration_seconds.to_bits())?;
        if has_markers {
            AnimationMarker::validate_track(&clip.markers)?;
            out.word(clip.markers.len() as u32)?;
            for marker in &clip.markers {
                out.push(&marker.phase.to_le_bytes())?;
                write_name(out, Some(&marker.name))?;
            }
        }
        out.word(
            clip.channels
                .len()
                .try_into()
                .map_err(|_| "too many channels")?,
        )?;
        for channel in &clip.channels {
            let prop = match channel.property {
                Property::Translation => 0,
                Property::Rotation => 1,
                Property::Scale => 2,
                Property::MorphTargetWeights => return Err("unsupported morph channel".into()),
            };
            out.word(channel.node.try_into().map_err(|_| "node index overflow")?)?;
            out.word(
                prop | if channel.interpolation == Interpolation::Step {
                    STEP
                } else {
                    0
                },
            )?;
            let count_offset = out.bytes.len();
            out.word(0)?;
            let key_bytes = if prop == 1 { 12 } else { 16 };
            let max = MAX_KEYS.min((out.limit - out.bytes.len()) / key_bytes);
            if channel.times.len() > max {
                return Err("cooked key limit exceeded".into());
            }
            let mut count = 0u32;
            let mut emit = |time: f32| -> Result<(), String> {
                if count as usize >= max {
                    return Err("cooked key limit exceeded".into());
                }
                out.word(time.to_bits())?;
                match channel.sample(time)? {
                    super::TransformSample::Rotation(q) => {
                        for v in q {
                            out.push(&((v * 32767.).round() as i16).to_le_bytes())?;
                        }
                    }
                    super::TransformSample::Translation(v) | super::TransformSample::Scale(v) => {
                        for x in v {
                            out.word(x.to_bits())?;
                        }
                    }
                }
                count += 1;
                Ok(())
            };
            let first = *channel.times.first().ok_or("empty animation channel")?;
            emit(first)?;
            for pair in channel.times.windows(2) {
                let [start, end] = [pair[0], pair[1]];
                if channel.interpolation == Interpolation::CubicSpline {
                    let interval = f64::from(end) - f64::from(start);
                    let steps = (interval * f64::from(rate)).ceil();
                    if steps > max as f64 {
                        return Err("cubic track exceeds cook limit".into());
                    }
                    let mut previous = start;
                    for i in 1..steps as usize {
                        let time = (f64::from(start) + interval * (i as f64 / steps)) as f32;
                        if time > previous && time < end {
                            emit(time)?;
                            previous = time;
                        }
                    }
                }
                emit(end)?;
            }
            out.bytes[count_offset..count_offset + 4].copy_from_slice(&count.to_le_bytes());
        }
    }
    Ok(())
}

pub(crate) fn decode(
    input: &mut Input<'_>,
    graph: &ModelGraph,
    trs_nodes: &[bool],
    has_markers: bool,
) -> Result<Vec<AnimationClip>, String> {
    let n = input.count(u32::MAX as usize, 12, size_of::<AnimationClip>())?;
    let mut clips = Vec::with_capacity(n);
    for _ in 0..n {
        let name = input.name()?;
        let duration_seconds = input.float()?;
        if !duration_seconds.is_finite() || duration_seconds < 0. {
            return Err("invalid clip duration".into());
        }
        let mut markers = Vec::new();
        if has_markers {
            let count = input.count(
                AnimationMarker::MAX_PER_TRACK,
                12,
                size_of::<AnimationMarker>(),
            )?;
            if duration_seconds == 0. && count > 0 {
                return Err("animation markers require a positive clip duration".into());
            }
            markers.reserve_exact(count);
            for _ in 0..count {
                let phase = f64::from_le_bytes(input.take(8)?.try_into().unwrap());
                let name = input.name()?.ok_or("missing animation marker name")?;
                markers.push(AnimationMarker { phase, name });
            }
            AnimationMarker::validate_track(&markers)?;
        }
        let n = input.count(
            trs_nodes.len().saturating_mul(3),
            24,
            size_of::<AnimationChannel>(),
        )?;
        if n == 0 {
            return Err("empty cooked clip".into());
        }
        let mut channels = Vec::with_capacity(n);
        let mut targets = HashSet::new();
        let mut duration = 0f32;
        for _ in 0..n {
            let node = input.word()?;
            let index = graph
                .node_selected(&ModelNodeSelector::SourceIndex(node))
                .map_err(|e| e.to_string())?;
            let tag = input.word()?;
            let property = match tag & !STEP {
                0 => Property::Translation,
                1 => Property::Rotation,
                2 => Property::Scale,
                _ => return Err("invalid cooked channel tag".into()),
            };
            if !trs_nodes[index] || !targets.insert((index, tag & !STEP)) {
                return Err("invalid cooked animation target".into());
            }
            let interpolation = if tag & STEP != 0 {
                Interpolation::Step
            } else {
                Interpolation::Linear
            };
            let rotation = property == Property::Rotation;
            let keys = input.count(
                MAX_KEYS,
                if rotation { 12 } else { 16 },
                size_of::<Vec4>() + 4,
            )?;
            if keys == 0 {
                return Err("empty cooked animation channel".into());
            }
            let mut times = Vec::with_capacity(keys);
            let mut values = Vec::with_capacity(keys);
            for _ in 0..keys {
                let t = input.float()?;
                if !t.is_finite()
                    || t < 0.
                    || t > duration_seconds
                    || times.last().is_some_and(|last| t <= *last)
                {
                    return Err("invalid cooked key time".into());
                }
                times.push(t);
                let value = if rotation {
                    let mut q = [0.; 4];
                    for v in &mut q {
                        let word = i16::from_le_bytes(input.take(2)?.try_into().unwrap());
                        if word == i16::MIN {
                            return Err("invalid packed rotation".into());
                        }
                        *v = f32::from(word) / 32767.;
                    }
                    let q = Vec4::from_array(q);
                    if (q.length() - 1.).abs() > 0.001 {
                        return Err("invalid packed rotation length".into());
                    }
                    q.normalize()
                } else {
                    let v = Vec4::new(input.float()?, input.float()?, input.float()?, 0.);
                    if !v.is_finite() {
                        return Err("non-finite cooked key".into());
                    }
                    v
                };
                values.push(value);
            }
            duration = duration.max(*times.last().unwrap());
            channels.push(AnimationChannel {
                node: node as usize,
                property,
                interpolation,
                times,
                values,
            });
        }
        if duration_seconds != duration {
            return Err("clip duration disagrees with keys".into());
        }
        clips.push(AnimationClip {
            name,
            duration_seconds,
            markers,
            channels,
        });
    }
    Ok(clips)
}
