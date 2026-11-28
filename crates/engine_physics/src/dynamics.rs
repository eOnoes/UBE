//! Scene-owned body intent; Rapier handles and solver ownership remain private.
use super::*;
use engine_scene::{BodyKind, BodyMass, BodyMotion, CollisionProfile, RigidBody as BodyDefinition};
mod commands;
mod joints;
pub use commands::{BodyCommand, BodyCommandError};
pub use joints::{JointStats, JointStatus};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DynamicsStepReport {
    pub advanced: usize,
    pub rejected: usize,
    pub depenetrated: bool,
}
#[derive(Debug, thiserror::Error)]
pub enum DynamicsError {
    #[error(transparent)]
    Actor(#[from] ActorError),
    #[error(transparent)]
    Events(#[from] PhysicsEventError),
    #[error("dynamics step must be positive and at most 100 ms")]
    Step,
}
pub(super) struct BodyEntry {
    pub(super) handle: RigidBodyHandle,
    pub(super) definition: BodyDefinition,
    collider: engine_scene::ColliderShape,
    geometry_id: usize,
    profile: CollisionProfile,
    motion: BodyMotion,
    world: [[f32; 4]; 4],
    scale: glam::Vec3,
    rejected: bool,
}
#[derive(Default)]
pub(super) struct Dynamics {
    pipeline: PhysicsPipeline,
    // Query-tree updates must not consume/drop the solver's pair-change history.
    broad_phase: BroadPhaseBvh,
    impulses: ImpulseJointSet,
    multibodies: MultibodyJointSet,
    ccd: CCDSolver,
    pub(super) entries: HashMap<Entity, BodyEntry>,
    moving: HashSet<Entity>,
    joints: joints::JointRuntime,
}
impl PhysicsWorld {
    pub fn dynamic_body_count(&self) -> usize {
        self.dynamics
            .entries
            .values()
            .filter(|entry| entry.definition.kind == BodyKind::Dynamic)
            .count()
    }
    pub fn moving_body_count(&self) -> usize {
        self.dynamics.moving.len()
    }
    pub(super) fn remove_body(&mut self, entity: Entity) {
        if let Some(entry) = self.dynamics.entries.remove(&entity) {
            self.dynamics.moving.remove(&entity);
            if let Some(&collider) = self.entity_colliders.get(&entity) {
                self.colliders.set_parent(collider, None, &mut self.bodies);
            }
            self.bodies.remove(
                entry.handle,
                &mut self.islands,
                &mut self.colliders,
                &mut self.dynamics.impulses,
                &mut self.dynamics.multibodies,
                &mut self.soft_bodies,
                false,
            );
            if self.dynamics.entries.is_empty() {
                self.dynamics = Default::default();
                self.narrow_phase = NarrowPhase::new();
            }
        }
    }
    pub(super) fn sync_body(
        &mut self,
        scene: &Scene,
        entity: Entity,
        collider: Option<ColliderShape>,
        modified: &mut Vec<ColliderHandle>,
        report: &mut PhysicsSyncReport,
    ) {
        let Some(definition) = scene.rigid_body(entity) else {
            return;
        };
        let Some(collider) = collider else {
            report.invalid += 1;
            return;
        };
        let Some(world) = scene.world_matrix(entity) else {
            report.invalid += 1;
            return;
        };
        let motion = scene.body_motion(entity).unwrap_or_default();
        let geometry_id = match &collider {
            ColliderShape::CookedMesh { source } => source.resolved_identity(),
            _ => 0,
        };
        let profile = scene.collision_profile(entity).unwrap_or_default();
        if self.dynamics.entries.get(&entity).is_some_and(|e| {
            e.definition == definition
                && e.collider == collider
                && e.geometry_id == geometry_id
                && e.profile == profile
                && e.motion == motion
                && e.world == world
        }) {
            return;
        }
        let Some((pose, shape)) = geometry_pose(scene, entity, &collider) else {
            report.invalid += 1;
            return;
        };
        let scale = Mat4::from_cols_array_2d(&world)
            .to_scale_rotation_translation()
            .0;
        let existing = self.dynamics.entries.get(&entity);
        let kind = match definition.kind {
            BodyKind::Dynamic => RigidBodyType::Dynamic,
            BodyKind::KinematicPosition => RigidBodyType::KinematicPositionBased,
            BodyKind::Static => RigidBodyType::Fixed,
        };
        let handle = if let Some(entry) = existing {
            let body = &mut self.bodies[entry.handle];
            if entry.definition.kind != definition.kind {
                body.reset_forces(false);
                body.reset_torques(false);
            }
            body.set_body_type(kind, true);
            body.set_linear_damping(definition.linear_damping);
            body.set_angular_damping(definition.angular_damping);
            body.set_gravity_scale(definition.gravity_scale, false);
            body.enable_ccd(definition.ccd);
            if definition.kind == BodyKind::KinematicPosition {
                body.set_next_kinematic_position(pose);
            } else if entry.world != world {
                body.set_position(pose, true);
            }
            if entry.motion != motion || entry.definition.kind != definition.kind {
                body.set_linvel(Vector::from(motion.linear_velocity), false);
                body.set_angvel(Vector::from(motion.angular_velocity), false);
                if motion.sleeping {
                    body.sleep();
                } else {
                    body.wake_up(true);
                }
            }
            entry.handle
        } else {
            self.bodies.insert(
                RigidBodyBuilder::new(kind)
                    .pose(pose)
                    .linvel(Vector::from(motion.linear_velocity))
                    .angvel(Vector::from(motion.angular_velocity))
                    .linear_damping(definition.linear_damping)
                    .angular_damping(definition.angular_damping)
                    .gravity_scale(definition.gravity_scale)
                    .ccd_enabled(definition.ccd)
                    .sleeping(motion.sleeping),
            )
        };
        let collision = if let Some(&collision) = self.entity_colliders.get(&entity) {
            self.colliders
                .set_parent(collision, Some(handle), &mut self.bodies);
            let c = &mut self.colliders[collision];
            c.set_shape(shape);
            c.set_position_wrt_parent(Pose::IDENTITY);
            c.set_collision_groups(queries::groups(profile.layers));
            c.set_sensor(profile.sensor);
            c.set_active_collision_types(if profile.sensor {
                ActiveCollisionTypes::all()
            } else {
                ActiveCollisionTypes::default()
            });
            c.set_friction(definition.friction);
            c.set_restitution(definition.restitution);
            match definition.mass {
                BodyMass::Mass(v) => c.set_mass(v),
                BodyMass::Density(v) => c.set_density(v),
            }
            report.updated += 1;
            collision
        } else {
            let c = ColliderBuilder::new(shape)
                .collision_groups(queries::groups(profile.layers))
                .sensor(profile.sensor)
                .active_collision_types(if profile.sensor {
                    ActiveCollisionTypes::all()
                } else {
                    ActiveCollisionTypes::default()
                })
                .friction(definition.friction)
                .restitution(definition.restitution)
                .user_data(scene.persistent_id(entity).map_or(0, |id| id.get() as u128));
            let c = match definition.mass {
                BodyMass::Mass(v) => c.mass(v),
                BodyMass::Density(v) => c.density(v),
            };
            let collision = self
                .colliders
                .insert_with_parent(c, handle, &mut self.bodies);
            self.entity_colliders.insert(entity, collision);
            report.inserted += 1;
            collision
        };
        self.bodies
            .propagate_modified_body_positions_to_colliders(&mut self.colliders);
        modified.push(collision);
        if definition.kind == BodyKind::Static {
            self.dynamics.moving.remove(&entity);
        } else {
            self.dynamics.moving.insert(entity);
        }
        self.dynamics.entries.insert(
            entity,
            BodyEntry {
                handle,
                definition,
                collider,
                geometry_id,
                profile,
                motion,
                world,
                scale,
                rejected: false,
            },
        );
    }
    /// Runs one real fixed-step solver, publishes pose/motion through Scene's
    /// guarded setters and updates the collision snapshot. Saved motion contains
    /// stable intent, never solver handles or contact warm-start caches.
    #[cfg_attr(
        feature = "profiling",
        tracing::instrument(level = "trace", target = "ube::frame", name = "physics", skip_all)
    )]
    pub fn step_dynamics(
        &mut self,
        scene: &mut Scene,
        elapsed: Duration,
    ) -> Result<DynamicsStepReport, DynamicsError> {
        if elapsed.is_zero() || elapsed > Duration::from_millis(100) {
            return Err(DynamicsError::Step);
        }
        let changes = scene.take_physics_changes();
        self.sync(scene, changes);
        self.refresh_player_actor(scene)?;
        let actors = self.prepare_actors(scene, elapsed);
        let params = IntegrationParameters {
            dt: elapsed.as_secs_f32(),
            ..Default::default()
        };
        self.dynamics.pipeline.step(
            Vector::Y * self.config.gravity,
            &params,
            &mut self.islands,
            &mut self.dynamics.broad_phase,
            &mut self.narrow_phase,
            &mut self.bodies,
            &mut self.colliders,
            &mut self.dynamics.impulses,
            &mut self.dynamics.multibodies,
            &mut self.soft_bodies,
            &mut self.dynamics.ccd,
            &(),
            &(),
        );
        // Public force/torque commands last for this solver step, never for an
        // unsaved backend lifetime. Sustained forces are game-owned intent.
        for entity in &self.dynamics.moving {
            let body = &mut self.bodies[self.dynamics.entries[entity].handle];
            body.reset_forces(false);
            body.reset_torques(false);
        }
        let mut entities = self.dynamics.moving.iter().copied().collect::<Vec<_>>();
        entities.sort_by_key(|e| (scene.hierarchy_depth(*e), scene.persistent_id(*e)));
        let mut report = DynamicsStepReport::default();
        let mut restored = Vec::new();
        let mut frames = Vec::with_capacity(entities.len());
        for entity in &entities {
            let entry = self.dynamics.entries.get(entity).expect("owned body");
            let body = &self.bodies[entry.handle];
            let position = body.position();
            let r: rapier3d::na::UnitQuaternion<f32> = position.rotation.into();
            let q = r.quaternion();
            let world = Mat4::from_scale_rotation_translation(
                entry.scale,
                glam::Quat::from_xyzw(q.i, q.j, q.k, q.w),
                glam::Vec3::from(position.translation.to_array()),
            );
            let motion = BodyMotion {
                linear_velocity: body.linvel().to_array(),
                angular_velocity: body.angvel().to_array(),
                sleeping: entry.definition.kind == BodyKind::Dynamic && body.is_sleeping(),
            };
            frames.push(engine_scene::BodyFrame {
                entity: *entity,
                world: world.to_cols_array_2d(),
                motion,
            });
        }
        let actor_frames = actors.iter().map(|a| a.frame).collect::<Vec<_>>();
        let result = scene.try_publish_body_actor_frames(&frames, &actor_frames);
        for frame in &frames {
            let entity = &frame.entity;
            let entry = self.dynamics.entries.get_mut(entity).expect("owned body");
            if result.is_ok() {
                report.advanced += 1;
                entry.motion = frame.motion;
                entry.rejected = false;
            } else {
                // Scene publication is atomic across the entire moving hierarchy.
                // Restore published body poses/motion; solver contact caches are not rewound.
                let old = Mat4::from_cols_array_2d(&entry.world);
                let (_, q, t) = old.to_scale_rotation_translation();
                let body = &mut self.bodies[entry.handle];
                body.set_position(
                    Pose::from_parts(
                        Vector::from(t.to_array()),
                        UnitQuaternion::from_quaternion(Quaternion::new(q.w, q.x, q.y, q.z)).into(),
                    ),
                    false,
                );
                body.set_linvel(Vector::from(entry.motion.linear_velocity), false);
                body.set_angvel(Vector::from(entry.motion.angular_velocity), false);
                if entry.motion.sleeping {
                    body.sleep();
                }
                if !entry.rejected {
                    tracing::warn!(
                        ?entity, reason=%result.as_ref().expect_err("rejected publication"),
                        "body publication rejected; last published pose and motion retained"
                    );
                }
                entry.rejected = true;
                report.rejected += 1;
                if let Some(&c) = self.entity_colliders.get(entity) {
                    restored.push(c);
                }
            }
        }
        self.finish_actors(&actors, result.is_ok());
        self.bodies
            .propagate_modified_body_positions_to_colliders(&mut self.colliders);
        restored.extend(
            entities
                .iter()
                .filter_map(|e| self.entity_colliders.get(e).copied()),
        );
        // The solver clears ColliderChanges at step completion. Publish exact
        // current bounds explicitly instead of relying on those cleared flags.
        for &handle in &restored {
            if let Some(collider) = self.colliders.get(handle) {
                self.broad_phase
                    .set_aabb(&params, handle, collider.compute_aabb());
            }
        }
        self.broad_phase.update(
            &params,
            &self.colliders,
            &self.bodies,
            &restored,
            &[],
            &mut Vec::new(),
        );
        for entity in entities {
            if let Some(world) = scene.world_matrix(entity) {
                self.dynamics
                    .entries
                    .get_mut(&entity)
                    .expect("owned body")
                    .world = world;
            }
        }
        let changes = scene.take_physics_changes();
        let sync = self.sync(scene, changes);
        report.depenetrated = sync.depenetrated | self.resolve_overlap();
        self.collect_events(elapsed)?;
        Ok(report)
    }
}

#[cfg(test)]
mod tests;
