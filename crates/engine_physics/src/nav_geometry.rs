//! Immutable synchronized static geometry for off-thread layered navigation.
//! Source ownership shares counted native shapes; no game components are cloned.
use super::*;
use engine_scene::{CollisionLayers, EntityRef, LayerMask, PersistentId};
use std::sync::Arc;
mod obstacles;
mod walk_batch;

const MAX_WALK_TICKS: usize = 4036;
const WALK_SETTLE_TICKS: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NavGeometryFilter {
    pub mask: LayerMask,
    pub interaction: CollisionLayers,
}
impl Default for NavGeometryFilter {
    fn default() -> Self {
        Self {
            mask: LayerMask::ALL,
            interaction: CollisionLayers {
                member: LayerMask::NPC,
                collides_with: LayerMask::ALL,
            },
        }
    }
}
#[derive(Clone, Copy, Debug)]
pub struct NavGeometryLimits {
    pub max_colliders: usize,
    pub max_mesh_triangles: usize,
}
impl Default for NavGeometryLimits {
    fn default() -> Self {
        Self {
            max_colliders: 8192,
            max_mesh_triangles: 1_048_576,
        }
    }
}
impl NavGeometryLimits {
    fn validate(self) -> Result<(), NavGeometryError> {
        if !(1..=16384).contains(&self.max_colliders)
            || !(1..=4_194_304).contains(&self.max_mesh_triangles)
        {
            return Err(NavGeometryError::Invalid(
                "geometry limits outside bounded ranges",
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NavGeometryError {
    #[error("invalid navigation geometry: {0}")]
    Invalid(&'static str),
    #[error("navigation geometry limit: {0}")]
    Limit(&'static str),
    #[error("navigation work cancelled")]
    Cancelled,
    #[error(transparent)]
    Query(#[from] PhysicsQueryError),
}
#[derive(Clone)]
struct SourceCollider {
    entity: EntityRef,
    pose: Pose,
    shape: SharedShape,
    groups: InteractionGroups,
    bounds: rapier3d::parry::bounding_volume::Aabb,
    navigation_only: bool,
}
impl SourceCollider {
    fn identity(&self) -> (PersistentId, bool) {
        (self.entity.id(), self.navigation_only)
    }
    fn same_geometry(&self, other: &Self) -> bool {
        self.identity() == other.identity()
            && self.pose == other.pose
            && self.groups == other.groups
            && if self.navigation_only {
                self.bounds == other.bounds
            } else {
                self.same_native_shape(other)
            }
    }

    fn same_native_shape(&self, other: &Self) -> bool {
        if Arc::ptr_eq(&self.shape.0, &other.shape.0) {
            return true;
        }
        // Loading a district recreates native primitives. Compare their full
        // local geometry. Meshes retain allocation identity so same-bound mesh
        // revisions can never silently recover an obsolete graph.
        if let (Some(a), Some(b)) = (self.shape.as_cuboid(), other.shape.as_cuboid()) {
            a.half_extents == b.half_extents
        } else if let (Some(a), Some(b)) = (self.shape.as_ball(), other.shape.as_ball()) {
            a.radius == b.radius
        } else if let (Some(a), Some(b)) = (self.shape.as_capsule(), other.shape.as_capsule()) {
            a.radius == b.radius && a.segment.a == b.segment.a && a.segment.b == b.segment.b
        } else {
            false
        }
    }
}
struct Source {
    filter: NavGeometryFilter,
    limits: NavGeometryLimits,
    colliders: Vec<SourceCollider>,
}
/// Process-local geometry identity, never saved. Strong ownership prevents shape
/// address reuse while a worker/published graph still holds its comparison key.
/// This is geometry identity, not a scene/session domain; runtime requests must
/// also carry their owner lifecycle identity before publishing worker output.
#[derive(Clone)]
pub struct NavGeometryKey(Arc<Source>);
impl PartialEq for NavGeometryKey {
    fn eq(&self, other: &Self) -> bool {
        self.0.filter == other.0.filter
            && self.0.colliders.len() == other.0.colliders.len()
            && self
                .0
                .colliders
                .iter()
                .zip(&other.0.colliders)
                .all(|(a, b)| a.same_geometry(b))
    }
}
impl Eq for NavGeometryKey {}
impl std::fmt::Debug for NavGeometryKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NavGeometryKey")
            .field("colliders", &self.0.colliders.len())
            .finish_non_exhaustive()
    }
}
#[derive(Clone)]
pub struct NavGeometrySnapshot(Arc<Source>);
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NavWorkStats {
    pub used: u64,
    pub collider_visits: u64,
    pub shape_queries: u64,
    pub triangle_samples: u64,
    pub surface_comparisons: u64,
    pub client_operations: u64,
}
/// Cooperative owner cancellation checked at charged operation boundaries.
#[derive(Clone, Default, Debug)]
pub struct NavCancelToken(Arc<std::sync::atomic::AtomicBool>);
impl NavCancelToken {
    pub fn cancel(&self) {
        self.0.store(true, std::sync::atomic::Ordering::Release);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::Acquire)
    }
}
/// Counts each collider visit, native convex ray query, triangle sample and merge
/// comparison. Native BVH internals are not instruction-counted by this budget.
#[derive(Clone, Debug)]
pub struct NavWorkBudget {
    limit: u64,
    stats: NavWorkStats,
    cancellation: Option<NavCancelToken>,
}
impl NavWorkBudget {
    pub fn new(limit: u64) -> Result<Self, NavGeometryError> {
        if !(1..=100_000_000).contains(&limit) {
            return Err(NavGeometryError::Invalid("work limit must be1..100000000"));
        }
        Ok(Self {
            limit,
            stats: NavWorkStats::default(),
            cancellation: None,
        })
    }
    pub fn with_cancellation(mut self, token: NavCancelToken) -> Self {
        self.cancellation = Some(token);
        self
    }
    pub fn stats(&self) -> NavWorkStats {
        self.stats
    }
    /// Charge one bounded outer build/search operation. This does not claim
    /// instruction-level accounting of native acceleration internals.
    pub fn charge(&mut self) -> Result<(), NavGeometryError> {
        self.spend(4)
    }
    fn spend(&mut self, kind: u8) -> Result<(), NavGeometryError> {
        if self
            .cancellation
            .as_ref()
            .is_some_and(NavCancelToken::is_cancelled)
        {
            return Err(NavGeometryError::Cancelled);
        }
        if self.stats.used == self.limit {
            return Err(NavGeometryError::Limit("surface query work"));
        }
        self.stats.used += 1;
        match kind {
            0 => self.stats.collider_visits += 1,
            1 => self.stats.shape_queries += 1,
            2 => self.stats.triangle_samples += 1,
            3 => self.stats.surface_comparisons += 1,
            _ => self.stats.client_operations += 1,
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct NavSurface {
    pub entity: EntityRef,
    pub point: [f32; 3],
    pub normal: [f32; 3],
}
impl PhysicsWorld {
    /// Capture the last synchronized world, not pending scene edits. Sensors and
    /// dynamic/kinematic bodies are excluded; dynamic obstacles are a separate
    /// navigation service. Any invalid synchronized collider rejects the snapshot.
    pub fn navigation_geometry(
        &self,
        filter: NavGeometryFilter,
        limits: NavGeometryLimits,
    ) -> Result<NavGeometrySnapshot, NavGeometryError> {
        limits.validate()?;
        if !self.invalid_colliders.is_empty() {
            return Err(NavGeometryError::Invalid(
                "synchronized world has invalid colliders",
            ));
        }
        let group = queries::groups(filter.interaction);
        let mut colliders = Vec::new();
        let mut triangles = 0usize;
        for (_, c) in self.colliders.iter() {
            if c.is_sensor()
                || c.collision_groups().memberships.bits() & filter.mask.bits() == 0
                || !c.collision_groups().test(group)
                || c.parent().is_some_and(|h| !self.bodies[h].is_fixed())
            {
                continue;
            }
            if colliders.len() == limits.max_colliders {
                return Err(NavGeometryError::Limit("static colliders"));
            }
            let id = u64::try_from(c.user_data)
                .ok()
                .and_then(|x| PersistentId::new(x).ok())
                .ok_or(NavGeometryError::Invalid("static collider identity"))?;
            if let Some(mesh) = c.shape().as_trimesh() {
                triangles = triangles
                    .checked_add(mesh.num_triangles())
                    .ok_or(NavGeometryError::Limit("mesh triangles"))?;
                if triangles > limits.max_mesh_triangles {
                    return Err(NavGeometryError::Limit("mesh triangles"));
                }
            } else if c.shape().as_cuboid().is_none()
                && c.shape().as_ball().is_none()
                && c.shape().as_capsule().is_none()
                && c.shape().as_convex_polyhedron().is_none()
            {
                return Err(NavGeometryError::Invalid("unsupported static shape"));
            }
            let bounds = c.compute_aabb();
            if !bounds.mins.is_finite() || !bounds.maxs.is_finite() {
                return Err(NavGeometryError::Invalid("nonfinite static bounds"));
            }
            colliders.push(SourceCollider {
                entity: EntityRef::new(id),
                pose: *c.position(),
                shape: c.shared_shape().clone(),
                groups: c.collision_groups(),
                bounds,
                navigation_only: false,
            });
        }
        colliders.sort_by_key(SourceCollider::identity);
        Ok(NavGeometrySnapshot(Arc::new(Source {
            filter,
            limits,
            colliders,
        })))
    }
}
impl NavGeometrySnapshot {
    pub fn key(&self) -> NavGeometryKey {
        NavGeometryKey(self.0.clone())
    }
    pub fn collider_count(&self) -> usize {
        self.0.colliders.len()
    }
    /// Exact changed source bounds against a retained key. Includes both old
    /// and new bounds for moved/replaced shapes; a filter change requires a full
    /// build. Work and output are bounded by the snapshot collider capacities.
    pub fn changed_bounds(
        &self,
        previous: &NavGeometryKey,
        budget: &mut NavWorkBudget,
    ) -> Result<Vec<[[f32; 3]; 2]>, NavGeometryError> {
        if self.0.filter != previous.0.filter {
            return Err(NavGeometryError::Invalid(
                "geometry filter changed; full rebuild required",
            ));
        }
        let mut changed = Vec::new();
        let mut a = 0;
        let mut b = 0;
        let bounds = |c: &SourceCollider| [c.bounds.mins.to_array(), c.bounds.maxs.to_array()];
        while a < previous.0.colliders.len() || b < self.0.colliders.len() {
            budget.charge()?;
            let old = previous.0.colliders.get(a);
            let new = self.0.colliders.get(b);
            match (old, new) {
                (Some(old), Some(new)) if old.identity() == new.identity() => {
                    if !old.same_geometry(new) {
                        changed.push(bounds(old));
                        if bounds(old) != bounds(new) {
                            changed.push(bounds(new));
                        }
                    }
                    a += 1;
                    b += 1;
                }
                (Some(old), Some(new)) if old.identity() < new.identity() => {
                    changed.push(bounds(old));
                    a += 1;
                }
                (Some(_), Some(new)) => {
                    changed.push(bounds(new));
                    b += 1;
                }
                (Some(old), None) => {
                    changed.push(bounds(old));
                    a += 1;
                }
                (None, Some(new)) => {
                    changed.push(bounds(new));
                    b += 1;
                }
                (None, None) => break,
            }
        }
        Ok(changed)
    }
    /// Build private query acceleration on the worker, not in capture(). Only
    /// immutable shared shapes and plain geometry cross the thread boundary.
    pub fn prepare(self) -> NavQueryWorld {
        let mut world = PhysicsWorld::from_scene(&Scene::new(), [0.; 3]);
        let mut modified = Vec::new();
        for c in &self.0.colliders {
            modified.push(
                world.colliders.insert(
                    ColliderBuilder::new(c.shape.clone())
                        .position(c.pose)
                        .collision_groups(c.groups)
                        .user_data(u128::from(c.entity.id().get()))
                        .build(),
                ),
            );
        }
        world.broad_phase.update(
            &IntegrationParameters::default(),
            &world.colliders,
            &world.bodies,
            &modified,
            &[],
            &mut Vec::new(),
        );
        NavQueryWorld {
            source: self,
            world,
        }
    }
    /// All upward triangle surfaces, including multiple floors in one mesh.
    /// Convex primitives contribute their actual top ray hit, not an AABB floor.
    /// Coplanar hits merge conservatively; distinct heights never silently truncate.
    pub fn surfaces_at(
        &self,
        x: f32,
        z: f32,
        min_y: f32,
        max_y: f32,
        max_surfaces: usize,
        budget: &mut NavWorkBudget,
    ) -> Result<Vec<NavSurface>, NavGeometryError> {
        if ![x, z, min_y, max_y]
            .iter()
            .all(|v| v.is_finite() && v.abs() <= MAX_COORDINATE)
            || min_y >= max_y
            || !(1..=64).contains(&max_surfaces)
        {
            return Err(NavGeometryError::Invalid(
                "surface column coordinates/range/count",
            ));
        }
        let mut out: Vec<NavSurface> = Vec::new();
        let mut add = |entity: &EntityRef,
                       y: f32,
                       normal: Vector,
                       budget: &mut NavWorkBudget|
         -> Result<(), NavGeometryError> {
            if !y.is_finite() || !normal.is_finite() {
                return Err(NavGeometryError::Invalid("nonfinite surface result"));
            }
            if y < min_y || y > max_y || normal.y <= 0. {
                return Ok(());
            }
            for old in &mut out {
                budget.spend(3)?;
                if (old.point[1] - y).abs() <= 0.0001 {
                    if normal.y < old.normal[1] {
                        old.normal = normal.to_array();
                    }
                    if entity.id() < old.entity.id() {
                        old.entity = entity.clone();
                    }
                    return Ok(());
                }
            }
            if out.len() == max_surfaces {
                return Err(NavGeometryError::Limit("column surfaces"));
            }
            out.push(NavSurface {
                entity: entity.clone(),
                point: [x, y, z],
                normal: normal.to_array(),
            });
            Ok(())
        };
        for c in &self.0.colliders {
            budget.spend(0)?;
            if c.navigation_only
                || x < c.bounds.mins.x
                || x > c.bounds.maxs.x
                || z < c.bounds.mins.z
                || z > c.bounds.maxs.z
                || c.bounds.maxs.y < min_y
                || c.bounds.mins.y > max_y
            {
                continue;
            }
            if let Some(mesh) = c.shape.as_trimesh() {
                for triangle in mesh.triangles() {
                    budget.spend(2)?;
                    let a = c.pose.transform_point(triangle.a);
                    let b = c.pose.transform_point(triangle.b);
                    let d = c.pose.transform_point(triangle.c);
                    let a64 = glam::DVec3::from_array(a.to_array().map(f64::from));
                    let b64 = glam::DVec3::from_array(b.to_array().map(f64::from));
                    let d64 = glam::DVec3::from_array(d.to_array().map(f64::from));
                    let normal64 = (b64 - a64).cross(d64 - a64);
                    if normal64.y <= 0. {
                        continue;
                    }
                    let normal64 = normal64.normalize();
                    let normal =
                        Vector::new(normal64.x as f32, normal64.y as f32, normal64.z as f32);
                    let denominator = (f64::from(b.z) - f64::from(d.z))
                        * (f64::from(a.x) - f64::from(d.x))
                        + (f64::from(d.x) - f64::from(b.x)) * (f64::from(a.z) - f64::from(d.z));
                    if denominator == 0. {
                        continue;
                    }
                    let u = ((f64::from(b.z) - f64::from(d.z)) * (f64::from(x) - f64::from(d.x))
                        + (f64::from(d.x) - f64::from(b.x)) * (f64::from(z) - f64::from(d.z)))
                        / denominator;
                    let v = ((f64::from(d.z) - f64::from(a.z)) * (f64::from(x) - f64::from(d.x))
                        + (f64::from(a.x) - f64::from(d.x)) * (f64::from(z) - f64::from(d.z)))
                        / denominator;
                    let w = 1. - u - v;
                    if u >= -1e-7 && v >= -1e-7 && w >= -1e-7 {
                        let y =
                            (u * f64::from(a.y) + v * f64::from(b.y) + w * f64::from(d.y)) as f32;
                        add(&c.entity, y, normal, budget)?;
                    }
                }
            } else {
                budget.spend(1)?;
                let origin_y = c.bounds.maxs.y + (c.bounds.maxs.y.abs() * 0.000001).max(0.01);
                let ray = Ray::new(Vector::new(x, origin_y, z), -Vector::Y);
                if let Some(hit) =
                    c.shape
                        .cast_ray_and_get_normal(&c.pose, &ray, origin_y - min_y, false)
                {
                    add(&c.entity, origin_y - hit.time_of_impact, hit.normal, budget)?;
                }
            }
        }
        out.sort_by(|a, b| {
            b.point[1]
                .total_cmp(&a.point[1])
                .then_with(|| a.entity.id().cmp(&b.entity.id()))
        });
        Ok(out)
    }
}
/// Worker-owned query world retaining the exact source shapes/key. No runtime
/// game/input/solver/asset owner is borrowed and no native handle is exposed.
pub struct NavQueryWorld {
    source: NavGeometrySnapshot,
    world: PhysicsWorld,
}
impl NavQueryWorld {
    fn capsule(
        feet: [f32; 3],
        config: CharacterConfig,
        margin: f32,
    ) -> Result<(Capsule, Pose), NavGeometryError> {
        config
            .validate()
            .map_err(|_| NavGeometryError::Invalid("character configuration"))?;
        if !feet
            .iter()
            .all(|v| v.is_finite() && v.abs() <= MAX_COORDINATE)
            || !margin.is_finite()
            || !(0.0..=0.25).contains(&margin)
        {
            return Err(NavGeometryError::Invalid("capsule feet/clearance margin"));
        }
        let shape = Capsule::new_y(config.standing_half_height, config.capsule_radius + margin);
        let center = Vector::from(feet)
            + Vector::Y * (config.capsule_center_height(PlayerStance::Standing) + margin + 0.02);
        Ok((shape, Pose::from_translation(center)))
    }
    fn controller_skin(config: CharacterConfig, shape: &Capsule) -> f32 {
        let height = 2. * (config.standing_half_height + shape.radius);
        match actors::controller(config).offset {
            CharacterLength::Relative(fraction) => height * fraction,
            CharacterLength::Absolute(length) => length,
        }
    }
    /// Actual horizontal standing envelope, including margin and native skin.
    /// Shared by sampling, connection bounds and regional invalidation.
    pub fn clearance_radius(config: CharacterConfig, margin: f32) -> Result<f32, NavGeometryError> {
        let (shape, _) = Self::capsule([0.; 3], config, margin)?;
        Ok(shape.radius + Self::controller_skin(config, &shape))
    }
    /// Standing clearance includes the real controller's contact skin as well
    /// as the authored margin. A merely non-intersecting capsule can still be
    /// unreachable inside that skin; such nodes must not capture goal attachment.
    pub fn capsule_clear(
        &self,
        feet: [f32; 3],
        config: CharacterConfig,
        margin: f32,
        budget: &mut NavWorkBudget,
    ) -> Result<bool, NavGeometryError> {
        let (walking_shape, mut pose) = Self::capsule(feet, config, margin)?;
        let skin = Self::controller_skin(config, &walking_shape);
        let shape = Capsule::new_y(config.standing_half_height, walking_shape.radius + skin);
        // Retain the same clearance above a ray-sampled floor while testing the
        // controller's horizontal and overhead envelope.
        pose.translation.y += skin;
        budget.spend(1)?;
        let query = self.world.broad_phase.as_query_pipeline(
            self.world.narrow_phase.query_dispatcher(),
            &self.world.bodies,
            &self.world.colliders,
            QueryFilter::default()
                .exclude_sensors()
                .groups(queries::groups(self.source.0.filter.interaction)),
        );
        Ok(query.intersect_shape(pose, &shape).next().is_none())
    }
    /// Resolve a blocked tread sample to real standing support within one step.
    /// A rounded capsule can stand slightly above a short tread on its next
    /// riser's corner. Keep X/Z fixed; never admit a guessed raised/airborne pose.
    /// Supply an upward-facing ray surface from this snapshot; already-clear
    /// surface points retain their exact authored height. Every accepted node
    /// still needs an independently proven walking link.
    pub fn standing_feet(
        &self,
        feet: [f32; 3],
        config: CharacterConfig,
        margin: f32,
        budget: &mut NavWorkBudget,
    ) -> Result<Option<[f32; 3]>, NavGeometryError> {
        if self.capsule_clear(feet, config, margin, budget)? {
            return Ok(Some(feet));
        }
        if config.step_height == 0. {
            return Ok(None);
        }
        let mut raised = feet;
        raised[1] += config.step_height;
        let (shape, pose) = Self::capsule(raised, config, margin)?;
        if !self.capsule_clear(raised, config, margin, budget)? {
            return Ok(None);
        }
        budget.spend(1)?;
        let query = self.world.broad_phase.as_query_pipeline(
            self.world.narrow_phase.query_dispatcher(),
            &self.world.bodies,
            &self.world.colliders,
            QueryFilter::default()
                .exclude_sensors()
                .groups(queries::groups(self.source.0.filter.interaction)),
        );
        let mut controller = actors::controller(config);
        controller.slide = false;
        let support = controller.move_shape(
            1. / 60.,
            &query,
            &shape,
            &pose,
            -Vector::Y * (config.step_height + 0.05),
            |_| {},
        );
        if !support.grounded
            || support.translation.x.abs() > 0.00001
            || support.translation.z.abs() > 0.00001
        {
            return Ok(None);
        }
        let center = pose.translation + support.translation;
        let candidate = [
            feet[0],
            center.y - config.capsule_center_height(PlayerStance::Standing) - margin,
            feet[2],
        ];
        if candidate[1] < feet[1] - 0.00001
            || candidate[1] > feet[1] + config.step_height + 0.05
            || !self.capsule_clear(candidate, config, margin, budget)?
        {
            return Ok(None);
        }
        Ok(Some(candidate))
    }
    /// Native P2 controller tests a horizontal walking connection, including
    /// autostep/slope/snap limits. It never lifts a capsule directly to a target
    /// floor. Both endpoints require real clearance and the result must ground.
    pub fn walk_connection(
        &self,
        start: [f32; 3],
        end: [f32; 3],
        config: CharacterConfig,
        margin: f32,
        budget: &mut NavWorkBudget,
    ) -> Result<bool, NavGeometryError> {
        let (shape, pose) = Self::capsule(start, config, margin)?;
        Self::capsule(end, config, margin)?;
        let delta = Vector::from(end) - Vector::from(start);
        if delta.length() > 4096. {
            return Err(NavGeometryError::Invalid("walking connection exceeds4096m"));
        }
        if !self.capsule_clear(start, config, margin, budget)?
            || !self.capsule_clear(end, config, margin, budget)?
        {
            return Ok(false);
        }
        budget.spend(1)?;
        let query = self.world.broad_phase.as_query_pipeline(
            self.world.narrow_phase.query_dispatcher(),
            &self.world.bodies,
            &self.world.colliders,
            QueryFilter::default()
                .exclude_sensors()
                .groups(queries::groups(self.source.0.filter.interaction)),
        );
        let controller = actors::controller(config);
        // A clearance probe starts2cm above the surface. Establish real ground
        // contact before testing autostep; a controller starting in air cannot
        // legitimately climb a curb even when its endpoints are both clear.
        let support =
            controller.move_shape(1. / 60., &query, &shape, &pose, -Vector::Y * 0.05, |_| {});
        if !support.grounded {
            return Ok(false);
        }
        let mut current = pose;
        current.translation += support.translation;
        let horizontal = Vector::new(delta.x, 0., delta.z).length();
        let per_tick = config.walk_speed / 60.;
        if per_tick <= 0. {
            return Err(NavGeometryError::Invalid(
                "navigation requires positive walk speed",
            ));
        }
        let ticks = (horizontal / per_tick).ceil() as usize;
        if ticks > MAX_WALK_TICKS {
            return Err(NavGeometryError::Limit("walking connection steps"));
        }
        let mut vertical = 0_f32;
        let mut grounded = true;
        let expected = Vector::from(end)
            + Vector::Y * (config.capsule_center_height(PlayerStance::Standing) + margin);
        // Use the same fixed-step gravity/controller sequence as a real actor.
        // One long cast can stop halfway through autostep with an airborne pose.
        for _ in 0..ticks + WALK_SETTLE_TICKS {
            budget.spend(1)?;
            let remaining = Vector::new(
                expected.x - current.translation.x,
                0.,
                expected.z - current.translation.z,
            );
            let distance = remaining.length();
            let velocity = if distance > 0.00001 {
                remaining / distance * distance.min(per_tick)
            } else {
                Vector::ZERO
            };
            if grounded {
                vertical = 0.;
            }
            vertical = (vertical + config.gravity / 60.).max(-config.max_fall_speed);
            let movement = controller.move_shape(
                1. / 60.,
                &query,
                &shape,
                &current,
                velocity + Vector::Y * (vertical / 60.),
                |_| {},
            );
            current.translation += movement.translation;
            grounded = movement.grounded;
            if grounded
                && (current.translation.x - expected.x).abs() < 0.01
                && (current.translation.z - expected.z).abs() < 0.01
                && (current.translation.y - expected.y).abs() < 0.06
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn key(&self) -> NavGeometryKey {
        self.source.key()
    }
    pub fn source(&self) -> &NavGeometrySnapshot {
        &self.source
    }
    pub fn queries(&self) -> PhysicsQueries<'_> {
        self.world.queries()
    }
}
#[cfg(test)]
mod tests;
