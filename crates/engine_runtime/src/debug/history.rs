use engine_scene::{Entity, EntityRef, PersistentId, Scene, Transform};
use std::collections::{HashSet, VecDeque};

const LIMIT: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HistoryStep {
    Undo,
    Redo,
}

struct TransformChange {
    target: EntityRef,
    parent: Option<PersistentId>,
    selected_ancestor: Option<PersistentId>,
    before: Transform,
    after: Transform,
}

pub(super) fn selected_ancestor(
    scene: &Scene,
    entity: Entity,
    selected: &HashSet<Entity>,
) -> Option<Entity> {
    let mut parent = scene.parent(entity);
    while let Some(p) = parent {
        if selected.contains(&p) {
            return Some(p);
        }
        parent = scene.parent(p);
    }
    None
}

struct FieldChange {
    target: EntityRef,
    type_name: &'static str,
    field: String,
    before: engine_scene::ComponentValue,
    after: engine_scene::ComponentValue,
}
enum Change {
    Transforms(Vec<TransformChange>),
    Field(FieldChange),
    Prefab {
        snapshot: std::sync::Arc<engine_scene::PrefabEditSnapshot>,
        placed: bool,
    },
}
impl Change {
    fn len(&self) -> usize {
        match self {
            Self::Transforms(group) => group.len(),
            Self::Field(_) => 1,
            Self::Prefab { snapshot, .. } => snapshot.entity_count(),
        }
    }
}

/// The cursor counts gestures, including gestures that changed several transforms.
#[derive(Default)]
pub(super) struct EditHistory {
    changes: VecDeque<Change>,
    cursor: usize,
    retained_targets: usize,
}
impl EditHistory {
    pub(super) fn record(&mut self, scene: &Scene, before: &[(Entity, Transform)]) {
        let selected = before.iter().map(|&(e, _)| e).collect();
        let group: Vec<_> = before
            .iter()
            .map(|&(entity, local)| TransformChange {
                target: scene.entity_ref(entity).expect("validated selected entity"),
                parent: scene.parent(entity).and_then(|p| scene.persistent_id(p)),
                selected_ancestor: selected_ancestor(scene, entity, &selected)
                    .and_then(|e| scene.persistent_id(e)),
                before: local,
                after: scene.local_transform(entity).expect("published transform"),
            })
            .collect();
        if group.iter().all(|c| c.before == c.after) {
            return;
        }
        self.push(Change::Transforms(group));
    }
    pub(super) fn record_field(
        &mut self,
        target: EntityRef,
        field: &engine_scene::InspectedField,
        after: engine_scene::ComponentValue,
    ) {
        if field.value != after {
            self.push(Change::Field(FieldChange {
                target,
                type_name: field.type_name,
                field: field.field.name.clone(),
                before: field.value.clone(),
                after,
            }));
        }
    }
    pub(super) fn record_prefab(
        &mut self,
        snapshot: std::sync::Arc<engine_scene::PrefabEditSnapshot>,
        placed: bool,
    ) {
        self.push(Change::Prefab { snapshot, placed });
    }
    pub(super) fn prefab_step(
        &self,
        step: HistoryStep,
    ) -> Option<(std::sync::Arc<engine_scene::PrefabEditSnapshot>, bool)> {
        let index = match step {
            HistoryStep::Undo => self.cursor.checked_sub(1)?,
            HistoryStep::Redo => self.cursor,
        };
        match self.changes.get(index)? {
            Change::Prefab { snapshot, placed } => {
                Some((snapshot.clone(), *placed == (step == HistoryStep::Redo)))
            }
            _ => None,
        }
    }
    pub(super) fn finish_prefab(
        &mut self,
        step: HistoryStep,
        updated: std::sync::Arc<engine_scene::PrefabEditSnapshot>,
    ) {
        let index = match step {
            HistoryStep::Undo => self.cursor - 1,
            HistoryStep::Redo => self.cursor,
        };
        let Change::Prefab { snapshot, .. } = &mut self.changes[index] else {
            unreachable!("pending prefab owns history cursor")
        };
        *snapshot = updated;
        match step {
            HistoryStep::Undo => self.cursor -= 1,
            HistoryStep::Redo => self.cursor += 1,
        }
    }
    fn push(&mut self, group: Change) {
        while self.changes.len() > self.cursor {
            self.retained_targets -= self.changes.pop_back().unwrap().len();
        }
        // Always retain the newest complete gesture, even on a very large selection.
        while !self.changes.is_empty()
            && (self.changes.len() >= LIMIT || self.retained_targets + group.len() > 65_536)
        {
            self.retained_targets -= self.changes.pop_front().unwrap().len();
        }
        self.retained_targets += group.len();
        self.changes.push_back(group);
        self.cursor = self.changes.len();
    }
    pub(super) fn counts(&self) -> (usize, usize) {
        (self.cursor, self.changes.len() - self.cursor)
    }
    pub(super) fn apply(
        &mut self,
        scene: &mut Scene,
        step: HistoryStep,
        registered: impl FnOnce(engine_core::AssetId) -> bool,
    ) -> Result<Vec<EntityRef>, String> {
        let index = match step {
            HistoryStep::Undo => self.cursor.checked_sub(1).ok_or("Nothing to undo")?,
            HistoryStep::Redo => self.cursor,
        };
        let targets = match self.changes.get(index).ok_or("Nothing to redo")? {
            Change::Prefab { .. } => {
                return Err("Prefab history requires resource publication".into());
            }
            Change::Transforms(group) => Self::apply_transforms(group, scene, step)?,
            Change::Field(change) => {
                let entity = change
                    .target
                    .resolved(scene)
                    .ok_or("Edited entity is no longer in the scene")?;
                let (expected, next) = match step {
                    HistoryStep::Undo => (&change.after, &change.before),
                    HistoryStep::Redo => (&change.before, &change.after),
                };
                scene
                    .edit_game_field_with_assets(
                        entity,
                        change.type_name,
                        &change.field,
                        expected,
                        next,
                        registered,
                    )
                    .map_err(|e| e.to_string())?;
                vec![change.target.clone()]
            }
        };
        self.cursor = match step {
            HistoryStep::Undo => index,
            HistoryStep::Redo => index + 1,
        };
        Ok(targets)
    }
    fn apply_transforms(
        group: &[TransformChange],
        scene: &mut Scene,
        step: HistoryStep,
    ) -> Result<Vec<EntityRef>, String> {
        let mut edits = Vec::new();
        let entities = group
            .iter()
            .map(|change| {
                change
                    .target
                    .resolved(scene)
                    .ok_or("Edited entity is no longer in the scene")
            })
            .collect::<Result<Vec<_>, _>>()?;
        let selected = entities.iter().copied().collect();
        for (change, entity) in group.iter().zip(entities) {
            if selected_ancestor(scene, entity, &selected).and_then(|e| scene.persistent_id(e))
                != change.selected_ancestor
            {
                return Err("Selected hierarchy changed since the inspector edit".into());
            }

            let (expected, next) = match step {
                HistoryStep::Undo => (change.after, change.before),
                HistoryStep::Redo => (change.before, change.after),
            };
            if scene.parent(entity).and_then(|p| scene.persistent_id(p)) != change.parent {
                return Err("Edited entity has a different parent".into());
            }
            if scene.local_transform(entity) != Some(expected) {
                return Err("Entity transform changed since the inspector edit".into());
            }
            if expected != next {
                edits.push((entity, next));
            }
        }
        scene
            .try_set_disjoint_local_transforms(&edits)
            .map_err(|e| e.to_string())?;
        Ok(group.iter().map(|c| c.target.clone()).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::debug::{DebugEdit, DebugInspector};

    #[test]
    fn undo_preserves_redo_on_noop_or_failure_and_branches_on_a_real_change() {
        let mut inspector = DebugInspector::default();
        let mut scene = Scene::new();
        let parent = scene.spawn(Transform::default());
        let child = scene.spawn(Transform::default());
        inspector.selected = scene.entity_ref(child).into_iter().collect();
        let move_x = DebugEdit::Translate([1., 0., 0.]);
        let (_, after) = inspector.apply_edit(&mut scene, move_x).unwrap();
        inspector
            .apply_edit(&mut scene, DebugEdit::RotateY(0.7))
            .unwrap();
        assert_eq!(
            inspector
                .apply_history(&mut scene, HistoryStep::Undo)
                .unwrap()
                .1,
            after
        );
        inspector
            .apply_edit(&mut scene, DebugEdit::Translate([0.; 3]))
            .unwrap();
        assert!(
            inspector
                .apply_edit(&mut scene, DebugEdit::Translate([f32::NAN; 3]))
                .is_err()
        );
        assert_eq!(inspector.history.counts(), (1, 1));
        scene.set_parent(child, Some(parent)).unwrap();
        assert!(
            inspector
                .apply_history(&mut scene, HistoryStep::Redo)
                .is_err()
        );
        assert_eq!(scene.local_transform(child), Some(after));
        scene.set_parent(child, None).unwrap();
        let other = after.with_scale(2.);
        scene.try_set_local_transform(child, other).unwrap();
        assert!(
            inspector
                .apply_history(&mut scene, HistoryStep::Undo)
                .is_err()
        );
        assert_eq!(scene.local_transform(child), Some(other));
        assert_eq!(inspector.history.counts(), (1, 1));
        scene.try_set_local_transform(child, after).unwrap();
        inspector.selected = scene.entity_ref(parent).into_iter().collect();
        inspector
            .apply_history(&mut scene, HistoryStep::Redo)
            .unwrap();
        assert_eq!(inspector.selected_entity(&scene), Some(child));
        inspector
            .apply_history(&mut scene, HistoryStep::Undo)
            .unwrap();
        inspector.apply_edit(&mut scene, move_x).unwrap();
        assert!(
            inspector
                .apply_history(&mut scene, HistoryStep::Redo)
                .is_err()
        );
        let previous = scene.local_transform(child).unwrap();
        assert!(scene.despawn(child));
        let replacement = scene.spawn(previous);
        assert_eq!(replacement.index(), child.index());
        assert!(
            inspector
                .apply_history(&mut scene, HistoryStep::Undo)
                .is_err()
        );
        assert_eq!(scene.local_transform(replacement), Some(previous));
    }

    #[test]
    fn unloaded_target_can_be_undone_after_its_district_returns() {
        let mut scene = Scene::new();
        let root = scene.spawn(Transform::default());
        let id = scene.persistent_id(root).unwrap();
        let mut inspector = DebugInspector::default();
        inspector
            .apply_edit(&mut scene, DebugEdit::Translate([2., 0., 0.]))
            .unwrap();
        let doc = scene.unload_cell(id).unwrap();
        let neighbor = scene.spawn(Transform::default().with_translation([2., 0., 0.]));
        assert!(
            inspector
                .apply_history(&mut scene, HistoryStep::Undo)
                .is_err()
        );
        let returned = scene.load_cell(id, &doc, &Default::default()).unwrap();
        assert_ne!(root, returned);
        assert_eq!(
            inspector
                .apply_history(&mut scene, HistoryStep::Undo)
                .unwrap(),
            (returned, Transform::default())
        );
        assert_eq!(
            scene.local_transform(neighbor).unwrap().translation,
            [2., 0., 0.]
        );
    }

    #[test]
    fn bounded_history_replays_exact_accepted_transforms_and_resets_on_replacement() {
        let mut inspector = DebugInspector::default();
        let mut scene = Scene::new();
        let entity = scene.spawn(Transform::default().with_scale_xyz([1., 2., 3.]));
        let mut states = Vec::new();
        for _ in 0..LIMIT + 3 {
            states.push(
                inspector
                    .apply_edit(&mut scene, DebugEdit::RotateY(0.13))
                    .unwrap()
                    .1,
            );
        }
        assert_eq!(inspector.history.counts(), (LIMIT, 0));
        for transform in states[2..states.len() - 1].iter().rev() {
            assert_eq!(
                inspector
                    .apply_history(&mut scene, HistoryStep::Undo)
                    .unwrap()
                    .1,
                *transform
            );
        }
        assert!(
            inspector
                .apply_history(&mut scene, HistoryStep::Undo)
                .is_err()
        );
        for transform in &states[3..] {
            assert_eq!(
                inspector
                    .apply_history(&mut scene, HistoryStep::Redo)
                    .unwrap()
                    .1,
                *transform
            );
        }
        inspector.scene_replaced();
        assert_eq!(inspector.history.counts(), (0, 0));
        assert_eq!(scene.local_transform(entity), states.last().copied());
    }
}
