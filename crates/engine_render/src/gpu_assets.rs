//! Surface-independent owner used by Renderer and the native resource diagnostic.
use crate::{
    RenderError, SharedResourceStats,
    model::{self, TexturedModel},
    pipeline::GeometryPipeline,
    shared_resources, upload,
};
use engine_assets::{
    AssetKey, AssetPayload, AssetUploader, ResidentAsset, StaticModel, UploadAllowance, UploadStep,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
#[derive(Default)]
pub(crate) struct GpuAssets {
    pub(crate) models: HashMap<usize, TexturedModel>,
    pub(crate) next_model: usize,
    pub(crate) uploads: HashMap<AssetKey, upload::ModelUpload>,
    pub(crate) managed: HashMap<AssetKey, usize>,
    pub(crate) character_templates: HashMap<usize, (u64, Rc<crate::skinning::SharedSkin>)>,
    // Actor index -> (owning server, template index). Retiring a revision also retires its palettes.
    pub(crate) managed_actors: HashMap<usize, (u64, usize)>,
    pub(crate) managed_textures: HashMap<AssetKey, Rc<model::GpuTexture>>,
    pub(crate) managed_materials: HashMap<AssetKey, Rc<model::GpuMaterial>>,
    pub(crate) resources: shared_resources::ResourcePool,
    pub(crate) resource_stats_cache: RefCell<HashMap<u64, SharedResourceStats>>,
}
impl GpuAssets {
    pub(crate) fn store_model(&mut self, model: TexturedModel) -> Result<usize, RenderError> {
        let index = self.next_model;
        self.next_model = self
            .next_model
            .checked_add(1)
            .ok_or_else(|| RenderError::Gpu("model token space exhausted".into()))?;
        self.models.insert(index, model);
        Ok(index)
    }
    pub fn managed_resource_stats(&self, server_id: u64) -> SharedResourceStats {
        if let Some(stats) = self.resource_stats_cache.borrow().get(&server_id) {
            return *stats;
        }
        let mut f = shared_resources::Footprint::default();
        for (key, index) in &self.managed {
            if key.server_id() == server_id
                && let Some(m) = self.models.get(index)
            {
                f.geometry(&m.primitives);
                if let Some((_, skin)) = self.character_templates.get(index) {
                    f.stats.logical_gpu_bytes += skin.weight_bytes();
                }
            }
        }
        for (actor, (owner, _)) in &self.managed_actors {
            if *owner == server_id {
                f.stats.logical_gpu_bytes += self.models[actor].gpu_bytes;
            }
        }
        for (key, image) in &self.managed_textures {
            if key.server_id() == server_id {
                f.image(image);
            }
        }
        for (key, material) in &self.managed_materials {
            if key.server_id() == server_id {
                f.material(material);
            }
        }
        for (key, upload) in &self.uploads {
            if key.server_id() == server_id {
                upload.footprint(&mut f);
            }
        }
        let mut cache = self.resource_stats_cache.borrow_mut();
        if cache.len() >= 256 {
            cache.clear();
        }
        cache.insert(server_id, f.stats);
        f.stats
    }
}
pub(crate) struct GpuUploader<'a> {
    pub state: &'a mut GpuAssets,
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub geometry: &'a GeometryPipeline,
}
fn model_geometry(payload: &AssetPayload) -> Option<&StaticModel> {
    payload.downcast_ref::<StaticModel>().or_else(|| {
        payload
            .downcast_ref::<std::sync::Arc<engine_assets::rig::AnimatedModel>>()
            .map(|m| m.geometry())
    })
}

impl GpuUploader<'_> {
    fn prepare_upload(
        &mut self,
        key: AssetKey,
        payload: &AssetPayload,
    ) -> Result<&mut upload::ModelUpload, String> {
        use std::collections::hash_map::Entry;
        match self.state.uploads.entry(key) {
            Entry::Occupied(e) => Ok(e.into_mut()),
            Entry::Vacant(e) => {
                let upload = if let Some(rig) =
                    payload.downcast_ref::<std::sync::Arc<engine_assets::rig::AnimatedModel>>()
                {
                    upload::ModelUpload::character(rig, self.device)
                } else if let Some(m) = payload.downcast_ref::<StaticModel>() {
                    upload::ModelUpload::new(m, self.device)
                } else if let Some(t) = payload.downcast_ref::<engine_assets::TextureAsset>() {
                    upload::ModelUpload::texture(t, self.device)
                } else if let Some(m) = payload.downcast_ref::<engine_assets::MaterialAsset>() {
                    upload::ModelUpload::material(m, self.device)
                } else {
                    return Err(
                        "renderer supports model, character, texture and material payloads".into(),
                    );
                }
                .map_err(|e| e.to_string())?;
                Ok(e.insert(upload))
            }
        }
    }
}
impl AssetUploader for GpuUploader<'_> {
    fn transfer_bytes(&mut self, key: AssetKey, payload: &AssetPayload) -> Result<usize, String> {
        if payload
            .downcast_ref::<engine_assets::PrefabAsset>()
            .is_some()
            || payload
                .downcast_ref::<std::sync::Arc<engine_scene::DecodedCellFile>>()
                .is_some()
        {
            return Ok(0);
        }
        let device = self.device;
        Ok(self
            .prepare_upload(key, payload)?
            .transfer_bytes(model_geometry(payload), device))
    }
    fn step(
        &mut self,
        key: AssetKey,
        payload: &AssetPayload,
        allowance: UploadAllowance,
    ) -> Result<UploadStep, String> {
        if payload
            .downcast_ref::<engine_assets::PrefabAsset>()
            .is_some()
            || payload
                .downcast_ref::<std::sync::Arc<engine_scene::DecodedCellFile>>()
                .is_some()
        {
            return Ok(UploadStep {
                bytes: 0,
                reused_bytes: 0,
                pending_gpu_bytes: 0,
                ready: Some(ResidentAsset {
                    token: 0,
                    gpu_bytes: 0,
                }),
            });
        }
        self.state
            .resource_stats_cache
            .get_mut()
            .remove(&key.server_id());
        let model = model_geometry(payload);
        self.prepare_upload(key, payload)?;
        let upload = self.state.uploads.get_mut(&key).unwrap();
        let progress = upload
            .step(
                self.device,
                self.queue,
                self.geometry,
                model,
                &mut self.state.resources,
                allowance,
            )
            .map_err(|e| e.to_string())?;
        let gpu_bytes = upload.gpu_bytes;
        let ready = if upload.complete() {
            let mut upload = self.state.uploads.remove(&key).unwrap();
            let token = match upload.kind {
                upload::UploadKind::Model => {
                    let skin = upload.take_skin().map_err(|e| e.to_string())?;
                    let index = self
                        .state
                        .store_model(upload.finish())
                        .map_err(|e| e.to_string())?;
                    if let Some(skin) = skin {
                        self.state
                            .character_templates
                            .insert(index, (key.server_id(), skin));
                    }
                    self.state.managed.insert(key, index);
                    index as u64
                }
                upload::UploadKind::Texture => {
                    let image = upload.finish_texture();
                    let token = image.id;
                    self.state.managed_textures.insert(key, image);
                    token
                }
                upload::UploadKind::Material => {
                    let material = upload.finish_material();
                    let token = material.token.0.get();
                    self.state.managed_materials.insert(key, material);
                    token
                }
            };
            Some(ResidentAsset { token, gpu_bytes })
        } else {
            None
        };
        Ok(UploadStep {
            bytes: progress.bytes,
            reused_bytes: progress.reused,
            pending_gpu_bytes: if ready.is_some() { 0 } else { gpu_bytes },
            ready,
        })
    }
    fn discard(&mut self, key: AssetKey, _: Option<ResidentAsset>) {
        self.state
            .resource_stats_cache
            .get_mut()
            .remove(&key.server_id());
        self.state.uploads.remove(&key);
        self.state.managed_textures.remove(&key);
        self.state.managed_materials.remove(&key);
        if let Some(index) = self.state.managed.remove(&key) {
            if self.state.character_templates.remove(&index).is_some() {
                self.state.managed_actors.retain(|actor, (_, template)| {
                    if *template != index {
                        return true;
                    }
                    self.state.models.remove(actor);
                    false
                });
            }
            self.state.models.remove(&index);
        }
    }
    fn supports_reuse(&self) -> bool {
        true
    }
    fn promote(
        &mut self,
        current: AssetKey,
        replacement: AssetKey,
        previous: Option<ResidentAsset>,
    ) -> AssetKey {
        self.discard(current, previous);
        if let Some(model) = self.state.managed.remove(&replacement) {
            self.state.managed.insert(current, model);
        }
        if let Some(image) = self.state.managed_textures.remove(&replacement) {
            self.state.managed_textures.insert(current, image);
        }
        if let Some(material) = self.state.managed_materials.remove(&replacement) {
            self.state.managed_materials.insert(current, material);
        }
        current
    }
    fn managed_gpu_bytes(&self, server_id: u64) -> Option<usize> {
        Some(
            self.state
                .managed_resource_stats(server_id)
                .logical_gpu_bytes,
        )
    }
}
