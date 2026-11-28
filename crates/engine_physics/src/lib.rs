//! Physics-backed scene collision and first-person character movement.

mod actors;
#[cfg(test)]
mod affine_tests;
mod character_config;
mod character_state;
mod nav_geometry;
mod player_actor;
pub use actors::{ActorDrive, ActorError, ActorSnapshot, ActorStats, ActorStatus};
pub use nav_geometry::{
    NavCancelToken, NavGeometryError, NavGeometryFilter, NavGeometryKey, NavGeometryLimits,
    NavGeometrySnapshot, NavQueryWorld, NavSurface, NavWorkBudget, NavWorkStats,
};
mod dynamics;
mod events;
pub use events::{
    MAX_PHYSICS_EVENT_PAIRS, MAX_PHYSICS_EVENTS, PhysicsEvent, PhysicsEventConfig,
    PhysicsEventError, PhysicsEventKind, PhysicsEventState, PhysicsPair,
};
mod mesh_geometry;
pub use mesh_geometry::{
    MeshColliderError, MeshPreparationBudget, MeshPreparationStats, PreparedMeshCollider,
    PreparedMeshGeometry,
};
mod queries;
#[cfg(test)]
mod shape_tests;
pub use character_config::{CharacterConfig, CharacterConfigError, ValidatedCharacterConfig};
pub use character_state::{CharacterState, CharacterStateError};
pub use dynamics::{
    BodyCommand, BodyCommandError, DynamicsError, DynamicsStepReport, JointStats, JointStatus,
};
pub use queries::{
    MAX_QUERY_EXCLUSIONS, MAX_QUERY_HITS, PhysicsQueries, PhysicsQueryError, PhysicsQueryFilter,
    QueryHit, QueryPose, QueryShape, SensorSelection,
};

use std::collections::{HashMap, HashSet};
use std::time::Duration;

#[cfg(test)]
use engine_scene::MAX_SCALE;
use engine_scene::{BoxCollider, ColliderShape, Entity, MAX_COORDINATE, PhysicsChanges, Scene};
use glam::Mat4;
use rapier3d::control::{CharacterAutostep, CharacterLength, KinematicCharacterController};
use rapier3d::na::{Quaternion, UnitQuaternion};
use rapier3d::prelude::*;

pub use engine_scene::PlayerStance;

// Backend shape helpers stay private; the public posture/configuration types
// are shared with persistent scene actor descriptors.
trait StanceShape {
    fn capsule(self, config: CharacterConfig) -> Capsule;
    fn center_height(self, config: CharacterConfig) -> f32;
}
impl StanceShape for PlayerStance {
    fn capsule(self, config: CharacterConfig) -> Capsule {
        let half_height = match self {
            Self::Standing => config.standing_half_height,
            Self::Crouching => config.crouching_half_height,
            Self::Prone => config.prone_half_height,
        };
        Capsule::new_y(half_height, config.capsule_radius)
    }

    fn center_height(self, config: CharacterConfig) -> f32 {
        config.capsule_center_height(self)
    }
}

/// Result of a collision-aware character movement step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CharacterMovement {
    pub position: [f32; 3],
    pub grounded: bool,
}

/// Geometry changes applied without recreating the character. Counts exclude unchanged handles.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PhysicsSyncReport {
    pub inserted: usize,
    pub updated: usize,
    pub removed: usize,
    pub invalid: usize,
    pub depenetrated: bool,
    pub unresolved_overlap: bool,
}
impl PhysicsSyncReport {
    pub fn touched_colliders(self) -> usize {
        self.inserted + self.updated + self.removed
    }
}

/// Owns static scene collision geometry and a kinematic first-person character.
pub struct PhysicsWorld {
    bodies: RigidBodySet,
    colliders: ColliderSet,
    broad_phase: BroadPhaseBvh,
    narrow_phase: NarrowPhase,
    controller: KinematicCharacterController,
    character_shape: Capsule,
    stance: PlayerStance,
    position: Vector,
    vertical_velocity: f32,
    grounded: bool,
    entity_colliders: HashMap<Entity, ColliderHandle>,
    invalid_colliders: HashSet<Entity>,
    islands: IslandManager,
    soft_bodies: SoftBodySet,
    overlap_warned: bool,
    config: CharacterConfig,
    dynamics: dynamics::Dynamics,
    events: PhysicsEventState,
    actors: actors::ActorRuntime,
    player_actor: Option<engine_scene::EntityRef>,
}

impl PhysicsWorld {
    pub fn from_scene(scene: &Scene, capsule_center: [f32; 3]) -> Self {
        Self::with_settings(scene, capsule_center, ValidatedCharacterConfig::default())
    }

    pub fn try_with_character(
        scene: &Scene,
        capsule_center: [f32; 3],
        config: CharacterConfig,
    ) -> Result<Self, CharacterConfigError> {
        if capsule_center
            .iter()
            .any(|v| !v.is_finite() || v.abs() > MAX_COORDINATE)
        {
            return Err(CharacterConfigError {
                field: "capsule_center",
                reason: "coordinates must be finite and inside scene bounds",
            });
        }
        Ok(Self::with_settings(
            scene,
            capsule_center,
            config.try_into()?,
        ))
    }

    #[doc(hidden)]
    pub fn with_settings(
        scene: &Scene,
        capsule_center: [f32; 3],
        settings: ValidatedCharacterConfig,
    ) -> Self {
        Self::build(scene, capsule_center, PlayerStance::Standing, settings)
    }

    fn build(
        scene: &Scene,
        capsule_center: [f32; 3],
        stance: PlayerStance,
        settings: ValidatedCharacterConfig,
    ) -> Self {
        let config = settings.config();
        let mut world = Self {
            bodies: RigidBodySet::new(),
            colliders: ColliderSet::new(),
            broad_phase: BroadPhaseBvh::new(),
            narrow_phase: NarrowPhase::new(),
            entity_colliders: HashMap::new(),
            invalid_colliders: HashSet::new(),
            islands: IslandManager::new(),
            soft_bodies: SoftBodySet::new(),
            overlap_warned: false,
            controller: actors::controller(config),
            character_shape: stance.capsule(config),
            stance,
            position: Vector::from(capsule_center),
            vertical_velocity: 0.0,
            grounded: false,
            config,
            dynamics: Default::default(),
            events: Default::default(),
            actors: Default::default(),
            player_actor: None,
        };
        world.replace_scene_collision(scene);
        world
    }

    /// Applies only dirty geometry; actor state and queued camera/input state are retained.
    pub fn sync(&mut self, scene: &Scene, changes: PhysicsChanges) -> PhysicsSyncReport {
        self.sync_entities(scene, changes.entities())
    }

    /// Explicit scene lifecycle boundary: replace geometry, keep the current actor.
    pub fn replace_scene_collision(&mut self, scene: &Scene) -> PhysicsSyncReport {
        self.replace_collision_player(scene, None)
    }

    fn replace_collision_player(
        &mut self,
        scene: &Scene,
        player_actor: Option<engine_scene::EntityRef>,
    ) -> PhysicsSyncReport {
        self.player_actor = player_actor;
        self.actors = Default::default();
        self.events = Default::default();
        self.colliders = ColliderSet::new();
        self.bodies = RigidBodySet::new();
        self.dynamics = Default::default();
        self.islands = IslandManager::new();
        self.soft_bodies = SoftBodySet::new();
        self.broad_phase = BroadPhaseBvh::new();
        self.narrow_phase = NarrowPhase::new();
        self.entity_colliders.clear();
        self.invalid_colliders.clear();
        self.overlap_warned = false;
        self.sync_entities(scene, scene.entities())
    }

    fn sync_entities(
        &mut self,
        scene: &Scene,
        entities: impl IntoIterator<Item = Entity>,
    ) -> PhysicsSyncReport {
        let mut report = PhysicsSyncReport::default();
        let mut modified = Vec::new();
        let mut removed = Vec::new();
        for entity in entities {
            let definition = match scene.collider_shape(entity) {
                // Workers bind cooked shapes after startup. Until then, neither queries
                // nor bodies should use geometry left over from an earlier binding.
                Some(ColliderShape::CookedMesh { source }) if source.geometry().is_none() => None,
                collider if scene.rigid_body(entity).is_some() => {
                    self.sync_body(scene, entity, collider, &mut modified, &mut report);
                    continue;
                }
                collider => collider,
            };
            self.remove_body(entity);
            let shape = definition
                .as_ref()
                .and_then(|shape| geometry_pose(scene, entity, shape));
            if definition.is_some() && shape.is_none() {
                if self.invalid_colliders.insert(entity) {
                    tracing::warn!(
                        ?entity,
                        "derived collider transform is outside representable world bounds; skipped"
                    );
                }
                report.invalid += 1;
            } else {
                self.invalid_colliders.remove(&entity);
            }
            let profile = scene.collision_profile(entity).unwrap_or_default();
            let material = scene.rigid_body(entity).unwrap_or_default();
            let identity = scene.persistent_id(entity).map_or(0, |id| id.get() as u128);
            match (self.entity_colliders.get(&entity).copied(), shape) {
                (Some(handle), Some((pose, shape))) => {
                    if let Some(collider) = self.colliders.get_mut(handle) {
                        collider.set_shape(shape);
                        collider.set_position(pose);
                        collider.set_collision_groups(queries::groups(profile.layers));
                        collider.set_sensor(profile.sensor);
                        collider.set_active_collision_types(if profile.sensor {
                            ActiveCollisionTypes::all()
                        } else {
                            ActiveCollisionTypes::default()
                        });
                        collider.user_data = identity;
                        collider.set_friction(material.friction);
                        collider.set_restitution(material.restitution);
                        modified.push(handle);
                        report.updated += 1;
                    }
                }
                (None, Some((pose, shape))) => {
                    let handle = self.colliders.insert(
                        ColliderBuilder::new(shape)
                            .position(pose)
                            .friction(material.friction)
                            .restitution(material.restitution)
                            .collision_groups(queries::groups(profile.layers))
                            .sensor(profile.sensor)
                            .active_collision_types(if profile.sensor {
                                ActiveCollisionTypes::all()
                            } else {
                                ActiveCollisionTypes::default()
                            })
                            .user_data(identity),
                    );
                    self.entity_colliders.insert(entity, handle);
                    modified.push(handle);
                    report.inserted += 1;
                }
                (Some(handle), None) => {
                    self.colliders.remove(
                        handle,
                        &mut self.islands,
                        &mut self.bodies,
                        &mut self.soft_bodies,
                        false,
                    );
                    self.entity_colliders.remove(&entity);
                    removed.push(handle);
                    report.removed += 1;
                }
                (None, None) => {}
            }
        }
        self.sync_joints(scene);
        self.sync_actors(scene);
        let _ = self.refresh_player_actor(scene);
        if !modified.is_empty() || !removed.is_empty() {
            self.broad_phase.update(
                &IntegrationParameters::default(),
                &self.colliders,
                &self.bodies,
                &modified,
                &removed,
                &mut Vec::new(),
            );
            report.depenetrated = self.resolve_overlap();
            report.unresolved_overlap = self.overlap_warned;
        }
        report
    }

    fn penetrations(&self, position: Vector) -> Vec<(Vector, f32)> {
        let filter = self
            .player_actor
            .as_ref()
            .and_then(|target| {
                self.entity_colliders
                    .iter()
                    .find_map(|(entity, &collider)| {
                        (self.colliders[collider].user_data == u128::from(target.id().get()))
                            .then(|| {
                                self.dynamics
                                    .entries
                                    .get(entity)
                                    .map(|entry| (entry.handle, collider))
                            })
                            .flatten()
                    })
            })
            .map_or_else(queries::player_filter, |(body, collider)| {
                QueryFilter::default()
                    .exclude_sensors()
                    .exclude_rigid_body(body)
                    .groups(self.colliders[collider].collision_groups())
            });
        let queries = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            filter,
        );
        queries
            .intersect_shape(Pose::from_translation(position), &self.character_shape)
            .filter_map(|(_, collider)| {
                // The backend contact routine can report zero depth for exactly
                // coincident parallel capsules. Measure upright segment distance
                // directly so a saved actor cannot load inside another capsule.
                if let Some(capsule) = collider.shape().as_capsule() {
                    let a = collider.position().transform_point(capsule.segment.a);
                    let b = collider.position().transform_point(capsule.segment.b);
                    if (a.x - b.x).abs() < 0.00001 && (a.z - b.z).abs() < 0.00001 {
                        let low = a.y.min(b.y);
                        let high = a.y.max(b.y);
                        let mine_low = position.y
                            + self
                                .character_shape
                                .segment
                                .a
                                .y
                                .min(self.character_shape.segment.b.y);
                        let mine_high = position.y
                            + self
                                .character_shape
                                .segment
                                .a
                                .y
                                .max(self.character_shape.segment.b.y);
                        let gap = if mine_low > high {
                            mine_low - high
                        } else if mine_high < low {
                            mine_high - low
                        } else {
                            0.
                        };
                        let separation = Vector::new(position.x - a.x, gap, position.z - a.z);
                        let distance = separation.length();
                        let depth = capsule.radius + self.character_shape.radius - distance;
                        return (depth > 0.0001).then(|| {
                            let normal = if distance > 0.000001 {
                                separation / distance
                            } else {
                                Vector::X
                            };
                            (normal, depth)
                        });
                    }
                }
                let contact = rapier3d::parry::query::contact(
                    collider.position(),
                    collider.shape(),
                    &Pose::from_translation(position),
                    &self.character_shape,
                    0.0,
                )
                .ok()
                .flatten()?;
                (contact.dist < -0.0001 && contact.normal1.is_finite())
                    .then_some((contact.normal1, -contact.dist))
            })
            .collect()
    }

    fn resolve_overlap(&mut self) -> bool {
        if self.player_actor.is_some() {
            return false;
        }
        self.resolve_character_overlap()
    }

    fn resolve_character_overlap(&mut self) -> bool {
        let original = self.position;
        if self.penetrations(original).is_empty() {
            self.overlap_warned = false;
            return false;
        }
        for n in 1..=20 {
            let candidate = original + Vector::Y * (n as f32 * 0.025);
            if candidate.abs().max_element() <= MAX_COORDINATE
                && self.penetrations(candidate).is_empty()
            {
                self.position = candidate;
                self.overlap_warned = false;
                return true;
            }
        }
        let mut candidate = original;
        for _ in 0..8 {
            let contacts = self.penetrations(candidate);
            let Some((normal, depth)) = contacts.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))
            else {
                self.position = candidate;
                self.overlap_warned = false;
                return true;
            };
            candidate += normal * (depth + 0.002);
            if !candidate.is_finite()
                || (candidate - original).length() > 2.0
                || candidate.abs().max_element() > MAX_COORDINATE
            {
                break;
            }
        }
        if candidate.is_finite()
            && (candidate - original).length() <= 2.0
            && candidate.abs().max_element() <= MAX_COORDINATE
            && self.penetrations(candidate).is_empty()
        {
            self.position = candidate;
            self.overlap_warned = false;
            return true;
        }
        if !self.overlap_warned {
            tracing::warn!(position=?original,"character overlap unresolved after bounded depenetration; position retained");
        }
        self.overlap_warned = true;
        false
    }

    /// Resets the actor explicitly without discarding the static collision world.
    pub fn respawn(&mut self, position: [f32; 3]) -> bool {
        if self.player_actor.is_some() {
            return false;
        }
        if position
            .iter()
            .any(|v| !v.is_finite() || v.abs() > MAX_COORDINATE)
        {
            return false;
        }
        self.position = Vector::from(position);
        self.stance = PlayerStance::Standing;
        self.character_shape = self.stance.capsule(self.config);
        self.vertical_velocity = 0.0;
        self.grounded = false;
        self.overlap_warned = false;
        self.resolve_overlap();
        true
    }

    /// Changes capsule height while preserving foot position and rejecting occupied space.
    pub fn set_stance(&mut self, stance: PlayerStance) -> bool {
        if self.player_actor.is_some() {
            return false;
        }
        if self.stance == stance {
            return true;
        }
        let target = self.position
            + Vector::Y
                * (stance.center_height(self.config) - self.stance.center_height(self.config));
        let shape = stance.capsule(self.config);
        let queries = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            queries::player_filter(),
        );
        if queries
            .intersect_shape(Pose::from_translation(target + Vector::Y * 0.02), &shape)
            .next()
            .is_some()
        {
            return false;
        }
        self.character_shape = shape;
        self.stance = stance;
        self.position = target;
        self.vertical_velocity = self.vertical_velocity.min(0.0);
        true
    }

    /// Starts a standing jump. Returns false while airborne, crouching, or prone.
    pub fn jump(&mut self, speed: f32) -> bool {
        if self.player_actor.is_some() {
            return false;
        }
        if !self.grounded || self.stance != PlayerStance::Standing || speed <= 0.0 {
            return false;
        }
        self.vertical_velocity = speed;
        self.grounded = false;
        true
    }

    pub fn grounded(&self) -> bool {
        self.grounded
    }

    pub fn stance(&self) -> PlayerStance {
        self.stance
    }

    pub fn move_character(
        &mut self,
        horizontal_velocity: [f32; 3],
        elapsed: Duration,
    ) -> CharacterMovement {
        if self.player_actor.is_some() {
            return CharacterMovement {
                position: self.position(),
                grounded: self.grounded,
            };
        }
        let dt = elapsed.as_secs_f32();
        if self.grounded && self.vertical_velocity < 0.0 {
            self.vertical_velocity = 0.0;
        }
        self.vertical_velocity =
            (self.vertical_velocity + self.config.gravity * dt).max(-self.config.max_fall_speed);
        let desired = Vector::new(
            horizontal_velocity[0] * dt,
            self.vertical_velocity * dt,
            horizontal_velocity[2] * dt,
        );
        let queries = self.broad_phase.as_query_pipeline(
            self.narrow_phase.query_dispatcher(),
            &self.bodies,
            &self.colliders,
            queries::player_filter(),
        );
        let (motor, desired) = actors::prepare_capsule_step(
            self.controller,
            &queries,
            &self.character_shape,
            self.position,
            desired,
            self.grounded,
        );
        let movement = motor.move_shape(
            dt,
            &queries,
            &self.character_shape,
            &Pose::from_translation(self.position),
            desired,
            |_| {},
        );
        self.position += movement.translation;
        // Rapier predicts ground contact a short distance below the capsule.
        // Departing jumps can still be inside that prediction band. They must
        // retain upward velocity instead of being treated as a landing.
        let ascending = self.vertical_velocity > 0.0;
        if ascending && movement.translation.y < desired.y - 0.0001 {
            // An obstructed ascent (e.g. a ceiling) must not hang until the
            // unachieved ballistic arc expires.
            self.vertical_velocity = 0.0;
        }
        self.grounded = movement.grounded && !ascending;
        if self.grounded {
            self.vertical_velocity = 0.0;
        }
        CharacterMovement {
            position: self.position.into(),
            grounded: self.grounded,
        }
    }

    pub fn position(&self) -> [f32; 3] {
        self.position.into()
    }

    pub fn static_collider_count(&self) -> usize {
        self.entity_colliders
            .len()
            .saturating_sub(self.dynamics.entries.len())
    }
}

// Local-transform checks alone cannot prevent overflow/underflow after hierarchy
// composition. Reject unsafe derived shapes before calling Rapier constructors.
fn geometry_pose(
    scene: &Scene,
    entity: Entity,
    shape: &ColliderShape,
) -> Option<(Pose, SharedShape)> {
    if let ColliderShape::CookedMesh { source } = shape {
        let data = source
            .geometry()?
            .as_any()
            .downcast_ref::<PreparedMeshCollider>()?;
        let prepared = data
            .prepare(
                scene.world_matrix(entity)?,
                scene
                    .rigid_body(entity)
                    .map_or(engine_scene::BodyKind::Static, |b| b.kind),
            )
            .ok()?;
        return Some((prepared.pose, prepared.shape));
    }
    if let ColliderShape::Box { half_extents } = *shape {
        return collider_pose(scene, entity, BoxCollider::new(half_extents).ok()?);
    }
    let world = Mat4::from_cols_array_2d(&scene.world_matrix(entity)?);
    shape.validate_world_matrix(world.to_cols_array_2d()).ok()?;
    let (scale, rotation, translation) = world.to_scale_rotation_translation();
    if !scale.is_finite() || !rotation.is_finite() || !translation.is_finite() {
        return None;
    }
    let r = UnitQuaternion::from_quaternion(Quaternion::new(
        rotation.w, rotation.x, rotation.y, rotation.z,
    ));
    let pose = Pose::from_parts(Vector::from(translation.to_array()), r.into());
    let geometry = match *shape {
        ColliderShape::Sphere { radius } => SharedShape::ball(radius * scale.x),
        ColliderShape::Capsule {
            radius,
            half_height,
        } => SharedShape::capsule_y(half_height * scale.x, radius * scale.x),
        ColliderShape::Box { .. } => return None,
        ColliderShape::CookedMesh { .. } => return None,
    };
    Some((pose, geometry))
}
fn collider_pose(
    scene: &Scene,
    entity: Entity,
    collider: BoxCollider,
) -> Option<(Pose, SharedShape)> {
    let values = scene.world_matrix(entity)?;
    if values.iter().flatten().any(|v| !v.is_finite()) {
        return None;
    }
    let matrix = Mat4::from_cols_array_2d(&values);
    let axes = [matrix.x_axis, matrix.y_axis, matrix.z_axis];
    for axis in axes {
        let squared = axis.truncate().length_squared();
        if !squared.is_normal() {
            return None;
        }
    }
    if !matrix.determinant().is_normal() || matrix.determinant() <= 0. {
        return None;
    }
    let translation = matrix.w_axis.truncate();
    if !translation.is_finite() || translation.abs().max_element() > MAX_COORDINATE {
        return None;
    }
    let raw = collider.half_extents();
    let lengths = axes.map(|axis| axis.truncate().length());
    let extents = [
        raw[0] * lengths[0],
        raw[1] * lengths[1],
        raw[2] * lengths[2],
    ];
    if extents
        .iter()
        .any(|v| !v.is_finite() || *v <= 0.0 || *v > MAX_COORDINATE)
    {
        return None;
    }
    let normalized = axes.map(|axis| axis.truncate().normalize());
    let tolerance = 64. * f32::EPSILON;
    if normalized[0].dot(normalized[1]).abs() <= tolerance
        && normalized[0].dot(normalized[2]).abs() <= tolerance
        && normalized[1].dot(normalized[2]).abs() <= tolerance
    {
        // Preserve the established cuboid/pose arithmetic for ordinary TRS.
        let (scale, rotation, _) = matrix.to_scale_rotation_translation();
        if !scale.is_finite() || !rotation.is_finite() {
            return None;
        }
        let half = [raw[0] * scale.x, raw[1] * scale.y, raw[2] * scale.z];
        if half
            .iter()
            .any(|value| !value.is_finite() || *value <= 0. || *value > MAX_COORDINATE)
        {
            return None;
        }
        let rotation = UnitQuaternion::from_quaternion(Quaternion::new(
            rotation.w, rotation.x, rotation.y, rotation.z,
        ));
        return Some((
            Pose::from_parts(
                Vector::new(translation.x, translation.y, translation.z),
                rotation.into(),
            ),
            SharedShape::cuboid(half[0], half[1], half[2]),
        ));
    }
    // An affine image of a box is convex. Use its eight actual corners and a
    // fixed outward closed topology; no hull guess or bounding-box expansion.
    const FACES: [[u32; 3]; 12] = [
        [0, 4, 6],
        [0, 6, 2],
        [1, 3, 7],
        [1, 7, 5],
        [0, 1, 5],
        [0, 5, 4],
        [2, 6, 7],
        [2, 7, 3],
        [0, 2, 3],
        [0, 3, 1],
        [4, 5, 7],
        [4, 7, 6],
    ];
    let points = (0..8)
        .map(|bits| {
            let local = glam::Vec3::new(
                if bits & 1 == 0 { -raw[0] } else { raw[0] },
                if bits & 2 == 0 { -raw[1] } else { raw[1] },
                if bits & 4 == 0 { -raw[2] } else { raw[2] },
            );
            let point = matrix.transform_vector3(local);
            Vector::new(point.x, point.y, point.z)
        })
        .collect::<Vec<_>>();
    for face in FACES {
        let normal = (points[face[1] as usize] - points[face[0] as usize])
            .cross(points[face[2] as usize] - points[face[0] as usize]);
        if !normal.length_squared().is_normal() {
            return None;
        }
    }
    let shape = SharedShape::convex_mesh(points, &FACES)?;
    Some((
        Pose::from_translation(Vector::new(translation.x, translation.y, translation.z)),
        shape,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine_scene::{BoxCollider, Transform};

    const STEP: Duration = Duration::from_nanos(16_666_667);

    #[test]
    fn ceiling_contact_cancels_upward_velocity_and_starts_falling() {
        let mut scene = course_floor();
        let ceiling = scene.spawn(Transform::default().with_translation([0.0, 2.3, 0.0]));
        scene.set_collider(ceiling, Some(BoxCollider::new([2.0, 0.1, 2.0]).unwrap()));
        let mut world = PhysicsWorld::from_scene(&scene, [0.0, 0.92, 0.0]);
        for _ in 0..30 {
            world.move_character([0.0; 3], STEP);
        }
        assert!(world.jump(7.0));
        let mut highest = world.position()[1];
        for _ in 0..8 {
            highest = highest.max(world.move_character([0.0; 3], STEP).position[1]);
        }
        assert!(highest <= 1.31, "ceiling penetration {highest}");
        assert!(
            world.vertical_velocity < 0.0,
            "ceiling left upward velocity {}",
            world.vertical_velocity
        );
        assert!(
            world.position()[1] < highest - 0.01,
            "did not fall after ceiling contact"
        );
    }

    fn actor_state(world: &PhysicsWorld) -> ([f32; 3], PlayerStance, f32, bool) {
        (
            world.position(),
            world.stance,
            world.vertical_velocity,
            world.grounded,
        )
    }

    #[test]
    fn dirty_geometry_preserves_stance_grounded_and_ballistic_state() {
        for (stance, motion) in [
            (PlayerStance::Standing, 0),
            (PlayerStance::Crouching, 0),
            (PlayerStance::Prone, 0),
            (PlayerStance::Standing, 1),
            (PlayerStance::Standing, 2),
        ] {
            let mut scene = course_floor();
            let mut world = PhysicsWorld::from_scene(&scene, [0.0, 0.92, 0.0]);
            scene.take_physics_changes();
            for _ in 0..30 {
                world.move_character([0.0; 3], STEP);
            }
            assert!(world.set_stance(stance));
            if motion == 1 {
                assert!(world.jump(7.0));
                world.move_character([0.0; 3], STEP);
            }
            if motion == 2 {
                assert!(world.respawn([0.0, 5.0, 0.0]));
                world.move_character([0.0; 3], STEP);
            }
            let before = actor_state(&world);
            let other = scene.spawn(Transform::default().with_translation([5.0, 0.5, 0.0]));
            scene.set_collider(other, Some(BoxCollider::new([0.5; 3]).unwrap()));
            let changes = scene.take_physics_changes();
            assert_eq!(world.sync(&scene, changes).inserted, 1);
            assert_eq!(actor_state(&world), before);
            scene.despawn(other);
            let changes = scene.take_physics_changes();
            assert_eq!(world.sync(&scene, changes).removed, 1);
            assert_eq!(actor_state(&world), before);
        }
    }

    #[test]
    fn parent_reparent_removal_and_shape_edits_update_real_collider_handles() {
        let mut scene = Scene::new();
        let parent = scene.spawn(Transform::default().with_translation([5.0, 3.0, 0.0]));
        let child = scene.spawn(Transform::default().with_translation([1.0, 0.0, 0.0]));
        scene.set_collider(child, Some(BoxCollider::new([0.5; 3]).unwrap()));
        scene.set_parent(child, Some(parent)).unwrap();
        let mut world = PhysicsWorld::from_scene(&scene, [0.0, 0.92, 0.0]);
        scene.take_physics_changes();
        let handle = world.entity_colliders[&child];
        scene.set_local_transform(
            parent,
            Transform::default().with_translation([8.0, 3.0, 0.0]),
        );
        let changes = scene.take_physics_changes();
        assert_eq!(world.sync(&scene, changes).updated, 1);
        assert_eq!(world.entity_colliders[&child], handle);
        assert!((world.colliders[handle].position().translation.x - 9.0).abs() < 0.00001);
        let other = scene.spawn(Transform::default().with_translation([12.0, 3.0, 0.0]));
        scene.set_parent(child, Some(other)).unwrap();
        let changes = scene.take_physics_changes();
        world.sync(&scene, changes);
        assert!((world.colliders[handle].position().translation.x - 13.0).abs() < 0.00001);
        scene.despawn(other);
        let changes = scene.take_physics_changes();
        world.sync(&scene, changes);
        assert!((world.colliders[handle].position().translation.x - 1.0).abs() < 0.00001);
        scene.set_collider(child, None);
        let changes = scene.take_physics_changes();
        world.sync(&scene, changes);
        assert!(world.colliders.get(handle).is_none());
        assert_eq!(world.static_collider_count(), 0);
        assert!(world.penetrations(Vector::new(1.0, 0.0, 0.0)).is_empty());
    }

    #[test]
    fn one_changed_collider_in_ten_thousand_touches_one_handle() {
        let mut scene = Scene::new();
        let mut target = None;
        for i in 0..10_000 {
            let entity = scene.spawn(Transform::default().with_translation([
                100.0 + i as f32 * 5.0,
                1.0,
                0.0,
            ]));
            scene.set_collider(entity, Some(BoxCollider::new([0.5; 3]).unwrap()));
            if i == 5_000 {
                target = Some(entity);
            }
        }
        let mut world = PhysicsWorld::from_scene(&scene, [0.0, 0.92, 0.0]);
        scene.take_physics_changes();
        let target = target.unwrap();
        let handle = world.entity_colliders[&target];
        scene.set_local_transform(
            target,
            Transform::default().with_translation([500.0, 5.0, 0.0]),
        );
        let changes = scene.take_physics_changes();
        assert_eq!(changes.len(), 1);
        let report = world.sync(&scene, changes);
        assert_eq!(report.touched_colliders(), 1);
        assert_eq!(report.updated, 1);
        assert_eq!(world.static_collider_count(), 10_000);
        assert_eq!(world.entity_colliders[&target], handle);
        assert!((world.colliders[handle].position().translation.y - 5.0).abs() < 0.00001);
    }

    #[test]
    fn bounded_depenetration_handles_low_crates_and_deeper_contact_pushes() {
        for height in [0.2, 1.0] {
            let mut scene = course_floor();
            let mut world = PhysicsWorld::from_scene(&scene, [0.0, 0.92, 0.0]);
            scene.take_physics_changes();
            for _ in 0..30 {
                world.move_character([0.0; 3], STEP);
            }
            let before = world.position();
            let velocity = world.vertical_velocity;
            let block =
                scene.spawn(Transform::default().with_translation([0.0, height * 0.5, 0.0]));
            scene.set_collider(
                block,
                Some(BoxCollider::new([0.5, height * 0.5, 0.5]).unwrap()),
            );
            let changes = scene.take_physics_changes();
            let report = world.sync(&scene, changes);
            assert!(
                report.depenetrated && !report.unresolved_overlap,
                "height {height} report {report:?}"
            );
            assert!(world.penetrations(world.position).is_empty());
            assert_eq!(world.vertical_velocity, velocity);
            if height == 1.0 {
                assert!(
                    (world.position - Vector::from(before)).length() > 0.5,
                    "normal-contact fallback was not required"
                );
            }
        }
    }

    #[test]
    fn unresolved_overlap_retains_pose_and_respawn_keeps_static_handles() {
        let mut scene = course_floor();
        let mut world = PhysicsWorld::from_scene(&scene, [0.0, 0.92, 0.0]);
        scene.take_physics_changes();
        let before = world.position();
        let floor_handle = world.entity_colliders[&scene.entities()[0]];
        let block = scene.spawn(Transform::default());
        scene.set_collider(block, Some(BoxCollider::new([50.0; 3]).unwrap()));
        let changes = scene.take_physics_changes();
        let report = world.sync(&scene, changes);
        assert!(report.unresolved_overlap);
        assert_eq!(world.position(), before);
        scene.despawn(block);
        let changes = scene.take_physics_changes();
        world.sync(&scene, changes);
        assert!(world.respawn([2.0, 4.0, 2.0]));
        assert_eq!(world.entity_colliders[&scene.entities()[0]], floor_handle);
        assert!(!world.respawn([f32::NAN, 0.0, 0.0]));
    }

    #[test]
    fn full_scene_replacement_preserves_actor_state() {
        let mut world = PhysicsWorld::from_scene(&course_floor(), [0.0, 0.92, 0.0]);
        for _ in 0..30 {
            world.move_character([0.0; 3], STEP);
        }
        assert!(world.set_stance(PlayerStance::Prone));
        let before = actor_state(&world);
        world.replace_scene_collision(&course_floor());
        assert_eq!(actor_state(&world), before);
    }

    #[test]
    fn moved_and_removed_wall_changes_real_character_queries() {
        let mut scene = collision_scene();
        let mut world = PhysicsWorld::from_scene(&scene, [0.0, 0.92, 0.0]);
        scene.take_physics_changes();
        for _ in 0..30 {
            world.move_character([0.0; 3], STEP);
        }
        for _ in 0..30 {
            world.move_character([3.0, 0.0, 0.0], STEP);
        }
        assert!(world.position()[0] < 0.7);
        let wall = scene.entities()[1];
        scene.set_local_transform(wall, Transform::default().with_translation([4.0, 1.0, 0.0]));
        let changes = scene.take_physics_changes();
        world.sync(&scene, changes);
        for _ in 0..30 {
            world.move_character([3.0, 0.0, 0.0], STEP);
        }
        assert!(world.position()[0] > 1.8);
        scene.set_collider(wall, None);
        let changes = scene.take_physics_changes();
        world.sync(&scene, changes);
        for _ in 0..90 {
            world.move_character([3.0, 0.0, 0.0], STEP);
        }
        assert!(world.position()[0] > 5.0);
    }

    #[test]
    fn invalid_derived_collider_is_removed_then_valid_geometry_recovers() {
        let mut scene = Scene::new();
        let root = scene.spawn(Transform::default());
        let child = scene.spawn(
            Transform::default()
                .with_translation([10.0, 3.0, 0.0])
                .with_scale(MAX_SCALE),
        );
        scene.set_parent(child, Some(root)).unwrap();
        scene.set_collider(child, Some(BoxCollider::new([0.5; 3]).unwrap()));
        let mut world = PhysicsWorld::from_scene(&scene, [0.0, 0.92, 0.0]);
        scene.take_physics_changes();
        assert_eq!(world.static_collider_count(), 1);
        // Both local transforms are valid, but the composed physical box
        // exceeds scene bounds. A large axis alone can be safe when the
        // authored dimensions compensate, so test the resulting geometry.
        scene.set_local_transform(root, Transform::default().with_scale(MAX_SCALE));
        let changes = scene.take_physics_changes();
        let report = world.sync(&scene, changes);
        assert_eq!((report.invalid, report.removed), (1, 1));
        scene.set_local_transform(root, Transform::default());
        let changes = scene.take_physics_changes();
        assert_eq!(world.sync(&scene, changes).inserted, 1);
        assert_eq!(world.static_collider_count(), 1);
    }

    #[test]
    fn same_batch_removed_and_reused_entity_keeps_new_collision_query_live() {
        let mut scene = course_floor();
        let old = scene.spawn(Transform::default().with_translation([6.0, 1.0, 0.0]));
        scene.set_collider(old, Some(BoxCollider::new([0.1, 1.0, 2.0]).unwrap()));
        let mut world = PhysicsWorld::from_scene(&scene, [0.0, 0.92, 0.0]);
        scene.take_physics_changes();
        let old_handle = world.entity_colliders[&old];
        scene.despawn(old);
        let new = scene.spawn(Transform::default().with_translation([1.0, 1.0, 0.0]));
        assert_eq!(old.index(), new.index());
        assert_ne!(old, new);
        scene.set_collider(new, Some(BoxCollider::new([0.1, 1.0, 2.0]).unwrap()));
        let changes = scene.take_physics_changes();
        let report = world.sync(&scene, changes);
        assert_eq!((report.removed, report.inserted), (1, 1));
        assert!(!world.entity_colliders.contains_key(&old));
        assert_ne!(world.entity_colliders[&new], old_handle);
        for _ in 0..30 {
            world.move_character([0.0; 3], STEP);
        }
        for _ in 0..90 {
            world.move_character([3.0, 0.0, 0.0], STEP);
        }
        assert!(
            world.position()[0] < 0.7,
            "reused collider missing from broad phase {:?}",
            world.position()
        );
    }

    fn course_floor() -> Scene {
        let mut scene = Scene::new();
        let floor = scene.spawn(Transform::default().with_translation([0.0, -0.1, 0.0]));
        scene.set_collider(floor, Some(BoxCollider::new([20.0, 0.1, 3.0]).unwrap()));
        scene
    }

    fn step_course(height: f32, config: CharacterConfig) -> PhysicsWorld {
        let mut scene = course_floor();
        let step = scene.spawn(Transform::default().with_translation([1.8, height * 0.5, 0.0]));
        scene.set_collider(
            step,
            Some(BoxCollider::new([0.5, height * 0.5, 2.0]).unwrap()),
        );
        let mut world = PhysicsWorld::try_with_character(&scene, [0.0, 0.92, 0.0], config).unwrap();
        for _ in 0..30 {
            world.move_character([0.0; 3], STEP);
        }
        world
    }

    #[test]
    fn low_curb_is_climbed_and_high_obstacle_blocks_motion() {
        let mut curb = step_course(0.2, CharacterConfig::default());
        let mut highest = curb.position()[1];
        for _ in 0..42 {
            highest = highest.max(curb.move_character([3.0, 0.0, 0.0], STEP).position[1]);
        }
        assert!(curb.position()[0] > 1.8, "curb {:?}", curb.position());
        assert!(highest > 1.09, "curb height {highest}");
        let mut wall = step_course(0.5, CharacterConfig::default());
        for _ in 0..100 {
            wall.move_character([3.0, 0.0, 0.0], STEP);
        }
        assert!(wall.position()[0] < 1.2, "wall {:?}", wall.position());
    }

    #[test]
    fn disabling_autostep_prevents_the_same_low_curb_trajectory() {
        let mut world = step_course(
            0.2,
            CharacterConfig {
                step_height: 0.0,
                ..CharacterConfig::default()
            },
        );
        for _ in 0..42 {
            world.move_character([3.0, 0.0, 0.0], STEP);
        }
        assert!(
            world.position()[0] < 1.8,
            "disabled step {:?}",
            world.position()
        );
    }

    fn ramp_course(degrees: f32) -> Scene {
        let mut scene = course_floor();
        let angle = degrees.to_radians();
        let ramp = scene.spawn(Transform {
            translation: [
                2.0 * angle.cos() + 0.1 * angle.sin(),
                2.0 * angle.sin() - 0.1 * angle.cos(),
                0.0,
            ],
            rotation: [0.0, 0.0, (angle * 0.5).sin(), (angle * 0.5).cos()],
            scale: [1.0; 3],
        });
        scene.set_collider(ramp, Some(BoxCollider::new([2.0, 0.1, 2.0]).unwrap()));
        scene
    }

    #[test]
    fn shallow_ramp_is_climbed_but_steep_ramp_slides_down() {
        let mut shallow = PhysicsWorld::from_scene(&ramp_course(30.0), [-0.5, 0.92, 0.0]);
        for _ in 0..30 {
            shallow.move_character([0.0; 3], STEP);
        }
        for _ in 0..70 {
            shallow.move_character([3.0, 0.0, 0.0], STEP);
        }
        assert!(
            shallow.position()[0] > 1.8 && shallow.position()[1] > 1.8,
            "shallow {:?}",
            shallow.position()
        );
        let mut steep = PhysicsWorld::from_scene(&ramp_course(60.0), [1.0, 3.0, 0.0]);
        for _ in 0..120 {
            steep.move_character([0.0; 3], STEP);
        }
        assert!(
            steep.position()[0] < 0.8 && steep.position()[1] < 2.5,
            "steep {:?}",
            steep.position()
        );
    }

    #[test]
    fn descending_stairs_keep_ground_contact() {
        let mut scene = course_floor();
        for (x, height) in [(-0.5, 0.6), (0.5, 0.4), (1.5, 0.2)] {
            let stair = scene.spawn(Transform::default().with_translation([x, height * 0.5, 0.0]));
            scene.set_collider(
                stair,
                Some(BoxCollider::new([0.5, height * 0.5, 2.0]).unwrap()),
            );
        }
        let mut world = PhysicsWorld::from_scene(&scene, [-0.6, 1.52, 0.0]);
        for _ in 0..30 {
            world.move_character([0.0; 3], STEP);
        }
        let mut airborne = 0;
        for _ in 0..100 {
            if !world.move_character([2.0, 0.0, 0.0], STEP).grounded {
                airborne += 1;
            }
        }
        assert!(world.position()[0] > 2.5, "stairs {:?}", world.position());
        assert_eq!(airborne, 0, "steps introduced airborne frames");
    }

    #[test]
    fn custom_gravity_capsule_and_fall_limit_change_real_motion() {
        let floor = course_floor();
        let config = CharacterConfig {
            capsule_radius: 0.4,
            gravity: -5.0,
            max_fall_speed: 1.0,
            ..CharacterConfig::default()
        };
        let mut configured =
            PhysicsWorld::try_with_character(&floor, [0.0, 2.0, 0.0], config).unwrap();
        let mut default = PhysicsWorld::from_scene(&floor, [0.0, 2.0, 0.0]);
        for _ in 0..30 {
            configured.move_character([0.0; 3], STEP);
            default.move_character([0.0; 3], STEP);
        }
        assert!(configured.position()[1] > default.position()[1] + 0.5);
        for _ in 0..180 {
            configured.move_character([0.0; 3], STEP);
        }
        assert!(
            (configured.position()[1] - 1.0).abs() < 0.04,
            "configured capsule {:?}",
            configured.position()
        );
    }

    fn collision_scene() -> Scene {
        let mut scene = Scene::new();
        let floor = scene.spawn(Transform::default().with_translation([0.0, -0.1, 0.0]));
        scene.set_collider(floor, Some(BoxCollider::new([10.0, 0.1, 10.0]).unwrap()));
        let wall = scene.spawn(Transform::default().with_translation([1.0, 1.0, 0.0]));
        scene.set_collider(wall, Some(BoxCollider::new([0.1, 1.0, 2.0]).unwrap()));
        scene
    }

    #[test]
    fn character_falls_onto_floor_and_stays_grounded() {
        let scene = collision_scene();
        let mut physics = PhysicsWorld::from_scene(&scene, [0.0, 2.0, 0.0]);
        assert_eq!(physics.static_collider_count(), 2);

        let mut movement = physics.move_character([0.0; 3], STEP);
        for _ in 0..120 {
            movement = physics.move_character([0.0; 3], STEP);
        }

        assert!(movement.grounded);
        assert!((movement.position[1] - 0.9).abs() < 0.03);
        let resting_height = movement.position[1];
        for _ in 0..120 {
            movement = physics.move_character([0.0; 3], STEP);
            assert!(movement.grounded);
            assert!((movement.position[1] - resting_height).abs() < 0.0005);
        }
    }

    #[test]
    fn wall_stops_forward_movement_without_blocking_floor_collision() {
        let scene = collision_scene();
        let mut physics = PhysicsWorld::from_scene(&scene, [0.0, 0.91, 0.0]);
        for _ in 0..10 {
            physics.move_character([0.0; 3], STEP);
        }

        let mut movement = physics.move_character([3.0, 0.0, 0.0], STEP);
        for _ in 0..120 {
            movement = physics.move_character([3.0, 0.0, 0.0], STEP);
        }

        assert!(movement.grounded);
        assert!(movement.position[0] < 0.62, "{:?}", movement.position);
    }

    #[test]
    fn diagonal_motion_slides_along_wall() {
        let scene = collision_scene();
        let mut physics = PhysicsWorld::from_scene(&scene, [0.0, 0.91, -1.0]);
        for _ in 0..10 {
            physics.move_character([0.0; 3], STEP);
        }

        let mut movement = physics.move_character([3.0, 0.0, 2.0], STEP);
        for _ in 0..60 {
            movement = physics.move_character([3.0, 0.0, 2.0], STEP);
        }

        assert!(movement.position[0] < 0.62);
        assert!(movement.position[2] > -0.5);
    }

    #[test]
    fn stance_changes_preserve_feet_and_restore_standing_height() {
        let scene = collision_scene();
        let mut physics = PhysicsWorld::from_scene(&scene, [0.0, 0.91, -1.0]);
        for _ in 0..10 {
            physics.move_character([0.0; 3], STEP);
        }

        assert!(physics.set_stance(PlayerStance::Crouching));
        assert!((physics.position()[1] - 0.65).abs() < 0.03);
        assert!(physics.set_stance(PlayerStance::Prone));
        assert!((physics.position()[1] - 0.35).abs() < 0.03);
        assert!(physics.set_stance(PlayerStance::Standing));
        assert!((physics.position()[1] - 0.9).abs() < 0.03);
    }

    #[test]
    fn jumping_requires_standing_ground_contact() {
        let scene = collision_scene();
        let mut physics = PhysicsWorld::from_scene(&scene, [0.0, 0.91, -1.0]);
        for _ in 0..10 {
            physics.move_character([0.0; 3], STEP);
        }
        assert!(physics.set_stance(PlayerStance::Crouching));
        assert!(!physics.jump(7.0));
        assert!(physics.set_stance(PlayerStance::Standing));

        let start_height = physics.position()[1];
        assert!(physics.jump(7.0));
        let movement = physics.move_character([0.0; 3], Duration::from_millis(100));
        assert!(movement.position[1] > start_height + 0.4);
        for _ in 0..120 {
            physics.move_character([0.0; 3], STEP);
        }
        assert!(physics.grounded());
    }

    #[test]
    fn standing_is_rejected_under_a_low_ceiling() {
        let mut scene = collision_scene();
        let ceiling = scene.spawn(Transform::default().with_translation([0.0, 1.5, -1.0]));
        scene.set_collider(ceiling, Some(BoxCollider::new([2.0, 0.1, 2.0]).unwrap()));
        let mut physics = PhysicsWorld::from_scene(&scene, [0.0, 0.91, -1.0]);
        assert!(physics.set_stance(PlayerStance::Crouching));
        assert!(!physics.set_stance(PlayerStance::Standing));
        assert_eq!(physics.stance(), PlayerStance::Crouching);
    }
}

#[cfg(test)]
mod derived_shape_tests {
    use super::*;
    use engine_scene::Transform;
    #[test]
    fn pathological_derived_shapes_are_rejected_before_physics() {
        for (scale, extent) in [(1.0e-30, 1.0), (MAX_SCALE * 0.5, f32::MAX)] {
            let mut scene = Scene::new();
            let e = scene
                .try_spawn(Transform::default().with_scale(scale))
                .unwrap();
            scene.set_collider(e, Some(BoxCollider::new([extent; 3]).unwrap()));
            assert!(collider_pose(&scene, e, scene.collider(e).unwrap()).is_none());
            assert_eq!(
                PhysicsWorld::from_scene(&scene, [0.0, 1.0, 0.0]).static_collider_count(),
                0
            );
        }
        let mut scene = Scene::new();
        let parent = scene
            .try_spawn(Transform::default().with_scale(MAX_SCALE))
            .unwrap();
        let child = scene
            .try_spawn(Transform::default().with_scale(MAX_SCALE))
            .unwrap();
        scene.set_parent(child, Some(parent)).unwrap();
        scene.set_collider(child, Some(BoxCollider::new([1.0; 3]).unwrap()));
        assert_eq!(
            PhysicsWorld::from_scene(&scene, [0.0, 1.0, 0.0]).static_collider_count(),
            0
        );
    }
    #[test]
    fn ordinary_box_transforms_keep_expected_world_extent() {
        let mut scene = Scene::new();
        let e = scene
            .try_spawn(
                Transform::default()
                    .with_scale(2.0)
                    .with_translation([1.0, 2.0, 3.0]),
            )
            .unwrap();
        let (_, shape) =
            collider_pose(&scene, e, BoxCollider::new([1.0, 2.0, 3.0]).unwrap()).unwrap();
        assert_eq!(
            shape.as_cuboid().unwrap().half_extents.to_array(),
            [2.0, 4.0, 6.0]
        );
    }
}
