//! Charged retained native data, including shapes kept alive by physics after
//! source-cache eviction. This is not allocator/RSS or construction-scratch usage.
use super::*;
use rapier3d::parry::shape::Shape;
use std::mem::size_of_val;
use std::sync::{Mutex, Weak};

pub(super) type LinearKey = [u32; 16];
#[derive(Clone)]
pub(super) struct CachedNative {
    pub shape: SharedShape,
    pub half: glam::Vec3,
}
struct Allocation {
    source: Weak<MeshData>,
    key: LinearKey,
    shape: Weak<dyn Shape>,
    half: glam::Vec3,
    bytes: usize,
}
struct State {
    allocations: Vec<Allocation>,
    limit: usize,
    max_shapes: usize,
    builds: u64,
    hits: u64,
    evictions: u64,
}
#[derive(Clone)]
pub struct MeshPreparationBudget(Arc<Mutex<State>>);
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MeshPreparationStats {
    pub live_shapes: usize,
    pub charged_native_bytes: usize,
    pub limit_bytes: usize,
    pub max_shapes: usize,
    pub native_builds: u64,
    pub cache_hits: u64,
    pub cache_evictions: u64,
}
impl Default for MeshPreparationBudget {
    fn default() -> Self {
        Self::new(256 * 1024 * 1024, 4096).expect("native mesh budget constants")
    }
}
impl MeshPreparationBudget {
    pub fn new(limit_bytes: usize, max_shapes: usize) -> Result<Self, MeshColliderError> {
        if !(1..=1024 * 1024 * 1024).contains(&limit_bytes) || !(1..=65536).contains(&max_shapes) {
            return Err(error(
                "native preparation budget requires1..1GiB and1..65536 shapes",
            ));
        }
        Ok(Self(Arc::new(Mutex::new(State {
            allocations: vec![],
            limit: limit_bytes,
            max_shapes,
            builds: 0,
            hits: 0,
            evictions: 0,
        }))))
    }
    pub fn stats(&self) -> Result<MeshPreparationStats, MeshColliderError> {
        let mut state = self
            .0
            .lock()
            .map_err(|_| error("native preparation budget unavailable"))?;
        state.allocations.retain(|a| a.shape.strong_count() != 0);
        Ok(MeshPreparationStats {
            live_shapes: state.allocations.len(),
            charged_native_bytes: state.allocations.iter().map(|a| a.bytes).sum(),
            limit_bytes: state.limit,
            max_shapes: state.max_shapes,
            native_builds: state.builds,
            cache_hits: state.hits,
            cache_evictions: state.evictions,
        })
    }
    pub fn same_owner(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
    pub(super) fn find(
        &self,
        source: &Arc<MeshData>,
        key: LinearKey,
    ) -> Result<Option<CachedNative>, MeshColliderError> {
        let mut state = self
            .0
            .lock()
            .map_err(|_| error("native preparation budget unavailable"))?;
        state.allocations.retain(|a| a.shape.strong_count() != 0);
        let source = Arc::downgrade(source);
        Ok(state
            .allocations
            .iter()
            .find(|a| a.source.ptr_eq(&source) && a.key == key)
            .and_then(|a| {
                a.shape.upgrade().map(|shape| CachedNative {
                    shape: SharedShape(shape),
                    half: a.half,
                })
            }))
    }
    pub(super) fn built(&self) -> Result<(), MeshColliderError> {
        let mut state = self
            .0
            .lock()
            .map_err(|_| error("native preparation budget unavailable"))?;
        state.builds = state.builds.saturating_add(1);
        Ok(())
    }
    pub(super) fn hit(&self) -> Result<(), MeshColliderError> {
        let mut state = self
            .0
            .lock()
            .map_err(|_| error("native preparation budget unavailable"))?;
        state.hits = state.hits.saturating_add(1);
        Ok(())
    }
    pub(super) fn evicted(&self) -> Result<(), MeshColliderError> {
        let mut state = self
            .0
            .lock()
            .map_err(|_| error("native preparation budget unavailable"))?;
        state.evictions = state.evictions.saturating_add(1);
        Ok(())
    }
    pub(super) fn register(
        &self,
        source: &Arc<MeshData>,
        key: LinearKey,
        native: &CachedNative,
    ) -> Result<(), MeshColliderError> {
        let bytes = charge(&native.shape)?;
        let mut state = self
            .0
            .lock()
            .map_err(|_| error("native preparation budget unavailable"))?;
        state.allocations.retain(|a| a.shape.strong_count() != 0);
        let used = state.allocations.iter().map(|a| a.bytes).sum::<usize>();
        if state.allocations.len() >= state.max_shapes || bytes > state.limit.saturating_sub(used) {
            return Err(error(
                "native mesh preparation retained-data budget exceeded",
            ));
        }
        state.allocations.push(Allocation {
            source: Arc::downgrade(source),
            key,
            shape: Arc::downgrade(&native.shape.0),
            half: native.half,
            bytes,
        });
        Ok(())
    }
}
fn charge(shape: &SharedShape) -> Result<usize, MeshColliderError> {
    let native = if let Some(mesh) = shape.as_trimesh() {
        // Upstream reports vector capacities/BVH/topology, as an approximation.
        mesh.total_memory_size()
    } else if let Some(poly) = shape.as_convex_polyhedron() {
        // Private convex capacities are not exposed. Charge twice occupied
        // buffers plus fixed slack; include its unexposed edge/vertex adjacency.
        let occupied = size_of_val(poly.points())
            + size_of_val(poly.vertices())
            + size_of_val(poly.edges())
            + size_of_val(poly.faces())
            + size_of_val(poly.vertices_adj_to_face())
            + size_of_val(poly.edges_adj_to_face())
            + 2 * size_of_val(poly.faces_adj_to_vertex());
        size_of_val(poly) + 2 * occupied + 1024
    } else {
        return Err(error("unexpected prepared native shape type"));
    };
    native
        .checked_add(size_of::<Allocation>() + 2 * size_of::<usize>())
        .ok_or_else(|| error("native preparation charge overflow"))
}
