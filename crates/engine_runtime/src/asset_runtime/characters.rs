use super::{ModelHandle, RuntimeAssets};
use crate::GameEvent;
use engine_assets::rig::{
    RigPose,
    playback::{AnimationFrame, Animator},
};
use engine_scene::{Entity, Scene};
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

struct Sample {
    template: usize,
    state: Animator,
    frame: AnimationFrame,
}

#[derive(Default)]
pub(super) struct Characters {
    samples: HashMap<Entity, Sample>,
    errors: HashMap<Entity, String>,
    // GPU indices belong to the current renderer. Never copy them into staged scene leases.
    actors: HashMap<Entity, (usize, usize)>,
    // Rebuilt from the exact local joint pose used to update the GPU on each presentation.
    // None keeps a missing owner or joint from drawing a prop at its unrelated scene origin.
    attachments: HashMap<Entity, Option<(Entity, glam::Mat4)>>,
    root_drivers: Vec<Entity>,
    root_errors: HashMap<Entity, String>,
}

impl Characters {
    fn reject(&mut self, entity: Entity, reason: String, strict: bool) -> Result<(), String> {
        if strict {
            return Err(reason);
        }
        if self.errors.get(&entity) != Some(&reason) {
            tracing::warn!(?entity, %reason, "character animation rejected; retaining last working pose");
            self.errors.insert(entity, reason);
        }
        Ok(())
    }
}

pub(crate) trait CharacterOutput {
    fn instantiate(
        &mut self,
        template: usize,
        pose: &RigPose,
    ) -> Result<usize, engine_render::RenderError>;
    fn update(&mut self, actor: usize, pose: &RigPose) -> Result<(), engine_render::RenderError>;
    fn remove(&mut self, actor: usize);
}
macro_rules! character_output {
    ($backend:ty) => {
        impl CharacterOutput for $backend {
            fn instantiate(
                &mut self,
                template: usize,
                pose: &RigPose,
            ) -> Result<usize, engine_render::RenderError> {
                self.instantiate_character(template, pose)
            }
            fn update(
                &mut self,
                actor: usize,
                pose: &RigPose,
            ) -> Result<(), engine_render::RenderError> {
                self.pose_character(actor, pose)
            }
            fn remove(&mut self, actor: usize) {
                self.remove_character(actor);
            }
        }
    };
}
character_output!(engine_render::Renderer);
#[cfg(any(feature = "playtest-headless", all(test, feature = "resource-churn")))]
character_output!(engine_render::HeadlessAssetHost);

impl RuntimeAssets {
    fn character(
        &self,
        scene: &Scene,
        entity: Entity,
    ) -> Option<(
        usize,
        &engine_assets::Handle<std::sync::Arc<engine_assets::rig::AnimatedModel>>,
    )> {
        if !self.live.matches_reference(entity, scene) {
            return None;
        }
        let ModelHandle::Character(handle) = self.live.model_handle(entity)? else {
            return None;
        };
        Some((self.server.resident(handle)?.token as usize, handle))
    }
    #[cfg_attr(
        feature = "profiling",
        tracing::instrument(level = "trace", target = "ube::frame", name = "animation", skip_all)
    )]
    pub(crate) fn step_characters(
        &mut self,
        scene: &mut Scene,
        dt: Duration,
        tick: u64,
        strict: bool,
    ) -> Result<Vec<GameEvent>, String> {
        self.characters.root_drivers.clear();
        self.characters.root_errors.retain(|mesh, _| {
            scene
                .animator(*mesh)
                .is_some_and(|a| a.root_motion.is_some())
        });
        self.characters
            .samples
            .retain(|e, _| scene.animator(*e).is_some());
        self.characters
            .errors
            .retain(|e, _| scene.animator(*e).is_some());
        let mut actors: Vec<_> = scene
            .animators()
            .filter_map(|(e, _)| scene.entity_ref(e).map(|id| (id, e)))
            .collect();
        actors.sort_unstable_by_key(|(id, _)| id.id());
        let mut events = Vec::new();
        for (id, entity) in actors {
            let Some((template, handle)) = self.character(scene, entity) else {
                continue;
            };
            let mut state = scene.animator(entity).unwrap().clone();
            let Some(frame) = self.server.with_ready(handle, |model| {
                model.step_animator(&mut state, dt.as_secs_f64())
            }) else {
                continue;
            };
            let mut frame = match frame {
                Ok(frame) => frame,
                Err(error) => {
                    self.characters.reject(entity, error.to_string(), strict)?;
                    continue;
                }
            };
            events.extend(
                frame
                    .markers
                    .drain(..)
                    .map(|marker| GameEvent::AnimationMarker {
                        entity: id.clone(),
                        tick,
                        marker,
                    }),
            );
            events.extend(frame.completions.drain(..).map(|completion| {
                GameEvent::AnimationCompleted {
                    entity: id.clone(),
                    tick,
                    completion,
                }
            }));
            scene
                .try_set_animator(entity, Some(state.clone()))
                .map_err(|e| e.to_string())?;
            if frame.root_displacement.is_some() {
                self.characters.root_drivers.push(entity);
            }
            self.characters.samples.insert(
                entity,
                Sample {
                    template,
                    state,
                    frame,
                },
            );
        }
        Ok(events)
    }
    pub(crate) fn drive_animation_roots(
        &mut self,
        scene: &Scene,
        physics: &mut engine_physics::PhysicsWorld,
        step: Duration,
        strict: bool,
    ) -> Result<(), String> {
        if self.characters.root_drivers.is_empty() {
            return Ok(());
        }
        let mut owners = HashSet::new();
        let mut conflicts = HashSet::new();
        let mut requested = Vec::new();
        for &mesh in &self.characters.root_drivers {
            let sample = &self.characters.samples[&mesh];
            if !self.live.matches_reference(mesh, scene)
                || scene.animator(mesh).and_then(|a| a.root_motion.as_ref())
                    != sample.state.root_motion.as_ref()
            {
                continue;
            }
            let owner = std::iter::successors(Some(mesh), |e| scene.parent(*e))
                .find(|&e| scene.actor(e).is_some());
            let Some(owner) = owner else {
                continue;
            };
            if !owners.insert(owner) {
                conflicts.insert(owner);
            }
            let transform = scene
                .world_matrix(mesh)
                .ok_or("animated mesh transform unavailable")?;
            let delta = glam::Mat4::from_cols_array_2d(&transform).transform_vector3(
                glam::Vec3::from_array(sample.frame.root_displacement.expect("root driver")),
            );
            let velocity = [
                delta.x / step.as_secs_f32(),
                0.,
                delta.z / step.as_secs_f32(),
            ];
            requested.push((mesh, owner, velocity));
        }
        for (mesh, owner, velocity) in requested {
            let result = if conflicts.contains(&owner) {
                Err("multiple animated meshes drive one actor".to_owned())
            } else {
                let target = scene.entity_ref(owner).ok_or("root motion actor missing")?;
                physics
                    .set_actor_horizontal_velocity(scene, &target, velocity)
                    .map_err(|e| e.to_string())
            };
            match result {
                Ok(()) => {
                    self.characters.root_errors.remove(&mesh);
                }
                Err(error) if strict => return Err(error),
                Err(error) => {
                    if self.characters.root_errors.get(&mesh) != Some(&error) {
                        tracing::warn!(?mesh,%error,"root motion drive rejected");
                        self.characters.root_errors.insert(mesh, error);
                    }
                }
            }
        }
        Ok(())
    }
    pub(crate) fn present_characters(
        &mut self,
        scene: &Scene,
        alpha: f32,
        output: &mut impl CharacterOutput,
        strict: bool,
    ) -> Result<(), String> {
        self.characters.attachments.clear();
        let mut by_owner = HashMap::<Entity, Vec<_>>::new();
        for (prop, binding) in scene.joint_attachments() {
            self.characters.attachments.insert(prop, None);
            if let Some(owner) = binding.entity.resolved(scene) {
                by_owner.entry(owner).or_default().push((prop, binding));
            }
        }
        self.characters.actors.retain(|e, (template, actor)| {
            if self.live.matches_reference(*e, scene)
                && let Some(ModelHandle::Character(h)) = self.live.model_handle(*e)
                && self
                    .server
                    .resident(h)
                    .is_some_and(|r| r.token as usize == *template)
            {
                return true;
            }
            output.remove(*actor);
            false
        });
        for (entity, state) in scene.animators() {
            let Some((template, handle)) = self.character(scene, entity) else {
                continue;
            };
            let sample = self
                .characters
                .samples
                .get(&entity)
                .filter(|s| s.template == template && &s.state == state);
            let Some(pose) = self.server.with_ready(handle, |model| {
                let pose = match sample {
                    Some(s) => s.frame.pose(model, alpha),
                    None => model.animator_pose(state),
                }?;
                let mut joints = Vec::new();
                if let Some(props) = by_owner.get(&entity) {
                    for &(prop, binding) in props {
                        if let Ok(index) = model.geometry().graph.node_selected(&binding.joint)
                            && let Some(joint) = pose.node_world(index)
                        {
                            joints.push((
                                prop,
                                joint * glam::Mat4::from_cols_array_2d(&binding.offset.columns()),
                            ));
                        }
                    }
                }
                Ok::<_, engine_assets::ModelGraphError>((pose, joints))
            }) else {
                continue;
            };
            let result = pose.map_err(|e| e.to_string()).and_then(|(pose, joints)| {
                if let Some((_, actor)) = self.characters.actors.get(&entity) {
                    output.update(*actor, &pose).map_err(|e| e.to_string())?;
                } else {
                    let actor = output
                        .instantiate(template, &pose)
                        .map_err(|e| e.to_string())?;
                    self.characters.actors.insert(entity, (template, actor));
                }
                for (prop, local) in joints {
                    self.characters
                        .attachments
                        .insert(prop, Some((entity, local)));
                }
                Ok(())
            });
            match result {
                Ok(()) => {
                    self.characters.errors.remove(&entity);
                }
                Err(reason) => self.characters.reject(entity, reason, strict)?,
            }
        }
        Ok(())
    }
    /// Compose props from the same visible, camera-specific owner transforms as the meshes.
    pub(crate) fn attached_models<'a>(
        &self,
        mut items: Vec<crate::simulation::SceneModel<'a>>,
    ) -> Vec<crate::simulation::SceneModel<'a>> {
        if self.characters.attachments.is_empty() {
            return items;
        }
        let mut worlds = HashMap::new();
        let mut pending = HashMap::new();
        // Only attachment owners and their props need extra storage in a large scene.
        let owners: HashSet<_> = self
            .characters
            .attachments
            .values()
            .flatten()
            .map(|(owner, _)| *owner)
            .collect();
        for item in &items {
            match self.characters.attachments.get(&item.entity) {
                Some(Some(binding)) => {
                    pending.insert(item.entity, (binding.0, binding.1, item.coverage));
                }
                Some(None) => {}
                None if owners.contains(&item.entity) => {
                    worlds.insert(
                        item.entity,
                        (
                            glam::Mat4::from_cols_array_2d(&item.transform),
                            item.coverage,
                        ),
                    );
                }
                None => {}
            }
        }
        let mut chain = Vec::new();
        for item in &items {
            if !pending.contains_key(&item.entity) {
                continue;
            }
            let mut owner = item.entity;
            // Removing each edge bounds work even if a loaded scene contains a cycle.
            while let Some((parent, local, coverage)) = pending.remove(&owner) {
                chain.push((owner, local, coverage));
                owner = parent;
            }
            if let Some((mut world, mut inherited)) = worlds.get(&owner).copied() {
                for &(prop, local, coverage) in chain.iter().rev() {
                    world *= local;
                    if engine_core::AffineTransform::new(world.to_cols_array_2d()).is_err() {
                        break;
                    }
                    inherited = inherited.min(coverage);
                    worlds.insert(prop, (world, inherited));
                }
            }
            chain.clear();
        }
        items.retain_mut(|item| {
            if !self.characters.attachments.contains_key(&item.entity) {
                return true;
            }
            let Some((world, coverage)) = worlds.get(&item.entity) else {
                return false;
            };
            item.transform = world.to_cols_array_2d();
            item.coverage = *coverage;
            true
        });
        items
    }
    /// Resolve shared static assets against the current server for this presentation.
    /// The returned lookup borrows the live assets, including animated actor bindings.
    pub(crate) fn frame_model_indices(&self) -> impl Fn(Entity) -> usize + '_ {
        let live = &self.live;
        let indices: Vec<_> =
            if live.bound_revision.is_some() && !live.static_model_groups.is_empty() {
                live.model_representatives
                    .iter()
                    .map(|&entity| live.index(entity, &self.server, 0))
                    .collect()
            } else {
                Vec::new()
            };
        move |entity| {
            if !indices.is_empty()
                && let Some(&(owner, group)) = live.static_model_groups.get(entity.index() as usize)
                && owner == entity
                && owner != Entity::INVALID
            {
                indices[group]
            } else {
                self.render_index(entity)
            }
        }
    }

    pub(crate) fn render_index(&self, entity: Entity) -> usize {
        if let Some(ModelHandle::Character(_)) = self.live.model_handle(entity) {
            return self
                .characters
                .actors
                .get(&entity)
                .map_or(0, |(_, actor)| *actor);
        }
        self.live.index(entity, &self.server, 0)
    }
}
