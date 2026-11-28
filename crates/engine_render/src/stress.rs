//! Native offscreen acceptance/benchmark using the same prepare and encode functions as Renderer.
use crate::{
    Camera, FrameDrawLimits, RenderItem, capture::Target, frame_draws, gpu_failure,
    model::TexturedModel, pipeline::GeometryPipeline, shared_resources::ResourcePool,
};
use std::{
    collections::HashMap,
    path::PathBuf,
    time::{Duration, Instant},
};
#[derive(Clone, Debug)]
pub struct StressConfig {
    pub local_lights: usize,
    pub diffuse_bands: u8,
    pub gradient_sky: bool,
    pub anti_aliasing: engine_core::AntiAliasing,
    pub sun_shadow: Option<engine_core::SunShadowSettings>,
    /// Mount a spotlight for an equal-light comparison. Some(true) enables its shadow.
    pub flashlight: Option<bool>,
    pub draw_limits: FrameDrawLimits,
    pub profile: bool,
    pub props: usize,
    pub frames: usize,
    pub warmup: usize,
    pub width: u32,
    pub height: u32,
    pub compare: bool,
    pub transparency_probe: bool,
    pub capture_rgba: Option<PathBuf>,
}
impl Default for StressConfig {
    fn default() -> Self {
        Self {
            local_lights: 0,
            diffuse_bands: 0,
            gradient_sky: false,
            anti_aliasing: Default::default(),
            sun_shadow: None,
            flashlight: None,
            draw_limits: FrameDrawLimits::default(),
            profile: false,
            props: 5000,
            frames: 60,
            warmup: 20,
            width: 640,
            height: 360,
            compare: false,
            transparency_probe: false,
            capture_rgba: None,
        }
    }
}
fn camera(frame: usize, props: usize) -> Camera {
    let scale = ((props as f64 * 2.).sqrt().ceil() as f32 / 100.).max(0.02);
    let angle = frame as f32 * 0.015;
    let eye = [
        angle.sin() * 100. * scale,
        80. * scale,
        angle.cos() * 100. * scale,
    ];
    let target = if frame / 20 % 3 == 2 {
        [800. * scale, 80. * scale, 800. * scale]
    } else if frame / 20 % 3 == 1 {
        [-30. * scale, 0., 0.]
    } else {
        [0., 0., 0.]
    };
    Camera::new(eye, target).with_settings(
        engine_core::ValidatedCameraConfig::try_from(engine_core::CameraConfig {
            vertical_fov_degrees: 80.,
            far_plane: 1000.,
            ..Default::default()
        })
        .unwrap(),
    )
}
#[allow(clippy::too_many_arguments)]
pub(super) fn render(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    target: &Target,
    geometry: &mut GeometryPipeline,
    frame: &mut frame_draws::FrameDraws,
    items: &[RenderItem<'_>],
    models: &HashMap<usize, TexturedModel>,
    pool: &ResourcePool,
    fallback: &std::rc::Rc<crate::model::GpuMaterial>,
    camera: &Camera,
    cull: bool,
    batch: bool,
    limit: usize,
    mut profile: Option<&mut crate::render_profile::RenderProfile>,
) -> Result<(usize, u64), String> {
    let aspect = target.width as f32 / target.height as f32;
    frame_draws::prepare(
        frame,
        crate::RenderItems::Plain(items),
        &frame_draws::FrameResources {
            models,
            resources: pool,
            fallback,
        },
        camera,
        aspect,
        limit,
        cull,
    );
    if let Some(p) = profile.as_deref_mut() {
        p.mark("color_prepare");
    }
    if frame.stats.truncated {
        return Err(format!(
            "stress draw staging exceeded the per-view limit of {limit} records"
        ));
    }
    if !geometry.ensure_capacity(device, frame.draws.len())
        || !geometry.update_camera(queue, camera, aspect, &frame.draws)
    {
        return Err("stress frame exceeded bounded admission/storage".into());
    }
    if let Some(p) = profile.as_deref_mut() {
        p.mark("color_upload");
    }
    let mut encoder = device.create_command_encoder(&Default::default());
    (frame.stats.sun_shadow, frame.stats.flashlight_shadow) = geometry.encode_shadows(
        device,
        queue,
        &mut encoder,
        camera,
        aspect,
        crate::RenderItems::Plain(items),
        &frame_draws::FrameResources {
            models,
            resources: pool,
            fallback,
        },
        limit,
        profile.as_deref_mut().and_then(|p| p.gpu.as_mut()),
    );
    if let Some(p) = profile.as_deref_mut() {
        p.mark("shadow_prepare_upload_encode");
    }
    if frame.stats.sun_shadow.truncated || frame.stats.flashlight_shadow.truncated {
        return Err("stress shadow admission exceeded".into());
    }
    let counts = {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Offscreen Production Geometry"),
            timestamp_writes: profile
                .as_deref_mut()
                .and_then(|p| p.gpu.as_mut())
                .map(|g| g.writes(crate::render_profile::COLOR)),
            color_attachments: &[Some(target.scene_color.attachment(wgpu::Color {
                r: 0.02,
                g: 0.03,
                b: 0.05,
                a: 1.,
            }))],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &target.depth.view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.),
                    store: wgpu::StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        frame.encode(
            &mut pass,
            geometry,
            &frame_draws::FrameResources {
                models,
                resources: pool,
                fallback,
            },
            batch,
        )
    };
    target.scene_color.resolve(
        &mut encoder,
        &target.view,
        profile
            .as_deref_mut()
            .and_then(|p| p.gpu.as_mut())
            .map(|g| g.writes(crate::render_profile::TONE_MAP)),
    );
    if let Some(p) = profile.as_deref_mut() {
        p.resolve(&mut encoder);
        p.mark("color_tone_map_encode_and_query_resolve");
    }
    let submission = queue.submit([encoder.finish()]);
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(submission),
            timeout: Some(Duration::from_secs(20)),
        })
        .map_err(|e| e.to_string())?;
    if let Some(p) = profile {
        p.mark("submit_and_wait");
    }
    // This probe compares geometry submissions independently of background draws.
    let sky = geometry.shadow.settings.gradient_sky;
    Ok((counts.0 - usize::from(sky), counts.1 - u64::from(sky)))
}
pub fn run_stress(config: StressConfig) -> Result<serde_json::Value, String> {
    let settings = engine_core::RenderSettings {
        diffuse_bands: config.diffuse_bands,
        gradient_sky: config.gradient_sky,
        anti_aliasing: config.anti_aliasing,
        sun_shadow: config.sun_shadow,
        flashlight_shadow: config.flashlight == Some(true),
        ..Default::default()
    };
    settings.validate().map_err(|e| e.to_string())?;
    if config.local_lights > crate::MAX_LOCAL_LIGHTS - usize::from(config.flashlight.is_some())
        || config.props == 0
        || config.props > 20000
        || config.frames == 0
        || config.frames > 36000
        || config.warmup > 1000
        || config.width == 0
        || config.height == 0
        || config.width > 4096
        || config.height > 4096
    {
        return Err("stress settings exceed bounded prop/frame/extent limits".into());
    }
    let setup_start = Instant::now();
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::DX12;
    let instance = wgpu::Instance::new(desc);
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
        .map_err(|e| e.to_string())?;
    let info = adapter.get_info();
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: if config.profile {
            adapter.features() & wgpu::Features::TIMESTAMP_QUERY
        } else {
            wgpu::Features::empty()
        },
        ..Default::default()
    }))
    .map_err(|e| e.to_string())?;
    let failure = gpu_failure::GpuFailure::install(&device);
    let supports_msaa4 = crate::tone_map::supports_msaa4(&adapter);
    let mode = crate::tone_map::effective_aa(settings.anti_aliasing, supports_msaa4);
    let per_view = config
        .draw_limits
        .per_view(settings.shadow_map_count())
        .map_err(|e| e.to_string())?;
    let mut geometry = GeometryPipeline::with_shadows(
        &device,
        crate::tone_map::SCENE_FORMAT,
        1,
        per_view.uniform_bytes,
        settings,
        mode.sample_count(),
    )
    .map_err(|e| e.to_string())?;
    let limit = per_view.record_limit(geometry.object_stride(), device.limits().max_buffer_size);
    let mut pool = ResourcePool::default();
    geometry.diffuse_bands = config.diffuse_bands;
    let mut models = HashMap::new();
    let source = engine_assets::StaticModel::placeholder();
    let mut cpu_models = Vec::new();
    for kind in 0..20 {
        let mut model = source.clone();
        if kind == 0 {
            model.graph = engine_assets::ModelGraph::new(
                vec![
                    engine_assets::ModelNode {
                        source_index: 0,
                        name: Some("StressRoot".into()),
                        parent: None,
                        local: glam::Mat4::from_translation(glam::Vec3::new(2., 0., 0.))
                            .to_cols_array_2d(),
                        primitives: vec![],
                    },
                    engine_assets::ModelNode {
                        source_index: 1,
                        name: Some("StressPart".into()),
                        parent: Some(0),
                        local: glam::Mat4::from_translation(glam::Vec3::new(-2., 0., 0.))
                            .to_cols_array_2d(),
                        primitives: vec![0],
                    },
                ],
                1,
            )
            .map_err(|e| e.to_string())?;
        }

        let scale = glam::Vec3::new(
            0.5 + kind as f32 * 0.025,
            0.5 + (kind * 7 % 20) as f32 * 0.025,
            0.5 + (kind * 13 % 20) as f32 * 0.03,
        );
        for v in &mut model.meshes[0].vertices {
            v.position = (glam::Vec3::from(v.position) * scale).to_array();
        }
        if kind == 0 {
            model.meshes[0].uv_sets = 1;
        }
        let material = std::sync::Arc::make_mut(&mut model.meshes[0].material);
        if kind == 5
            && let Some(t) = &mut material.base_color_texture
        {
            t.tex_coord = 1;
        }

        material.double_sided = kind % 3 == 0;
        if kind == 19 {
            material.alpha_mode = engine_assets::AlphaMode::Mask;
        }
        if config.transparency_probe && (kind == 2 || kind == 3) {
            material.alpha_mode = engine_assets::AlphaMode::Blend;
            material.base_color_factor = [0.2 + 0.2 * kind as f32, 0.3, 0.8, 0.45];
        }
        models.insert(
            kind,
            TexturedModel::from_asset(&device, &queue, &geometry, &model, &mut pool)
                .map_err(|e| e.to_string())?,
        );
        cpu_models.push(model);
    }
    let fallback = models[&0].primitives[0].material.clone();
    let columns = ((config.props as f64 * 2.).sqrt().ceil() as usize).max(1);
    let rows = config.props.div_ceil(columns);
    let mut light_scene = engine_scene::Scene::new();
    let grid = config.local_lights.isqrt().max(1);
    for i in 0..config.local_lights {
        let x = ((i % grid) as f32 + 0.5) / grid as f32 - 0.5;
        let z = ((i / grid) as f32 + 0.5) / config.local_lights.div_ceil(grid) as f32 - 0.5;
        let t = engine_scene::Transform::default().with_translation([
            x * columns as f32 * 1.2,
            3.,
            z * rows as f32 * 1.2,
        ]);
        let e = light_scene.spawn(t);
        light_scene
            .try_set_light(
                e,
                Some(engine_scene::SceneLight::Point {
                    color: [1., 0.4, 0.15],
                    intensity: 32.,
                    range: 14.,
                }),
            )
            .map_err(|e| e.to_string())?;
    }
    if config.flashlight.is_some() {
        // Scale the test rig with the elevated camera so it illuminates the prop grid.
        let scale = (columns as f32 / 100.).max(0.02);
        let lamp = light_scene.spawn(engine_scene::Transform::default().with_translation([
            2. * scale,
            -scale,
            0.,
        ]));
        light_scene
            .try_set_light(
                lamp,
                Some(engine_scene::SceneLight::Spot {
                    color: [1., 0.93, 0.8],
                    intensity: (8000. * scale * scale).min(10000.),
                    range: 230. * scale,
                    inner_degrees: 12.,
                    outer_degrees: 24.,
                    camera_relative: true,
                }),
            )
            .map_err(|e| e.to_string())?;
    }
    light_scene.update_world_transforms();
    let uv1_override = models[&5].primitives[0].material.token;
    let items = (0..config.props)
        .map(|i| {
            let mut scale = glam::Vec3::new(
                if i % 7 == 0 { -0.55 } else { 0.55 },
                0.55 + (i % 3) as f32 * 0.1,
                0.55,
            );
            let mut position = glam::Vec3::new(
                (i % columns) as f32 * 1.2 - columns as f32 * 0.6,
                0.,
                (i / columns) as f32 * 1.2 - rows as f32 * 0.6,
            );
            if config.transparency_probe && (i % 20 == 2 || i % 20 == 3) {
                position = glam::Vec3::new(0., 0., (i / 20) as f32 * 0.3 - 0.6);
                scale *= 3.;
            }
            let material_override = if config.transparency_probe && i % 13 == 0 {
                Some(uv1_override)
            } else if config.transparency_probe && i % 17 == 0 {
                Some(crate::MaterialToken(std::num::NonZeroU64::MAX))
            } else {
                None
            };
            RenderItem {
                material_override,
                model_index: i % 20,
                pose: None,
                transform: glam::Mat4::from_scale_rotation_translation(
                    scale,
                    glam::Quat::from_rotation_y((i % 11) as f32 * 0.2),
                    position,
                )
                .to_cols_array_2d(),
            }
        })
        .collect::<Vec<_>>();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let tone_mapper = crate::tone_map::ToneMapper::new(&device, format, 0., mode);
    let target = Target::with_format(&device, config.width, config.height, format, &tone_mapper)?;
    let reference = if config.compare {
        Some(Target::with_format(
            &device,
            config.width,
            config.height,
            format,
            &tone_mapper,
        )?)
    } else {
        None
    };
    let mut frame = frame_draws::FrameDraws::default();
    let mut timings = engine_core::FrameTimeHistogram::default();
    let mut max_calls = 0;
    let mut max_visible = 0;
    let mut max_culled = 0;
    let mut max_triangles = 0;
    let mut max_blended = 0;
    let mut staging_growths = 0;
    let mut uniform_growths = 0;
    let mut comparisons = 0;
    let mut nonbackground = 0;
    let setup_elapsed = setup_start.elapsed();
    let preflight_start = Instant::now();
    // A far-away entity becomes visible only after a parent-node pose. Also
    // prove incompatible layouts, invalid matrices and override fallbacks.
    let mut pose = engine_core::ModelPose::new();
    pose.set_local(
        "StressRoot",
        glam::Mat4::from_translation(glam::Vec3::new(-998., 0., 0.)).to_cols_array_2d(),
    )
    .map_err(|e| e.to_string())?;
    let resolved = cpu_models[0]
        .graph
        .resolve_pose(&pose)
        .map_err(|e| e.to_string())?;
    let incompatible = engine_assets::StaticModel::placeholder()
        .graph
        .resolve_pose(&engine_core::ModelPose::new())
        .map_err(|e| e.to_string())?;
    let translate =
        |x| glam::Mat4::from_translation(glam::Vec3::new(x, 0., -3.)).to_cols_array_2d();
    let probe = [
        RenderItem {
            model_index: 0,
            pose: Some(&resolved),
            transform: translate(1000.),
            material_override: Some(uv1_override),
        },
        RenderItem {
            model_index: 0,
            pose: None,
            transform: translate(1000.),
            material_override: None,
        },
        RenderItem {
            model_index: 0,
            pose: Some(&incompatible),
            transform: translate(0.),
            material_override: None,
        },
        RenderItem {
            model_index: 0,
            pose: None,
            transform: glam::Mat4::ZERO.to_cols_array_2d(),
            material_override: None,
        },
        RenderItem {
            model_index: 1,
            pose: None,
            transform: translate(1.),
            material_override: Some(uv1_override),
        },
        RenderItem {
            model_index: 1,
            pose: None,
            transform: translate(-1.),
            material_override: Some(crate::MaterialToken(std::num::NonZeroU64::MAX)),
        },
    ];
    let probe_camera = Camera::new([0., 0., 0.], [0., 0., -1.]);
    render(
        &device,
        &queue,
        &target,
        &mut geometry,
        &mut frame,
        &probe,
        &models,
        &pool,
        &fallback,
        &probe_camera,
        true,
        true,
        limit,
        None,
    )?;
    if (
        frame.stats.examined_instances,
        frame.draws.len(),
        frame.stats.culled_instances,
        frame.stats.invalid_instances,
    ) != (6, 3, 1, 2)
    {
        return Err("graph/pose/invalid culling classification failed".into());
    }
    let posed = frame
        .draws
        .iter()
        .find(|d| d.model == 0)
        .ok_or("posed instance was culled")?;
    if posed.transform != translate(0.) || posed.material != Some(fallback.token) {
        return Err("pose composition or incompatible-UV fallback failed".into());
    }
    if !frame
        .draws
        .iter()
        .any(|d| d.model == 1 && d.transform == translate(1.) && d.material == Some(uv1_override))
        || !frame.draws.iter().any(|d| {
            d.model == 1 && d.transform == translate(-1.) && d.material == Some(fallback.token)
        })
    {
        return Err("valid/stale override selection failed".into());
    }
    let posed_pixels = target.pixels(&device, &queue)?;
    render(
        &device,
        &queue,
        &target,
        &mut geometry,
        &mut frame,
        &probe,
        &models,
        &pool,
        &fallback,
        &probe_camera,
        false,
        false,
        limit,
        None,
    )?;
    let reference_pixels = target.pixels(&device, &queue)?;
    if posed_pixels
        .iter()
        .zip(&reference_pixels)
        .any(|(a, b)| a.abs_diff(*b) > 1)
    {
        return Err("posed/culling reference pixels differ".into());
    }
    let preflight_elapsed = preflight_start.elapsed();
    let mut warmup_max = None;
    let warmup_start = Instant::now();
    for index in 0..config.warmup {
        let view = camera(index, config.props);
        let frame_start = Instant::now();
        geometry.lighting.upload(
            &queue,
            &crate::SceneLighting::from_scene(&light_scene, &view),
        );
        render(
            &device,
            &queue,
            &target,
            &mut geometry,
            &mut frame,
            &items,
            &models,
            &pool,
            &fallback,
            &view,
            true,
            true,
            limit,
            None,
        )?;
        let elapsed = frame_start.elapsed();
        warmup_max = Some(warmup_max.unwrap_or(Duration::ZERO).max(elapsed));
    }
    let warmup_elapsed = warmup_start.elapsed();
    let (mut max_flashlight_calls, mut max_flashlight_bytes) = (0, 0);
    let mut max_cascade_calls = [0; 3];
    let (mut max_shadow_calls, mut max_shadow_bytes, mut max_total_calls) = (0, 0, 0);
    let mut profile = config
        .profile
        .then(|| crate::render_profile::RenderProfile::new(&device, config.frames));
    for index in 0..config.frames {
        let camera = camera(index, config.props);
        let start = Instant::now();
        geometry.lighting.upload(
            &queue,
            &crate::SceneLighting::from_scene(&light_scene, &camera),
        );
        if let Some(p) = &mut profile {
            p.begin(start);
            p.mark("light_selection_upload");
        }
        let (calls, triangles) = render(
            &device,
            &queue,
            &target,
            &mut geometry,
            &mut frame,
            &items,
            &models,
            &pool,
            &fallback,
            &camera,
            true,
            true,
            limit,
            profile.as_mut(),
        )?;
        timings.record(start.elapsed());
        max_calls = max_calls.max(calls);
        max_shadow_calls = max_shadow_calls.max(frame.stats.sun_shadow.draw_calls);
        for (peak, calls) in max_cascade_calls
            .iter_mut()
            .zip(frame.stats.sun_shadow.cascade_draw_calls)
        {
            *peak = (*peak).max(calls);
        }
        max_shadow_bytes = max_shadow_bytes.max(frame.stats.sun_shadow.gpu_bytes);
        let flash = frame.stats.flashlight_shadow;
        max_flashlight_calls = max_flashlight_calls.max(flash.draw_calls);
        max_flashlight_bytes = max_flashlight_bytes.max(flash.gpu_bytes);
        max_total_calls = max_total_calls.max(
            calls
                + frame.stats.sun_shadow.draw_calls
                + flash.draw_calls
                + usize::from(config.gradient_sky)
                + 1,
        );
        max_visible = max_visible.max(frame.draws.len());
        max_blended = max_blended.max(frame.draws.iter().filter(|d| d.pipeline & 4 != 0).count());
        max_culled = max_culled.max(frame.stats.culled_instances);
        max_triangles = max_triangles.max(triangles);
        staging_growths += frame.stats.staging_growths;
        uniform_growths += geometry.uniform_growths();
        if index == 0
            || config.compare && (index == config.frames / 2 || index + 1 == config.frames)
        {
            let pixels = target.pixels(&device, &queue)?;
            if index == 0 {
                nonbackground = if config.gradient_sky {
                    render(
                        &device,
                        &queue,
                        &target,
                        &mut geometry,
                        &mut frame,
                        &[],
                        &models,
                        &pool,
                        &fallback,
                        &camera,
                        true,
                        true,
                        limit,
                        None,
                    )?;
                    let background = target.pixels(&device, &queue)?;
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .zip(background.as_chunks::<4>().0)
                        .filter(|(a, b)| a != b)
                        .count()
                } else {
                    pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .filter(|p| *p != &pixels[..4])
                        .count()
                };
                if let Some(path) = &config.capture_rgba {
                    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
                        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                    }
                    std::fs::write(path, &pixels).map_err(|e| e.to_string())?;
                }
            }
            if let Some(reference) = &reference {
                let (individual, _) = render(
                    &device,
                    &queue,
                    reference,
                    &mut geometry,
                    &mut frame,
                    &items,
                    &models,
                    &pool,
                    &fallback,
                    &camera,
                    false,
                    false,
                    limit,
                    None,
                )?;
                if individual != config.props {
                    return Err("reference dropped input instances".into());
                }
                let expected = reference.pixels(&device, &queue)?;
                let differing = pixels
                    .iter()
                    .zip(&expected)
                    .filter(|(a, b)| a.abs_diff(**b) > 1)
                    .count();
                if differing != 0 {
                    return Err(format!(
                        "batched/culled vs individual reference differs in {differing} channels"
                    ));
                }
                comparisons += 1;
            }
        }
    }
    if failure.message().is_some() {
        return Err(format!("GPU validation: {:?}", failure.message()));
    }
    if max_visible != config.props || nonbackground == 0 {
        return Err(format!(
            "stress did not visibly exercise all props: max_visible={max_visible}, pixels={nonbackground}"
        ));
    }
    if !config.transparency_probe && config.props == 5000 && max_calls >= 200 {
        return Err(format!("5000-prop target exceeded: {max_calls} draws"));
    }
    let dist = timings.distribution().ok_or("no measured frames")?;
    let ms = |duration: std::time::Duration| duration.as_secs_f64() * 1000.;
    let mut report = serde_json::json!({
        "passed": true,
        "props": config.props,
        "local_lights": config.local_lights + usize::from(config.flashlight.is_some()),
        "flashlight":config.flashlight,
        "max_flashlight_draw_calls":max_flashlight_calls,
        "flashlight_shadow_gpu_bytes":max_flashlight_bytes,
        "diffuse_bands": config.diffuse_bands,
        "distinct_meshes": 20,
        "frames": config.frames,
        "warmup": config.warmup,
        "max_draw_calls": max_calls,
        "post_process_draws_per_frame": 1,
        "sky_draws_per_frame":usize::from(config.gradient_sky),
        "max_total_draw_calls": max_total_calls,
        "max_sun_shadow_draw_calls":max_shadow_calls,
        "max_cascade_draw_calls":max_cascade_calls,
        "sun_shadow_gpu_bytes":max_shadow_bytes,
        "max_visible_instances": max_visible,
        "max_culled_instances": max_culled,
        "max_triangles": max_triangles,
        "frame_ms_mean": timings.mean_ms(),
        "frame_ms_p95": ms(dist.p95),
        "timing": "synchronized offscreen CPU+GPU completion, not interactive FPS",
        "engine_staging_growths_after_warmup": staging_growths,
        "instance_cpu_growths_after_warmup": uniform_growths,
        "retained_staging_bytes": frame.stats.retained_staging_bytes,
        "retained_instance_and_camera_cpu_bytes": geometry.uniform_cpu_bytes(),
        "instance_and_camera_gpu_bytes": geometry.uniform_gpu_bytes(),
        "reference_pixel_comparisons": comparisons,
        "graph_pose_pixel_comparisons": 1,
        "graph_pose_and_override_classification": true,
        "nonbackground_pixels": nonbackground,
        "transparency_probe": config.transparency_probe,
        "max_blended_instances": max_blended,
        "adapter": info.name,
        "backend": format!("{:?}",info.backend),
        "width": config.width,
        "height": config.height,
        "window_created": false,
        "output_device_opened": false
    });
    if let Some(profile) = profile {
        report["profile"] = profile.report(&device, &queue)?;
    }
    report["startup"] = serde_json::json!({
        "device_and_scene_setup_ms": ms(setup_elapsed), "preflight_checks_ms": ms(preflight_elapsed),
        "warmup_total_ms": ms(warmup_elapsed), "warmup_frame_ms_max": warmup_max.map(ms),
    });
    report["frame_draw_budget"] = serde_json::json!({
        "staging_bytes": config.draw_limits.staging_bytes, "uniform_bytes": config.draw_limits.uniform_bytes,
        "per_view_records": limit,
    });
    report["frame_ms_p50"] = ms(dist.p50).into();
    report["frame_ms_p99"] = ms(dist.p99).into();
    report["frame_ms_max"] = ms(dist.maximum).into();
    report["frame_time_histogram"] = serde_json::json!({
        "samples": dist.samples, "upper_inclusive_us": engine_core::FRAME_BUDGET_LIMITS_US,
        "counts": dist.bins,
    });
    let (color, depth) =
        crate::tone_map::attachment_bytes(config.width, config.height, mode.sample_count());
    report["hdr_color_attachment_bytes"] = color.into();
    report["depth_attachment_bytes"] = depth.into();
    report["anti_aliasing_requested"] = serde_json::json!(config.anti_aliasing);
    report["anti_aliasing_active"] = serde_json::json!(mode);
    Ok(report)
}

#[cfg(test)]
mod config_tests {
    use super::*;
    #[test]
    fn invalid_stress_requests_fail_before_gpu_setup() {
        for config in [
            StressConfig {
                props: 0,
                ..Default::default()
            },
            StressConfig {
                props: 20001,
                ..Default::default()
            },
            StressConfig {
                frames: 0,
                ..Default::default()
            },
            StressConfig {
                frames: 36001,
                ..Default::default()
            },
            StressConfig {
                width: 0,
                ..Default::default()
            },
            StressConfig {
                height: 4097,
                ..Default::default()
            },
            StressConfig {
                warmup: 1001,
                ..Default::default()
            },
        ] {
            assert!(run_stress(config).unwrap_err().contains("settings"));
        }
    }
}
