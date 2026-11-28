//! Atomic pose/motion publication after one solver step. No game data is cloned.
use crate::{
    BodyKind, BodyMotion, Entity, MAX_COORDINATE, Scene, SceneDataError, SceneMutationError,
    Transform,
};
use glam::{Mat4, Vec4};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug)]
pub struct BodyFrame {
    pub entity: Entity,
    pub world: [[f32; 4]; 4],
    pub motion: BodyMotion,
}
/// Transient motor result paired with the same entity's BodyFrame. Its capsule,
/// posture and motion publish together only after the whole hierarchy validates.
#[derive(Clone, Copy, Debug)]
pub struct ActorMotorFrame {
    pub entity: Entity,
    pub state: crate::ActorMotorState,
}
fn invalid(reason: impl Into<String>) -> SceneMutationError {
    SceneDataError::Invalid(reason.into()).into()
}
impl Scene {
    /// Preflights poses against one prospective hierarchy, including affected
    /// descendants, before changing any pose/motion. No game Clone/codec runs.
    /// Frames are transient active-scene data, never serialized native handles.
    /// Contact caches remain the physics backend's responsibility.
    pub fn try_publish_body_frames(
        &mut self,
        frames: &[BodyFrame],
    ) -> Result<(), SceneMutationError> {
        self.try_publish_body_actor_frames(frames, &[])
    }
    pub fn try_publish_body_actor_frames(
        &mut self,
        frames: &[BodyFrame],
        actors: &[ActorMotorFrame],
    ) -> Result<(), SceneMutationError> {
        let mut requested = HashMap::new();
        for frame in frames {
            if !self.contains(frame.entity) {
                return Err(SceneMutationError::MissingEntity);
            }
            if !self
                .rigid_body(frame.entity)
                .is_some_and(|b| b.kind != BodyKind::Static)
            {
                return Err(invalid("body frame requires a moving rigid body"));
            }
            frame.motion.validate().map_err(invalid)?;
            let world = Mat4::from_cols_array_2d(&frame.world);
            if !world.is_finite()
                || world.row(3) != Vec4::W
                || world.w_axis.truncate().abs().max_element() > MAX_COORDINATE
            {
                return Err(invalid(
                    "body frame world matrix must be finite affine and inside scene bounds",
                ));
            }
            if requested.insert(frame.entity, frame).is_some() {
                return Err(invalid("body frame entity is duplicated"));
            }
        }
        let mut motor_updates = HashMap::new();
        for frame in actors {
            let definition = self
                .actor(frame.entity)
                .ok_or_else(|| invalid("actor frame requires actor intent"))?;
            definition
                .validate_target(
                    self,
                    frame.entity,
                    self.actor_motor(frame.entity).expect("actor motor default"),
                )
                .map_err(invalid)?;
            frame.state.validate_for(definition).map_err(invalid)?;
            if !requested.contains_key(&frame.entity)
                || motor_updates.insert(frame.entity, frame.state).is_some()
            {
                return Err(invalid(
                    "actor frame requires one matching body frame and cannot repeat an entity",
                ));
            }
        }
        let mut roots = Vec::new();
        for &entity in requested.keys() {
            let mut parent = self.parent(entity);
            let mut covered = false;
            while let Some(p) = parent {
                if requested.contains_key(&p) {
                    covered = true;
                    break;
                }
                parent = self.parent(p);
            }
            if !covered {
                roots.push(entity);
            }
        }
        roots.sort_by_key(|e| self.persistent_id(*e));
        let mut writes = Vec::new();
        for root in roots {
            let parent = self
                .parent(root)
                .and_then(|p| self.world_matrix(p))
                .map(|m| Mat4::from_cols_array_2d(&m));
            let mut pending = vec![(root, parent)];
            while let Some((entity, parent)) = pending.pop() {
                let frame = requested.get(&entity);
                let local = if let Some(frame) = frame {
                    let desired = Mat4::from_cols_array_2d(&frame.world);
                    let matrix = if let Some(parent) = parent {
                        let det = parent.determinant();
                        if !parent.is_finite() || !det.is_finite() || det <= 0. {
                            return Err(invalid("body frame parent matrix is not invertible"));
                        }
                        parent.inverse() * desired
                    } else {
                        desired
                    };
                    Transform::from_trs_matrix(matrix)
                        .map_err(|e| invalid(format!("body frame {entity:?}: {e}")))?
                } else {
                    self.local_transform(entity)
                        .ok_or(SceneMutationError::MissingEntity)?
                };
                // Validate reconstructed values, including float effects.
                let world = parent.map_or_else(|| local.matrix(), |p| p * local.matrix());
                let actor_shape = motor_updates.get(&entity).map(|state| {
                    self.actor(entity)
                        .expect("preflighted actor")
                        .collider(state.stance)
                });
                let shape = actor_shape.or_else(|| self.collider_shape(entity));
                if let Some(shape) = &shape {
                    shape.validate_world(world).map_err(invalid)?;
                }
                if motor_updates.contains_key(&entity) {
                    self.actor(entity)
                        .expect("preflighted actor")
                        .validate_world(world)
                        .map_err(invalid)?;
                }
                if let Some(body) = self.rigid_body(entity) {
                    let motion = frame.map_or_else(
                        || self.body_motion(entity).unwrap_or_default(),
                        |f| f.motion,
                    );
                    crate::rigid_body::validate_space(body, motion, shape.as_ref(), world, parent)
                        .map_err(|e| invalid(format!("body frame {entity:?}: {e}")))?;
                }
                if let Some(frame) = frame {
                    writes.push((entity, local, frame.motion));
                }
                if let Some(children) = self.children(entity) {
                    for &child in children {
                        pending.push((child, Some(world)));
                    }
                }
            }
        }
        for (entity, state) in motor_updates {
            let shape = self
                .actor(entity)
                .expect("preflighted actor")
                .collider(state.stance);
            if self.collider_shape(entity) != Some(shape.clone()) {
                self.runtime_components
                    .insert(entity, shape)
                    .expect("protected actor capsule storage");
                self.physics_dirty.insert(entity);
            }
            if self.actor_motor(entity) != Some(state) {
                self.runtime_components
                    .insert(entity, state)
                    .expect("protected actor motor storage");
                self.physics_dirty.insert(entity);
            }
        }
        let mut dirty = HashSet::new();
        for (entity, local, motion) in writes {
            if self.local_transform(entity) != Some(local) {
                self.node_mut(entity)
                    .expect("preflighted body entity")
                    .local = local;
                for descendant in self.subtree(entity) {
                    dirty.insert(descendant);
                }
            }
            if self.body_motion(entity) != Some(motion) {
                self.runtime_components
                    .insert(entity, motion)
                    .expect("protected body motion storage");
                self.physics_dirty.insert(entity);
            }
        }
        for entity in dirty {
            self.world_cache.mark(entity);
            if self.has_collider(entity) {
                self.physics_dirty.insert(entity);
            }
        }
        Ok(())
    }
}
