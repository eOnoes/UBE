//! Bounded world-space operations; no backend handles escape to game code.
use super::*;
use engine_scene::EntityRef;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BodyCommand {
    Impulse {
        vector: [f32; 3],
        point: Option<[f32; 3]>,
    },
    /// Accumulates force for one fixed solver step, then clears automatically.
    Force {
        vector: [f32; 3],
        point: Option<[f32; 3]>,
    },
    TorqueImpulse([f32; 3]),
    /// Accumulates torque for one fixed solver step, then clears automatically.
    Torque([f32; 3]),
    Velocity {
        linear: [f32; 3],
        angular: [f32; 3],
    },
    /// World pose, retaining world scale. Quaternion order is x/y/z/w.
    Teleport {
        position: [f32; 3],
        rotation: [f32; 4],
        reset_velocity: bool,
    },
    Sleep,
    Wake,
}
#[derive(Debug, thiserror::Error)]
#[error("body command rejected: {0}")]
pub struct BodyCommandError(String);
fn invalid(reason: impl ToString) -> BodyCommandError {
    BodyCommandError(reason.to_string())
}
fn bounded(values: &[f32], limit: f32) -> Result<(), BodyCommandError> {
    if values.iter().any(|v| !v.is_finite() || v.abs() > limit) {
        return Err(invalid("non-finite or out-of-bounds command vector"));
    }
    Ok(())
}
impl BodyCommand {
    /// Input validation does not inspect or mutate a scene. Force/impulse/torque
    /// components are bounded to1e6; resulting motion has Scene's tighter limits.
    pub fn validate(&self) -> Result<(), BodyCommandError> {
        match *self {
            Self::Impulse { vector, point } | Self::Force { vector, point } => {
                bounded(&vector, 1_000_000.)?;
                if let Some(point) = point {
                    bounded(&point, MAX_COORDINATE)?;
                }
            }
            Self::TorqueImpulse(vector) | Self::Torque(vector) => bounded(&vector, 1_000_000.)?,
            Self::Velocity { linear, angular } => BodyMotion {
                linear_velocity: linear,
                angular_velocity: angular,
                sleeping: false,
            }
            .validate()
            .map_err(invalid)?,
            Self::Teleport {
                position, rotation, ..
            } => {
                bounded(&position, MAX_COORDINATE)?;
                let norm = rotation.iter().map(|v| v * v).sum::<f32>();
                if !norm.is_finite() || (norm - 1.).abs() > 0.001 {
                    return Err(invalid(
                        "teleport rotation must be a finite unit quaternion",
                    ));
                }
            }
            Self::Sleep | Self::Wake => {}
        }
        Ok(())
    }
}
fn motion(body: &rapier3d::dynamics::RigidBody) -> BodyMotion {
    BodyMotion {
        linear_velocity: body.linvel().to_array(),
        angular_velocity: body.angvel().to_array(),
        sleeping: body.is_dynamic() && body.is_sleeping(),
    }
}
impl PhysicsWorld {
    /// Publishes checked motion/pose and synchronizes real native query geometry.
    /// Non-teleport commands require Dynamic. Teleport also supports static
    /// colliders and position-kinematic bodies; hierarchy/shear guards still apply.
    /// Already committed scene edits synchronize before native effect preflight.
    pub fn apply_body_command(
        &mut self,
        scene: &mut Scene,
        target: &EntityRef,
        command: BodyCommand,
    ) -> Result<PhysicsSyncReport, BodyCommandError> {
        command.validate()?;
        let entity = target
            .resolved(scene)
            .ok_or_else(|| invalid("target is missing or stale"))?;
        if scene.collider_shape(entity).is_none() {
            return Err(invalid("target requires a collider"));
        }
        let kind = scene
            .rigid_body(entity)
            .map_or(BodyKind::Static, |b| b.kind);
        if kind != BodyKind::Dynamic && !matches!(command, BodyCommand::Teleport { .. }) {
            return Err(invalid("operation requires a dynamic rigid body"));
        }
        let old_world = scene
            .world_matrix(entity)
            .ok_or_else(|| invalid("target world pose unavailable"))?;
        let teleport = if let BodyCommand::Teleport {
            position, rotation, ..
        } = command
        {
            let original = Mat4::from_cols_array_2d(&old_world);
            let (scale, old_rotation, translation) = original.to_scale_rotation_translation();
            let reconstructed =
                Mat4::from_scale_rotation_translation(scale, old_rotation, translation);
            if !scale.is_finite()
                || scale.min_element() <= 0.
                || !old_rotation.is_finite()
                || original
                    .to_cols_array()
                    .into_iter()
                    .zip(reconstructed.to_cols_array())
                    .any(|(a, b)| {
                        !b.is_finite() || (a - b).abs() > 0.0001 * a.abs().max(b.abs()).max(1.)
                    })
            {
                return Err(invalid(
                    "teleport requires a representable positive-scale world TRS",
                ));
            }
            let q = glam::Quat::from_xyzw(rotation[0], rotation[1], rotation[2], rotation[3])
                .normalize();
            Some(Mat4::from_scale_rotation_translation(
                scale,
                q,
                glam::Vec3::from(position),
            ))
        } else {
            None
        };
        let changes = scene.take_physics_changes();
        let before = self.sync(scene, changes);
        if kind == BodyKind::Static {
            scene
                .try_set_world_matrix(
                    entity,
                    teleport
                        .expect("static mode preflighted")
                        .to_cols_array_2d(),
                )
                .map_err(invalid)?;
        } else {
            let entry = self
                .dynamics
                .entries
                .get(&entity)
                .ok_or_else(|| invalid("native body is unavailable"))?;
            let handle = entry.handle;
            // Clone only this native body. Invalid mass-scaled impulses and
            // unrepresentable parented teleports never modify its live state.
            let mut candidate = self.bodies[handle].clone();
            candidate.recompute_mass_properties_from_colliders(&self.colliders);
            match command {
                BodyCommand::Impulse { vector, point } => match point {
                    Some(point) => candidate.apply_impulse_at_point(
                        Vector::from(vector),
                        Vector::from(point),
                        true,
                    ),
                    None => candidate.apply_impulse(Vector::from(vector), true),
                },
                BodyCommand::Force { vector, point } => match point {
                    Some(point) => candidate.add_force_at_point(
                        Vector::from(vector),
                        Vector::from(point),
                        true,
                    ),
                    None => candidate.add_force(Vector::from(vector), true),
                },
                BodyCommand::TorqueImpulse(vector) => {
                    candidate.apply_torque_impulse(Vector::from(vector), true)
                }
                BodyCommand::Torque(vector) => candidate.add_torque(Vector::from(vector), true),
                BodyCommand::Velocity { linear, angular } => {
                    candidate.set_linvel(Vector::from(linear), true);
                    candidate.set_angvel(Vector::from(angular), true);
                    candidate.wake_up(true);
                }
                BodyCommand::Teleport { reset_velocity, .. } => {
                    let world = teleport.unwrap();
                    let (_, q, t) = world.to_scale_rotation_translation();
                    let pose = Pose::from_parts(
                        Vector::from(t.to_array()),
                        UnitQuaternion::from_quaternion(Quaternion::new(q.w, q.x, q.y, q.z)).into(),
                    );
                    candidate.set_position(pose, true);
                    candidate.set_next_kinematic_position(pose);
                    if reset_velocity {
                        candidate.set_linvel(Vector::ZERO, false);
                        candidate.set_angvel(Vector::ZERO, false);
                        candidate.reset_forces(false);
                        candidate.reset_torques(false);
                    }
                }
                BodyCommand::Sleep => {
                    candidate.set_linvel(Vector::ZERO, false);
                    candidate.set_angvel(Vector::ZERO, false);
                    candidate.reset_forces(false);
                    candidate.reset_torques(false);
                    candidate.sleep();
                }
                BodyCommand::Wake => candidate.wake_up(true),
            }
            let current_motion = motion(&candidate);
            current_motion.validate().map_err(invalid)?;
            // Bound accumulated force effects conservatively over the largest
            // supported solver step (100ms), including off-center torque.
            let mut forecast = candidate.clone();
            forecast.apply_impulse(candidate.user_force() * 0.1, true);
            forecast.apply_torque_impulse(candidate.user_torque() * 0.1, true);
            motion(&forecast).validate().map_err(invalid)?;
            let mut actor_frames = Vec::new();
            if let BodyCommand::Teleport { reset_velocity, .. } = command
                && let Some(definition) = scene.actor(entity)
                && let Some(mut state) = scene.actor_motor(entity)
                && definition.validate_target(scene, entity, state).is_ok()
            {
                state.grounded = false;
                if reset_velocity {
                    state.vertical_velocity = 0.;
                }
                actor_frames.push(engine_scene::ActorMotorFrame { entity, state });
            }
            scene
                .try_publish_body_actor_frames(
                    &[engine_scene::BodyFrame {
                        entity,
                        world: teleport.map_or(old_world, |m| m.to_cols_array_2d()),
                        motion: current_motion,
                    }],
                    &actor_frames,
                )
                .map_err(invalid)?;
            self.bodies[handle] = candidate;
        }
        if teleport.is_some() {
            assert!(scene.mark_teleported(entity));
        }
        let changes = scene.take_physics_changes();
        let mut after = self.sync(scene, changes);
        after.depenetrated |= before.depenetrated;
        Ok(after)
    }
}

#[cfg(test)]
mod tests;
