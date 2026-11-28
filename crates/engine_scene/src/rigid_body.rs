//! Backend-independent body intent and authoritative motion, persisted by scene v5.
use crate::{ColliderShape, Component, Entity, Scene, SceneDataError, SceneMutationError};
use glam::Mat4;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyKind {
    Static,
    Dynamic,
    KinematicPosition,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyMass {
    Mass(f32),
    Density(f32),
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RigidBody {
    pub kind: BodyKind,
    pub mass: BodyMass,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub gravity_scale: f32,
    pub ccd: bool,
    pub friction: f32,
    pub restitution: f32,
}
impl Default for RigidBody {
    fn default() -> Self {
        Self {
            kind: BodyKind::Dynamic,
            mass: BodyMass::Mass(1.),
            linear_damping: 0.,
            angular_damping: 0.,
            gravity_scale: 1.,
            ccd: false,
            friction: 0.5,
            restitution: 0.,
        }
    }
}
impl Component for RigidBody {
    const TYPE_NAME: &'static str = "engine.rigid_body.v1";
}
impl RigidBody {
    pub fn validate(&self) -> Result<(), String> {
        let mass = match self.mass {
            BodyMass::Mass(v) | BodyMass::Density(v) => v,
        };
        if !mass.is_finite() || !(0.0001..=1_000_000.).contains(&mass) {
            return Err("body mass/density must be finite in 0.0001..=1000000".into());
        }
        for (value, lo, hi) in [
            (self.linear_damping, 0., 1000.),
            (self.angular_damping, 0., 1000.),
            (self.gravity_scale, -100., 100.),
            (self.friction, 0., 10.),
            (self.restitution, 0., 1.),
        ] {
            if !value.is_finite() || !(lo..=hi).contains(&value) {
                return Err(
                    "body damping, gravity, friction or restitution is outside its finite bounds"
                        .into(),
                );
            }
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BodyMotion {
    pub linear_velocity: [f32; 3],
    pub angular_velocity: [f32; 3],
    pub sleeping: bool,
}
impl Component for BodyMotion {
    const TYPE_NAME: &'static str = "engine.body_motion.v1";
}
impl BodyMotion {
    pub fn validate(&self) -> Result<(), String> {
        if self.sleeping
            && self
                .linear_velocity
                .iter()
                .chain(&self.angular_velocity)
                .any(|v| *v != 0.)
        {
            return Err("sleeping bodies must have zero linear and angular velocity".into());
        }
        if self
            .linear_velocity
            .iter()
            .any(|v| !v.is_finite() || v.abs() > 100_000.)
            || self
                .angular_velocity
                .iter()
                .any(|v| !v.is_finite() || v.abs() > 10_000.)
        {
            return Err(
                "body velocities must be finite, linear <=100000 and angular <=10000 per axis"
                    .into(),
            );
        }
        Ok(())
    }
}
fn error(reason: String) -> SceneMutationError {
    SceneDataError::Invalid(reason).into()
}
pub(crate) fn conformal(matrix: Mat4) -> bool {
    let a = [
        matrix.x_axis.truncate(),
        matrix.y_axis.truncate(),
        matrix.z_axis.truncate(),
    ];
    let l = a.map(|v| v.length());
    l.iter().all(|v| v.is_finite() && *v > 0.)
        && l.iter()
            .all(|v| (*v - l[0]).abs() <= 64. * f32::EPSILON * l[0])
        && (a[0] / l[0]).dot(a[1] / l[1]).abs() <= 64. * f32::EPSILON
        && (a[0] / l[0]).dot(a[2] / l[2]).abs() <= 64. * f32::EPSILON
        && (a[1] / l[1]).dot(a[2] / l[2]).abs() <= 64. * f32::EPSILON
}
impl Scene {
    pub fn rigid_body(&self, e: Entity) -> Option<RigidBody> {
        self.runtime_component::<RigidBody>(e).copied()
    }
    pub fn body_motion(&self, e: Entity) -> Option<BodyMotion> {
        self.rigid_body(e).map(|_| {
            self.runtime_component::<BodyMotion>(e)
                .copied()
                .unwrap_or_default()
        })
    }
    pub fn try_set_rigid_body(
        &mut self,
        e: Entity,
        body: Option<RigidBody>,
    ) -> Result<(), SceneMutationError> {
        if !self.contains(e) {
            return Err(SceneMutationError::MissingEntity);
        }
        let motion = body.map(|b| {
            if b.kind == BodyKind::Static {
                BodyMotion::default()
            } else {
                self.body_motion(e).unwrap_or_default()
            }
        });
        self.validate_body_fields(e, body, motion, self.collider_shape(e).as_ref())
            .map_err(error)?;
        if self.rigid_body(e) != body || self.body_motion(e) != motion {
            match body {
                Some(body) => {
                    self.runtime_components
                        .insert(e, body)
                        .map_err(|e| error(e.to_string()))?;
                    self.runtime_components
                        .insert(e, motion.unwrap_or_default())
                        .map_err(|e| error(e.to_string()))?;
                }
                None => {
                    self.runtime_components
                        .remove_type(std::any::TypeId::of::<RigidBody>(), e);
                    self.runtime_components
                        .remove_type(std::any::TypeId::of::<BodyMotion>(), e);
                }
            }
            self.physics_dirty.insert(e);
        }
        Ok(())
    }
    pub fn try_set_body_motion(
        &mut self,
        e: Entity,
        motion: BodyMotion,
    ) -> Result<(), SceneMutationError> {
        if !self.contains(e) {
            return Err(SceneMutationError::MissingEntity);
        }
        self.validate_body_fields(
            e,
            self.rigid_body(e),
            Some(motion),
            self.collider_shape(e).as_ref(),
        )
        .map_err(error)?;
        if self.body_motion(e) != Some(motion) {
            self.runtime_components
                .insert(e, motion)
                .map_err(|e| error(e.to_string()))?;
            self.physics_dirty.insert(e);
        }
        Ok(())
    }
    pub(crate) fn body_stamp(
        &self,
        e: Entity,
    ) -> (
        Option<crate::CollisionProfile>,
        Option<RigidBody>,
        Option<BodyMotion>,
        Option<ColliderShape>,
        usize,
    ) {
        (
            self.runtime_component::<crate::CollisionProfile>(e)
                .copied(),
            self.rigid_body(e),
            self.runtime_component::<BodyMotion>(e).copied(),
            self.runtime_component::<ColliderShape>(e).cloned(),
            match self.collider_shape(e) {
                Some(ColliderShape::CookedMesh { source }) => source.resolved_identity(),
                _ => 0,
            },
        )
    }
    pub(crate) fn validate_body_fields(
        &self,
        e: Entity,
        body: Option<RigidBody>,
        motion: Option<BodyMotion>,
        collider: Option<&ColliderShape>,
    ) -> Result<(), String> {
        if let Some(shape) = collider {
            self.check_mesh_binding(shape)?;
        }
        let Some(body) = body else {
            return if motion.is_some() {
                Err("body motion requires a rigid body".into())
            } else {
                Ok(())
            };
        };
        let world =
            Mat4::from_cols_array_2d(&self.world_matrix(e).ok_or("body entity is missing")?);
        let parent = self
            .parent(e)
            .and_then(|p| self.world_matrix(p))
            .map(|m| Mat4::from_cols_array_2d(&m));
        validate_space(body, motion.unwrap_or_default(), collider, world, parent)
    }
    pub(crate) fn validate_body_subtree(
        &self,
        root: Entity,
        parent: Option<Entity>,
        local: crate::Transform,
    ) -> Result<(), SceneDataError> {
        // Decorative leaves cannot move a body or a shape in their subtree.
        // Avoid flushing the world's pending transforms just to read their parent.
        if self
            .children(root)
            .is_some_and(|children| children.is_empty())
            && self.rigid_body(root).is_none()
            && self.runtime_component::<ColliderShape>(root).is_none()
        {
            return Ok(());
        }
        let body_store = self
            .runtime_components
            .erased(std::any::TypeId::of::<RigidBody>());
        let shape_store = self
            .runtime_components
            .erased(std::any::TypeId::of::<ColliderShape>());
        if body_store.is_none_or(|s| s.entities().is_empty())
            && shape_store.is_none_or(|s| s.entities().is_empty())
        {
            return Ok(());
        }
        let parent = parent
            .and_then(|p| self.world_matrix(p))
            .map(|m| Mat4::from_cols_array_2d(&m));
        let mut pending = vec![(root, parent, local.matrix())];
        while let Some((e, parent, local)) = pending.pop() {
            let world = parent.map_or(local, |p| p * local);
            if let Some(shape) = self.runtime_component::<ColliderShape>(e) {
                shape
                    .validate_world(world)
                    .map_err(SceneDataError::Invalid)?;
            }
            if let Some(body) = self.rigid_body(e) {
                validate_space(
                    body,
                    self.body_motion(e).unwrap_or_default(),
                    self.collider_shape(e).as_ref(),
                    world,
                    parent,
                )
                .map_err(SceneDataError::Invalid)?;
            }
            if let Some(children) = self.children(e) {
                for &child in children {
                    pending.push((
                        child,
                        Some(world),
                        self.local_transform(child)
                            .ok_or_else(|| {
                                SceneDataError::Invalid("body descendant is missing".into())
                            })?
                            .matrix(),
                    ));
                }
            }
        }
        Ok(())
    }
}
pub(crate) fn validate_space(
    body: RigidBody,
    motion: BodyMotion,
    collider: Option<&ColliderShape>,
    world: Mat4,
    parent: Option<Mat4>,
) -> Result<(), String> {
    validate_body_intrinsic(Some(body), Some(motion), collider)?;
    let collider = collider.ok_or("rigid bodies require a collider")?;
    if !world.is_finite()
        || world.w_axis.truncate().abs().max_element() > crate::MAX_COORDINATE
        || !world.determinant().is_finite()
        || world.determinant() <= 0.
    {
        return Err("body world transform is outside finite scene bounds".into());
    }
    let axes = [
        world.x_axis.truncate(),
        world.y_axis.truncate(),
        world.z_axis.truncate(),
    ];
    let lengths = axes.map(|a| a.length());
    collider.validate_world(world)?;
    if let ColliderShape::CookedMesh { source } = collider {
        if let Some(geometry) = source.geometry() {
            geometry.validate_world(world.to_cols_array_2d(), body.kind)?;
        }
    } else {
        let half = collider.local_half_extents()?;
        for i in 0..3 {
            let extent = half[i] * lengths[i];
            if !extent.is_finite()
                || extent <= 0.
                || extent > crate::MAX_COORDINATE
                || (body.kind != BodyKind::Static && !(0.0001..=10_000.).contains(&extent))
            {
                return Err("body extents exceed supported bounds (moving bodies: 0.0001..=10000 per half-axis)".into());
            }
        }
    }
    if body.kind != BodyKind::Static {
        if parent.is_some_and(|p| !conformal(p)) {
            return Err(
                "moving bodies require a rigid or uniformly scaled parent world transform".into(),
            );
        }
        for (a, b) in [(0, 1), (0, 2), (1, 2)] {
            if (axes[a] / lengths[a]).dot(axes[b] / lengths[b]).abs() > 64. * f32::EPSILON {
                return Err("moving body world transforms cannot contain shear".into());
            }
        }
    }
    Ok(())
}

/// Template normalization has no instance world yet. Intrinsic/schema rejection
/// is still mandatory; only final spatial constraints are deferred.
pub(crate) fn validate_body_intrinsic(
    body: Option<RigidBody>,
    motion: Option<BodyMotion>,
    collider: Option<&ColliderShape>,
) -> Result<(), String> {
    let Some(body) = body else {
        return if motion.is_some() {
            Err("body motion requires a rigid body".into())
        } else {
            Ok(())
        };
    };
    let motion = motion.unwrap_or_default();
    if body.kind == BodyKind::Dynamic
        && matches!(collider, Some(ColliderShape::CookedMesh { source }) if source.selection().kind == crate::CookedMeshKind::TriangleMesh)
    {
        return Err("dynamic triangle meshes are unsupported; use a cooked convex hull".into());
    }
    body.validate()?;
    motion.validate()?;
    if body.kind == BodyKind::Static && motion != BodyMotion::default() {
        return Err("static bodies require zero, awake motion state".into());
    }
    if body.kind == BodyKind::KinematicPosition && motion.sleeping {
        return Err("kinematic position bodies cannot sleep".into());
    }
    collider
        .ok_or("rigid bodies require a collider")?
        .validate()?;
    Ok(())
}

#[cfg(test)]
mod tests;
