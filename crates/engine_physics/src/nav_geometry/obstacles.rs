//! Navigation-only authored boxes supplement, never replace, native geometry.
use super::*;
#[cfg(test)]
mod tests;
impl NavGeometrySnapshot {
    /// Replace the complete logical-obstacle overlay from current committed scene
    /// intent. Call after synchronizing native geometry at the same owner step.
    /// Disabled/filtered obstacles disappear; repeated capture has value-stable
    /// identity even though its virtual cuboids are newly allocated. Actual native
    /// shapes remain strongly owned. Neither scene nor physics is mutated.
    pub fn with_scene_obstacles(
        &self,
        scene: &Scene,
        budget: &mut NavWorkBudget,
    ) -> Result<Self, NavGeometryError> {
        let mut colliders = Vec::new();
        for collider in &self.0.colliders {
            budget.charge()?;
            if !collider.navigation_only {
                colliders.push(collider.clone());
            }
        }
        let mut count = 0;
        for (entity, obstacle) in scene.nav_obstacles() {
            budget.charge()?;
            count += 1;
            if count > engine_scene::MAX_NAV_OBSTACLES {
                return Err(NavGeometryError::Limit("navigation obstacles"));
            }
            obstacle
                .validate()
                .map_err(|_| NavGeometryError::Invalid("navigation obstacle definition"))?;
            let filter = self.0.filter;
            if !obstacle.enabled
                || !obstacle.layers.member.intersects(filter.mask)
                || !obstacle.layers.interacts(filter.interaction)
            {
                continue;
            }
            if colliders.len() == self.0.limits.max_colliders {
                return Err(NavGeometryError::Limit(
                    "static colliders plus navigation obstacles",
                ));
            }
            let [min, max] = obstacle
                .world_bounds(scene.world_matrix(entity).ok_or(NavGeometryError::Invalid(
                    "navigation obstacle pose missing",
                ))?)
                .map_err(|_| NavGeometryError::Invalid("navigation obstacle world bounds"))?;
            let min = Vector::from(min);
            let max = Vector::from(max);
            let center = (min + max) * 0.5;
            // Cover both ends despite asymmetric floating-point rounding far from
            // the origin. Never silently shrink the authored blocking volume.
            let half = (center - min).max(max - center);
            let shape = SharedShape::cuboid(half.x, half.y, half.z);
            let pose = Pose::from_translation(center);
            let bounds = shape.compute_aabb(&pose);
            if !bounds.mins.is_finite()
                || !bounds.maxs.is_finite()
                || bounds.mins.abs().max_element() > MAX_COORDINATE
                || bounds.maxs.abs().max_element() > MAX_COORDINATE
            {
                return Err(NavGeometryError::Invalid(
                    "navigation obstacle native bounds",
                ));
            }
            colliders.push(SourceCollider {
                entity: scene
                    .entity_ref(entity)
                    .ok_or(NavGeometryError::Invalid("navigation obstacle identity"))?,
                pose,
                shape,
                bounds,
                groups: queries::groups(obstacle.layers),
                navigation_only: true,
            });
        }
        colliders.sort_by_key(SourceCollider::identity);
        Ok(Self(Arc::new(Source {
            filter: self.0.filter,
            limits: self.0.limits,
            colliders,
        })))
    }
}
