//! Cooked-data -> real native geometry. Asset leases/publication are runtime-owned.
//! No hull generation, bounding-box substitution or native-handle serialization.
use super::*;
use engine_assets::StaticModel;
use engine_scene::{BodyKind, CookedMeshKind, MeshColliderSelection};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
mod budget;
use budget::{CachedNative, LinearKey};
pub use budget::{MeshPreparationBudget, MeshPreparationStats};
const NATIVE_CACHE_VARIANTS: usize = 4;

const MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;

#[derive(Clone, Debug, thiserror::Error, PartialEq)]
#[error("mesh collider: {0}")]
pub struct MeshColliderError(pub String);
fn error(reason: impl Into<String>) -> MeshColliderError {
    MeshColliderError(reason.into())
}

/// Independent immutable cooked geometry; cloning shares its CPU allocation.
/// This has no scene identity and does not install a collider in a running game.
#[derive(Clone)]
pub struct PreparedMeshCollider {
    data: Arc<MeshData>,
}
struct MeshData {
    vertices: Vec<glam::Vec3>,
    triangles: Vec<[u32; 3]>,
    kind: CookedMeshKind,
    budget: MeshPreparationBudget,
    preparations: Mutex<VecDeque<(LinearKey, CachedNative)>>,
    building: Mutex<()>,
}
impl engine_scene::MeshColliderGeometry for PreparedMeshCollider {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn kind(&self) -> CookedMeshKind {
        PreparedMeshCollider::kind(self)
    }
    fn validate_world(&self, world: [[f32; 4]; 4], body: BodyKind) -> Result<(), String> {
        self.prepare(world, body)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}
/// Validated native shape and pose, ready for a physics publication boundary.
/// Native backend types stay private to this crate.
pub struct PreparedMeshGeometry {
    pub(crate) shape: SharedShape,
    pub(crate) pose: Pose,
    kind: CookedMeshKind,
    _budget: MeshPreparationBudget,
}
impl PreparedMeshGeometry {
    pub fn world_bounds(&self) -> [[f32; 3]; 2] {
        let bounds = self.shape.compute_aabb(&self.pose);
        [bounds.mins.into(), bounds.maxs.into()]
    }
    pub fn kind(&self) -> CookedMeshKind {
        self.kind
    }
}
impl PreparedMeshCollider {
    /// Uses the selected node's full authored graph transform. ModelPose edits
    /// are deliberately separate; callers must prepare an explicit new geometry
    /// revision to change collision, rather than silently following visual poses.
    pub fn from_model(
        model: &StaticModel,
        selection: &MeshColliderSelection,
    ) -> Result<Self, MeshColliderError> {
        Self::from_model_with_budget(model, selection, MeshPreparationBudget::default())
    }
    pub fn from_model_with_budget(
        model: &StaticModel,
        selection: &MeshColliderSelection,
        budget: MeshPreparationBudget,
    ) -> Result<Self, MeshColliderError> {
        selection.validate().map_err(error)?;
        let node = model
            .graph
            .node_selected(&selection.node)
            .map_err(|e| error(e.to_string()))?;
        let primitive = *model.graph.nodes()[node]
            .primitives
            .get(selection.primitive as usize)
            .ok_or_else(|| error("selected node has no such primitive ordinal"))?;
        // This validates the cook's source hash against actual public mesh data.
        let cooked = model.collision_mesh(primitive).map_err(error)?;
        let geometry = match selection.kind {
            CookedMeshKind::ConvexHull => cooked.convex_hull().ok_or_else(|| {
                error(format!(
                    "convex cook unavailable: {:?}",
                    cooked.hull_status()
                ))
            })?,
            CookedMeshKind::TriangleMesh => cooked.triangle_mesh().ok_or_else(|| {
                error(format!(
                    "triangle cook unavailable: {:?}",
                    cooked.triangle_status()
                ))
            })?,
        };
        let bytes = geometry
            .vertices()
            .len()
            .checked_add(geometry.triangles().len())
            .and_then(|n| n.checked_mul(12))
            .ok_or_else(|| error("input byte count overflow"))?;
        if bytes > MAX_INPUT_BYTES {
            return Err(error("selected geometry exceeds 64 MiB input limit"));
        }
        let transform = Mat4::from_cols_array_2d(
            &model
                .graph
                .node_world(node)
                .ok_or_else(|| error("selected node has no world transform"))?,
        );
        check_affine(transform)?;
        let vertices = geometry
            .vertices()
            .iter()
            .map(|p| transform.transform_point3(glam::Vec3::from(*p)))
            .collect::<Vec<_>>();
        let mut triangles = geometry.triangles().to_vec();
        if transform.determinant() < 0. {
            for face in &mut triangles {
                face.swap(1, 2);
            }
        }
        validate_geometry(&vertices, &triangles)?;
        Ok(Self {
            data: Arc::new(MeshData {
                vertices,
                triangles,
                kind: selection.kind,
                budget,
                preparations: Mutex::new(VecDeque::new()),
                building: Mutex::new(()),
            }),
        })
    }
    pub fn kind(&self) -> CookedMeshKind {
        self.data.kind
    }
    /// Shared vertex/index buffer bytes, excluding owner/header and native data.
    pub fn source_bytes(&self) -> usize {
        self.data.vertices.capacity() * size_of::<glam::Vec3>()
            + self.data.triangles.capacity() * 12
    }
    /// Bake scale/shear into vertices, preserving the actual cooked topology.
    /// Dynamic concave meshes reject before allocating or constructing a shape.
    /// Static and position-kinematic triangle meshes are supported.
    pub fn prepare(
        &self,
        world: [[f32; 4]; 4],
        body_kind: BodyKind,
    ) -> Result<PreparedMeshGeometry, MeshColliderError> {
        self.prepare_inner(world, body_kind, true)?
            .ok_or_else(|| error("native preparation produced no geometry"))
    }
    /// Validate an already-built native variant without constructing a missing
    /// one. Runtime staging uses None to schedule cold work on its CPU worker.
    pub fn try_prepare_cached(
        &self,
        world: [[f32; 4]; 4],
        body_kind: BodyKind,
    ) -> Result<Option<PreparedMeshGeometry>, MeshColliderError> {
        self.prepare_inner(world, body_kind, false)
    }
    fn prepare_inner(
        &self,
        world: [[f32; 4]; 4],
        body_kind: BodyKind,
        build: bool,
    ) -> Result<Option<PreparedMeshGeometry>, MeshColliderError> {
        if self.kind() == CookedMeshKind::TriangleMesh && body_kind == BodyKind::Dynamic {
            return Err(error(
                "dynamic triangle meshes are unsupported; use a cooked convex hull",
            ));
        }
        let world = Mat4::from_cols_array_2d(&world);
        check_affine(world)?;
        let translation = world.w_axis.truncate();
        let (linear, pose) = if body_kind == BodyKind::Static {
            let mut linear = world;
            linear.w_axis = glam::Vec4::W;
            (
                linear,
                Pose::from_translation(Vector::from(translation.to_array())),
            )
        } else {
            let axes = [
                world.x_axis.truncate(),
                world.y_axis.truncate(),
                world.z_axis.truncate(),
            ];
            let lengths = axes.map(|a| a.length());
            if world.determinant() <= 0.
                || [(0, 1), (0, 2), (1, 2)].iter().any(|&(a, b)| {
                    (axes[a] / lengths[a]).dot(axes[b] / lengths[b]).abs() > 64. * f32::EPSILON
                })
            {
                return Err(error(
                    "moving mesh world transforms require positive TRS without shear",
                ));
            }
            let (scale, rotation, _) = world.to_scale_rotation_translation();
            if !scale.is_finite() || !rotation.is_finite() {
                return Err(error("invalid moving mesh scale/rotation"));
            }
            let rotation = UnitQuaternion::from_quaternion(Quaternion::new(
                rotation.w, rotation.x, rotation.y, rotation.z,
            ));
            (
                Mat4::from_scale(scale),
                Pose::from_parts(Vector::from(translation.to_array()), rotation.into()),
            )
        };
        let key = linear
            .to_cols_array()
            .map(|v| if v == 0. { 0 } else { v.to_bits() });
        let lookup = || -> Result<Option<CachedNative>, MeshColliderError> {
            let cache = match self.data.preparations.try_lock() {
                Ok(cache) => cache,
                Err(std::sync::TryLockError::WouldBlock) if !build => return Ok(None),
                Err(std::sync::TryLockError::WouldBlock) => self
                    .data
                    .preparations
                    .lock()
                    .map_err(|_| error("native preparation cache unavailable"))?,
                Err(std::sync::TryLockError::Poisoned(_)) => {
                    return Err(error("native preparation cache unavailable"));
                }
            };
            match cache
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, n)| n.clone())
            {
                Some(native) => Ok(Some(native)),
                None => self.data.budget.find(&self.data, key),
            }
        };
        let mut cached = lookup()?;
        if cached.is_none() && !build {
            return Ok(None);
        }
        // Serialize cold misses separately. Existing variants remain readable
        // while a worker validates/builds a different linear transform.
        let _building = if cached.is_none() {
            let guard = self
                .data
                .building
                .lock()
                .map_err(|_| error("native preparation builder unavailable"))?;
            cached = lookup()?;
            Some(guard)
        } else {
            None
        };
        let created = cached.is_none();
        let native = match cached {
            Some(n) => n,
            None => self.build_native(linear, pose, body_kind)?,
        };
        check_moving(native.half, self.kind(), body_kind)?;
        // Retain the original per-vertex world check for every pose. Sharing
        // never substitutes an AABB or skips near-boundary/rotation validation.
        for vertex in &self.data.vertices {
            let p = pose * Vector::from(linear.transform_point3(*vertex).to_array());
            if !p.is_finite() || p.abs().max_element() > MAX_COORDINATE {
                return Err(error("mesh vertices exceed world coordinate bounds"));
            }
        }
        let mut cache = self
            .data
            .preparations
            .lock()
            .map_err(|_| error("native preparation cache unavailable"))?;
        cache.retain(|(k, _)| *k != key);
        if cache.len() >= NATIVE_CACHE_VARIANTS {
            cache.pop_front();
            self.data.budget.evicted()?;
        }
        if created {
            self.data.budget.register(&self.data, key, &native)?;
        } else {
            self.data.budget.hit()?;
        }
        cache.push_back((key, native.clone()));
        Ok(Some(PreparedMeshGeometry {
            shape: native.shape,
            pose,
            kind: self.kind(),
            _budget: self.data.budget.clone(),
        }))
    }
    pub fn preparation_stats(&self) -> Result<MeshPreparationStats, MeshColliderError> {
        self.data.budget.stats()
    }
    pub fn uses_preparation_budget(&self, budget: &MeshPreparationBudget) -> bool {
        self.data.budget.same_owner(budget)
    }
    fn build_native(
        &self,
        linear: Mat4,
        pose: Pose,
        body_kind: BodyKind,
    ) -> Result<CachedNative, MeshColliderError> {
        let vertices = self
            .data
            .vertices
            .iter()
            .map(|p| linear.transform_point3(*p))
            .collect::<Vec<_>>();
        validate_geometry(&vertices, &self.data.triangles)?;
        let [min, max] = bounds(&vertices);
        let half = (max - min) * 0.5;
        check_moving(half, self.kind(), body_kind)?;
        // Bounding world coordinates must be valid, including rotation and offsets.
        for vertex in &vertices {
            let p = pose * Vector::from(vertex.to_array());
            if !p.is_finite() || p.abs().max_element() > MAX_COORDINATE {
                return Err(error("mesh vertices exceed world coordinate bounds"));
            }
        }
        let points = vertices
            .into_iter()
            .map(|p| Vector::from(p.to_array()))
            .collect();
        let mut triangles = self.data.triangles.clone();
        if linear.determinant() < 0. {
            for face in &mut triangles {
                face.swap(1, 2);
            }
        }
        self.data.budget.built()?;
        let shape = match self.kind() {
            CookedMeshKind::ConvexHull => SharedShape::convex_mesh(points, &triangles)
                .ok_or_else(|| error("native convex construction rejected cooked topology"))?,
            CookedMeshKind::TriangleMesh => SharedShape::trimesh(points, triangles)
                .map_err(|e| error(format!("native triangle construction: {e}")))?,
        };
        if self.kind() == CookedMeshKind::ConvexHull {
            let mass = shape.mass_properties(1.);
            if !mass.mass().is_finite()
                || mass.mass() <= 0.
                || !mass.local_com.is_finite()
                || !mass.principal_inertia().is_finite()
                || mass.principal_inertia().min_element() <= 0.
            {
                return Err(error(
                    "derived convex mass/inertia is not finite and positive",
                ));
            }
        }
        Ok(CachedNative { shape, half })
    }
}
fn check_moving(
    half: glam::Vec3,
    kind: CookedMeshKind,
    body: BodyKind,
) -> Result<(), MeshColliderError> {
    if body != BodyKind::Static
        && (half.max_element() > 10_000.
            || (kind == CookedMeshKind::ConvexHull && half.min_element() < 0.0001))
    {
        return Err(error("moving mesh half-extents exceed supported bounds"));
    }
    Ok(())
}
fn check_affine(matrix: Mat4) -> Result<(), MeshColliderError> {
    engine_scene::AffineTransform::new(matrix.to_cols_array_2d())
        .map_err(|e| error(e.to_string()))?;
    if !matrix.determinant().is_finite() || matrix.determinant() == 0. {
        return Err(error(
            "mesh matrix determinant is not finite and invertible",
        ));
    }
    Ok(())
}
fn bounds(vertices: &[glam::Vec3]) -> [glam::Vec3; 2] {
    vertices.iter().fold(
        [
            glam::Vec3::splat(f32::INFINITY),
            glam::Vec3::splat(f32::NEG_INFINITY),
        ],
        |[min, max], p| [min.min(*p), max.max(*p)],
    )
}
fn validate_geometry(
    vertices: &[glam::Vec3],
    triangles: &[[u32; 3]],
) -> Result<(), MeshColliderError> {
    if vertices.len() < 3 || triangles.is_empty() {
        return Err(error("empty/degenerate cooked geometry"));
    }
    if vertices
        .iter()
        .any(|v| !v.is_finite() || v.abs().max_element() > MAX_COORDINATE)
    {
        return Err(error(
            "derived mesh vertices exceed finite coordinate bounds",
        ));
    }
    for face in triangles {
        let mut points = [glam::DVec3::ZERO; 3];
        for i in 0..3 {
            points[i] = vertices
                .get(face[i] as usize)
                .ok_or_else(|| error("invalid cooked triangle index"))?
                .as_dvec3();
        }
        let area = (points[1] - points[0])
            .cross(points[2] - points[0])
            .length_squared();
        if !area.is_finite() || area <= 0. {
            return Err(error("derived triangle is degenerate"));
        }
        let normal = (points[1] - points[0])
            .as_vec3()
            .cross((points[2] - points[0]).as_vec3());
        if !normal.length_squared().is_normal() {
            return Err(error("derived triangle exceeds stable native precision"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
