//! Stable scene-owned constraints; only the backend owns native joint handles.
use super::*;
use engine_scene::{EntityRef, JointDefinition, JointFrame, JointKind};
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JointStatus {
    Active,
    Suspended { reason: String },
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct JointStats {
    pub active: usize,
    pub suspended: usize,
}
struct Cached {
    owner: EntityRef,
    definition: JointDefinition,
    body_a: RigidBodyHandle,
    body_b: RigidBodyHandle,
    adjustment_a: Option<[u32; 4]>,
    adjustment_b: Option<[u32; 4]>,
    handle: ImpulseJointHandle,
}
#[derive(Default)]
pub(super) struct JointRuntime {
    active: HashMap<Entity, Cached>,
    statuses: HashMap<Entity, JointStatus>,
}
fn frame(
    scene: &Scene,
    entity: Entity,
    entry: &BodyEntry,
    value: JointFrame,
) -> (Pose, Option<[u32; 4]>) {
    let mut rotation = glam::Quat::from_array(value.rotation).normalize();
    let mut anchor = glam::Vec3::from(value.anchor);
    let adjustment = if entry.definition.kind == BodyKind::Static
        && matches!(
            scene.collider_shape(entity),
            Some(engine_scene::ColliderShape::CookedMesh { .. })
        ) {
        // Static cooked shapes bake their linear map into geometry. Keep the
        // public frame aligned to scene-body orientation, independent of that
        // backend representation. Dynamic/primitive bodies use it directly.
        let (_, world_rotation, _) = Mat4::from_cols_array_2d(&scene.world_matrix(entity).unwrap())
            .to_scale_rotation_translation();
        let q = world_rotation.normalize();
        anchor = q * anchor;
        rotation = q * rotation;
        Some(q.to_array().map(f32::to_bits))
    } else {
        None
    };
    (
        Pose::from_parts(
            Vector::from(anchor.to_array()),
            UnitQuaternion::from_quaternion(Quaternion::new(
                rotation.w, rotation.x, rotation.y, rotation.z,
            ))
            .into(),
        ),
        adjustment,
    )
}
fn native(definition: &JointDefinition, a: Pose, b: Pose) -> GenericJoint {
    let locked = match definition.kind {
        JointKind::Fixed => JointAxesMask::LOCKED_FIXED_AXES,
        JointKind::Hinge { .. } => JointAxesMask::LOCKED_REVOLUTE_AXES,
    };
    let mut builder = GenericJointBuilder::new(locked)
        .local_frame1(a)
        .local_frame2(b)
        .contacts_enabled(definition.contacts_enabled);
    if let JointKind::Hinge { limits, motor } = definition.kind {
        if let Some(limits) = limits {
            builder = builder.limits(JointAxis::AngX, limits);
        }
        if let Some(motor) = motor {
            builder = builder
                .motor_model(JointAxis::AngX, MotorModel::ForceBased)
                .set_motor(
                    JointAxis::AngX,
                    motor.target_angle,
                    motor.target_velocity,
                    motor.stiffness,
                    motor.damping,
                )
                .motor_max_force(JointAxis::AngX, motor.max_torque);
        }
    }
    builder.build()
}
impl JointRuntime {
    fn sync(
        &mut self,
        scene: &Scene,
        entries: &HashMap<Entity, BodyEntry>,
        joints: &mut ImpulseJointSet,
    ) {
        let mut desired = scene.joint_definitions().collect::<Vec<_>>();
        desired.sort_by_key(|(owner, _)| scene.persistent_id(*owner));
        let owners = desired
            .iter()
            .map(|(owner, _)| *owner)
            .collect::<HashSet<_>>();
        let mut removed = self
            .active
            .iter()
            .filter(|(owner, _)| !owners.contains(owner))
            .map(|(owner, cached)| (*owner, cached.owner.id()))
            .collect::<Vec<_>>();
        removed.sort_by_key(|(_, id)| *id);
        for (owner, _) in removed {
            let cached = self.active.remove(&owner).unwrap();
            joints.remove(cached.handle, true);
        }
        self.statuses.retain(|owner, _| owners.contains(owner));
        for (owner, definition) in desired {
            let prepared = (|| {
                definition.validate_targets(scene)?;
                let ea = definition.body_a.resolved(scene).unwrap();
                let eb = definition.body_b.resolved(scene).unwrap();
                let a = entries
                    .get(&ea)
                    .ok_or("first native joint body is unavailable")?;
                let b = entries
                    .get(&eb)
                    .ok_or("second native joint body is unavailable")?;
                if a.handle == b.handle {
                    return Err("joint native endpoints alias".into());
                }
                let (frame_a, adjustment_a) = frame(scene, ea, a, definition.frame_a);
                let (frame_b, adjustment_b) = frame(scene, eb, b, definition.frame_b);
                Ok((
                    a.handle,
                    b.handle,
                    frame_a,
                    frame_b,
                    adjustment_a,
                    adjustment_b,
                ))
            })();
            match prepared {
                Ok((a, b, fa, fb, adjustment_a, adjustment_b)) => {
                    let unchanged = self.active.get(&owner).is_some_and(|cached| {
                        cached.definition == *definition
                            && cached.body_a == a
                            && cached.body_b == b
                            && cached.adjustment_a == adjustment_a
                            && cached.adjustment_b == adjustment_b
                            && joints.get(cached.handle).is_some()
                    });
                    if !unchanged {
                        let prepared = native(definition, fa, fb);
                        if let Some(old) = self.active.remove(&owner) {
                            joints.remove(old.handle, true);
                        }
                        let handle = joints.insert(a, b, prepared, true);
                        self.active.insert(
                            owner,
                            Cached {
                                owner: scene.entity_ref(owner).unwrap(),
                                definition: definition.clone(),
                                body_a: a,
                                body_b: b,
                                adjustment_a,
                                adjustment_b,
                                handle,
                            },
                        );
                    }
                    self.statuses.insert(owner, JointStatus::Active);
                }
                Err(reason) => {
                    if let Some(old) = self.active.remove(&owner) {
                        joints.remove(old.handle, true);
                    }
                    let status = JointStatus::Suspended { reason };
                    if self.statuses.get(&owner) != Some(&status) {
                        tracing::warn!(
                            ?owner,
                            ?status,
                            "joint suspended; persistent intent retained"
                        );
                    }
                    self.statuses.insert(owner, status);
                }
            }
        }
    }
}
impl PhysicsWorld {
    pub(crate) fn sync_joints(&mut self, scene: &Scene) {
        self.dynamics
            .joints
            .sync(scene, &self.dynamics.entries, &mut self.dynamics.impulses);
    }
    pub fn joint_stats(&self) -> JointStats {
        JointStats {
            active: self.dynamics.impulses.len(),
            suspended: self
                .dynamics
                .joints
                .statuses
                .values()
                .filter(|s| matches!(s, JointStatus::Suspended { .. }))
                .count(),
        }
    }
    pub fn joint_status(&self, scene: &Scene, owner: &EntityRef) -> Option<JointStatus> {
        self.dynamics
            .joints
            .statuses
            .get(&owner.resolved(scene)?)
            .cloned()
    }
}
#[cfg(test)]
mod tests;
