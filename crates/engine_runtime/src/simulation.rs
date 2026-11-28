use crate::interpolation::{WorldMatrix, interpolate_world};
use engine_core::{FixedStep, StepOutcome};
use engine_scene::{Entity, PersistentId, Scene};
use std::collections::HashMap;
use std::time::Duration;
pub(crate) const SIMULATION_STEP: Duration = Duration::from_nanos(16_666_667);
const MAX_STEPS_PER_FRAME: u32 = 5;
#[derive(Clone, Copy)]
pub(crate) enum StepBoundary {
    Before,
    After,
}
/// Application-owned fixed-step scene logic.
pub type SceneUpdate = Box<dyn FnMut(&mut Scene, Duration) + 'static>;
/// Renderer-neutral extraction, retaining the runtime entity for diagnostics.
#[derive(Clone, Copy, Debug)]
pub struct SceneModel<'a> {
    pub coverage: f32,
    pub entity: engine_scene::Entity,
    pub model_path: &'a str,
    pub transform: [[f32; 4]; 4],
}
#[derive(Default)]
struct ModelOrder {
    owners: Vec<(Entity, Option<PersistentId>)>,
    indices: Vec<usize>,
}

impl ModelOrder {
    fn collect<'a>(
        &mut self,
        scene: &'a Scene,
        matrices: &[(Entity, WorldMatrix)],
        previous: Option<(&HashMap<Entity, WorldMatrix>, f32)>,
        owner: Option<Entity>,
        fade: f32,
    ) -> Vec<SceneModel<'a>> {
        let lookup = scene.model_lookup();
        let mut output = Vec::with_capacity(matrices.len());
        let model = |&(entity, current): &(Entity, WorldMatrix)| {
            let model_path = lookup(entity).map(|m| m.as_str()).or_else(|| {
                scene
                    .prefab_unavailable(entity)
                    .map(|_| "__ube_unavailable_prefab__")
            })?;
            let coverage = crate::camera_mode::mesh_coverage(scene, entity, owner, fade);
            if coverage == 0. {
                return None;
            }
            let transform = previous
                .and_then(|(prior, alpha)| {
                    prior
                        .get(&entity)
                        .map(|m| interpolate_world(*m, current, alpha))
                })
                .unwrap_or(current);
            Some(SceneModel {
                entity,
                model_path,
                coverage,
                transform,
            })
        };
        if scene.world_cells().is_none() {
            output.extend(matrices.iter().filter_map(model));
            return output;
        }
        // Equal-depth ties follow persistent identity even when a cell comes back in
        // different slots. A replacement scene can reuse slots and generations, so
        // compare persistent IDs as well. Transforms and coverage always come from this frame.
        if self.owners.len() != matrices.len()
            || !self
                .owners
                .iter()
                .zip(matrices)
                .all(|(&(old, id), &(entity, _))| {
                    old == entity && id == scene.persistent_id(entity)
                })
        {
            self.owners.clear();
            self.owners
                .extend(matrices.iter().map(|(e, _)| (*e, scene.persistent_id(*e))));
            self.indices.clear();
            self.indices.extend(0..matrices.len());
            self.indices
                .sort_unstable_by_key(|&i| (self.owners[i].1, i));
        }
        output.extend(self.indices.iter().filter_map(|&i| model(&matrices[i])));
        output
    }
}

/// Fixed-step scene ownership without built-in game or demonstration behavior.
pub struct Simulation {
    scene: Scene,
    fixed_step: FixedStep,
    update: Option<SceneUpdate>,
    // Only entities that moved during the last fixed tick need a previous matrix.
    previous: HashMap<Entity, WorldMatrix>,
    model_order: ModelOrder,
    current: Vec<(Entity, WorldMatrix)>,
    scratch: Vec<(Entity, WorldMatrix)>,
    alpha: f32,
    tick: u64,
}
impl Simulation {
    pub fn completed_tick(&self) -> u64 {
        self.tick
    }
    pub(crate) fn from_saved_scene(scene: Scene, tick: u64) -> Self {
        let mut simulation = Self::from_scene(scene, None);
        simulation.tick = tick;
        simulation
    }
    pub fn from_scene(scene: Scene, update: Option<SceneUpdate>) -> Self {
        let mut current = Vec::new();
        scene.collect_presentation_transforms(&mut current);
        Self {
            previous: HashMap::new(),
            model_order: ModelOrder::default(),
            scratch: Vec::new(),
            current,
            alpha: 0.0,
            tick: 0,
            scene,
            fixed_step: FixedStep::new(SIMULATION_STEP, MAX_STEPS_PER_FRAME),
            update,
        }
    }
    pub fn replace_scene(&mut self, scene: Scene) {
        scene.collect_presentation_transforms(&mut self.current);
        self.previous.clear();
        self.alpha = 0.0;
        self.tick = 0;
        self.scene = scene;
        self.fixed_step = FixedStep::new(SIMULATION_STEP, MAX_STEPS_PER_FRAME);
    }
    /// Publish a prepared live-world edit without restarting game time or the
    /// fixed-step remainder. Interpolation must not blend incompatible worlds.
    pub(crate) fn apply_watched_scene(&mut self, scene: Scene) {
        scene.collect_presentation_transforms(&mut self.current);
        self.previous.clear();
        self.scene = scene;
    }
    #[cfg(test)]
    pub fn advance(&mut self, elapsed: Duration) -> StepOutcome {
        self.advance_with(elapsed, |_, _| {})
    }
    #[cfg(test)]
    pub fn advance_with(
        &mut self,
        elapsed: Duration,
        mut before_scene_update: impl FnMut(Duration, &mut Scene),
    ) -> StepOutcome {
        self.advance_with_clock(elapsed, |step, scene, _| before_scene_update(step, scene))
    }
    #[cfg(test)]
    pub fn advance_with_clock(
        &mut self,
        elapsed: Duration,
        mut before_scene_update: impl FnMut(Duration, &mut Scene, u64),
    ) -> StepOutcome {
        self.refresh_external_edits();
        let outcome = self.fixed_step.advance(elapsed);
        self.alpha = (outcome.remainder.as_secs_f64() / SIMULATION_STEP.as_secs_f64()) as f32;
        for _ in 0..outcome.steps {
            self.previous.clear();
            self.tick = self.tick.saturating_add(1);
            before_scene_update(SIMULATION_STEP, &mut self.scene, self.tick);
            if let Some(update) = &mut self.update {
                update(&mut self.scene, SIMULATION_STEP);
            }
            self.capture_fixed_step();
        }
        outcome
    }
    /// Shared runtime boundaries; sessions may wait or stop around a complete tick.
    /// Scene update finishes before After; presentation bookkeeping follows it.
    pub(crate) fn advance_controlled<E>(
        &mut self,
        elapsed: Duration,
        mut boundary: impl FnMut(StepBoundary, Duration, &mut Scene, u64) -> Result<bool, E>,
    ) -> Result<StepOutcome, E> {
        self.refresh_external_edits();
        let mut outcome = self.fixed_step.advance(elapsed);
        self.alpha = (outcome.remainder.as_secs_f64() / SIMULATION_STEP.as_secs_f64()) as f32;
        let requested = outcome.steps;
        outcome.steps = 0;
        for _ in 0..requested {
            let tick = self.tick.saturating_add(1);
            #[cfg(feature = "profiling")]
            let _step = tracing::trace_span!(target: "ube::frame", "fixed_update").entered();
            if !boundary(StepBoundary::Before, SIMULATION_STEP, &mut self.scene, tick)? {
                self.fixed_step = FixedStep::new(SIMULATION_STEP, MAX_STEPS_PER_FRAME);
                self.alpha = 0.;
                outcome.remainder = Duration::ZERO;
                break;
            }
            self.tick = tick;
            self.previous.clear();
            if let Some(update) = &mut self.update {
                update(&mut self.scene, SIMULATION_STEP);
            }
            outcome.steps += 1;
            let running = boundary(StepBoundary::After, SIMULATION_STEP, &mut self.scene, tick)?;
            self.capture_fixed_step();
            if !running {
                self.fixed_step = FixedStep::new(SIMULATION_STEP, MAX_STEPS_PER_FRAME);
                self.alpha = 0.;
                outcome.remainder = Duration::ZERO;
                break;
            }
        }
        Ok(outcome)
    }
    #[cfg_attr(
        feature = "profiling",
        tracing::instrument(level = "trace", target = "ube::frame", name = "transforms", skip_all)
    )]
    fn capture_fixed_step(&mut self) {
        self.scene
            .collect_presentation_transforms(&mut self.scratch);
        let mut old = self.current.iter().peekable();
        for (entity, matrix) in &self.scratch {
            while old.peek().is_some_and(|(e, _)| e.index() < entity.index()) {
                old.next();
            }
            if let Some((prior_entity, prior)) = old.peek()
                && prior_entity == entity
                && prior != matrix
            {
                self.previous.insert(*entity, *prior);
            }
        }
        self.finish_capture();
    }

    fn matrix_in(snapshot: &[(Entity, WorldMatrix)], entity: Entity) -> Option<&WorldMatrix> {
        let i = snapshot
            .binary_search_by_key(&entity.index(), |(e, _)| e.index())
            .ok()?;
        let (owner, matrix) = &snapshot[i];
        (*owner == entity).then_some(matrix)
    }

    fn finish_capture(&mut self) {
        std::mem::swap(&mut self.scratch, &mut self.current);
        for entity in self.scene.take_teleported_entities() {
            self.previous.remove(&entity);
        }
    }

    fn refresh_external_edits(&mut self) {
        self.scene
            .collect_presentation_transforms(&mut self.scratch);
        // An edit between ticks replaces the displayed pose immediately, even
        // when a slot was reused. Untouched moving entities keep interpolation.
        self.previous.retain(|entity, _| {
            Self::matrix_in(&self.scratch, *entity)
                .is_some_and(|new| Some(new) == Self::matrix_in(&self.current, *entity))
        });
        self.finish_capture();
    }

    pub fn interpolation_alpha(&self) -> f32 {
        self.alpha
    }

    /// Read the same refreshed fixed-step snapshots as the geometry for this presentation.
    pub fn render_lighting(&self, camera: &engine_render::Camera) -> engine_render::SceneLighting {
        engine_render::SceneLighting::with_transforms(&self.scene, camera, |entity| {
            let current = *Self::matrix_in(&self.current, entity)?;
            Some(self.previous.get(&entity).map_or(current, |previous| {
                interpolate_world(*previous, current, self.alpha)
            }))
        })
    }

    #[cfg_attr(
        feature = "profiling",
        tracing::instrument(level = "trace", target = "ube::frame", name = "extract", skip_all)
    )]
    pub fn render_model_transforms(
        &mut self,
        owner: Option<Entity>,
        fade: f32,
    ) -> Vec<SceneModel<'_>> {
        self.refresh_external_edits();
        self.model_order.collect(
            &self.scene,
            &self.current,
            Some((&self.previous, self.alpha)),
            owner,
            fade,
        )
    }

    #[cfg(feature = "playtest-headless")]
    pub(crate) fn exact_view_models(
        &mut self,
        owner: Option<Entity>,
        fade: f32,
    ) -> Vec<SceneModel<'_>> {
        self.scene
            .collect_presentation_transforms(&mut self.scratch);
        self.model_order
            .collect(&self.scene, &self.scratch, None, owner, fade)
    }

    pub fn scene(&self) -> &Scene {
        &self.scene
    }
    pub fn scene_mut(&mut self) -> &mut Scene {
        &mut self.scene
    }
    pub fn model_transforms(&self) -> Vec<SceneModel<'_>> {
        let mut matrices = Vec::new();
        self.scene.collect_presentation_transforms(&mut matrices);
        ModelOrder::default().collect(&self.scene, &matrices, None, None, 0.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine_scene::{ModelReference, Transform};
    const EXAMPLE_MODEL_PATH: &str = "assets/models/BoxTextured.glb";
    fn translating_simulation() -> Simulation {
        let mut scene = Scene::new();
        let entity = scene.spawn(Transform::default());
        scene.set_model(
            entity,
            Some(ModelReference::new(EXAMPLE_MODEL_PATH).unwrap()),
        );
        Simulation::from_scene(
            scene,
            Some(Box::new(move |scene, _| {
                let t = scene.local_transform(entity).unwrap();
                scene.set_local_transform(
                    entity,
                    t.with_translation([t.translation[0] + 1.0, 0.0, 0.0]),
                );
            })),
        )
    }

    #[test]
    fn district_model_order_rechecks_persistent_identity_when_scenes_reuse_handles() {
        let mut initial = Scene::new();
        let left = initial.spawn(Transform::default());
        let right = initial.spawn(Transform::default());
        for (entity, path) in [(left, "left.glb"), (right, "right.glb")] {
            initial.set_model(entity, Some(ModelReference::new(path).unwrap()));
        }
        let mut doc = initial.to_document().unwrap();
        let mut order = ModelOrder::default();
        let mut matrices = Vec::new();
        let mut extracted = |scene: &Scene| {
            scene.collect_presentation_transforms(&mut matrices);
            order
                .collect(scene, &matrices, None, None, 0.)
                .into_iter()
                .map(|m| (m.entity, m.transform[3][0]))
                .collect::<Vec<_>>()
        };
        let slot_order = vec![(left, 0.), (right, 0.)];
        assert_eq!(extracted(&initial), slot_order);
        initial
            .configure_world_cells(Vec::new(), 32., 0, 1)
            .unwrap();
        let first = extracted(&initial);
        assert_ne!(doc.entities[0].persistent_id, doc.entities[1].persistent_id);
        let (a, b) = doc.entities.split_at_mut(1);
        std::mem::swap(&mut a[0].persistent_id, &mut b[0].persistent_id);
        let mut replaced = Scene::from_document(&doc).unwrap();
        assert_eq!(extracted(&replaced), slot_order);
        replaced
            .configure_world_cells(Vec::new(), 32., 0, 1)
            .unwrap();
        assert_eq!(extracted(&replaced), vec![first[1], first[0]]);
        replaced.set_local_transform(
            first[1].0,
            Transform::default().with_translation([5., 0., 0.]),
        );
        assert_eq!(extracted(&replaced), vec![(first[1].0, 5.), first[0]]);
    }

    fn render_x(sim: &mut Simulation) -> f32 {
        sim.render_model_transforms(None, 0.)[0].transform[3][0]
    }

    #[test]
    fn interpolation_keeps_last_two_steps_and_does_not_mutate_authority() {
        let mut sim = translating_simulation();
        let result = sim.advance(SIMULATION_STEP * 3 + SIMULATION_STEP / 2);
        assert_eq!(result.steps, 3);
        assert!((render_x(&mut sim) - 2.5).abs() < 0.00001);
        assert_eq!(sim.model_transforms()[0].transform[3][0], 3.0);
        assert_eq!(sim.advance(SIMULATION_STEP / 4).steps, 0);
        assert!((render_x(&mut sim) - 2.75).abs() < 0.00001);
        assert_eq!(sim.model_transforms()[0].transform[3][0], 3.0);
    }

    #[test]
    fn stationary_sheared_children_keep_the_exact_world_matrix_at_fractional_frames() {
        let mut scene = Scene::new();
        let parent = scene.spawn(Transform::default().with_scale_xyz([2., 1., 0.5]));
        let child = scene.spawn(Transform::default().with_rotation_y(0.7));
        scene.set_parent(child, Some(parent)).unwrap();
        scene.set_model(
            child,
            Some(ModelReference::new(EXAMPLE_MODEL_PATH).unwrap()),
        );
        let expected = scene.world_matrix(child).unwrap();
        let mut sim = Simulation::from_scene(scene, None);
        sim.advance(SIMULATION_STEP + SIMULATION_STEP / 2);
        assert_eq!(sim.render_model_transforms(None, 0.)[0].transform, expected);
        assert!(sim.previous.is_empty());
    }

    #[test]
    fn zero_remainder_presents_previous_completed_step() {
        let mut sim = translating_simulation();
        sim.advance(SIMULATION_STEP * 2);
        assert_eq!(render_x(&mut sim), 1.0);
        assert_eq!(sim.model_transforms()[0].transform[3][0], 2.0);
    }

    #[test]
    fn ancestor_teleport_snaps_through_zero_step_frames_then_resumes_motion() {
        let mut scene = Scene::new();
        let parent = scene.spawn(Transform::default());
        let child = scene.spawn(Transform::default().with_translation([1.0, 0.0, 0.0]));
        scene.set_parent(child, Some(parent)).unwrap();
        scene.set_model(
            child,
            Some(ModelReference::new(EXAMPLE_MODEL_PATH).unwrap()),
        );
        let mut first = true;
        let mut sim = Simulation::from_scene(
            scene,
            Some(Box::new(move |scene, _| {
                let t = scene.local_transform(parent).unwrap();
                scene.set_local_transform(
                    parent,
                    t.with_translation([t.translation[0] + 10.0, 0.0, 0.0]),
                );
                if first {
                    assert!(scene.mark_teleported(parent));
                    first = false;
                }
            })),
        );
        sim.advance(SIMULATION_STEP + SIMULATION_STEP / 4);
        assert_eq!(render_x(&mut sim), 11.0);
        assert_eq!(sim.advance(SIMULATION_STEP / 4).steps, 0);
        assert_eq!(render_x(&mut sim), 11.0);
        sim.advance(SIMULATION_STEP);
        assert!((render_x(&mut sim) - 16.0).abs() < 0.00001);
    }

    #[test]
    fn external_edits_new_generations_and_reload_never_blend_stale_history() {
        let mut sim = translating_simulation();
        sim.advance(SIMULATION_STEP + SIMULATION_STEP / 2);
        let old = sim.scene().entities()[0];
        sim.scene_mut()
            .set_local_transform(old, Transform::default().with_translation([20.0, 0.0, 0.0]));
        assert_eq!(render_x(&mut sim), 20.0);
        assert!(sim.scene_mut().despawn(old));
        assert!(!sim.scene_mut().mark_teleported(old));
        let new = sim
            .scene_mut()
            .spawn(Transform::default().with_translation([30.0, 0.0, 0.0]));
        assert_eq!(new.index(), old.index());
        assert_ne!(new.generation(), old.generation());
        sim.scene_mut()
            .set_model(new, Some(ModelReference::new(EXAMPLE_MODEL_PATH).unwrap()));
        assert_eq!(render_x(&mut sim), 30.0);
        let mut replacement = Scene::new();
        let reused = replacement.spawn(Transform::default().with_translation([40.0, 0.0, 0.0]));
        assert_eq!(reused, old);
        replacement.set_model(
            reused,
            Some(ModelReference::new(EXAMPLE_MODEL_PATH).unwrap()),
        );
        sim.replace_scene(replacement);
        assert_eq!(sim.interpolation_alpha(), 0.0);
        assert_eq!(render_x(&mut sim), 40.0);
    }

    fn rotating_simulation() -> Simulation {
        let mut scene = Scene::new();
        let root = scene.spawn(Transform::default().with_translation([0.0, 1.0, 0.0]));
        let model = scene.spawn(Transform::default().with_translation([1.5, 0.0, 0.0]));
        scene.set_parent(model, Some(root)).unwrap();
        scene.set_model(
            model,
            Some(ModelReference::new(EXAMPLE_MODEL_PATH).unwrap()),
        );
        let mut elapsed = 0.0;
        Simulation::from_scene(
            scene,
            Some(Box::new(move |s, dt| {
                elapsed += dt.as_secs_f32();
                let t = Transform::default()
                    .with_translation([0.0, 1.0, 0.0])
                    .with_rotation_y(elapsed * 0.6);
                assert!(s.set_local_transform(root, t));
            })),
        )
    }

    #[test]
    fn reconstructs_hierarchy_and_model_reference_from_scene() {
        let mut scene = Scene::new();
        let root = scene.spawn(Transform::default().with_translation([2.0, 0.0, 0.0]));
        let model_entity = scene.spawn(Transform::default().with_translation([1.5, 0.0, 0.0]));
        scene.set_parent(model_entity, Some(root)).unwrap();
        scene.set_model(
            model_entity,
            Some(ModelReference::new(EXAMPLE_MODEL_PATH).unwrap()),
        );

        let simulation = Simulation::from_scene(scene, None);
        let models = simulation.model_transforms();
        let matrix = models[0].transform;

        assert_eq!(models.len(), 1);
        assert_eq!(models[0].model_path, EXAMPLE_MODEL_PATH);
        assert!((matrix[3][0] - 3.5).abs() < 0.0001);
        assert!(matrix[3][1].abs() < 0.0001);
        assert!(matrix[3][2].abs() < 0.0001);
    }

    #[test]
    fn extracts_every_model_with_its_own_transform() {
        let mut scene = Scene::new();
        let first = scene.spawn(Transform::default().with_translation([1.0, 0.0, 0.0]));
        let second = scene.spawn(Transform::default().with_translation([-1.0, 0.0, 0.0]));
        let model = ModelReference::new(EXAMPLE_MODEL_PATH).unwrap();
        scene.set_model(first, Some(model.clone()));
        scene.set_model(second, Some(model));

        let simulation = Simulation::from_scene(scene, None);
        let models = simulation.model_transforms();

        assert_eq!(models.len(), 2);
        assert_eq!(models[0].transform[3][0], 1.0);
        assert_eq!(models[1].transform[3][0], -1.0);
    }

    #[test]
    fn application_update_controls_the_selected_entity_at_fixed_steps() {
        let mut scene = Scene::new();
        let model_entity = scene.spawn(Transform::default());
        scene.set_model(
            model_entity,
            Some(ModelReference::new(EXAMPLE_MODEL_PATH).unwrap()),
        );
        let mut update_steps = 0;
        let update = Box::new(move |scene: &mut Scene, _| {
            update_steps += 1;
            let transform = Transform::default().with_translation([update_steps as f32, 0.0, 0.0]);
            assert!(scene.set_local_transform(model_entity, transform));
        });
        let mut simulation = Simulation::from_scene(scene, Some(update));

        let outcome = simulation.advance(SIMULATION_STEP * 3);

        assert_eq!(outcome.steps, 3);
        assert_eq!(simulation.model_transforms()[0].transform[3][0], 3.0);
    }

    #[test]
    fn accepts_an_empty_scene_without_implicit_animation() {
        let mut scene = Scene::new();
        let entity = scene.spawn(Transform::default());
        let mut sim = Simulation::from_scene(scene, None);
        sim.advance(SIMULATION_STEP * 5);
        assert_eq!(
            sim.scene().local_transform(entity),
            Some(Transform::default())
        );
        assert!(
            Simulation::from_scene(Scene::new(), None)
                .model_transforms()
                .is_empty()
        );
    }
    #[test]
    fn watched_publication_preserves_ticks_remainder_updater_and_snaps_render_history() {
        let mut sim = translating_simulation();
        sim.advance(SIMULATION_STEP * 3 + SIMULATION_STEP / 2);
        let tick = sim.tick;
        let alpha = sim.interpolation_alpha();
        let mut staged = sim.scene().clone();
        let entity = staged.entities()[0];
        let mut transform = staged.local_transform(entity).unwrap();
        transform.translation[0] = 50.;
        staged.set_local_transform(entity, transform);
        sim.apply_watched_scene(staged);
        assert_eq!(sim.tick, tick);
        assert_eq!(sim.interpolation_alpha(), alpha);
        assert!((render_x(&mut sim) - 50.).abs() < 0.0001);
        let elapsed = SIMULATION_STEP - SIMULATION_STEP / 2;
        assert_eq!(sim.advance(elapsed).steps, 1);
        assert_eq!(sim.tick, tick + 1);
        assert!(sim.scene().local_transform(entity).unwrap().translation[0] > 50.);
    }
    #[test]
    fn replacement_preserves_updater_and_resets_remainder() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        let mut sim = Simulation::from_scene(
            Scene::new(),
            Some(Box::new(move |_, _| {
                c.fetch_add(1, Ordering::SeqCst);
            })),
        );
        sim.advance(SIMULATION_STEP / 2);
        sim.replace_scene(Scene::new());
        sim.advance(SIMULATION_STEP / 2);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        sim.advance(SIMULATION_STEP);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        sim.replace_scene(Scene::new());
        sim.advance(SIMULATION_STEP);
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn fixed_steps_change_the_child_world_transform() {
        let mut simulation = rotating_simulation();
        let initial = simulation.model_transforms()[0].transform;

        let outcome = simulation.advance(SIMULATION_STEP * 2);

        assert_eq!(outcome.steps, 2);
        assert_ne!(simulation.model_transforms()[0].transform, initial);
    }

    #[test]
    fn batched_and_split_time_produce_the_same_transform() {
        let mut batched = rotating_simulation();
        let mut split = rotating_simulation();

        batched.advance(SIMULATION_STEP * 4);
        for _ in 0..4 {
            split.advance(SIMULATION_STEP);
        }

        assert_eq!(
            batched.model_transforms()[0].transform,
            split.model_transforms()[0].transform
        );
    }

    #[test]
    fn fractional_time_does_not_advance_the_scene() {
        let mut simulation = rotating_simulation();
        let initial = simulation.model_transforms()[0].transform;

        let outcome = simulation.advance(SIMULATION_STEP / 2);

        assert_eq!(outcome.steps, 0);
        assert_eq!(simulation.model_transforms()[0].transform, initial);
    }
}

#[cfg(test)]
mod clock_tests {
    use super::*;
    #[test]
    fn fixed_tick_samples_match_across_render_cadences_and_ignore_unexecuted_time() {
        let collect = |frames: usize, multiplier: u32| {
            let mut sim = Simulation::from_scene(Scene::new(), None);
            let mut out = Vec::new();
            for _ in 0..frames {
                sim.advance_with_clock(SIMULATION_STEP * multiplier, |_, _, tick| {
                    out.push(crate::SimulationTick::new(42, tick).sample(17))
                });
            }
            out
        };
        let a = collect(60, 1);
        let b = collect(30, 2);
        assert_eq!(a.len(), 60);
        assert_eq!(a, b);
        let mut sim = Simulation::from_scene(Scene::new(), None);
        let mut ticks = Vec::new();
        sim.advance_with_clock(Duration::ZERO, |_, _, tick| ticks.push(tick));
        assert!(ticks.is_empty());
        let outcome = sim.advance_with_clock(SIMULATION_STEP * 100, |_, _, tick| ticks.push(tick));
        assert!(!outcome.dropped.is_zero());
        assert_eq!(ticks, vec![1, 2, 3, 4, 5]);
        sim.advance_with_clock(SIMULATION_STEP, |_, _, tick| ticks.push(tick));
        assert_eq!(ticks.last(), Some(&6));
        sim.replace_scene(Scene::new());
        sim.advance_with_clock(SIMULATION_STEP, |_, _, tick| ticks.push(tick));
        assert_eq!(ticks.last(), Some(&1));
    }
}

#[cfg(test)]
mod controlled_tests {
    use super::*;
    #[test]
    fn controlled_boundaries_pause_before_work_observe_scene_update_and_stop_inside_batch() {
        let mut scene = Scene::new();
        let e = scene.spawn(engine_scene::Transform::default());
        let mut sim = Simulation::from_scene(
            scene,
            Some(Box::new(move |scene, _| {
                let mut transform = scene.local_transform(e).unwrap();
                transform.translation[0] += 1.;
                scene.try_set_local_transform(e, transform).unwrap();
            })),
        );
        let paused = sim
            .advance_controlled::<()>(SIMULATION_STEP * 5, |stage, _, scene, tick| {
                assert!(matches!(stage, StepBoundary::Before));
                assert_eq!(tick, 1);
                assert_eq!(scene.local_transform(e).unwrap().translation[0], 0.);
                Ok(false)
            })
            .unwrap();
        assert_eq!(paused.steps, 0);
        let mut order = Vec::new();
        let run = sim
            .advance_controlled::<()>(SIMULATION_STEP * 5, |stage, _, scene, tick| {
                let after = matches!(stage, StepBoundary::After);
                order.push((tick, after));
                assert_eq!(
                    scene.local_transform(e).unwrap().translation[0],
                    if after { tick as f32 } else { tick as f32 - 1. }
                );
                Ok(!(after && tick == 3))
            })
            .unwrap();
        assert_eq!(run.steps, 3);
        assert_eq!(
            order,
            [
                (1, false),
                (1, true),
                (2, false),
                (2, true),
                (3, false),
                (3, true)
            ]
        );
        let next = sim
            .advance_controlled::<()>(SIMULATION_STEP, |_, _, _, tick| {
                assert_eq!(tick, 4);
                Ok(true)
            })
            .unwrap();
        assert_eq!(next.steps, 1);
    }
}
