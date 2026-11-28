//! UBEM v4 embeds v3 geometry and animation. V5 adds clip markers. V7 embeds painted v6 geometry with the marker-capable clip layout.
use super::*;
use crate::{
    animation::cooked,
    model_codec::{CookedModel, ModelCookMode},
    resource_codec::Reader,
};
#[cfg(feature = "model-cook")]
use crate::{model_codec::ModelCookOptions, resource_codec::Writer};
use sha2::{Digest, Sha256};

const HEADER: usize = 48;
const LIMIT: usize = 512 * 1024 * 1024;
const NONE: u32 = u32::MAX;
pub const DEFAULT_SAMPLE_RATE: u32 = 30;

pub struct AnimationData {
    rig: Rig,
    clips: Vec<AnimationClip>,
    pub sample_rate: u32,
}
impl AnimationData {
    pub fn clips(&self) -> &[AnimationClip] {
        &self.clips
    }
    pub fn skin_count(&self) -> usize {
        self.rig.skins.len()
    }
}

pub(crate) struct Input<'a> {
    reader: Reader<'a>,
    budget: usize,
}
impl Input<'_> {
    pub(crate) fn word(&mut self) -> Result<u32, String> {
        self.reader.word()
    }
    pub(crate) fn float(&mut self) -> Result<f32, String> {
        self.reader.float()
    }
    pub(crate) fn take(&mut self, n: usize) -> Result<&[u8], String> {
        self.reader.take(n)
    }
    pub(crate) fn count(&mut self, max: usize, wire: usize, ram: usize) -> Result<usize, String> {
        let n = self.word()? as usize;
        if n > max
            || n.checked_mul(wire)
                .is_none_or(|v| v > self.reader.bytes.len() - self.reader.offset)
        {
            return Err("invalid cooked rig count".into());
        }
        self.budget = self
            .budget
            .checked_sub(n.checked_mul(ram).ok_or("rig size overflow")?)
            .ok_or("decoded rig exceeds limit")?;
        Ok(n)
    }
    pub(crate) fn name(&mut self) -> Result<Option<String>, String> {
        let marker = self.word()?;
        if marker == NONE {
            return Ok(None);
        }
        let n = marker as usize;
        if n > 4096 {
            return Err("rig name exceeds limit".into());
        }
        self.budget = self
            .budget
            .checked_sub(n)
            .ok_or("rig name exceeds budget")?;
        Ok(Some(
            std::str::from_utf8(self.take(n)?)
                .map_err(|_| "invalid rig name")?
                .to_owned(),
        ))
    }
    fn floats<const N: usize>(&mut self) -> Result<[f32; N], String> {
        let mut v = [0.; N];
        for val in &mut v {
            *val = self.float()?;
            if !val.is_finite() {
                return Err("non-finite rig data".into());
            }
        }
        Ok(v)
    }
}

#[cfg(feature = "model-cook")]
pub(crate) fn write_name(out: &mut Writer, name: Option<&str>) -> Result<(), String> {
    if let Some(name) = name {
        if name.len() > 4096 {
            return Err("rig name exceeds limit".into());
        }
        out.word(name.len() as u32)?;
        out.push(name.as_bytes())
    } else {
        out.word(NONE)
    }
}

/// Cook a complete animated model. Sampling rate governs subdivision of cubic
/// tracks. Step boundaries and authored linear keys retain their timestamps.
#[cfg(feature = "model-cook")]
pub fn encode(
    mut model: AnimatedModel,
    options: ModelCookOptions,
    sample_rate: u32,
    limit: usize,
) -> Result<Vec<u8>, String> {
    if options.mode != ModelCookMode::Hierarchy
        || !(1..=240).contains(&sample_rate)
        || !(HEADER..=LIMIT).contains(&limit)
    {
        return Err("invalid animated cook mode, sample rate or limit".into());
    }
    let geometry = crate::model_codec::encode_geometry(
        model.geometry,
        options,
        limit - HEADER,
        &mut model.rig.influences,
    )?;
    let mut out = Writer {
        bytes: Vec::new(),
        limit,
    };
    out.push(b"UBEMDL\0\0")?;
    let has_markers = model.clips.iter().any(|clip| !clip.markers.is_empty());
    let has_colors = geometry[8] == 6;
    out.word(if has_colors {
        7
    } else if has_markers {
        5
    } else {
        4
    })?;
    out.word(geometry.len() as u32)?;
    out.push(&[0; 32])?;
    out.push(&geometry)?;
    drop(geometry);
    out.word(sample_rate)?;
    out.word(model.rig.skins.len() as u32)?;
    for skin in &model.rig.skins {
        write_name(&mut out, skin.name.as_deref())?;
        out.word(skin.joints.len() as u32)?;
        for (&node, matrix) in skin.joints.iter().zip(&skin.inverse_bind) {
            out.word(node as u32)?;
            for f in matrix.to_cols_array() {
                out.word(f.to_bits())?;
            }
        }
    }
    out.word(model.rig.rest.len() as u32)?;
    for (local, skin) in model.rig.rest.iter().zip(&model.rig.node_skins) {
        out.word(skin.map_or(NONE, |n| n as u32))?;
        out.word(u32::from(local.is_some()))?;
        if let Some(t) = local {
            for f in t
                .translation
                .to_array()
                .into_iter()
                .chain(t.rotation.to_array())
                .chain(t.scale.to_array())
            {
                out.word(f.to_bits())?;
            }
        }
    }
    out.word(model.rig.influences.len() as u32)?;
    for skin in model.rig.influences {
        let stream = skin.unwrap_or_default();
        out.word(stream.len() as u32)?;
        for v in stream {
            for j in v.joints {
                out.push(&j.to_le_bytes())?;
            }
            for w in v.weights {
                out.word(w.to_bits())?;
            }
        }
    }
    cooked::encode(
        &mut out,
        &model.clips,
        sample_rate,
        has_markers || has_colors,
    )?;
    let hash = Sha256::digest(&out.bytes[HEADER..]);
    out.bytes[16..HEADER].copy_from_slice(&hash);
    decode(&out.bytes, limit)?;
    Ok(out.bytes)
}

pub(crate) fn decode(bytes: &[u8], limit: usize) -> Result<CookedModel, String> {
    if bytes.len() < HEADER
        || bytes.len() > limit.min(LIMIT)
        || &bytes[..8] != b"UBEMDL\0\0"
        || !matches!(&bytes[8..12], [4 | 5 | 7, 0, 0, 0])
    {
        return Err("invalid animated model header".into());
    }
    if Sha256::digest(&bytes[HEADER..])[..] != bytes[16..HEADER] {
        return Err("animated model checksum mismatch".into());
    }
    let size = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let end = HEADER
        .checked_add(size)
        .ok_or("invalid animated geometry size")?;
    let payload = bytes
        .get(HEADER..end)
        .ok_or("truncated animated geometry")?;
    let geometry_version = if bytes[8] == 7 { 6 } else { 3 };
    if payload.get(..8) != Some(b"UBEMDL\0\0")
        || payload.get(8..12) != Some(&[geometry_version, 0, 0, 0])
    {
        return Err("unexpected geometry version in animated model".into());
    }
    let mut model = crate::model_codec::decode_model(payload, limit)?;
    if model.options.mode != ModelCookMode::Hierarchy {
        return Err("animated geometry must retain its hierarchy".into());
    }
    let graph = &model.model.graph;
    let nodes = graph.nodes();
    let mut input = Input {
        reader: Reader {
            bytes: &bytes[end..],
            offset: 0,
        },
        budget: limit
            .min(LIMIT)
            .checked_sub(model.model.retained_bytes())
            .ok_or("decoded geometry exceeds rig budget")?,
    };
    let rate = input.word()?;
    if !(1..=240).contains(&rate) {
        return Err("invalid cooked animation sample rate".into());
    }
    let mut roots = Vec::with_capacity(nodes.len());
    for (i, node) in nodes.iter().enumerate() {
        if node.parent.is_some_and(|p| p >= i) {
            return Err("rig requires parent-before-child node order".into());
        }
        roots.push(node.parent.map_or(i, |p| roots[p]));
    }
    let mut rig = Rig::default();
    let skins = input.count(nodes.len(), 8, size_of::<Skin>())?;
    for _ in 0..skins {
        let name = input.name()?;
        let count = input.count(MAX_SKIN_JOINTS, 68, size_of::<usize>() + size_of::<Mat4>())?;
        if count == 0 {
            return Err("empty cooked skin".into());
        }
        let mut joints = Vec::with_capacity(count);
        let mut inverse_bind = Vec::with_capacity(count);
        for _ in 0..count {
            let j = input.word()? as usize;
            if j >= nodes.len()
                || joints.contains(&j)
                || joints
                    .first()
                    .is_some_and(|&first| roots[first] != roots[j])
            {
                return Err("invalid cooked joint hierarchy".into());
            }
            joints.push(j);
            let m = Mat4::from_cols_array(&input.floats()?);
            inverse_bind
                .push(checked_model_matrix(m.to_cols_array_2d()).map_err(|e| e.to_string())?);
        }
        rig.skins.push(Skin {
            name,
            joints,
            inverse_bind,
        });
    }
    let count = input.count(
        nodes.len(),
        8,
        size_of::<Option<LocalTrs>>() + size_of::<Option<usize>>(),
    )?;
    if count != nodes.len() {
        return Err("cooked rig node count mismatch".into());
    }
    let mut limits = vec![None::<usize>; model.model.meshes.len()];
    for node in nodes {
        let skin = match input.word()? {
            NONE => None,
            v => Some(v as usize),
        };
        if let Some(s) = skin {
            let n = rig.skins.get(s).ok_or("invalid node skin")?.joints.len();
            if node.primitives.is_empty() {
                return Err("skinned node has no primitives".into());
            }
            for &p in &node.primitives {
                limits[p] = Some(limits[p].map_or(n, |old| old.min(n)));
            }
        }
        rig.node_skins.push(skin);
        let local = match input.word()? {
            0 => None,
            1 => {
                let t = LocalTrs {
                    translation: input.floats::<3>()?.into(),
                    rotation: Quat::from_array(input.floats()?),
                    scale: input.floats::<3>()?.into(),
                };
                if (t.rotation.length() - 1.).abs() > 0.001 {
                    return Err("invalid rest rotation".into());
                }
                let m = Mat4::from_scale_rotation_translation(t.scale, t.rotation, t.translation);
                if m.to_cols_array()
                    .iter()
                    .zip(node.local.iter().flatten())
                    .any(|(&a, &b)| !a.is_finite() || (a - b).abs() > 1e-4 * (1. + b.abs()))
                {
                    return Err("rest transforms disagree with geometry".into());
                }
                Some(t)
            }
            _ => return Err("invalid rest transform tag".into()),
        };
        rig.rest.push(local);
    }
    if input.count(limits.len(), 4, size_of::<Option<Vec<VertexInfluences>>>())? != limits.len() {
        return Err("skin primitive count mismatch".into());
    }
    for (mesh, limit) in model.model.meshes.iter().zip(limits) {
        let expected = limit.map_or(0, |_| mesh.vertices.len());
        let count = input.count(expected, 24, size_of::<VertexInfluences>())?;
        if count != expected {
            return Err("skin vertex count mismatch".into());
        }
        let Some(limit) = limit else {
            rig.influences.push(None);
            continue;
        };
        let mut weights = Vec::with_capacity(count);
        for _ in 0..count {
            let mut joints = [0; 4];
            for j in &mut joints {
                *j = u16::from_le_bytes(input.take(2)?.try_into().unwrap());
            }
            let w = input.floats::<4>()?;
            validate_weights(&joints, &w, limit)?;
            weights.push(VertexInfluences { joints, weights: w });
        }
        rig.influences.push(Some(weights));
    }
    let clips = cooked::decode(
        &mut input,
        graph,
        &rig.rest.iter().map(Option::is_some).collect::<Vec<_>>(),
        bytes[8] >= 5,
    )?;
    if input.reader.offset != input.reader.bytes.len() {
        return Err("unexpected trailing rig bytes".into());
    }
    model.animation = Some(AnimationData {
        rig,
        clips,
        sample_rate: rate,
    });
    Ok(model)
}

impl CookedModel {
    pub fn into_animated(self) -> Result<AnimatedModel, String> {
        let animation = self.animation.ok_or("cooked model has no animation data")?;
        Ok(AnimatedModel {
            geometry: self.model,
            rig: animation.rig,
            clips: animation.clips,
        })
    }
    pub fn into_static(self) -> Result<StaticModel, String> {
        if self.animation.is_some() {
            return Err("use the animated model loader for a cooked rig".into());
        }
        Ok(self.model)
    }
}
