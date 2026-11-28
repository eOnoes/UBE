//! Source animation clips. Node indices refer to the original glTF document.
pub(crate) mod cooked;
use crate::{
    AssetError, AssetRoot, include_accessor_buffers, invalid, load_selected_buffers, model_decode,
};
use engine_scene::animator::AnimationMarker;
use glam::{Quat, Vec4};
use gltf::accessor::{DataType, Dimensions};
use gltf::animation::{Interpolation, Property, util::ReadOutputs};
use std::{collections::HashSet, path::Path};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TransformSample {
    Translation([f32; 3]),
    Rotation([f32; 4]),
    Scale([f32; 3]),
}

#[derive(Clone, Debug)]
pub struct AnimationChannel {
    node: usize,
    property: Property,
    interpolation: Interpolation,
    times: Vec<f32>,
    values: Vec<Vec4>,
}

#[derive(Clone, Debug)]
pub struct AnimationClip {
    pub name: Option<String>,
    pub duration_seconds: f32,
    pub channels: Vec<AnimationChannel>,
    /// Fixed-step events authored on this glTF animation.
    pub markers: Vec<AnimationMarker>,
}

impl AnimationClip {
    pub(crate) fn heap_bytes(&self) -> usize {
        self.name.as_ref().map_or(0, String::capacity)
            + marker_bytes(&self.markers)
            + self.channels.capacity() * size_of::<AnimationChannel>()
            + self
                .channels
                .iter()
                .map(|c| {
                    c.times.capacity() * size_of::<f32>() + c.values.capacity() * size_of::<Vec4>()
                })
                .sum::<usize>()
    }
}

fn marker_bytes(markers: &Vec<AnimationMarker>) -> usize {
    markers.capacity() * size_of::<AnimationMarker>()
        + markers
            .iter()
            .map(|marker| marker.name.capacity())
            .sum::<usize>()
}

fn clip_markers(
    path: &Path,
    clip: &gltf::Animation<'_>,
    remaining: &mut usize,
) -> Result<Vec<AnimationMarker>, AssetError> {
    #[derive(serde::Deserialize)]
    struct Extras<'a> {
        #[serde(borrow)]
        ube_markers: Option<&'a serde_json::value::RawValue>,
    }

    let Some(extras) = clip.extras().as_ref() else {
        return Ok(Vec::new());
    };
    let json = extras.get().trim_start();
    if !json.starts_with('{') {
        return Ok(Vec::new());
    }
    let extras: Extras<'_> = serde_json::from_str(json)
        .map_err(|error| invalid(path, format!("animation extras: {error}")))?;
    let Some(list) = extras.ube_markers else {
        return Ok(Vec::new());
    };
    if list.get().len() > 64 * 1024 {
        return Err(invalid(path, "animation marker metadata exceeds 64 KiB"));
    }
    let markers: Vec<AnimationMarker> = serde_json::from_str(list.get())
        .map_err(|error| invalid(path, format!("animation markers: {error}")))?;
    AnimationMarker::validate_track(&markers).map_err(|message| invalid(path, message))?;
    model_decode::charge(path, remaining, marker_bytes(&markers), "animation markers")?;
    Ok(markers)
}

impl AnimationChannel {
    pub fn node_index(&self) -> usize {
        self.node
    }

    /// Sample one local transform property, holding the endpoints outside the key range.
    pub fn sample(&self, seconds: f32) -> Result<TransformSample, &'static str> {
        if !seconds.is_finite() {
            return Err("animation sample time must be finite");
        }
        let next = self.times.partition_point(|t| *t <= seconds);
        let left = next.saturating_sub(1);
        let cubic = self.interpolation == Interpolation::CubicSpline;
        let key = |i: usize| self.values[if cubic { 3 * i + 1 } else { i }];
        let mut value = key(left);
        if next != 0 && next < self.times.len() && seconds > self.times[left] {
            let dt = self.times[next] - self.times[left];
            let t = (seconds - self.times[left]) / dt;
            let end = key(next);
            value = match self.interpolation {
                Interpolation::Step => value,
                Interpolation::Linear if self.property == Property::Rotation => {
                    let start = Quat::from_array(value.to_array()).normalize();
                    let end = Quat::from_array(end.to_array()).normalize();
                    Vec4::from_array(start.slerp(end, t).to_array())
                }
                Interpolation::Linear => value.lerp(end, t),
                Interpolation::CubicSpline => {
                    let t2 = t * t;
                    let t3 = t2 * t;
                    value * (2. * t3 - 3. * t2 + 1.)
                        + self.values[3 * left + 2] * ((t3 - 2. * t2 + t) * dt)
                        + end * (-2. * t3 + 3. * t2)
                        + self.values[3 * next] * ((t3 - t2) * dt)
                }
            };
        }
        if !value.is_finite() {
            return Err("animation sample exceeds representable range");
        }
        Ok(match self.property {
            Property::Translation => TransformSample::Translation(value.truncate().to_array()),
            Property::Scale => TransformSample::Scale(value.truncate().to_array()),
            Property::Rotation => TransformSample::Rotation(
                value
                    .try_normalize()
                    .ok_or("animation sampled a degenerate rotation")?
                    .to_array(),
            ),
            Property::MorphTargetWeights => unreachable!("weight channels rejected during import"),
        })
    }
}

/// Read transform clips from a loose .gltf or .glb. External buffers resolve
/// through the same asset root and size checks used by model loading.
pub fn load_gltf_clips(
    root: &AssetRoot,
    file: impl AsRef<Path>,
) -> Result<Vec<AnimationClip>, AssetError> {
    let path = root.resolve(file)?;
    let limit = model_decode::DEFAULT_MODEL_BYTES;
    let input = model_decode::read(&path, limit)?;
    let gltf = gltf::Gltf::from_slice(&input).map_err(|source| AssetError::Import {
        path: path.clone(),
        source,
    })?;
    drop(input);
    let doc = gltf.document;
    if let Some(extension) = doc
        .extensions_required()
        .find(|name| !crate::material_import::supports_required_extension(name))
    {
        return Err(invalid(
            &path,
            format!("unsupported required glTF extension {extension}"),
        ));
    }
    let mut used = HashSet::new();
    include_clip_buffers(&doc, &mut used, None);
    let buffers = load_selected_buffers(&path, Some(root), None, &doc, gltf.blob, &used, limit)?;
    let mut remaining = limit;
    read_clips(&path, &doc, &buffers, &mut remaining, None)
}

pub(super) fn include_clip_buffers(
    doc: &gltf::Document,
    used: &mut HashSet<usize>,
    selected: Option<&HashSet<usize>>,
) {
    for animation in doc.animations() {
        for channel in animation.channels() {
            if selected.is_some_and(|set| !set.contains(&channel.target().node().index())) {
                continue;
            }
            include_accessor_buffers(channel.sampler().input(), used);
            include_accessor_buffers(channel.sampler().output(), used);
        }
    }
}

pub(super) fn read_clips(
    path: &Path,
    doc: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    remaining: &mut usize,
    selected: Option<&HashSet<usize>>,
) -> Result<Vec<AnimationClip>, AssetError> {
    let mut result = Vec::new();
    for clip in doc.animations() {
        let mut channels = Vec::new();
        let mut targets = HashSet::new();
        let mut duration = 0.0_f32;
        for source in clip.channels() {
            let target = source.target();
            if selected.is_some_and(|set| !set.contains(&target.node().index())) {
                continue;
            }
            if matches!(
                target.node().transform(),
                gltf::scene::Transform::Matrix { .. }
            ) {
                return Err(invalid(
                    path,
                    "animated node must use decomposed transforms",
                ));
            }
            if !targets.insert((target.node().index(), target.property() as u8)) {
                return Err(invalid(path, "duplicate animation channel target"));
            }
            let channel = read_channel(path, source, buffers, remaining)?;
            duration = duration.max(*channel.times.last().expect("validated non-empty channel"));
            channels.push(channel);
        }
        if channels.is_empty() {
            if clip.channels().next().is_some() {
                continue;
            }
            return Err(invalid(path, "animation clip has no channels"));
        }
        let markers = clip_markers(path, &clip, remaining)?;
        if duration == 0. && !markers.is_empty() {
            return Err(invalid(
                path,
                "animation markers require a positive clip duration",
            ));
        }
        result.push(AnimationClip {
            markers,
            name: clip.name().map(str::to_owned),
            duration_seconds: duration,
            channels,
        });
    }
    Ok(result)
}

fn read_channel(
    path: &Path,
    source: gltf::animation::Channel<'_>,
    buffers: &[gltf::buffer::Data],
    remaining: &mut usize,
) -> Result<AnimationChannel, AssetError> {
    let property = source.target().property();
    let sampler = source.sampler();
    let input = sampler.input();
    let output = sampler.output();
    let interpolation = sampler.interpolation();
    let cubic = interpolation == Interpolation::CubicSpline;
    let count = input.count();
    if input.data_type() != DataType::F32
        || input.dimensions() != Dimensions::Scalar
        || input.normalized()
        || count == 0
        || (cubic && count < 2)
        || count.checked_mul(if cubic { 3 } else { 1 }) != Some(output.count())
    {
        return Err(invalid(path, "invalid animation input or output count"));
    }
    let format_ok = match property {
        Property::Translation | Property::Scale => {
            output.dimensions() == Dimensions::Vec3
                && output.data_type() == DataType::F32
                && !output.normalized()
        }
        Property::Rotation => {
            output.dimensions() == Dimensions::Vec4
                && match output.data_type() {
                    DataType::F32 => !output.normalized(),
                    DataType::I8 | DataType::U8 | DataType::I16 | DataType::U16 => {
                        output.normalized()
                    }
                    _ => false,
                }
        }
        Property::MorphTargetWeights => {
            return Err(invalid(path, "morph weight animation is unsupported"));
        }
    };
    if !format_ok {
        return Err(invalid(path, "invalid transform animation output format"));
    }
    let decoded_bytes = output
        .count()
        .checked_mul(size_of::<Vec4>())
        .and_then(|n| n.checked_add(count.checked_mul(size_of::<f32>())?))
        .and_then(|n| n.checked_add(size_of::<AnimationChannel>()))
        .ok_or_else(|| invalid(path, "animation decoded size overflow"))?;
    model_decode::charge(path, remaining, decoded_bytes, "animation channels")?;
    for a in [input, output] {
        model_decode::accessor(path, a.clone())?;
        model_decode::sparse_indices(path, a, buffers)?;
    }
    let reader = source.reader(|buffer| buffers.get(buffer.index()).map(|data| data.0.as_slice()));
    let times: Vec<_> = reader
        .read_inputs()
        .ok_or_else(|| invalid(path, "missing animation times"))?
        .collect();
    if times.len() != count
        || times.iter().any(|t| !t.is_finite() || *t < 0.)
        || times.windows(2).any(|w| w[1] <= w[0])
    {
        return Err(invalid(
            path,
            "animation times must be finite, nonnegative and increasing",
        ));
    }
    let values: Vec<_> = match reader
        .read_outputs()
        .ok_or_else(|| invalid(path, "missing animation outputs"))?
    {
        ReadOutputs::Translations(v) | ReadOutputs::Scales(v) => {
            v.map(|[x, y, z]| Vec4::new(x, y, z, 0.)).collect()
        }
        ReadOutputs::Rotations(v) => v.into_f32().map(Vec4::from_array).collect(),
        ReadOutputs::MorphTargetWeights(_) => {
            return Err(invalid(path, "unsupported morph weight channel"));
        }
    };
    if values.len() != count * if cubic { 3 } else { 1 } || values.iter().any(|v| !v.is_finite()) {
        return Err(invalid(path, "invalid transform animation values"));
    }
    if property == Property::Rotation
        && values
            .iter()
            .skip(usize::from(cubic))
            .step_by(if cubic { 3 } else { 1 })
            .any(|v| (v.length() - 1.).abs() > 0.02)
    {
        return Err(invalid(
            path,
            "animation rotation keys must have unit length",
        ));
    }
    Ok(AnimationChannel {
        node: source.target().node().index(),
        property,
        interpolation,
        times,
        values,
    })
}
