//! Private resource attempts rebased on the latest game at command publication.
use super::*;
use crate::gameplay_context::{CommandError, CommandOutcome, invalid};

pub(crate) struct ResourceAttempt {
    scope: AssetScope,
    leases: SceneLeases,
}
impl ResourceAttempt {
    pub(crate) fn loaded(&self, assets: &RuntimeAssets) -> bool {
        // Failed attempts must reach commit so they can report their error.
        self.scope.is_invalidated()
            || (self.leases.all_ready(&assets.server).unwrap_or(true)
                && self.leases.meshes.work_ready())
    }
}
impl RuntimeAssets {
    pub(crate) fn prepare_command(
        &mut self,
        scene: &mut Scene,
        attempt: &mut Option<Box<ResourceAttempt>>,
        edit: impl FnOnce(&mut Scene) -> Result<CommandOutcome, CommandError>,
    ) -> Result<Option<CommandOutcome>, CommandError> {
        self.prepare_editor_command(scene, attempt, edit, |_, outcome| Ok(outcome))
    }

    pub(crate) fn prepare_editor_command<T, U>(
        &mut self,
        scene: &mut Scene,
        attempt: &mut Option<Box<ResourceAttempt>>,
        edit: impl FnOnce(&mut Scene) -> Result<T, CommandError>,
        verify: impl FnOnce(&Scene, T) -> Result<U, CommandError>,
    ) -> Result<Option<U>, CommandError> {
        if attempt.as_ref().is_some_and(|a| a.scope.is_invalidated()) {
            *attempt = None;
        }
        if attempt.is_none() {
            *attempt = Some(Box::new(ResourceAttempt {
                scope: self.server.create_scope().map_err(invalid)?,
                leases: SceneLeases::default(),
            }));
        }
        let previous = attempt.as_mut().expect("initialized resource attempt");
        let mut candidate = scene.resource_candidate();
        let outcome = edit(&mut candidate)?;
        enrich_scene(&mut candidate, previous.scope.registry()).map_err(invalid)?;
        // Retain existing committed versions. The previous attempt stays alive
        // through synchronization, so a changed target's ready scoped handle
        // survives rebasing even when its old live binding takes precedence.
        let mut leases = previous.leases.rebase(&self.live).map_err(invalid)?;
        leases
            .sync_selected(
                &candidate,
                &mut self.server,
                false,
                Some(&previous.scope),
                true,
            )
            .map_err(invalid)?;
        if !leases.all_ready(&self.server).map_err(invalid)? {
            previous.leases = leases;
            return Ok(None);
        }
        leases
            .refresh_poses(&candidate, &self.server, true)
            .map_err(invalid)?;
        leases
            .refresh_materials(&candidate, &self.server, true)
            .map_err(invalid)?;
        if !leases
            .meshes
            .refresh(&mut candidate, &self.server, true, &mut self.mesh_work)
            .map_err(invalid)?
        {
            previous.leases = leases;
            return Ok(None);
        }
        if !leases
            .scene_ready(&candidate, &self.server)
            .map_err(invalid)?
        {
            previous.leases = leases;
            return Ok(None);
        }
        candidate
            .require_resolved_mesh_colliders()
            .map_err(invalid)?;
        if previous.scope.is_invalidated() {
            *attempt = None;
            return Ok(None);
        }
        // The scope uses the working registry. Adopting it would unnecessarily
        // invalidate other committed scopes, so publish only scene + ownership.
        let outcome = verify(&candidate, outcome)?;
        self.live = leases;
        *scene = candidate;
        Ok(Some(outcome))
    }
}
