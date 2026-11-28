use super::*;
use std::sync::{RwLock, RwLockReadGuard};
#[cfg(test)]
mod tests;

/// Root depth is zero; a live entity can have at most64 ancestors.
pub const MAX_HIERARCHY_DEPTH: usize = 64;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum KeepTransform {
    #[default]
    Local,
    World,
}

/// Cumulative derived-cache work plus the current coalesced pending count.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WorldTransformStats {
    pub updates: u64,
    pub recomputed: u64,
    pub pending: usize,
}

/// Cumulative removal and hierarchy-unlink work. Map operations count entry lookups, not
/// internal hash probes/comparisons or destructors for game-owned values.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RemovalStats {
    pub visited: u64,
    pub child_edges: u64,
    pub removed: u64,
    pub sibling_unlinks: u64,
    pub sibling_moves: u64,
    pub component_stores: u64,
    pub prefab_lookups: u64,
    pub prefab_members: u64,
    pub prefab_instances: u64,
    pub deferred_lookups: u64,
}

#[derive(Clone, Debug, Default)]
struct Entry {
    generation: u32,
    matrix: Option<Mat4>,
}
#[derive(Clone, Debug, Default)]
struct State {
    entries: Vec<Entry>,
    dirty: HashSet<Entity>,
    scratch: Vec<Entity>,
    updates: u64,
    recomputed: u64,
    removals: RemovalStats,
}
impl State {
    fn matrix(&self, entity: Entity) -> Option<Mat4> {
        let entry = self.entries.get(entity.index as usize)?;
        (entry.generation == entity.generation)
            .then_some(entry.matrix)
            .flatten()
    }
    fn stats(&self) -> WorldTransformStats {
        WorldTransformStats {
            updates: self.updates,
            recomputed: self.recomputed,
            pending: self.dirty.len(),
        }
    }
}
#[derive(Debug, Default)]
pub(crate) struct WorldCache(RwLock<State>);
impl Clone for WorldCache {
    fn clone(&self) -> Self {
        Self(RwLock::new(self.read().clone()))
    }
}
impl WorldCache {
    fn read(&self) -> RwLockReadGuard<'_, State> {
        self.0
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    fn state_mut(&mut self) -> &mut State {
        self.0
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub(crate) fn spawn(&mut self, entity: Entity) {
        let state = self.state_mut();
        state.entries.resize_with(
            state.entries.len().max(entity.index as usize + 1),
            Entry::default,
        );
        state.entries[entity.index as usize] = Entry {
            generation: entity.generation,
            matrix: None,
        };
        state.dirty.insert(entity);
    }
    pub(crate) fn mark(&mut self, entity: Entity) {
        self.state_mut().dirty.insert(entity);
    }
    fn remove(&mut self, entity: Entity) {
        let state = self.state_mut();
        state.dirty.remove(&entity);
        if let Some(entry) = state.entries.get_mut(entity.index as usize) {
            entry.matrix = None;
        }
    }
}

struct ParentEdit {
    child: Entity,
    parent: Option<Entity>,
    local: Transform,
    depth: u8,
    descendants: Vec<(Entity, u8)>,
}

impl Scene {
    /// Borrowed child storage. Order is deterministic for the same mutations,
    /// but unlinking swaps in the last sibling; insertion order is not retained.
    /// Sort persistent identities separately when authoring order matters.
    pub fn children(&self, entity: Entity) -> Option<&[Entity]> {
        self.node(entity).map(|n| n.children.as_slice())
    }
    pub fn hierarchy_depth(&self, entity: Entity) -> Option<usize> {
        self.node(entity).map(|n| usize::from(n.depth))
    }
    pub fn world_transform_stats(&self) -> WorldTransformStats {
        self.world_cache.read().stats()
    }
    pub fn removal_stats(&self) -> RemovalStats {
        self.world_cache.read().removals
    }

    /// Flushes coalesced affected branches root-first. Cached reads also flush on
    /// demand, so existing callers cannot observe a stale world transform.
    pub fn update_world_transforms(&self) -> WorldTransformStats {
        let mut state = self
            .world_cache
            .0
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.dirty.is_empty() {
            return state.stats();
        }
        let mut pending = std::mem::take(&mut state.scratch);
        pending.clear();
        pending.extend(state.dirty.drain());
        pending.sort_unstable_by_key(|e| self.node(*e).map(|n| n.depth));
        for entity in pending.iter().copied() {
            let Some(node) = self.node(entity) else {
                continue;
            };
            let world = match node.parent {
                None if node.depth == 0 => Some(node.local.matrix()),
                Some(parent)
                    if self
                        .node(parent)
                        .is_some_and(|p| usize::from(p.depth) + 1 == usize::from(node.depth)) =>
                {
                    state
                        .matrix(parent)
                        .map(|world| world * node.local.matrix())
                }
                _ => None,
            };
            state.entries[entity.index as usize].matrix = world;
            state.recomputed = state.recomputed.saturating_add(1);
        }
        pending.clear();
        state.scratch = pending;
        state.updates = state.updates.saturating_add(1);
        state.stats()
    }

    /// Fill a reusable buffer with live model, unavailable-prefab and light
    /// matrices in slot order. The whole snapshot observes one hierarchy flush.
    pub fn collect_presentation_transforms(&self, out: &mut Vec<(Entity, [[f32; 4]; 4])>) {
        self.update_world_transforms();
        let state = self.world_cache.read();
        let models = self.runtime_components.store::<ModelReference>();
        let lights = self.runtime_components.store::<SceneLight>();
        out.clear();
        for (index, slot) in self.slots.iter().enumerate() {
            if slot.node.is_none() {
                continue;
            }
            let entity = Entity {
                index: index as u32,
                generation: slot.generation,
            };
            if (models.is_some_and(|s| s.get(entity).is_some())
                || lights.is_some_and(|s| s.get(entity).is_some())
                || self.prefab_unavailable(entity).is_some())
                && let Some(matrix) = state.matrix(entity)
            {
                out.push((entity, matrix.to_cols_array_2d()));
            }
        }
    }

    /// Constant-time generation-checked cache access after pending branch work.
    /// No ancestor traversal or recursive evaluation occurs on reads.
    pub fn world_matrix(&self, entity: Entity) -> Option<[[f32; 4]; 4]> {
        self.node(entity)?;
        {
            let state = self.world_cache.read();
            if state.dirty.is_empty() {
                return state.matrix(entity).map(|m| m.to_cols_array_2d());
            }
        }
        self.update_world_transforms();
        self.world_cache
            .read()
            .matrix(entity)
            .map(|m| m.to_cols_array_2d())
    }

    /// Compatibility parenting preserves the local transform.
    pub fn set_parent(&mut self, child: Entity, parent: Option<Entity>) -> Result<(), SceneError> {
        self.set_parent_with_mode(child, parent, KeepTransform::Local)
    }
    pub fn set_parent_with_mode(
        &mut self,
        child: Entity,
        parent: Option<Entity>,
        keep: KeepTransform,
    ) -> Result<(), SceneError> {
        if self.node(child).ok_or(SceneError::MissingChild)?.parent == parent {
            self.clear_deferred_prefab_parent(child);
            return Ok(());
        }
        let edit = self.prepare_parent_edit(child, parent, keep)?;
        self.publish_parent_edit(edit);
        self.clear_deferred_prefab_parent(child);
        Ok(())
    }
    pub(super) fn local_from_world(
        &self,
        parent: Option<Entity>,
        world: Mat4,
    ) -> Result<Transform, SceneError> {
        let local = if let Some(parent) = parent {
            let matrix = Mat4::from_cols_array_2d(
                &self
                    .world_matrix(parent)
                    .ok_or(SceneError::UnrepresentableTransform)?,
            );
            let determinant = matrix.determinant();
            if !determinant.is_finite() || determinant <= 0. {
                return Err(SceneError::UnrepresentableTransform);
            }
            matrix.inverse() * world
        } else {
            world
        };
        Transform::from_trs_matrix(local)
    }

    fn prepare_parent_edit(
        &self,
        child: Entity,
        parent: Option<Entity>,
        keep: KeepTransform,
    ) -> Result<ParentEdit, SceneError> {
        let node = self.node(child).ok_or(SceneError::MissingChild)?;
        let depth = if let Some(parent) = parent {
            let parent_node = self.node(parent).ok_or(SceneError::MissingParent)?;
            if child == parent || self.is_ancestor(child, parent) {
                return Err(SceneError::Cycle);
            }
            usize::from(parent_node.depth) + 1
        } else {
            0
        };
        if depth > MAX_HIERARCHY_DEPTH {
            return Err(SceneError::DepthLimit);
        }
        // A newly imported prop normally has no children. The root edit itself
        // carries its depth, so linking that prop needs no traversal allocation.
        let mut descendants = Vec::new();
        if !node.children.is_empty() {
            for entity in self.subtree(child).into_iter().skip(1) {
                let relative =
                    usize::from(self.node(entity).ok_or(SceneError::MissingChild)?.depth)
                        .checked_sub(usize::from(node.depth))
                        .ok_or(SceneError::Cycle)?;
                let next_depth = depth + relative;
                if next_depth > MAX_HIERARCHY_DEPTH {
                    return Err(SceneError::DepthLimit);
                }
                descendants.push((entity, next_depth as u8));
            }
        }
        let local = match keep {
            KeepTransform::Local => node.local,
            KeepTransform::World => {
                let world = Mat4::from_cols_array_2d(
                    &self
                        .world_matrix(child)
                        .ok_or(SceneError::UnrepresentableTransform)?,
                );
                self.local_from_world(parent, world)?
            }
        };
        self.validate_body_subtree(child, parent, local)
            .map_err(|_| SceneError::UnrepresentableTransform)?;
        Ok(ParentEdit {
            child,
            parent,
            local,
            depth: depth as u8,
            descendants,
        })
    }
    fn publish_parent_edit(&mut self, edit: ParentEdit) {
        self.unlink_child(edit.child);
        let parent_index = edit.parent.map_or(0, |parent| {
            let new = self.node_mut(parent).expect("preflighted parent");
            let index = new.children.len();
            new.children.push(edit.child);
            index
        });
        let node = self.node_mut(edit.child).expect("preflighted child");
        node.parent = edit.parent;
        node.parent_index = parent_index;
        node.local = edit.local;
        for (entity, depth) in std::iter::once((edit.child, edit.depth)).chain(edit.descendants) {
            self.node_mut(entity).expect("preflighted descendant").depth = depth;
            self.world_cache.mark(entity);
            if self.has_collider(entity) {
                self.physics_dirty.insert(entity);
            }
        }
    }

    fn unlink_child(&mut self, child: Entity) {
        let Some((parent, index)) = self
            .node(child)
            .and_then(|n| n.parent.map(|parent| (parent, n.parent_index)))
        else {
            return;
        };
        let Some(parent) = self.node_mut(parent) else {
            return;
        };
        // Only internal code can write these links. Do not panic on a broken
        // diagnostic fixture; never scan unrelated siblings to repair it.
        if parent.children.get(index) != Some(&child) {
            return;
        }
        parent.children.swap_remove(index);
        let moved = parent.children.get(index).copied();
        if let Some(moved) = moved {
            self.node_mut(moved).expect("live sibling").parent_index = index;
            let count = &mut self.world_cache.state_mut().removals.sibling_moves;
            *count = count.saturating_add(1);
        }
        let node = self.node_mut(child).expect("live child");
        node.parent = None;
        node.parent_index = 0;
        let count = &mut self.world_cache.state_mut().removals.sibling_unlinks;
        *count = count.saturating_add(1);
    }

    /// Legacy removal detaches direct children while retaining their locals.
    pub fn despawn(&mut self, entity: Entity) -> bool {
        self.despawn_with_mode(entity, KeepTransform::Local)
            .unwrap_or(false)
    }
    /// Stages every child detach before removing anything; a failed keep-world
    /// conversion preserves all entities, components and parent links.
    pub fn despawn_with_mode(
        &mut self,
        entity: Entity,
        keep: KeepTransform,
    ) -> Result<bool, SceneError> {
        let Some(node) = self.node(entity) else {
            return Ok(false);
        };
        let edits = node
            .children
            .iter()
            .map(|child| self.prepare_parent_edit(*child, None, keep))
            .collect::<Result<Vec<_>, _>>()?;
        // Every conversion succeeded before publication. Indexed unlinking
        // repairs the moved sibling's index after each constant-time detach.
        for edit in edits {
            self.publish_parent_edit(edit);
        }
        self.despawn_recursive(entity);
        Ok(true)
    }
    /// Removes the complete branch iteratively, including all typed data. Does
    /// not invert/decompose transforms and remains usable for extreme worlds.
    pub fn despawn_recursive(&mut self, entity: Entity) -> usize {
        if self.node(entity).is_none() {
            return 0;
        }
        let mut pending = vec![entity];
        let mut affected = Vec::new();
        while let Some(current) = pending.pop() {
            let count = &mut self.world_cache.state_mut().removals.visited;
            *count = count.saturating_add(1);
            if let Some(node) = self.node(current) {
                pending.extend(node.children.iter().copied());
                let edges = node.children.len() as u64;
                let count = &mut self.world_cache.state_mut().removals.child_edges;
                *count = count.saturating_add(edges);
                affected.push(current);
            }
        }
        self.unlink_child(entity);
        for entity in affected.iter().copied().rev() {
            if let Some(id) = self.persistent_id(entity) {
                let (lookups, member, instance) = self.prefab_instances.remove_identity(id);
                let stats = &mut self.world_cache.state_mut().removals;
                stats.prefab_lookups = stats.prefab_lookups.saturating_add(lookups);
                stats.prefab_members = stats.prefab_members.saturating_add(u64::from(member));
                stats.prefab_instances = stats.prefab_instances.saturating_add(u64::from(instance));
                stats.deferred_lookups = stats.deferred_lookups.saturating_add(1);
                self.identities.live.remove(&id);
            }
            if self.has_collider(entity) {
                self.physics_dirty.insert(entity);
            }
            self.world_cache.remove(entity);
            let slot = &mut self.slots[entity.index as usize];
            slot.node = None;
            let reusable = slot.generation.checked_add(1);
            if let Some(next) = reusable {
                slot.generation = next;
            }
            let stores = self.runtime_components.remove_entity(entity);
            let stats = &mut self.world_cache.state_mut().removals;
            stats.component_stores = stats.component_stores.saturating_add(stores as u64);
            stats.removed = stats.removed.saturating_add(1);
            self.teleported.remove(&entity);
            if reusable.is_some() {
                self.vacant.push(entity.index);
            }
        }
        affected.len()
    }
    pub(crate) fn mark_transform_subtree(&mut self, root: Entity) {
        for entity in self.subtree(root) {
            self.world_cache.mark(entity);
            if self.has_collider(entity) {
                self.physics_dirty.insert(entity);
            }
        }
    }
}

impl Transform {
    pub(crate) fn from_trs_matrix(matrix: Mat4) -> Result<Self, SceneError> {
        let determinant = matrix.determinant();
        if !matrix.is_finite() || !determinant.is_finite() || determinant <= 0. {
            return Err(SceneError::UnrepresentableTransform);
        }
        let (scale, rotation, translation) = matrix.to_scale_rotation_translation();
        let candidate = Self {
            scale: scale.to_array(),
            rotation: rotation.to_array(),
            translation: translation.to_array(),
        };
        candidate
            .validate()
            .map_err(|_| SceneError::UnrepresentableTransform)?;
        let reconstructed = candidate.matrix().to_cols_array();
        let original = matrix.to_cols_array();
        for column in 0..4 {
            let bound = if column == 3 {
                translation.abs().max_element().max(1.)
            } else {
                scale[column].abs()
            };
            for row in 0..4 {
                if (original[column * 4 + row] - reconstructed[column * 4 + row]).abs()
                    > 64. * f32::EPSILON * bound
                {
                    return Err(SceneError::UnrepresentableTransform);
                }
            }
        }
        Ok(candidate)
    }
}
