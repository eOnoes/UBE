//! Backend-independent, read-only queries over the last synchronized collision world.
use super::*;
use engine_scene::{CollisionLayers, EntityRef, LayerMask, PersistentId, Transform};
use rapier3d::parry::bounding_volume::BoundingVolume;
use rapier3d::parry::query::{ShapeCastOptions, ShapeCastStatus, cast_shapes};

pub const MAX_QUERY_HITS: usize = 4096;
pub const MAX_QUERY_EXCLUSIONS: usize = 256;
const MAX_CAST_CANDIDATES: usize = 32768;

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum PhysicsQueryError {
    #[error("invalid physics query: {0}")]
    Invalid(&'static str),
    #[error("physics query limit exceeded: {0}")]
    Limit(&'static str),
    #[error("collision world contains an invalid persistent identity")]
    Identity,
    #[error("physics geometry query is unsupported or failed to converge")]
    Geometry,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SensorSelection {
    #[default]
    Exclude,
    Include,
    Only,
}
/// `mask` selects collider membership. Optional `interaction` also applies the
/// bilateral collision rule; without it even a non-colliding sensor is queryable.
#[derive(Clone, Copy, Debug)]
pub struct PhysicsQueryFilter<'a> {
    pub mask: LayerMask,
    pub interaction: Option<CollisionLayers>,
    pub excluded: &'a [EntityRef],
    pub sensors: SensorSelection,
}
impl Default for PhysicsQueryFilter<'_> {
    fn default() -> Self {
        Self {
            mask: LayerMask::ALL,
            interaction: None,
            excluded: &[],
            sensors: SensorSelection::Exclude,
        }
    }
}
impl PhysicsQueryFilter<'_> {
    fn validate(self) -> Result<(), PhysicsQueryError> {
        if self.excluded.len() > MAX_QUERY_EXCLUSIONS {
            return Err(PhysicsQueryError::Limit("excluded entities"));
        }
        Ok(())
    }
    fn accepts(self, collider: &Collider) -> bool {
        collider.collision_groups().memberships.bits() & self.mask.bits() != 0
            && !self
                .excluded
                .iter()
                .any(|entity| entity.id().get() as u128 == collider.user_data)
            && match self.sensors {
                SensorSelection::Exclude => !collider.is_sensor(),
                SensorSelection::Include => true,
                SensorSelection::Only => collider.is_sensor(),
            }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QueryPose {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
}
impl QueryPose {
    pub const fn at(position: [f32; 3]) -> Self {
        Self {
            position,
            rotation: [0., 0., 0., 1.],
        }
    }
    fn checked(self) -> Result<Pose, PhysicsQueryError> {
        Transform {
            translation: self.position,
            rotation: self.rotation,
            scale: [1.; 3],
        }
        .validate()
        .map_err(|_| {
            PhysicsQueryError::Invalid(
                "pose must be finite, within scene bounds, with a unit quaternion",
            )
        })?;
        let [x, y, z, w] = self.rotation;
        Ok(Pose::from_parts(
            Vector::from(self.position),
            UnitQuaternion::from_quaternion(Quaternion::new(w, x, y, z)).into(),
        ))
    }
}
/// Capsule half-height measures its straight Y segment; radius caps both ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum QueryShape {
    Sphere { radius: f32 },
    Capsule { radius: f32, half_height: f32 },
}
impl QueryShape {
    fn checked(self) -> Result<SharedShape, PhysicsQueryError> {
        let (radius, half_height) = match self {
            Self::Sphere { radius } => (radius, 0.),
            Self::Capsule {
                radius,
                half_height,
            } => (radius, half_height),
        };
        if !radius.is_finite()
            || radius <= 0.
            || !half_height.is_finite()
            || half_height < 0.
            || radius + half_height > MAX_COORDINATE
        {
            return Err(PhysicsQueryError::Invalid(
                "shape dimensions must be finite, positive radius and nonnegative half-height, within scene bounds",
            ));
        }
        Ok(match self {
            Self::Sphere { .. } => SharedShape::ball(radius),
            Self::Capsule { .. } => SharedShape::capsule_y(half_height, radius),
        })
    }
}
/// Points and normals are in world space; distance is in world units. Hits are
/// ordered by distance then persistent ID, independent of BVH traversal order.
#[derive(Clone, Debug, PartialEq)]
pub struct QueryHit {
    pub entity: EntityRef,
    pub point: [f32; 3],
    pub normal: [f32; 3],
    pub distance: f32,
    pub initial_overlap: bool,
}
pub struct PhysicsQueries<'a> {
    world: &'a PhysicsWorld,
}
impl PhysicsWorld {
    /// Queries see the last `sync`/`replace_scene_collision`, not pending scene edits.
    /// The standalone character capsule is not a scene entity and is excluded.
    pub fn queries(&self) -> PhysicsQueries<'_> {
        PhysicsQueries { world: self }
    }
}
pub(super) fn groups(layers: CollisionLayers) -> InteractionGroups {
    InteractionGroups::new(
        Group::from_bits_retain(layers.member.bits()),
        Group::from_bits_retain(layers.collides_with.bits()),
        InteractionTestMode::And,
    )
}
pub(super) fn player_filter() -> QueryFilter<'static> {
    QueryFilter::default()
        .exclude_sensors()
        .groups(groups(CollisionLayers {
            member: LayerMask::PLAYER,
            collides_with: LayerMask::ALL,
        }))
}
fn identity(collider: &Collider) -> Result<EntityRef, PhysicsQueryError> {
    let value = u64::try_from(collider.user_data).map_err(|_| PhysicsQueryError::Identity)?;
    Ok(EntityRef::new(
        PersistentId::new(value).map_err(|_| PhysicsQueryError::Identity)?,
    ))
}
fn check_position(position: Vector) -> Result<(), PhysicsQueryError> {
    if !position.is_finite() || position.abs().max_element() > MAX_COORDINATE {
        Err(PhysicsQueryError::Invalid(
            "query extent lies outside scene coordinate bounds",
        ))
    } else {
        Ok(())
    }
}
fn check_extent(shape: &SharedShape, pose: &Pose) -> Result<(), PhysicsQueryError> {
    let bounds = shape.compute_aabb(pose);
    check_position(bounds.mins)?;
    check_position(bounds.maxs)
}
fn ray(origin: [f32; 3], direction: [f32; 3], distance: f32) -> Result<Ray, PhysicsQueryError> {
    let origin = Vector::from(origin);
    check_position(origin)?;
    let direction = Vector::from(direction);
    if !direction.is_finite()
        || direction.abs().max_element() == 0.
        || !distance.is_finite()
        || distance < 0.
    {
        return Err(PhysicsQueryError::Invalid(
            "ray requires a finite nonzero direction and nonnegative finite distance",
        ));
    }
    // Scale first so finite extreme/subnormal directions normalize without overflow/underflow.
    let direction = (direction / direction.abs().max_element()).normalize();
    check_position(origin + direction * distance)?;
    Ok(Ray::new(origin, direction))
}
fn order(a: &QueryHit, b: &QueryHit) -> std::cmp::Ordering {
    a.distance
        .total_cmp(&b.distance)
        .then_with(|| a.entity.id().cmp(&b.entity.id()))
}
impl PhysicsQueries<'_> {
    fn pipeline<'a>(
        &'a self,
        filter: PhysicsQueryFilter<'_>,
        predicate: &'a dyn Fn(ColliderHandle, &Collider) -> bool,
    ) -> QueryPipeline<'a> {
        self.world.broad_phase.as_query_pipeline(
            self.world.narrow_phase.query_dispatcher(),
            &self.world.bodies,
            &self.world.colliders,
            QueryFilter {
                groups: filter.interaction.map(groups),
                predicate: Some(predicate),
                ..Default::default()
            },
        )
    }
    pub fn raycast(
        &self,
        origin: [f32; 3],
        direction: [f32; 3],
        max_distance: f32,
        filter: PhysicsQueryFilter<'_>,
    ) -> Result<Option<QueryHit>, PhysicsQueryError> {
        Ok(self
            .raycast_all(origin, direction, max_distance, filter)?
            .into_iter()
            .next())
    }
    /// Solid rays starting inside a collider report distance zero and a zero normal.
    /// Exceeding the result limit returns an error, never a silently truncated list.
    pub fn raycast_all(
        &self,
        origin: [f32; 3],
        direction: [f32; 3],
        max_distance: f32,
        filter: PhysicsQueryFilter<'_>,
    ) -> Result<Vec<QueryHit>, PhysicsQueryError> {
        filter.validate()?;
        let ray = ray(origin, direction, max_distance)?;
        let predicate = |_: ColliderHandle, c: &Collider| filter.accepts(c);
        let pipeline = self.pipeline(filter, &predicate);
        let mut hits = Vec::new();
        for (_, collider, hit) in pipeline.intersect_ray(ray, max_distance, true) {
            if hits.len() == MAX_QUERY_HITS {
                return Err(PhysicsQueryError::Limit("ray hits"));
            }
            if !hit.time_of_impact.is_finite() || !hit.normal.is_finite() {
                return Err(PhysicsQueryError::Geometry);
            }
            hits.push(QueryHit {
                entity: identity(collider)?,
                point: (ray.origin + ray.dir * hit.time_of_impact).to_array(),
                normal: hit.normal.to_array(),
                distance: hit.time_of_impact,
                initial_overlap: hit.time_of_impact == 0.,
            });
        }
        hits.sort_by(order);
        Ok(hits)
    }
    pub fn overlap(
        &self,
        shape: QueryShape,
        pose: QueryPose,
        filter: PhysicsQueryFilter<'_>,
    ) -> Result<Vec<EntityRef>, PhysicsQueryError> {
        filter.validate()?;
        let pose = pose.checked()?;
        let shape = shape.checked()?;
        check_extent(&shape, &pose)?;
        let predicate = |_: ColliderHandle, c: &Collider| filter.accepts(c);
        let pipeline = self.pipeline(filter, &predicate);
        let mut hits = Vec::new();
        for (_, collider) in pipeline.intersect_shape(pose, shape.as_ref()) {
            if hits.len() == MAX_QUERY_HITS {
                return Err(PhysicsQueryError::Limit("overlap hits"));
            }
            hits.push(identity(collider)?);
        }
        hits.sort_by_key(EntityRef::id);
        Ok(hits)
    }
    /// Translation-only sweep to `end`, preserving the start rotation. The point
    /// and outward normal belong to the target collider. Initial overlaps count.
    pub fn shape_cast(
        &self,
        shape: QueryShape,
        start: QueryPose,
        end: [f32; 3],
        filter: PhysicsQueryFilter<'_>,
    ) -> Result<Option<QueryHit>, PhysicsQueryError> {
        filter.validate()?;
        let start = start.checked()?;
        let shape = shape.checked()?;
        let end = Vector::from(end);
        check_position(end)?;
        let finish = Pose::from_parts(end, start.rotation);
        check_extent(&shape, &start)?;
        check_extent(&shape, &finish)?;
        let velocity = end - start.translation;
        let distance = velocity.length();
        let bounds = shape
            .compute_aabb(&start)
            .merged(&shape.compute_aabb(&finish));
        let predicate = |_: ColliderHandle, c: &Collider| filter.accepts(c);
        let pipeline = self.pipeline(filter, &predicate);
        let mut nearest: Option<QueryHit> = None;
        for (n, (_, collider)) in pipeline.intersect_aabb_conservative(bounds).enumerate() {
            if n == MAX_CAST_CANDIDATES {
                return Err(PhysicsQueryError::Limit("shape cast candidates"));
            }
            let Some(hit) = cast_shapes(
                collider.position(),
                Vector::ZERO,
                collider.shape(),
                &start,
                velocity,
                shape.as_ref(),
                ShapeCastOptions::with_max_time_of_impact(1.),
            )
            .map_err(|_| PhysicsQueryError::Geometry)?
            else {
                continue;
            };
            if hit.status == ShapeCastStatus::Failed
                || hit.status == ShapeCastStatus::OutOfIterations
            {
                return Err(PhysicsQueryError::Geometry);
            }
            let point = collider.position() * hit.witness1;
            let normal = collider.position().rotation * hit.normal1;
            let impact = hit.time_of_impact * distance;
            if !point.is_finite() || !normal.is_finite() || !impact.is_finite() {
                return Err(PhysicsQueryError::Geometry);
            }
            let hit = QueryHit {
                entity: identity(collider)?,
                point: point.to_array(),
                normal: normal.to_array(),
                distance: impact,
                initial_overlap: hit.status == ShapeCastStatus::PenetratingOrWithinTargetDist,
            };
            if nearest
                .as_ref()
                .is_none_or(|current| order(&hit, current).is_lt())
            {
                nearest = Some(hit);
            }
        }
        Ok(nearest)
    }
}

#[cfg(test)]
mod tests;
