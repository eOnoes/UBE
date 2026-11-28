//! Primitive-local collision data. Runtime decoding needs no hull generator.
use crate::{StaticModel, TexturedMesh};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
pub(crate) const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_POINTS: usize = 1_000_000;
const MAX_TRIANGLES: usize = 2_000_000;
#[cfg(feature = "model-cook")]
const HULL_INPUT: usize = 4096;
const HULL_POINTS: usize = 1024;
const HULL_FACES: usize = 4096;
pub(crate) const VALIDATION_WORK: usize = 16_000_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollisionCookMode {
    None,
    #[default]
    Auto,
    Trimesh,
    ConvexHull,
    Both,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CollisionStatus {
    Ready,
    Disabled,
    Degenerate,
    BudgetExceeded,
    OutOfRange,
    HullFailed,
}
#[derive(Clone, Debug, PartialEq)]
pub struct TriangleGeometry {
    pub(crate) vertices: Vec<[f32; 3]>,
    pub(crate) triangles: Vec<[u32; 3]>,
}
impl TriangleGeometry {
    pub fn vertices(&self) -> &[[f32; 3]] {
        &self.vertices
    }
    pub fn triangles(&self) -> &[[u32; 3]] {
        &self.triangles
    }
    fn bytes(&self) -> usize {
        self.vertices.capacity() * 12 + self.triangles.capacity() * 12
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct MeshCollisionData {
    pub(crate) source_hash: String,
    pub(crate) triangle: Option<TriangleGeometry>,
    pub(crate) hull: Option<TriangleGeometry>,
    pub(crate) triangle_status: CollisionStatus,
    pub(crate) hull_status: CollisionStatus,
}
impl MeshCollisionData {
    #[cfg(feature = "model-cook")]
    pub(crate) fn encoded_bytes(&self) -> usize {
        self.triangle
            .iter()
            .chain(&self.hull)
            .map(|g| (g.vertices.len() + g.triangles.len()) * 12)
            .sum()
    }
    pub fn triangle_mesh(&self) -> Option<&TriangleGeometry> {
        self.triangle.as_ref()
    }
    pub fn convex_hull(&self) -> Option<&TriangleGeometry> {
        self.hull.as_ref()
    }
    pub fn triangle_status(&self) -> CollisionStatus {
        self.triangle_status
    }
    pub fn hull_status(&self) -> CollisionStatus {
        self.hull_status
    }
    pub(crate) fn retained_bytes(&self) -> usize {
        self.source_hash.capacity()
            + self.triangle.as_ref().map_or(0, TriangleGeometry::bytes)
            + self.hull.as_ref().map_or(0, TriangleGeometry::bytes)
    }
}
impl StaticModel {
    /// Validates that a public/procedural mesh was not edited after its collision cook.
    /// Data is primitive-local; hierarchy/instance transforms are applied by the consumer.
    pub fn collision_mesh(&self, primitive: usize) -> Result<&MeshCollisionData, String> {
        let mesh = self
            .meshes
            .get(primitive)
            .ok_or("unknown collision primitive")?;
        let data = self
            .collision
            .get(primitive)
            .ok_or("model has no cooked collision data; recook with collision enabled")?;
        if data.source_hash != source_hash(mesh) {
            return Err("collision data is stale relative to mesh positions/indices".into());
        }
        Ok(data)
    }
}
fn source_hash(mesh: &TexturedMesh) -> String {
    let mut h = Sha256::new();
    h.update((mesh.vertices.len() as u64).to_le_bytes());
    h.update((mesh.indices.len() as u64).to_le_bytes());
    for vertex in &mesh.vertices {
        for p in vertex.position {
            h.update(p.to_bits().to_le_bytes());
        }
    }
    for i in &mesh.indices {
        h.update(i.to_le_bytes());
    }
    format!("{:x}", h.finalize())
}
fn point_key(v: [f32; 3]) -> Result<[u32; 3], CollisionStatus> {
    if v.iter().any(|f| !f.is_finite() || f.abs() > 1_000_000.) {
        return Err(CollisionStatus::OutOfRange);
    }
    Ok(v.map(|f| if f == 0. { 0 } else { f.to_bits() }))
}
fn point(v: [f32; 3]) -> glam::DVec3 {
    glam::DVec3::new(v[0] as f64, v[1] as f64, v[2] as f64)
}
fn area(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f64 {
    (point(b) - point(a))
        .cross(point(c) - point(a))
        .length_squared()
}
fn rotate(t: [u32; 3]) -> [u32; 3] {
    let i = if t[0] <= t[1] && t[0] <= t[2] {
        0
    } else if t[1] <= t[2] {
        1
    } else {
        2
    };
    [t[i], t[(i + 1) % 3], t[(i + 2) % 3]]
}
fn triangle_data(mesh: &TexturedMesh) -> Result<TriangleGeometry, CollisionStatus> {
    if mesh.vertices.len() > MAX_POINTS || mesh.indices.len() / 3 > MAX_TRIANGLES {
        return Err(CollisionStatus::BudgetExceeded);
    }
    let mut points = BTreeMap::new();
    for t in mesh.indices.as_chunks::<3>().0 {
        let v = t.map(|i| mesh.vertices.get(i as usize).map(|p| p.position));
        let [Some(a), Some(b), Some(c)] = v else {
            return Err(CollisionStatus::Degenerate);
        };
        let keys = [point_key(a)?, point_key(b)?, point_key(c)?];
        if area(a, b, c) == 0. {
            continue;
        }
        for key in keys {
            points.insert(key, 0u32);
        }
    }
    if points.is_empty() {
        return Err(CollisionStatus::Degenerate);
    }
    let mut vertices = Vec::with_capacity(points.len());
    for (key, index) in &mut points {
        *index = vertices.len() as u32;
        vertices.push(key.map(f32::from_bits));
    }
    let mut triangles = Vec::with_capacity(mesh.indices.len() / 3);
    for t in mesh.indices.as_chunks::<3>().0 {
        let p = t.map(|i| mesh.vertices[i as usize].position);
        if area(p[0], p[1], p[2]) == 0. {
            continue;
        }
        triangles.push(rotate(p.map(|v| points[&point_key(v).unwrap()])));
    }
    triangles.sort_unstable();
    triangles.dedup();
    Ok(TriangleGeometry {
        vertices,
        triangles,
    })
}
fn validate_geometry(g: &TriangleGeometry, hull: bool) -> Result<(), String> {
    let (points, faces) = if hull {
        (HULL_POINTS, HULL_FACES)
    } else {
        (MAX_POINTS, MAX_TRIANGLES)
    };
    if g.vertices.is_empty()
        || g.vertices.len() > points
        || g.triangles.is_empty()
        || g.triangles.len() > faces
    {
        return Err("collision geometry count limit".into());
    }
    for v in &g.vertices {
        point_key(*v).map_err(|_| "collision coordinate out of range")?;
    }
    for t in &g.triangles {
        if t.iter().any(|&i| i as usize >= g.vertices.len())
            || area(
                g.vertices[t[0] as usize],
                g.vertices[t[1] as usize],
                g.vertices[t[2] as usize],
            ) == 0.
        {
            return Err("invalid/degenerate collision triangle".into());
        }
    }
    Ok(())
}
fn validate_hull(
    g: &TriangleGeometry,
    input: &TriangleGeometry,
    work: &mut usize,
) -> Result<(), String> {
    validate_geometry(g, true)?;
    let mut unique = std::collections::BTreeSet::new();
    if g.vertices
        .iter()
        .any(|v| !unique.insert(point_key(*v).unwrap()))
    {
        return Err("hull contains duplicate positions".into());
    }
    let mut used = vec![false; g.vertices.len()];
    for t in &g.triangles {
        for i in t {
            used[*i as usize] = true;
        }
    }
    if used.contains(&false) {
        return Err("hull contains unreferenced positions".into());
    }
    let cost = g
        .triangles
        .len()
        .checked_mul(g.vertices.len().saturating_add(input.vertices.len()))
        .and_then(|n| n.checked_add(g.vertices.len().checked_mul(input.vertices.len())?))
        .ok_or("hull work overflow")?;
    *work = work
        .checked_sub(cost)
        .ok_or("collision hull validation work exceeds limit")?;
    let center =
        g.vertices.iter().map(|p| point(*p)).sum::<glam::DVec3>() / g.vertices.len() as f64;
    let extent = g
        .vertices
        .iter()
        .map(|p| (point(*p) - center).length())
        .fold(0., f64::max);
    let tolerance = (extent * 1e-5).max(1e-12);
    // Containment alone would accept an inflated replacement hull. Every cooked
    // corner must also come from the source point set (within f32 hull roundoff).
    if g.vertices.iter().any(|p| {
        !input
            .vertices
            .iter()
            .any(|q| (point(*p) - point(*q)).length() <= tolerance)
    }) {
        return Err("hull corner is not a source position".into());
    }
    let mut edges = BTreeMap::<(u32, u32), (usize, i32)>::new();
    let mut volume = 0.;
    for t in &g.triangles {
        let [a, b, c] = t.map(|i| point(g.vertices[i as usize]));
        let normal = (b - a).cross(c - a).normalize();
        if g.vertices
            .iter()
            .chain(&input.vertices)
            .any(|p| normal.dot(point(*p) - a) > tolerance)
        {
            return Err("hull is inward, nonconvex or excludes source geometry".into());
        }
        volume += (a - center).dot((b - center).cross(c - center));
        for (x, y) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let pair = edges.entry((x.min(y), x.max(y))).or_default();
            pair.0 += 1;
            pair.1 += if x < y { 1 } else { -1 };
        }
    }
    if volume <= extent.powi(3) * 1e-12
        || edges.values().any(|&(count, sum)| count != 2 || sum != 0)
    {
        return Err("hull is not a closed positive-volume manifold".into());
    }
    Ok(())
}
#[cfg(feature = "model-cook")]
fn hull(input: &TriangleGeometry, work: &mut usize) -> Result<TriangleGeometry, CollisionStatus> {
    if input.vertices.len() > HULL_INPUT {
        return Err(CollisionStatus::BudgetExceeded);
    }
    let source: Vec<_> = input
        .vertices
        .iter()
        .map(|v| parry3d::math::Vector::new(v[0], v[1], v[2]))
        .collect();
    let (vertices, triangles) = parry3d::transformation::try_convex_hull(&source)
        .map_err(|_| CollisionStatus::HullFailed)?;
    if vertices.len() > HULL_POINTS || triangles.len() > HULL_FACES {
        return Err(CollisionStatus::BudgetExceeded);
    }
    let mut map = BTreeMap::new();
    for v in &vertices {
        map.insert(point_key(v.to_array())?, 0u32);
    }
    let mut ordered = Vec::new();
    for (key, i) in &mut map {
        *i = ordered.len() as u32;
        ordered.push(key.map(f32::from_bits));
    }
    let mut faces: Vec<_> = triangles
        .iter()
        .map(|t| rotate(t.map(|i| map[&point_key(vertices[i as usize].to_array()).unwrap()])))
        .collect();
    faces.sort_unstable();
    faces.dedup();
    let result = TriangleGeometry {
        vertices: ordered,
        triangles: faces,
    };
    validate_hull(&result, input, work).map_err(|e| {
        if e.contains("work exceeds") {
            CollisionStatus::BudgetExceeded
        } else {
            CollisionStatus::Degenerate
        }
    })?;
    Ok(result)
}
#[cfg(feature = "model-cook")]
pub(crate) fn derive(
    mesh: &TexturedMesh,
    mode: CollisionCookMode,
    work: &mut usize,
) -> Result<MeshCollisionData, String> {
    let (triangle, triangle_status) = match triangle_data(mesh) {
        Ok(t) => (Some(t), CollisionStatus::Ready),
        Err(e) => (None, e),
    };
    let (hull, hull_status) = if matches!(mode, CollisionCookMode::Trimesh) {
        (None, CollisionStatus::Disabled)
    } else if let Some(t) = &triangle {
        match hull(t, work) {
            Ok(h) => (Some(h), CollisionStatus::Ready),
            Err(e) => (None, e),
        }
    } else {
        (None, triangle_status)
    };
    let (triangle, triangle_status) = if mode == CollisionCookMode::ConvexHull {
        (None, CollisionStatus::Disabled)
    } else {
        (triangle, triangle_status)
    };
    let result = MeshCollisionData {
        source_hash: source_hash(mesh),
        triangle,
        hull,
        triangle_status,
        hull_status,
    };
    required(&result, mode)?;
    Ok(result)
}
#[cfg(feature = "model-cook")]
pub(crate) fn derive_bounded(
    mesh: &TexturedMesh,
    mode: CollisionCookMode,
    work: &mut usize,
    remaining: usize,
) -> Result<MeshCollisionData, String> {
    let mut data = derive(mesh, mode, work)?;
    if data.encoded_bytes() > remaining {
        if mode != CollisionCookMode::Auto {
            return Err("requested collision exceeds model collision byte budget".into());
        }
        data.triangle = None;
        data.hull = None;
        data.triangle_status = CollisionStatus::BudgetExceeded;
        data.hull_status = CollisionStatus::BudgetExceeded;
    }
    Ok(data)
}
fn required(data: &MeshCollisionData, mode: CollisionCookMode) -> Result<(), String> {
    if mode == CollisionCookMode::Trimesh && data.hull_status != CollisionStatus::Disabled
        || mode == CollisionCookMode::ConvexHull
            && data.triangle_status != CollisionStatus::Disabled
    {
        return Err("collision shape statuses conflict with explicit cook mode".into());
    }
    if matches!(mode, CollisionCookMode::Trimesh | CollisionCookMode::Both)
        && data.triangle.is_none()
        || matches!(
            mode,
            CollisionCookMode::ConvexHull | CollisionCookMode::Both
        ) && data.hull.is_none()
    {
        return Err(format!(
            "requested collision unavailable: triangle={:?}, hull={:?}",
            data.triangle_status, data.hull_status
        ));
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct GeometryRecord {
    vertices: usize,
    triangles: usize,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CollisionRecord {
    source_hash: String,
    triangle: Option<GeometryRecord>,
    hull: Option<GeometryRecord>,
    triangle_status: CollisionStatus,
    hull_status: CollisionStatus,
}
impl CollisionRecord {
    pub(crate) fn bytes(&self) -> Result<usize, String> {
        let mut bytes = 0usize;
        for (record, hull) in [(&self.triangle, false), (&self.hull, true)] {
            if let Some(r) = record {
                let (v, t) = if hull {
                    (HULL_POINTS, HULL_FACES)
                } else {
                    (MAX_POINTS, MAX_TRIANGLES)
                };
                if r.vertices == 0 || r.vertices > v || r.triangles == 0 || r.triangles > t {
                    return Err("collision section counts exceed limits".into());
                }
                bytes = bytes
                    .checked_add(
                        r.vertices
                            .checked_add(r.triangles)
                            .and_then(|n| n.checked_mul(12))
                            .ok_or("collision size overflow")?,
                    )
                    .ok_or("collision size overflow")?;
            }
        }
        if bytes > MAX_BYTES {
            return Err("collision data exceeds limit".into());
        }
        Ok(bytes)
    }
}
#[cfg(feature = "model-cook")]
pub(crate) fn write(
    data: &MeshCollisionData,
    writer: &mut crate::resource_codec::Writer,
) -> Result<CollisionRecord, String> {
    let record = |g: &TriangleGeometry| GeometryRecord {
        vertices: g.vertices.len(),
        triangles: g.triangles.len(),
    };
    let r = CollisionRecord {
        source_hash: data.source_hash.clone(),
        triangle: data.triangle.as_ref().map(record),
        hull: data.hull.as_ref().map(record),
        triangle_status: data.triangle_status,
        hull_status: data.hull_status,
    };
    r.bytes()?;
    for g in [&data.triangle, &data.hull].into_iter().flatten() {
        for v in &g.vertices {
            for f in v {
                writer.word(f.to_bits())?;
            }
        }
        for t in &g.triangles {
            for i in t {
                writer.word(*i)?;
            }
        }
    }
    Ok(r)
}
pub(crate) fn read(
    record: CollisionRecord,
    reader: &mut crate::resource_codec::Reader<'_>,
    mesh: &TexturedMesh,
    mode: CollisionCookMode,
    work: &mut usize,
) -> Result<MeshCollisionData, String> {
    record.bytes()?;
    let mut geometry = |r: Option<GeometryRecord>| -> Result<Option<TriangleGeometry>, String> {
        let Some(r) = r else {
            return Ok(None);
        };
        let mut vertices = Vec::with_capacity(r.vertices);
        let mut triangles = Vec::with_capacity(r.triangles);
        for _ in 0..r.vertices {
            vertices.push([reader.float()?, reader.float()?, reader.float()?]);
        }
        for _ in 0..r.triangles {
            triangles.push([reader.word()?, reader.word()?, reader.word()?]);
        }
        Ok(Some(TriangleGeometry {
            vertices,
            triangles,
        }))
    };
    let result = MeshCollisionData {
        source_hash: record.source_hash,
        triangle: geometry(record.triangle)?,
        hull: geometry(record.hull)?,
        triangle_status: record.triangle_status,
        hull_status: record.hull_status,
    };
    if result.source_hash != source_hash(mesh)
        || (result.triangle_status == CollisionStatus::Ready) != result.triangle.is_some()
        || (result.hull_status == CollisionStatus::Ready) != result.hull.is_some()
    {
        return Err("collision status/source identity mismatch".into());
    }
    let input = triangle_data(mesh);
    if let Some(t) = &result.triangle {
        validate_geometry(t, false)?;
        if input.as_ref().ok() != Some(t) {
            return Err("collision triangles differ from render geometry".into());
        }
    }
    if let Some(h) = &result.hull {
        validate_hull(
            h,
            input
                .as_ref()
                .map_err(|_| "hull source geometry unavailable")?,
            work,
        )?;
    }
    required(&result, mode)?;
    Ok(result)
}

#[cfg(all(test, feature = "model-cook"))]
mod tests;
