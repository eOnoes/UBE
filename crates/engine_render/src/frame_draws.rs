//! Bounded, reusable per-frame CPU draw staging before graph expansion.
use thiserror::Error;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameDrawLimits {
    pub staging_bytes: usize,
    pub uniform_bytes: u64,
}
impl Default for FrameDrawLimits {
    fn default() -> Self {
        Self {
            staging_bytes: 16 * 1024 * 1024,
            uniform_bytes: 64 * 1024 * 1024,
        }
    }
}
#[derive(Clone, Debug, Error)]
#[error("invalid frame draw limits: {0}")]
pub struct FrameDrawLimitError(pub &'static str);
impl FrameDrawLimits {
    pub fn validate(&self) -> Result<(), FrameDrawLimitError> {
        if self.staging_bytes < size_of::<Draw>() || self.staging_bytes > 64 * 1024 * 1024 {
            return Err(FrameDrawLimitError(
                "CPU staging must fit one draw and be at most 64 MiB",
            ));
        }
        if self.uniform_bytes < 256 || self.uniform_bytes > 256 * 1024 * 1024 {
            return Err(FrameDrawLimitError(
                "uniform storage must be 256 bytes to 256 MiB",
            ));
        }
        Ok(())
    }
    /// Split retained draw and instance capacity between the color and caster views.
    pub(crate) fn per_view(self, shadow_maps: usize) -> Result<Self, FrameDrawLimitError> {
        self.validate()?;
        let views = 1 + shadow_maps;
        let view = Self {
            staging_bytes: self.staging_bytes / views,
            uniform_bytes: self.uniform_bytes / views as u64,
        };
        view.validate().map_err(|_| {
            FrameDrawLimitError("sun shadows need capacity for the color and caster views")
        })?;
        Ok(view)
    }
    pub(crate) fn record_limit(self, stride: u64, device_bytes: u64) -> usize {
        if stride == 0 {
            return 0;
        }
        let uniform = self
            .uniform_bytes
            .saturating_sub(64)
            .min(device_bytes)
            .min(u64::from(u32::MAX))
            / stride;
        (self.staging_bytes / size_of::<Draw>()).min(usize::try_from(uniform).unwrap_or(usize::MAX))
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameDrawStats {
    pub sun_shadow: crate::SunShadowStats,
    pub flashlight_shadow: crate::ShadowStats,
    pub presented: bool,
    pub draw_limit: usize,
    pub staged_draws: usize,
    /// Skinned primitives admitted to the view after frustum culling.
    pub visible_skinned_primitives: usize,
    pub draw_calls: usize,
    pub triangles: u64,
    pub culled_instances: usize,
    pub camera_writes: usize,
    pub instance_upload_bytes: usize,
    pub examined_instances: usize,
    pub invalid_instances: usize,
    pub truncated: bool,
    pub allocation_failed: bool,
    pub staging_growths: usize,
    pub uniform_growths: usize,
    pub retained_staging_bytes: usize,
    pub retained_uniform_bytes: usize,
    pub gpu_uniform_bytes: u64,
    /// HDR color and depth attachments owned by the renderer.
    pub gpu_attachment_bytes: u64,
}
/// Retained draw staging, uniforms, render targets and shadow resources for one render view.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DrawMemory {
    pub cpu_bytes: u64,
    pub gpu_bytes: u64,
}

impl DrawMemory {
    pub(crate) fn measured(
        staging: usize,
        uniforms: usize,
        gpu_draw_bytes: u64,
        sun: crate::ShadowStats,
        flashlight: crate::ShadowStats,
    ) -> Self {
        let cpu_bytes = [
            staging,
            uniforms,
            sun.retained_cpu_bytes,
            flashlight.retained_cpu_bytes,
        ]
        .into_iter()
        .fold(0_u64, |sum, bytes| sum.saturating_add(bytes as u64));
        Self {
            cpu_bytes,
            gpu_bytes: gpu_draw_bytes
                .saturating_add(sun.gpu_bytes)
                .saturating_add(flashlight.gpu_bytes),
        }
    }
}

impl FrameDrawStats {
    pub fn memory(&self) -> DrawMemory {
        DrawMemory::measured(
            self.retained_staging_bytes,
            self.retained_uniform_bytes,
            self.gpu_uniform_bytes
                .saturating_add(self.gpu_attachment_bytes),
            self.sun_shadow,
            self.flashlight_shadow,
        )
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Draw {
    pub material: Option<crate::MaterialToken>,
    pub pipeline: u8,
    pub depth: f64,
    pub ordinal: usize,
    batch_first: usize,
    pub model: usize,
    pub primitive: usize,
    skin: Option<usize>,
    pub transform: [[f32; 4]; 4],
    pub normal: [[f32; 4]; 4],
    pub mirrored: bool,
}
impl Draw {
    pub fn new(model: usize, primitive: usize, matrix: [[f32; 4]; 4]) -> Option<Self> {
        let (inverse, determinant) =
            engine_core::AffineTransform::checked_inverse_and_determinant(matrix).ok()?;
        Some(Self {
            material: None,
            pipeline: 0,
            depth: 0.,
            ordinal: 0,
            batch_first: 0,
            model,
            primitive,
            skin: None,
            transform: matrix,
            normal: inverse.transpose().to_cols_array_2d(),
            mirrored: determinant < 0.,
        })
    }
}
#[derive(Default)]
pub(crate) struct FrameDraws {
    pub draws: Vec<Draw>,
    pub stats: FrameDrawStats,
}
#[derive(Clone, Copy)]
pub(crate) enum GeometryPass<'a> {
    Color,
    Shadow(usize),
    Pick(&'a wgpu::Device),
}

pub(crate) enum Candidate {
    Visible(Draw),
    Culled,
    Invalid,
}
impl FrameDraws {
    #[cfg(test)]
    pub fn collect<T>(
        &mut self,
        input: impl IntoIterator<Item = T>,
        limit: usize,
        mut build: impl FnMut(T) -> Option<Draw>,
    ) {
        self.collect_visible(input, limit, |item| {
            build(item).map_or(Candidate::Invalid, Candidate::Visible)
        });
    }

    pub fn collect_visible<T>(
        &mut self,
        input: impl IntoIterator<Item = T>,
        limit: usize,
        mut build: impl FnMut(T) -> Candidate,
    ) {
        self.draws.clear();
        self.stats = FrameDrawStats {
            draw_limit: limit,
            ..Default::default()
        };
        for item in input {
            // One lookahead detects excess without composing/allocating the omitted graph.
            if self.stats.examined_instances == limit {
                self.stats.truncated = true;
                break;
            }
            self.stats.examined_instances += 1;
            let mut draw = match build(item) {
                Candidate::Visible(draw) => draw,
                Candidate::Culled => {
                    self.stats.culled_instances += 1;
                    continue;
                }
                Candidate::Invalid => {
                    self.stats.invalid_instances += 1;
                    continue;
                }
            };
            draw.ordinal = self.stats.examined_instances - 1;
            if self.draws.len() == self.draws.capacity() {
                let desired = self.draws.capacity().saturating_mul(2).max(1024).min(limit);
                let extra = desired - self.draws.len();
                if self.draws.try_reserve_exact(extra).is_err() {
                    self.stats.allocation_failed = true;
                    self.stats.truncated = true;
                    break;
                }
                self.stats.staging_growths += 1;
            }
            self.stats.visible_skinned_primitives += usize::from(draw.skin.is_some());
            self.draws.push(draw);
        }
        self.stats.staged_draws = self.draws.len();
        self.stats.retained_staging_bytes = self.draws.capacity() * size_of::<Draw>();
    }
}
impl Draw {
    fn key(&self) -> (u8, u64, usize, usize, Option<usize>) {
        (
            self.pipeline,
            self.material.map_or(0, |t| t.0.get()),
            self.model,
            self.primitive,
            self.skin,
        )
    }
}
pub(crate) struct FrameResources<'a> {
    pub models: &'a std::collections::HashMap<usize, crate::model::TexturedModel>,
    pub resources: &'a crate::shared_resources::ResourcePool,
    pub fallback: &'a std::rc::Rc<crate::model::GpuMaterial>,
}
pub(crate) fn prepare(
    frame: &mut FrameDraws,
    items: crate::RenderItems<'_>,
    resources: &FrameResources<'_>,
    camera: &crate::Camera,
    aspect: f32,
    limit: usize,
    cull: bool,
) {
    let view = glam::Mat4::from_cols_array_2d(&camera.view_projection(aspect));
    let forward = (glam::Vec3::from(camera.target()) - glam::Vec3::from(camera.position()))
        .normalize_or_zero()
        .as_dvec3();
    prepare_view(
        frame,
        items,
        resources,
        limit,
        DrawView {
            frustum: cull.then(|| crate::culling::Frustum::new(view)),
            depth: Some((glam::Vec3::from(camera.position()).as_dvec3(), forward)),
        },
    );
}
pub(crate) struct DrawView {
    pub frustum: Option<crate::culling::Frustum>,
    /// Eye and forward for sorting transparent geometry. A shadow view skips blended casters.
    pub depth: Option<(glam::DVec3, glam::DVec3)>,
}
#[cfg_attr(
    feature = "profiling",
    tracing::instrument(level = "trace", target = "ube::frame", name = "cull", skip_all)
)]
pub(crate) fn prepare_view(
    frame: &mut FrameDraws,
    items: crate::RenderItems<'_>,
    resources: &FrameResources<'_>,
    limit: usize,
    view: DrawView,
) {
    let FrameResources {
        models,
        resources,
        fallback,
    } = resources;
    let input = items.visible().flat_map(|(source, item, coverage)| {
        models
            .get(&item.model_index)
            .into_iter()
            .flat_map(move |model| {
                model
                    .instances
                    .iter()
                    .enumerate()
                    .map(move |(index, instance)| (source, item, coverage, model, index, instance))
            })
    });
    frame.collect_visible(input, limit, |candidate| {
        let (source, item, coverage, model, index, instance) = candidate;
        let Some(p) = model.primitives.get(instance.primitive) else {
            return Candidate::Invalid;
        };
        if item.pose.is_some() && model.character.is_some() {
            return Candidate::Invalid;
        }
        let local = match item.pose {
            Some(pose) => match pose.apply(model.layout, instance) {
                Some(m) => m,
                None => return Candidate::Invalid,
            },
            None => instance.transform,
        };
        let world = glam::Mat4::from_cols_array_2d(&item.transform)
            * glam::Mat4::from_cols_array_2d(&local);
        let Some(mut draw) = Draw::new(
            item.model_index,
            instance.primitive,
            world.to_cols_array_2d(),
        ) else {
            return Candidate::Invalid;
        };
        // The normal matrix is consumed as a 3x3. Store the one-based
        // source item in two exact 16-bit halves, independent of GPU draw batching.
        let pick_id = u32::try_from(source)
            .ok()
            .and_then(|i| i.checked_add(1))
            .unwrap_or(0);
        draw.normal[0][3] = (pick_id & 0xffff) as f32;
        draw.normal[1][3] = (pick_id >> 16) as f32;
        let mut bounds = p.bounds;
        // The vertex shader uses the upper 3x3 of the normal transform. Its
        // spare homogeneous component carries coverage within the existing stride.
        draw.normal[3][3] = coverage;
        if let Some(actor) = &model.character {
            draw.skin = actor.palette_index(instance.node);
            bounds = actor.bounds[index];
        }
        if view
            .frustum
            .as_ref()
            .is_some_and(|f| !f.visible(bounds, world))
        {
            return Candidate::Culled;
        }
        let over = item
            .material_override
            .and_then(|t| resources.binding(t))
            .filter(|m| p.uv_sets & m.required_uv_sets == m.required_uv_sets);
        let material = if item.material_override.is_some() {
            over.as_ref().unwrap_or(fallback)
        } else {
            &p.material
        };
        draw.material = Some(material.token);
        draw.pipeline = u8::from(draw.mirrored)
            + 2 * u8::from(material.double_sided)
            + 4 * u8::from(material.alpha_mode == engine_assets::AlphaMode::Blend);
        if material.alpha_mode == engine_assets::AlphaMode::Blend {
            let Some((eye, forward)) = view.depth else {
                return Candidate::Culled;
            };
            draw.depth = (world.as_dmat4().transform_point3(if draw.skin.is_some() {
                bounds.center()
            } else {
                glam::Vec3::from(p.center).as_dvec3()
            }) - eye)
                .dot(forward);
        }
        Candidate::Visible(draw)
    });
    if view.depth.is_some() {
        frame.sort();
    } else {
        // The depth-only pass has no blended casters. Minimum depth is independent
        // of submission order, so only group compatible draws for instancing.
        frame.draws.sort_unstable_by_key(Draw::key);
    }
}
impl FrameDraws {
    fn sort(&mut self) {
        // Tokens identify compatible GPU bindings, but allocation/worker order
        // must not decide which opaque surface wins an equal-depth overlap.
        // Find each group's first scene ordinal in-place, with no scratch map.
        self.draws
            .sort_unstable_by(|a, b| a.key().cmp(&b.key()).then(a.ordinal.cmp(&b.ordinal)));
        let mut previous = None;
        let mut first = 0;
        for draw in &mut self.draws {
            let key = draw.key();
            if previous != Some(key) {
                first = draw.ordinal;
                previous = Some(key);
            }
            draw.batch_first = first;
        }
        self.draws.sort_unstable_by(|a, b| {
            let (ab, bb) = (a.pipeline & 4 != 0, b.pipeline & 4 != 0);
            ab.cmp(&bb).then_with(|| {
                if ab {
                    b.depth.total_cmp(&a.depth).then(a.ordinal.cmp(&b.ordinal))
                } else {
                    a.pipeline
                        .cmp(&b.pipeline)
                        .then(a.batch_first.cmp(&b.batch_first))
                        .then(a.ordinal.cmp(&b.ordinal))
                }
            })
        });
    }

    pub fn batches(&self, batched: bool) -> impl Iterator<Item = std::ops::Range<usize>> + '_ {
        let mut start = 0;
        std::iter::from_fn(move || {
            if start == self.draws.len() {
                return None;
            }
            let first = start;
            start += 1;
            if batched && self.draws[first].pipeline & 4 == 0 {
                while start < self.draws.len() && self.draws[start].key() == self.draws[first].key()
                {
                    start += 1;
                }
            }
            Some(first..start)
        })
    }
    pub fn encode(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        geometry: &crate::pipeline::GeometryPipeline,
        resources: &FrameResources<'_>,
        batched: bool,
    ) -> (usize, u64) {
        let sky = geometry.draw_sky(pass);
        let (calls, triangles) =
            self.encode_pass(pass, geometry, resources, batched, GeometryPass::Color);
        (calls + usize::from(sky), triangles + u64::from(sky))
    }
    pub(crate) fn encode_pass(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        geometry: &crate::pipeline::GeometryPipeline,
        resources: &FrameResources<'_>,
        batched: bool,
        kind: GeometryPass,
    ) -> (usize, u64) {
        let FrameResources {
            models,
            resources,
            fallback,
        } = resources;
        let mut calls = 0;
        let mut triangles = 0;
        let (group, instances) = if let GeometryPass::Shadow(index) = kind {
            geometry.shadow.caster_bindings(index)
        } else {
            (geometry.camera_bind_group(), geometry.instance_buffer())
        };
        pass.set_bind_group(0, group, &[]);
        pass.set_vertex_buffer(1, instances.slice(..));
        for range in self.batches(batched) {
            let draw = &self.draws[range.start];
            let p = &models[&draw.model].primitives[draw.primitive];
            let over = draw.material.and_then(|t| resources.binding(t));
            let material = if draw.material == Some(p.material.token) {
                &p.material
            } else {
                over.as_ref().unwrap_or(fallback)
            };
            let skinned = draw.skin.is_some();
            pass.set_pipeline(match kind {
                GeometryPass::Pick(device) => {
                    geometry.pick_pipeline(device, draw.pipeline, skinned)
                }
                GeometryPass::Shadow(_) => geometry.shadow.pipeline(draw.pipeline, skinned),
                GeometryPass::Color if skinned => geometry.skin_pipeline(draw.pipeline),
                GeometryPass::Color => geometry.pipeline(
                    draw.pipeline & 1 != 0,
                    draw.pipeline & 2 != 0,
                    draw.pipeline & 4 != 0,
                ),
            });
            if let Some(index) = draw.skin {
                let actor = models[&draw.model].character.as_ref().unwrap();
                pass.set_bind_group(2, actor.binding(index), &[]);
                pass.set_vertex_buffer(2, actor.stream(draw.primitive).slice(..));
            }
            pass.set_bind_group(1, &material.bind_group, &[]);
            pass.set_vertex_buffer(0, p.mesh.vertex_buffer.slice(..));
            pass.set_index_buffer(p.mesh.index_buffer.slice(..), p.mesh.index_format);
            pass.draw_indexed(
                0..p.mesh.index_count,
                0,
                range.start as u32..range.end as u32,
            );
            calls += 1;
            triangles += u64::from(p.mesh.index_count / 3) * range.len() as u64;
        }
        (calls, triangles)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn draw() -> Draw {
        Draw::new(0, 0, glam::Mat4::IDENTITY.to_cols_array_2d()).unwrap()
    }
    #[test]
    fn infinite_repeated_graph_stops_before_build_and_reuses_retained_storage() {
        let mut staging = FrameDraws::default();
        let limit = 7;
        let mut calls = 0;
        staging.collect(std::iter::repeat(()), limit, |()| {
            calls += 1;
            assert!(calls <= limit);
            Some(draw())
        });
        assert_eq!(calls, limit);
        assert_eq!(staging.stats.staged_draws, limit);
        assert!(staging.stats.truncated);
        assert!(staging.stats.retained_staging_bytes <= limit * size_of::<Draw>());
        let pointer = staging.draws.as_ptr();
        staging.collect((0..limit).map(|_| ()), limit, |()| Some(draw()));
        assert_eq!(pointer, staging.draws.as_ptr());
        assert_eq!(staging.stats.staging_growths, 0);
        assert!(!staging.stats.truncated);
        let mut rejected = 0;
        staging.collect(std::iter::repeat(()), limit, |()| {
            rejected += 1;
            assert!(rejected <= limit);
            None
        });
        assert_eq!(staging.stats.invalid_instances, limit);
        assert!(staging.stats.truncated);
        staging.collect([()], 0, |()| panic!("zero budget composed a draw"));
        assert!(staging.stats.truncated);
    }
    #[test]
    fn shadow_views_share_one_draw_staging_and_uniform_budget() {
        let limits = FrameDrawLimits::default();
        let per = limits.per_view(1).unwrap();
        assert_eq!(limits.per_view(0).unwrap(), limits);
        assert_eq!(per.staging_bytes * 2, limits.staging_bytes);
        assert_eq!(per.uniform_bytes * 2, limits.uniform_bytes);
        let three = limits.per_view(3).unwrap();
        assert_eq!(three.staging_bytes * 4, limits.staging_bytes);
        assert_eq!(three.uniform_bytes * 4, limits.uniform_bytes);
        let both = limits.per_view(4).unwrap();
        assert_eq!(both.staging_bytes, limits.staging_bytes / 5);
        assert_eq!(both.uniform_bytes, limits.uniform_bytes / 5);
        assert!(
            FrameDrawLimits {
                uniform_bytes: 256,
                ..limits
            }
            .per_view(1)
            .is_err()
        );
    }
    #[test]
    fn limits_combine_host_uniform_device_and_offset_bounds() {
        let limits = FrameDrawLimits {
            staging_bytes: 1024,
            uniform_bytes: 4096,
        };
        assert!(limits.validate().is_ok());
        assert_eq!(limits.record_limit(256, 512), 2);
        assert_eq!(limits.record_limit(256, 4096), 1024 / size_of::<Draw>());
        assert_eq!(limits.record_limit(0, u64::MAX), 0);
        assert_eq!(
            FrameDrawLimits {
                uniform_bytes: 512,
                ..limits
            }
            .record_limit(256, 4096),
            1
        );
        assert_eq!(limits.record_limit(256, 0), 0);
        assert!(
            FrameDrawLimits {
                staging_bytes: 0,
                ..limits
            }
            .validate()
            .is_err()
        );
        assert!(
            FrameDrawLimits {
                uniform_bytes: u64::MAX,
                ..limits
            }
            .validate()
            .is_err()
        );
    }
}

#[cfg(test)]
mod batch_tests {
    use super::*;
    fn d(model: usize, material: u64, pipeline: u8, depth: f64, ordinal: usize) -> Draw {
        let mut d = Draw::new(model, 0, glam::Mat4::IDENTITY.to_cols_array_2d()).unwrap();
        d.material = Some(crate::MaterialToken(
            std::num::NonZeroU64::new(material).unwrap(),
        ));
        d.pipeline = pipeline;
        d.depth = depth;
        d.ordinal = ordinal;
        d
    }
    #[test]
    fn opaque_order_is_independent_of_model_and_material_allocation_order() {
        let permutations = [
            [1, 2, 3],
            [1, 3, 2],
            [2, 1, 3],
            [2, 3, 1],
            [3, 1, 2],
            [3, 2, 1],
        ];
        for models in permutations {
            for materials in permutations {
                let mut frame = FrameDraws {
                    draws: vec![
                        d(models[0], materials[0] as u64, 0, 0., 0),
                        d(models[1], materials[1] as u64, 0, 0., 1),
                        d(models[0], materials[0] as u64, 0, 0., 2),
                        d(models[2], materials[2] as u64, 1, 0., 3),
                        d(models[1], materials[1] as u64, 4, 7., 4),
                        d(models[2], materials[0] as u64, 4, 7., 5),
                        d(models[0], materials[2] as u64, 4, 2., 6),
                        d(models[1], materials[1] as u64, 0, 0., 7),
                        d(models[2], materials[0] as u64, 0, 0., 8),
                    ],
                    ..Default::default()
                };
                frame.sort();
                assert_eq!(
                    frame
                        .draws
                        .iter()
                        .map(|draw| draw.ordinal)
                        .collect::<Vec<_>>(),
                    [0, 2, 1, 7, 8, 3, 4, 5, 6],
                    "models={models:?} materials={materials:?}"
                );
                assert_eq!(
                    frame.batches(true).collect::<Vec<_>>(),
                    [0..2, 2..4, 4..5, 5..6, 6..7, 7..8, 8..9]
                );
            }
        }
    }
    #[test]
    fn opaque_batches_use_pipeline_material_and_mesh_and_transparency_stays_individual() {
        let mut frame = FrameDraws {
            draws: vec![
                d(0, 1, 0, 0., 0),
                d(0, 1, 4, 2., 1),
                d(1, 1, 0, 0., 2),
                d(0, 2, 0, 0., 3),
                d(0, 1, 0, 0., 4),
                d(0, 1, 1, 0., 5),
                d(0, 1, 4, 8., 6),
                d(0, 1, 4, 8., 7),
                d(0, 1, 2, 0., 8),
            ],
            ..Default::default()
        };
        frame.sort();
        let ranges = frame.batches(true).collect::<Vec<_>>();
        assert_eq!(ranges.len(), 8);
        assert_eq!(ranges[0], 0..2);
        assert_eq!(
            frame
                .draws
                .iter()
                .filter(|d| d.pipeline & 4 != 0)
                .map(|d| d.ordinal)
                .collect::<Vec<_>>(),
            vec![6, 7, 1]
        );
        assert!(ranges.iter().skip(5).all(|r| r.len() == 1));
        assert_eq!(frame.batches(false).count(), 9);
    }
    #[test]
    fn culling_and_invalid_candidates_keep_the_examination_cap_without_staging_them() {
        let mut frame = FrameDraws::default();
        frame.collect_visible(std::iter::repeat(()), 5, |_| Candidate::Culled);
        assert_eq!(frame.stats.culled_instances, 5);
        assert_eq!(frame.stats.invalid_instances, 0);
        assert!(frame.stats.truncated && frame.draws.is_empty());
    }
}
#[cfg(test)]
mod allocation_tests {
    use super::*;
    use std::alloc::{GlobalAlloc, Layout, System};
    std::thread_local! {static COUNT:std::cell::Cell<(bool,usize)>=const {std::cell::Cell::new((false,0))};}
    struct Counter;
    fn note() {
        let _ = COUNT.try_with(|n| {
            let (enabled, count) = n.get();
            if enabled {
                n.set((true, count + 1));
            }
        });
    }
    unsafe impl GlobalAlloc for Counter {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            note();
            unsafe { System.alloc(l) }
        }
        unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
            note();
            unsafe { System.alloc_zeroed(l) }
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
            note();
            unsafe { System.realloc(p, l, n) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            unsafe { System.dealloc(p, l) }
        }
    }
    #[global_allocator]
    static ALLOCATOR: Counter = Counter;
    #[test]
    fn warmed_engine_collection_sort_and_batch_iteration_allocate_nothing() {
        fn fill(frame: &mut FrameDraws) {
            frame.collect_visible(0..5000, 6000, |i| {
                let mut d = Draw::new(i % 20, 0, glam::Mat4::IDENTITY.to_cols_array_2d()).unwrap();
                d.pipeline = (i % 3) as u8;
                Candidate::Visible(d)
            });
            frame.sort();
            assert!(frame.batches(true).count() <= 60);
        }
        let mut frame = FrameDraws::default();
        fill(&mut frame);
        COUNT.with(|n| n.set((true, 0)));
        for _ in 0..10 {
            fill(&mut frame);
        }
        let allocations = COUNT.with(|n| {
            let (_, c) = n.replace((false, 0));
            c
        });
        assert_eq!(allocations, 0);
        assert_eq!(frame.stats.staging_growths, 0);
    }
}
