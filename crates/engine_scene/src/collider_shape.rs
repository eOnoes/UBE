//! Guarded geometry intent. Legacy boxes retain their existing scene wire field.
use crate::{
    BoxCollider, Component, Entity, MAX_COORDINATE, Scene, SceneDataError, SceneMutationError,
};
use glam::Mat4;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ColliderShape {
    CookedMesh {
        source: crate::MeshColliderReference,
    },
    Box {
        half_extents: [f32; 3],
    },
    Sphere {
        radius: f32,
    },
    /// Half-height is the straight Y segment, excluding the spherical caps.
    Capsule {
        radius: f32,
        half_height: f32,
    },
}
impl Component for ColliderShape {
    const TYPE_NAME: &'static str = "engine.collider_shape.v1";
}
impl From<BoxCollider> for ColliderShape {
    fn from(value: BoxCollider) -> Self {
        Self::Box {
            half_extents: value.half_extents(),
        }
    }
}
impl ColliderShape {
    pub fn validate(&self) -> Result<(), String> {
        match *self {
            Self::CookedMesh { ref source } => source.validate(),
            Self::Box { half_extents } => BoxCollider::new(half_extents)
                .map(|_| ())
                .map_err(|e| e.to_string()),
            Self::Sphere { radius } => {
                if radius.is_finite() && radius > 0. {
                    Ok(())
                } else {
                    Err("sphere radius must be finite and positive".into())
                }
            }
            Self::Capsule {
                radius,
                half_height,
            } => {
                if radius.is_finite()
                    && radius > 0.
                    && half_height.is_finite()
                    && half_height >= 0.
                    && (radius + half_height).is_finite()
                {
                    Ok(())
                } else {
                    Err("capsule requires positive finite radius and nonnegative finite half-height".into())
                }
            }
        }
    }
    pub fn local_half_extents(&self) -> Result<[f32; 3], String> {
        self.validate()?;
        Ok(match *self {
            Self::CookedMesh { .. } => {
                return Err("cooked mesh bounds require prepared resource geometry".into());
            }
            Self::Box { half_extents } => half_extents,
            Self::Sphere { radius } => [radius; 3],
            Self::Capsule {
                radius,
                half_height,
            } => [radius, radius + half_height, radius],
        })
    }
    pub(crate) fn validate_world(&self, world: Mat4) -> Result<(), String> {
        self.validate()?;
        if let Self::CookedMesh { source } = self {
            crate::AffineTransform::new(world.to_cols_array_2d()).map_err(|e| e.to_string())?;
            if world.w_axis.truncate().abs().max_element() > MAX_COORDINATE {
                return Err("mesh world position exceeds scene bounds".into());
            }
            return source.geometry().map_or(Ok(()), |g| {
                g.validate_world(world.to_cols_array_2d(), crate::BodyKind::Static)
            });
        }
        if matches!(self, Self::Box { .. }) {
            return Ok(());
        }
        if !world.is_finite()
            || !world.determinant().is_finite()
            || world.determinant() <= 0.
            || world.w_axis.truncate().abs().max_element() > MAX_COORDINATE
            || !crate::rigid_body::conformal(world)
        {
            return Err("sphere/capsule world transforms require finite bounded position and uniform positive scale without shear".into());
        }
        let scale = world.x_axis.truncate().length();
        for half in self.local_half_extents()? {
            let extent = half * scale;
            if !extent.is_finite() || !(0.0001..=MAX_COORDINATE).contains(&extent) {
                return Err("sphere/capsule world half-extents must be in 0.0001..=1000000".into());
            }
        }
        Ok(())
    }
    /// Round shapes require uniform positive scale. Box affine geometry is
    /// resolved and checked by the physics bridge, preserving legacy scenes.
    pub fn validate_world_matrix(&self, world: [[f32; 4]; 4]) -> Result<(), String> {
        let world = Mat4::from_cols_array_2d(&world);
        if !world.is_finite() || world.row(3) != glam::Vec4::W {
            return Err("collider world matrix must be finite and affine".into());
        }
        self.validate_world(world)
    }
}
impl Scene {
    /// Complete geometry view; `collider()` remains the legacy box accessor.
    pub fn collider_shape(&self, e: Entity) -> Option<ColliderShape> {
        self.runtime_component::<ColliderShape>(e)
            .cloned()
            .or_else(|| self.collider(e).map(Into::into))
    }
    pub fn has_collider(&self, e: Entity) -> bool {
        self.has_runtime_component::<ColliderShape>(e) || self.collider(e).is_some()
    }
    pub fn try_set_collider_shape(
        &mut self,
        e: Entity,
        mut shape: Option<ColliderShape>,
    ) -> Result<(), SceneMutationError> {
        if !self.contains(e) {
            return Err(SceneMutationError::MissingEntity);
        }
        if let Some(shape) = &mut shape {
            self.inherit_mesh_resolution(e, shape);
            self.check_mesh_binding(shape)
                .map_err(SceneDataError::Invalid)?;
            shape.validate().map_err(SceneDataError::Invalid)?;
            shape
                .validate_world(Mat4::from_cols_array_2d(
                    &self
                        .world_matrix(e)
                        .ok_or(SceneMutationError::MissingEntity)?,
                ))
                .map_err(SceneDataError::Invalid)?;
        }
        self.validate_body_fields(e, self.rigid_body(e), self.body_motion(e), shape.as_ref())
            .map_err(SceneDataError::Invalid)?;
        let normalize_box = matches!(shape, Some(ColliderShape::Box { .. }))
            && self.has_runtime_component::<ColliderShape>(e);
        let geometry_id = |s: Option<&ColliderShape>| match s {
            Some(ColliderShape::CookedMesh { source }) => source.resolved_identity(),
            _ => 0,
        };
        if self.collider_shape(e) != shape
            || normalize_box
            || geometry_id(self.collider_shape(e).as_ref()) != geometry_id(shape.as_ref())
        {
            self.runtime_components
                .remove_type(std::any::TypeId::of::<BoxCollider>(), e);
            self.runtime_components
                .remove_type(std::any::TypeId::of::<ColliderShape>(), e);
            match shape {
                Some(ColliderShape::Box { half_extents }) => {
                    self.runtime_components
                        .insert(
                            e,
                            BoxCollider::new(half_extents).expect("validated box dimensions"),
                        )
                        .expect("engine box storage");
                }
                Some(shape) => {
                    self.runtime_components
                        .insert(e, shape)
                        .expect("protected geometry storage");
                }
                None => {}
            }
            self.physics_dirty.insert(e);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
