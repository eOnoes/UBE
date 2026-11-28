//! Strong scene material ownership and cached model/UV compatibility.
use engine_assets::{
    AssetRequest, AssetScope, AssetScopeMonitor, AssetServer, AssetState, Handle, MaterialAsset,
};
use engine_scene::{Entity, MaterialReference, Scene};
use std::{collections::HashMap, sync::Arc};

#[derive(Clone, Copy, Debug, Default)]
pub struct MaterialBindingStats {
    pub requested: usize,
    pub pending: usize,
    pub ready: usize,
    pub failed: usize,
}
#[derive(Clone, Default)]
struct Validation {
    model_key: Option<engine_assets::AssetKey>,
    layout: u64,
    required: u8,
    checked: bool,
    error: Option<Arc<str>>,
}
#[derive(Clone)]
struct Lease {
    reference: MaterialReference,
    handle: Handle<MaterialAsset>,
    validation: Validation,
    monitor: Option<AssetScopeMonitor>,
}
#[derive(Default)]
pub(crate) struct MaterialLeases {
    entries: HashMap<Entity, Lease>,
}
impl MaterialLeases {
    pub(crate) fn rebase(&self, live: &Self) -> Self {
        let mut entries = self.entries.clone();
        entries.extend(live.entries.clone());
        Self { entries }
    }
    pub fn sync(
        &mut self,
        scene: &Scene,
        server: &mut AssetServer,
        retry: bool,
    ) -> Result<(), String> {
        self.sync_selected(scene, server, retry, None, false)
    }
    pub fn sync_scoped(
        &mut self,
        scene: &Scene,
        server: &mut AssetServer,
        scope: &AssetScope,
    ) -> Result<(), String> {
        self.sync_selected(scene, server, false, Some(scope), false)
    }
    pub fn sync_watched(
        &mut self,
        scene: &Scene,
        server: &mut AssetServer,
        scope: &AssetScope,
    ) -> Result<(), String> {
        self.sync_selected(scene, server, false, Some(scope), true)
    }
    fn sync_selected(
        &mut self,
        scene: &Scene,
        server: &mut AssetServer,
        retry: bool,
        scope: Option<&AssetScope>,
        live: bool,
    ) -> Result<(), String> {
        self.entries
            .retain(|e, _| scene.material(*e).is_some() && scene.model(*e).is_some());
        let monitor = scope.map(AssetScope::monitor);
        let reusable = if live {
            self.entries
                .values()
                .filter(|l| l.monitor.as_ref().is_none_or(|m| !m.is_invalidated()))
                .map(|l| {
                    (
                        (l.reference.id(), l.reference.as_str().to_owned()),
                        (l.handle.clone(), l.monitor.clone()),
                    )
                })
                .collect::<HashMap<_, _>>()
        } else {
            HashMap::new()
        };
        for (entity, reference) in scene.components_in_slot_order::<MaterialReference>() {
            if scene.model(entity).is_none() {
                continue;
            }
            if self.entries.get(&entity).is_some_and(|l| {
                l.reference == *reference && (scope.is_none() || live || l.monitor == monitor)
            }) {
                continue;
            }
            let request = match reference.id() {
                Some(id) => AssetRequest::Id {
                    id,
                    path_hint: reference.as_str().into(),
                },
                None => reference.as_str().into(),
            };
            let (handle, selected_monitor) = if let Some(existing) =
                reusable.get(&(reference.id(), reference.as_str().to_owned()))
            {
                existing.clone()
            } else if let Some(scope) = scope {
                (server.load_scoped(scope, request)?, monitor.clone())
            } else {
                (
                    if retry {
                        server.retry_failed(request)
                    } else {
                        server.load(request)
                    },
                    None,
                )
            };
            if let Some(lease) = self.entries.get_mut(&entity)
                && lease.handle == handle
            {
                lease.reference = reference.clone();
                lease.monitor = selected_monitor;
                continue;
            }
            self.entries.insert(
                entity,
                Lease {
                    reference: reference.clone(),
                    handle,
                    validation: Default::default(),
                    monitor: selected_monitor,
                },
            );
        }
        Ok(())
    }
    pub fn needs_sync(&self, scene: &Scene) -> bool {
        scene
            .material_entities()
            .iter()
            .copied()
            .any(|e| scene.model(e).is_some() && !self.matches_reference(e, scene))
    }
    pub fn invalidation_tokens(&self) -> Vec<(engine_assets::AssetKey, u64)> {
        self.entries
            .values()
            .filter_map(|l| {
                l.monitor
                    .as_ref()
                    .map(|m| (l.handle.key(), m.invalidation_generation()))
            })
            .collect()
    }
    pub fn handle(&self, entity: Entity) -> Option<&Handle<MaterialAsset>> {
        self.entries.get(&entity).map(|l| &l.handle)
    }
    pub fn matches_reference(&self, entity: Entity, scene: &Scene) -> bool {
        self.entries
            .get(&entity)
            .is_some_and(|l| Some(&l.reference) == scene.material(entity))
    }
    pub fn all_loaded(&self, server: &AssetServer) -> Result<bool, String> {
        let mut ready = true;
        for lease in self.entries.values() {
            match server.state(&lease.handle) {
                Some(AssetState::Ready) => {}
                Some(AssetState::Failed(error)) => {
                    return Err(format!("material {}: {error}", lease.reference.as_str()));
                }
                _ => ready = false,
            }
        }
        Ok(ready)
    }
    pub fn refresh<'a>(
        &mut self,
        scene: &Scene,
        server: &AssetServer,
        model: impl Fn(Entity) -> Option<&'a crate::asset_runtime::ModelHandle>,
        strict: bool,
    ) -> Result<(), String> {
        if self.entries.is_empty() {
            return Ok(());
        }
        for entity in scene.entities() {
            let Some(lease) = self.entries.get_mut(&entity) else {
                continue;
            };
            let Some(handle) = model(entity) else {
                lease.validation = Default::default();
                continue;
            };
            if let Some(AssetState::Failed(error)) = handle.state(server) {
                lease.validation = Validation {
                    error: Some(error),
                    ..Default::default()
                };
                continue;
            }
            let Some(layout) = handle.with_geometry(server, |m| m.graph.layout_id()) else {
                lease.validation = Default::default();
                continue;
            };
            let Some(required) =
                server.with_ready(&lease.handle, |m| m.material.required_uv_sets())
            else {
                lease.validation = Default::default();
                continue;
            };
            if lease.validation.checked
                && lease.validation.model_key == Some(handle.key())
                && lease.validation.layout == layout
                && lease.validation.required == required
            {
                continue;
            }
            let compatible = handle
                .with_geometry(server, |m| {
                    !m.meshes.is_empty()
                        && m.meshes.iter().all(|p| p.uv_sets & required == required)
                })
                .unwrap();
            let error = (!compatible).then(|| {
                Arc::<str>::from(format!(
                    "material {} requires UV mask {required:#x}, unavailable on the target model",
                    lease.reference.as_str()
                ))
            });
            if let Some(error) = &error {
                tracing::warn!(?entity,%error,"scene material override rejected; using checker");
            }
            lease.validation = Validation {
                model_key: Some(handle.key()),
                layout,
                required,
                checked: true,
                error,
            };
        }
        if strict
            && let Some(error) = self
                .entries
                .values()
                .find_map(|l| l.validation.error.as_ref())
        {
            return Err(error.to_string());
        }
        Ok(())
    }
    pub fn state(&self, entity: Entity, server: &AssetServer) -> Option<AssetState> {
        let lease = self.entries.get(&entity)?;
        if let Some(AssetState::Failed(error)) = server.state(&lease.handle) {
            return Some(AssetState::Failed(error));
        }
        if let Some(error) = &lease.validation.error {
            return Some(AssetState::Failed(error.clone()));
        }
        Some(
            if lease.validation.checked && server.state(&lease.handle) == Some(AssetState::Ready) {
                AssetState::Ready
            } else {
                AssetState::Pending
            },
        )
    }
    pub fn stats(&self, server: &AssetServer) -> MaterialBindingStats {
        let mut stats = MaterialBindingStats {
            requested: self.entries.len(),
            ..Default::default()
        };
        for &entity in self.entries.keys() {
            match self.state(entity, server) {
                Some(AssetState::Ready) => stats.ready += 1,
                Some(AssetState::Failed(_)) => stats.failed += 1,
                _ => stats.pending += 1,
            }
        }
        stats
    }
    pub fn binding(
        &self,
        entity: Entity,
        server: &AssetServer,
        model_ready: impl FnOnce() -> bool,
        renderer: &engine_render::Renderer,
    ) -> Option<engine_render::MaterialToken> {
        let lease = self.entries.get(&entity)?;
        if !model_ready() {
            return None;
        }
        if self.state(entity, server) == Some(AssetState::Ready) {
            renderer
                .material_binding(lease.handle.key())
                .or(Some(renderer.placeholder_material()))
        } else {
            Some(renderer.placeholder_material())
        }
    }
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}
