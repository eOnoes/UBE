//! Normalize glTF surface primitives before normals, skinning, collision and cooking.
use crate::{AssetError, invalid};
use gltf::{Primitive, mesh::Mode};
use std::path::Path;

pub(super) fn is_surface(mode: Mode) -> bool {
    matches!(
        mode,
        Mode::Triangles | Mode::TriangleStrip | Mode::TriangleFan
    )
}

pub(super) fn splits_flat_vertices(p: &Primitive<'_>) -> bool {
    p.get(&gltf::Semantic::Normals).is_none()
        && (p.indices().is_some() || p.mode() != Mode::Triangles)
}

pub(super) fn corner_count(path: &Path, mode: Mode, inputs: usize) -> Result<usize, AssetError> {
    match mode {
        Mode::Triangles if inputs > 0 && inputs.is_multiple_of(3) => Ok(inputs),
        Mode::TriangleStrip | Mode::TriangleFan if inputs >= 3 => (inputs - 2)
            .checked_mul(3)
            .ok_or_else(|| invalid(path, "triangle corner count overflow")),
        _ if is_surface(mode) => Err(invalid(
            path,
            "primitive has empty vertices or incomplete triangles",
        )),
        _ => Err(invalid(
            path,
            format!("primitive uses unsupported mode {mode:?}; expected triangles"),
        )),
    }
}

/// The same corner order drives mesh indices and duplicated per-corner skin weights.
pub(super) fn read_corners<T>(
    path: &Path,
    p: &Primitive<'_>,
    buffers: &[gltf::buffer::Data],
    vertex_count: usize,
    mut map: impl FnMut(u32) -> Result<T, AssetError>,
) -> Result<Vec<T>, AssetError> {
    let mode = p.mode();
    let count = corner_count(path, mode, p.indices().map_or(vertex_count, |a| a.count()))?;
    let reader = p.reader(|buffer| Some(&buffers[buffer.index()]));
    let mut source: Box<dyn Iterator<Item = u32> + '_> = if p.indices().is_some() {
        Box::new(
            reader
                .read_indices()
                .ok_or_else(|| invalid(path, "unreadable triangle indices"))?
                .into_u32(),
        )
    } else {
        Box::new(
            0..u32::try_from(vertex_count)
                .map_err(|_| invalid(path, "vertex count exceeds index range"))?,
        )
    };
    let mut corners = Vec::with_capacity(count);
    if mode == Mode::Triangles {
        for index in source {
            corners.push(map(index)?);
        }
    } else {
        let missing = || invalid(path, "incomplete triangle surface");
        let first = source.next().ok_or_else(missing)?;
        let mut previous = first;
        let mut last = source.next().ok_or_else(missing)?;
        for (face, next) in source.enumerate() {
            let triangle = if mode == Mode::TriangleFan {
                [first, last, next]
            } else if face.is_multiple_of(2) {
                [previous, last, next]
            } else {
                [last, previous, next]
            };
            for index in triangle {
                corners.push(map(index)?);
            }
            previous = last;
            last = next;
        }
    }
    if corners.len() != count {
        return Err(invalid(path, "triangle corner count differs from accessor"));
    }
    Ok(corners)
}
