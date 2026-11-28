//! Entity-backed capsule motors in the same world as scene bodies and sensors.
use super::*;
use engine_scene::{ActorMotorFrame, BodyKind, EntityRef};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ActorDrive {
    /// World-space metres/second. Y must be zero; gravity/jump own vertical motion.
    pub horizontal_velocity: [f32; 3],
    pub jump: bool,
    pub stance: Option<PlayerStance>,
}
impl ActorDrive {
    pub fn validate(self) -> Result<(), ActorError> {
        let v = glam::Vec3::from(self.horizontal_velocity);
        if !v.is_finite() || v.y != 0. || v.length() > 1000. {
            return Err(ActorError::Invalid(
                "horizontal velocity must be finite, horizontal and at most1000m/s".into(),
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ActorStatus {
    Active,
    Suspended { reason: String },
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActorStats {
    pub active: usize,
    pub suspended: usize,
    pub advanced: usize,
    pub blocked_stances: usize,
    pub blocked_world_bounds: usize,
    pub applied_pushes: usize,
    pub rejected_pushes: usize,
    pub rejected_publications: usize,
}
/// Last synchronized native capsule pose with its checked scene motor state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ActorSnapshot {
    pub character: CharacterConfig,
    pub state: CharacterState,
}
impl ActorSnapshot {
    pub fn feet(self) -> [f32; 3] {
        let mut feet = self.state.position;
        feet[1] -= self.character.capsule_center_height(self.state.stance);
        feet
    }
}
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ActorError {
    #[error("actor target is missing or stale")]
    Missing,
    #[error("invalid actor request: {0}")]
    Invalid(String),
    #[error("actor is not active in the synchronized physics world")]
    Inactive,
}
#[derive(Default)]
pub(super) struct ActorRuntime {
    drives: HashMap<Entity, ActorDrive>,
    statuses: HashMap<Entity, ActorStatus>,
    stats: ActorStats,
}
pub(super) struct PreparedActor {
    pub frame: ActorMotorFrame,
    collider: ColliderHandle,
    body: RigidBodyHandle,
    original_shape: SharedShape,
    original_pose: Pose,
    start: Pose,
    target: Pose,
}
pub(super) fn controller(config: CharacterConfig) -> KinematicCharacterController {
    KinematicCharacterController {
        autostep: (config.step_height > 0.).then_some(CharacterAutostep {
            max_height: CharacterLength::Absolute(config.step_height),
            min_width: CharacterLength::Absolute(config.step_min_width),
            include_dynamic_bodies: false,
        }),
        max_slope_climb_angle: config.max_climb_angle_degrees.to_radians(),
        min_slope_slide_angle: config.min_slide_angle_degrees.to_radians(),
        snap_to_ground: (config.snap_distance > 0.)
            .then_some(CharacterLength::Absolute(config.snap_distance)),
        ..Default::default()
    }
}
/// Keep the stair-descent cast for travel. Repeating it under a stationary
/// capsule can move the capsule into a broad flat floor on successive ticks.
pub(super) fn prepare_capsule_step(
    mut motor: KinematicCharacterController,
    query: &QueryPipeline<'_>,
    capsule: &Capsule,
    position: Vector,
    mut desired: Vector,
    grounded: bool,
) -> (KinematicCharacterController, Vector) {
    if desired.x == 0. && desired.z == 0. {
        motor.snap_to_ground = None;
    } else if grounded && desired.y < 0. {
        // On a level static floor, a diagonal gravity sweep can lose forward
        // travel to the contact skin. Check support at the requested endpoint
        // so ramps, platform motion and walking off an edge keep normal gravity.
        let height = capsule.half_height() + capsule.radius;
        let skin = match motor.offset {
            CharacterLength::Absolute(metres) => metres,
            CharacterLength::Relative(fraction) => 2. * height * fraction,
        };
        let origin = position + Vector::new(desired.x, 0., desired.z);
        let ray = Ray::new(origin, -Vector::Y);
        if let Some((collider, hit)) =
            query.cast_ray_and_get_normal(&ray, height + skin + 0.001, true)
            && hit.normal.y >= 0.99999
            && (hit.time_of_impact - height).abs() <= skin + 0.001
            && query.colliders[collider]
                .parent()
                .is_none_or(|body| query.bodies[body].is_fixed())
        {
            // The destination is already supported within the controller skin.
            // A second downward shape cast can put a walking capsule inside a
            // broad floor face, leaving its feet below the navigation surface.
            motor.snap_to_ground = None;
            desired.y = 0.;
        }
    }
    (motor, desired)
}

impl PhysicsWorld {
    /// Fails for stale authored/native pose or capsule state. Call after sync;
    /// a newly queued kinematic teleport can remain unavailable until committed.
    pub fn actor_snapshot(
        &self,
        scene: &Scene,
        target: &EntityRef,
    ) -> Result<ActorSnapshot, ActorError> {
        let e = target.resolved(scene).ok_or(ActorError::Missing)?;
        let definition = scene.actor(e).ok_or(ActorError::Inactive)?;
        let motor = scene.actor_motor(e).ok_or(ActorError::Inactive)?;
        definition
            .validate_target(scene, e, motor)
            .map_err(ActorError::Invalid)?;
        if self.actor_status(scene, target) != Some(ActorStatus::Active) {
            return Err(ActorError::Inactive);
        }
        let entry = self.dynamics.entries.get(&e).ok_or(ActorError::Inactive)?;
        let body = &self.bodies[entry.handle];
        let h = self.entity_colliders.get(&e).ok_or(ActorError::Inactive)?;
        let expected = motor.stance.capsule(definition.character);
        if !self.colliders[*h].shape().as_capsule().is_some_and(|c| {
            c.radius == expected.radius
                && c.segment.a == expected.segment.a
                && c.segment.b == expected.segment.b
        }) {
            return Err(ActorError::Inactive);
        }
        let position = body.position().translation.to_array();
        let matrix = scene.world_matrix(e).ok_or(ActorError::Missing)?;
        // Hierarchy publication can recompose a parented pose with float error.
        // Return the native position, rejecting authored displacement beyond the
        // same sub-millimetre tolerance rather than substituting a scene pose.
        if position
            .iter()
            .zip(&matrix[3][..3])
            .any(|(a, b)| (a - b).abs() > 0.0001)
        {
            return Err(ActorError::Inactive);
        }
        let state = CharacterState {
            position,
            stance: motor.stance,
            vertical_velocity: motor.vertical_velocity,
            grounded: motor.grounded,
        };
        state
            .validate(definition.character)
            .map_err(|e| ActorError::Invalid(e.to_string()))?;
        Ok(ActorSnapshot {
            character: definition.character,
            state,
        })
    }
    pub fn commit_actor_drive(
        &mut self,
        scene: &mut Scene,
        target: &EntityRef,
        drive: ActorDrive,
    ) -> Result<PhysicsSyncReport, ActorError> {
        drive.validate()?;
        let changes = scene.take_physics_changes();
        let report = self.sync(scene, changes);
        self.drive_actor(scene, target, drive)?;
        Ok(report)
    }
    /// One fixed step only. A newer request for the same actor replaces its prior
    /// unconsumed request; held intent must be supplied again by the game.
    pub fn drive_actor(
        &mut self,
        scene: &Scene,
        target: &EntityRef,
        drive: ActorDrive,
    ) -> Result<(), ActorError> {
        drive.validate()?;
        let e = target.resolved(scene).ok_or(ActorError::Missing)?;
        let definition = scene.actor(e).ok_or(ActorError::Inactive)?;
        definition
            .validate_target(scene, e, scene.actor_motor(e).unwrap_or_default())
            .map_err(ActorError::Invalid)?;
        if self.actors.statuses.get(&e) != Some(&ActorStatus::Active) {
            return Err(ActorError::Inactive);
        }
        self.actors.drives.insert(e, drive);
        Ok(())
    }
    pub fn actor_status(&self, scene: &Scene, target: &EntityRef) -> Option<ActorStatus> {
        target
            .resolved(scene)
            .and_then(|e| self.actors.statuses.get(&e))
            .cloned()
    }
    /// Override horizontal travel for this tick, keeping the jump and stance
    /// requested by the player, navigation or game. The ordinary motor resolves collisions.
    pub fn set_actor_horizontal_velocity(
        &mut self,
        scene: &Scene,
        target: &EntityRef,
        velocity: [f32; 3],
    ) -> Result<(), ActorError> {
        let entity = target.resolved(scene).ok_or(ActorError::Missing)?;
        let previous = self.actors.drives.get(&entity).copied().unwrap_or_default();
        self.drive_actor(
            scene,
            target,
            ActorDrive {
                horizontal_velocity: velocity,
                ..previous
            },
        )
    }
    pub fn actor_stats(&self) -> ActorStats {
        let mut stats = self.actors.stats;
        stats.active = self
            .actors
            .statuses
            .values()
            .filter(|s| **s == ActorStatus::Active)
            .count();
        stats.suspended = self.actors.statuses.len() - stats.active;
        stats
    }
    pub(super) fn sync_actors(&mut self, scene: &Scene) {
        let old = std::mem::take(&mut self.actors.statuses);
        for (e, definition) in scene.actor_definitions() {
            let result = definition
                .validate_target(scene, e, scene.actor_motor(e).unwrap_or_default())
                .and_then(|()| {
                    if self
                        .dynamics
                        .entries
                        .get(&e)
                        .is_some_and(|b| b.definition.kind == BodyKind::KinematicPosition)
                        && self.entity_colliders.contains_key(&e)
                    {
                        Ok(())
                    } else {
                        Err("actor native body/capsule is unavailable".into())
                    }
                });
            let status = match result {
                Ok(()) => ActorStatus::Active,
                Err(reason) => ActorStatus::Suspended { reason },
            };
            if let Some(&h) = self.entity_colliders.get(&e) {
                let c = &mut self.colliders[h];
                c.set_active_collision_types(if status == ActorStatus::Active || c.is_sensor() {
                    ActiveCollisionTypes::all()
                } else {
                    ActiveCollisionTypes::default()
                });
            }
            self.actors.statuses.insert(e, status);
        }
        for e in old.keys().filter(|e| !self.actors.statuses.contains_key(e)) {
            if let Some(&h) = self.entity_colliders.get(e) {
                let c = &mut self.colliders[h];
                c.set_active_collision_types(if c.is_sensor() {
                    ActiveCollisionTypes::all()
                } else {
                    ActiveCollisionTypes::default()
                });
            }
        }
        self.actors
            .drives
            .retain(|e, _| self.actors.statuses.get(e) == Some(&ActorStatus::Active));
    }
    pub(super) fn actor_filter(
        &self,
        scene: &Scene,
        e: Entity,
        body: RigidBodyHandle,
    ) -> QueryFilter<'static> {
        QueryFilter::default()
            .exclude_sensors()
            .exclude_rigid_body(body)
            .groups(queries::groups(
                scene.collision_profile(e).unwrap_or_default().layers,
            ))
    }
    fn actor_query_pose(&mut self, h: ColliderHandle, pose: Pose) {
        self.colliders[h].set_position(pose);
        self.broad_phase.set_aabb(
            &IntegrationParameters::default(),
            h,
            self.colliders[h].compute_aabb(),
        );
        self.broad_phase.update(
            &IntegrationParameters::default(),
            &self.colliders,
            &self.bodies,
            &[h],
            &[],
            &mut Vec::new(),
        );
    }
    #[cfg_attr(
        feature = "profiling",
        tracing::instrument(level = "trace", target = "ube::frame", name = "motors", skip_all)
    )]
    pub(super) fn prepare_actors(
        &mut self,
        scene: &mut Scene,
        elapsed: Duration,
    ) -> Vec<PreparedActor> {
        self.actors.stats = Default::default();
        let drives = std::mem::take(&mut self.actors.drives);
        let mut entities = self
            .actors
            .statuses
            .iter()
            .filter_map(|(&e, s)| (*s == ActorStatus::Active).then_some(e))
            .collect::<Vec<_>>();
        entities.sort_by_key(|e| scene.persistent_id(*e));
        // Authored poses are already committed intent. Synchronize every actor
        // start before reserving destinations, rather than letting an old native
        // kinematic pose overwrite a game/editor translation or yaw change.
        for &e in &entities {
            let (_, q, t) =
                Mat4::from_cols_array_2d(&scene.world_matrix(e).expect("active actor pose"))
                    .to_scale_rotation_translation();
            let pose = Pose::from_parts(
                Vector::from(t.to_array()),
                UnitQuaternion::from_quaternion(Quaternion::new(q.w, q.x, q.y, q.z)).into(),
            );
            let body = self.dynamics.entries[&e].handle;
            if *self.bodies[body].position() != pose {
                self.bodies[body].set_position(pose, false);
                self.bodies[body].set_next_kinematic_position(pose);
                self.actor_query_pose(self.entity_colliders[&e], pose);
            }
        }
        let mut prepared = Vec::with_capacity(entities.len());
        let mut pushes = Vec::new();
        let dt = elapsed.as_secs_f32();
        for e in entities {
            let definition = *scene.actor(e).expect("active actor");
            let config = definition.character;
            let mut state = scene.actor_motor(e).expect("active motor");
            let original_stance = state.stance;
            let drive = drives.get(&e).copied().unwrap_or_default();
            let body = self.dynamics.entries[&e].handle;
            let collider = self.entity_colliders[&e];
            let original_pose = *self.bodies[body].position();
            let mut start = original_pose;
            let original_shape = self.colliders[collider].shared_shape().clone();
            if let Some(stance) = drive.stance.filter(|s| *s != state.stance) {
                let center = start.translation
                    + Vector::Y
                        * (stance.center_height(config) - state.stance.center_height(config));
                let shape = stance.capsule(config);
                let filter = self.actor_filter(scene, e, body);
                let query = self.broad_phase.as_query_pipeline(
                    self.narrow_phase.query_dispatcher(),
                    &self.bodies,
                    &self.colliders,
                    filter,
                );
                if query
                    .intersect_shape(Pose::from_translation(center + Vector::Y * 0.02), &shape)
                    .next()
                    .is_none()
                {
                    start.translation = center;
                    state.stance = stance;
                    state.vertical_velocity = state.vertical_velocity.min(0.);
                } else {
                    self.actors.stats.blocked_stances += 1;
                }
            }
            if drive.jump
                && state.grounded
                && state.stance == PlayerStance::Standing
                && config.jump_speed > 0.
            {
                state.vertical_velocity = config.jump_speed;
                state.grounded = false;
            }
            if state.grounded && state.vertical_velocity < 0. {
                state.vertical_velocity = 0.;
            }
            state.vertical_velocity =
                (state.vertical_velocity + config.gravity * dt).max(-config.max_fall_speed);
            let desired = Vector::new(
                drive.horizontal_velocity[0] * dt,
                state.vertical_velocity * dt,
                drive.horizontal_velocity[2] * dt,
            );
            let shape = state.stance.capsule(config);
            let motor = controller(config);
            let mut collisions = Vec::new();
            let filter = self.actor_filter(scene, e, body);
            let query = self.broad_phase.as_query_pipeline(
                self.narrow_phase.query_dispatcher(),
                &self.bodies,
                &self.colliders,
                filter,
            );
            let (motor, desired) = prepare_capsule_step(
                motor,
                &query,
                &shape,
                start.translation,
                desired,
                state.grounded,
            );
            let movement = motor.move_shape(dt, &query, &shape, &start, desired, |collision| {
                collisions.push(collision)
            });
            let mut target = start;
            target.translation += movement.translation;
            if !target.translation.is_finite()
                || target.translation.abs().max_element() > MAX_COORDINATE
            {
                self.actors.stats.blocked_world_bounds += 1;
                self.bodies[body].set_next_kinematic_position(original_pose);
                continue;
            }
            let ascending = state.vertical_velocity > 0.;
            if ascending && movement.translation.y < desired.y - 0.0001 {
                state.vertical_velocity = 0.;
            }
            state.grounded = movement.grounded && !ascending;
            if state.grounded {
                state.vertical_velocity = 0.;
            }
            // Reserve the destination only in the private controller query phase.
            // Restore native start poses before the shared solver consumes them.
            if state.stance != original_stance {
                self.colliders[collider].set_shape(SharedShape::new(shape));
            }
            self.actor_query_pose(collider, target);
            let mut remaining = definition.push_impulse_limit;
            let mut pushed = HashSet::new();
            for collision in collisions {
                if remaining <= 0. {
                    break;
                }
                let Some(c) = self.colliders.get(collision.handle) else {
                    continue;
                };
                let Some(h) = c.parent() else {
                    continue;
                };
                let b = &self.bodies[h];
                if !b.is_dynamic() || !pushed.insert(h) {
                    continue;
                }
                let m = b.mass();
                if !m.is_finite() || m <= 0. {
                    continue;
                }
                let direction = -collision.hit.normal1;
                let speed = (desired / dt - b.linvel()).dot(direction).max(0.);
                let magnitude =
                    (definition.mass * m / (definition.mass + m) * speed).min(remaining);
                if magnitude > 0.
                    && let Ok(raw) = u64::try_from(c.user_data)
                    && let Ok(id) = engine_scene::PersistentId::new(raw)
                {
                    pushes.push((EntityRef::new(id), direction * magnitude));
                    remaining -= magnitude;
                }
            }
            prepared.push(PreparedActor {
                frame: ActorMotorFrame { entity: e, state },
                collider,
                body,
                original_shape,
                original_pose,
                start,
                target,
            });
        }
        for p in &prepared {
            self.bodies[p.body].set_position(p.start, false);
            self.bodies[p.body].set_next_kinematic_position(p.target);
            self.actor_query_pose(p.collider, p.start);
        }
        for (target, vector) in pushes {
            match self.apply_body_command(
                scene,
                &target,
                BodyCommand::Impulse {
                    vector: vector.to_array(),
                    point: None,
                },
            ) {
                Ok(_) => self.actors.stats.applied_pushes += 1,
                Err(_) => self.actors.stats.rejected_pushes += 1,
            }
        }
        prepared
    }
    pub(super) fn finish_actors(&mut self, prepared: &[PreparedActor], published: bool) {
        if published {
            self.actors.stats.advanced = prepared.len();
        } else {
            self.actors.stats.rejected_publications = prepared.len();
            for p in prepared {
                self.colliders[p.collider].set_shape(p.original_shape.clone());
                self.bodies[p.body].set_position(p.original_pose, false);
                self.bodies[p.body].set_next_kinematic_position(p.original_pose);
            }
        }
    }
}
#[cfg(test)]
mod tests;
