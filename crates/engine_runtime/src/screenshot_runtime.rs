//! Exact current scene extraction for production/native and offscreen capture backends.
use crate::{
    asset_runtime::RuntimeAssets,
    playtest::{PlaytestError, live::Session},
    *,
};
pub(crate) trait Backend {
    fn lighting(&mut self, lighting: &engine_render::SceneLighting);
    fn present_characters(
        &mut self,
        assets: &mut RuntimeAssets,
        scene: &Scene,
    ) -> Result<(), String>;
    fn material(&self, key: engine_assets::AssetKey) -> Option<engine_render::MaterialToken>;
    fn capture(
        &mut self,
        camera: &engine_render::Camera,
        items: engine_render::RenderItems<'_>,
        width: u32,
        height: u32,
    ) -> Result<engine_render::CapturedFrame, String>;
}
impl Backend for engine_render::Renderer {
    fn lighting(&mut self, lighting: &engine_render::SceneLighting) {
        self.set_scene_lighting(lighting);
    }
    fn present_characters(
        &mut self,
        assets: &mut RuntimeAssets,
        scene: &Scene,
    ) -> Result<(), String> {
        assets.present_characters(scene, 1., self, true)
    }
    fn material(&self, key: engine_assets::AssetKey) -> Option<engine_render::MaterialToken> {
        self.material_binding(key)
    }
    fn capture(
        &mut self,
        camera: &engine_render::Camera,
        items: engine_render::RenderItems<'_>,
        width: u32,
        height: u32,
    ) -> Result<engine_render::CapturedFrame, String> {
        self.capture_items(camera, items, width, height, &[])
            .map_err(|e| e.to_string())
    }
}
#[cfg(any(feature = "playtest-headless", all(test, feature = "resource-churn")))]
pub(crate) struct Offscreen<'a> {
    pub host: &'a mut engine_render::HeadlessAssetHost,
    pub clear: [f64; 4],
}
#[cfg(any(feature = "playtest-headless", all(test, feature = "resource-churn")))]
impl Backend for Offscreen<'_> {
    fn lighting(&mut self, lighting: &engine_render::SceneLighting) {
        self.host.set_scene_lighting(lighting);
    }
    fn present_characters(
        &mut self,
        assets: &mut RuntimeAssets,
        scene: &Scene,
    ) -> Result<(), String> {
        assets.present_characters(scene, 1., self.host, true)
    }
    fn material(&self, key: engine_assets::AssetKey) -> Option<engine_render::MaterialToken> {
        self.host.material_binding(key)
    }
    fn capture(
        &mut self,
        camera: &engine_render::Camera,
        items: engine_render::RenderItems<'_>,
        width: u32,
        height: u32,
    ) -> Result<engine_render::CapturedFrame, String> {
        self.host
            .capture_items(camera, items, width, height, self.clear, &[])
    }
}
pub(crate) fn process(
    session: &mut Session,
    scene: &Scene,
    subject_owner: Option<Entity>,
    assets: &mut RuntimeAssets,
    backend: &mut impl Backend,
) -> Result<bool, PlaytestError> {
    let result = process_inner(session, scene, subject_owner, assets, backend);
    if let Err(error) = &result {
        session.fail_capture(&error.to_string());
    }
    result
}
fn process_inner(
    session: &mut Session,
    scene: &Scene,
    subject_owner: Option<Entity>,
    assets: &mut RuntimeAssets,
    backend: &mut impl Backend,
) -> Result<bool, PlaytestError> {
    let Some(view) = session.capture_view()? else {
        return Ok(false);
    };
    let ready = AssetView::read(&assets.live, &assets.server)
        .scene_ready(scene)
        .map_err(playtest::invalid)?;
    if !session.resources(ready)? {
        return Ok(false);
    }
    backend
        .present_characters(assets, scene)
        .map_err(playtest::invalid)?;
    let mut visible = Vec::new();
    for entity in scene.entities() {
        let Some(model) = scene.model(entity) else {
            continue;
        };
        let coverage =
            camera_mode::mesh_coverage(scene, entity, subject_owner, view.camera.subject_fade());
        if coverage == 0. {
            continue;
        }
        let transform = scene
            .world_matrix(entity)
            .ok_or_else(|| playtest::invalid("capture entity world transform absent"))?;
        if !transform.iter().flatten().all(|v| v.is_finite()) {
            return Err(playtest::invalid(
                "capture refuses nonfinite world geometry",
            ));
        }
        visible.push(crate::simulation::SceneModel {
            coverage,
            entity,
            model_path: model.as_str(),
            transform,
        });
    }
    let mut items = Vec::new();
    let model_index = assets.frame_model_indices();
    for item in assets.attached_models(visible) {
        let entity = item.entity;
        let material_override = if scene.material(entity).is_some() {
            Some(
                backend
                    .material(
                        assets
                            .live
                            .material_handle(entity)
                            .ok_or_else(|| playtest::invalid("capture material handle absent"))?
                            .key(),
                    )
                    .ok_or_else(|| playtest::invalid("capture GPU material absent"))?,
            )
        } else {
            None
        };
        items.push((
            engine_render::RenderItem {
                model_index: model_index(entity),
                material_override,
                pose: assets.live.pose(entity, &assets.server),
                transform: item.transform,
            },
            item.coverage,
        ));
    }
    backend.lighting(&engine_render::SceneLighting::from_scene(
        scene,
        &view.camera,
    ));
    let frame = backend
        .capture(
            &view.camera,
            engine_render::RenderItems::WithCoverage(&items),
            view.width,
            view.height,
        )
        .map_err(playtest::invalid)?;
    session.accept_capture(frame)?;
    Ok(true)
}
