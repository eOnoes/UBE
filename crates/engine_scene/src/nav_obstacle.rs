//! Authored navigation blocking volumes, independent of solver-driven bodies.
use crate::{CollisionLayers, Component, Entity, Scene, SceneDataError, SceneMutationError};
use serde::{Deserialize, Serialize};
use std::any::TypeId;

pub const MAX_NAV_OBSTACLES: usize = 2048;
/// A local box projected to a world-axis-aligned navigation-only volume.
/// Put door blockers on a stable doorway anchor and toggle enabled from game
/// rules. This does not add a physical collider or make the box top walkable.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NavObstacle {
    pub center: [f32; 3],
    pub half_extents: [f32; 3],
    pub enabled: bool,
    pub layers: CollisionLayers,
}
impl Default for NavObstacle {
    fn default() -> Self {
        Self {
            center: [0., 1., 0.],
            half_extents: [0.5, 1., 0.5],
            enabled: true,
            layers: Default::default(),
        }
    }
}
impl Component for NavObstacle {
    const TYPE_NAME: &'static str = "engine.nav_obstacle.v1";
}
impl NavObstacle {
    pub fn validate(&self) -> Result<(), String> {
        if self
            .center
            .iter()
            .any(|v| !v.is_finite() || v.abs() > crate::MAX_COORDINATE)
            || self
                .half_extents
                .iter()
                .any(|v| !v.is_finite() || !(0.0001..=10000.).contains(v))
        {
            return Err(
                "navigation obstacle requires finite bounded center and positive half extents"
                    .into(),
            );
        }
        Ok(())
    }
    /// Includes parent rotation, scale and affine shear by transforming all eight
    /// corners. This is an intentional blocking volume, not a mesh approximation.
    pub fn world_bounds(&self, matrix: [[f32; 4]; 4]) -> Result<[[f32; 3]; 2], String> {
        self.validate()?;
        if matrix.iter().flatten().any(|v| !v.is_finite())
            || matrix[0][3] != 0.
            || matrix[1][3] != 0.
            || matrix[2][3] != 0.
            || matrix[3][3] != 1.
        {
            return Err("navigation obstacle requires a finite affine world matrix".into());
        }
        let matrix = glam::Mat4::from_cols_array_2d(&matrix);
        let mut min = glam::Vec3::splat(f32::INFINITY);
        let mut max = glam::Vec3::splat(f32::NEG_INFINITY);
        for x in [-1., 1.] {
            for y in [-1., 1.] {
                for z in [-1., 1.] {
                    let point = matrix.transform_point3(
                        glam::Vec3::from_array(self.center)
                            + glam::Vec3::from_array(self.half_extents) * glam::Vec3::new(x, y, z),
                    );
                    if !point.is_finite() || point.abs().max_element() > crate::MAX_COORDINATE {
                        return Err(
                            "navigation obstacle world bounds exceed finite coordinates".into()
                        );
                    }
                    min = min.min(point);
                    max = max.max(point);
                }
            }
        }
        if min.cmpge(max).any() {
            return Err("navigation obstacle world bounds lost positive extent".into());
        }
        Ok([min.to_array(), max.to_array()])
    }
}
fn invalid(reason: impl Into<String>) -> SceneMutationError {
    SceneDataError::Invalid(reason.into()).into()
}
impl Scene {
    pub fn nav_obstacle(&self, entity: Entity) -> Option<&NavObstacle> {
        self.runtime_component(entity)
    }
    pub fn nav_obstacles(&self) -> impl Iterator<Item = (Entity, &NavObstacle)> {
        self.runtime_components
            .store::<NavObstacle>()
            .into_iter()
            .flat_map(|store| {
                store
                    .entities
                    .iter()
                    .filter_map(move |&e| store.get(e).map(|value| (e, value)))
            })
    }
    pub fn try_set_nav_obstacle(
        &mut self,
        entity: Entity,
        value: Option<NavObstacle>,
    ) -> Result<(), SceneMutationError> {
        if !self.contains(entity) {
            return Err(SceneMutationError::MissingEntity);
        }
        if let Some(value) = &value {
            value
                .world_bounds(
                    self.world_matrix(entity)
                        .ok_or(SceneMutationError::MissingEntity)?,
                )
                .map_err(invalid)?;
            if self.nav_obstacle(entity).is_none()
                && self.nav_obstacles().count() >= MAX_NAV_OBSTACLES
            {
                return Err(invalid("navigation obstacle limit reached"));
            }
        }
        if self.nav_obstacle(entity) != value.as_ref() {
            match value {
                Some(value) => {
                    self.runtime_components
                        .insert(entity, value)
                        .map_err(|e| invalid(e.to_string()))?;
                }
                None => {
                    self.runtime_components
                        .remove_type(TypeId::of::<NavObstacle>(), entity);
                }
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests;
