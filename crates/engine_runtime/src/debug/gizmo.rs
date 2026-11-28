//! World-axis handles. A gesture previews presentation transforms and publishes
//! one validated scene edit only when the button is released.
use super::{DebugCommand, DebugInspector};
use engine_render::Camera;
use engine_scene::{Entity, EntityRef, Scene, Transform};
use glam::{DMat4, DVec2, DVec3, Mat4};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Default, PartialEq)]
enum Mode {
    #[default]
    Move,
    Rotate,
}

#[derive(Clone, Copy)]
struct View {
    clip: DMat4,
    inverse: DMat4,
    pixels: DVec2,
}
impl View {
    fn new(camera: &Camera, size: [u32; 2]) -> Option<Self> {
        if size.contains(&0) {
            return None;
        }
        let clip =
            Mat4::from_cols_array_2d(&camera.view_projection(size[0] as f32 / size[1] as f32))
                .as_dmat4();
        let inverse = clip.inverse();
        inverse.is_finite().then_some(Self {
            clip,
            inverse,
            pixels: DVec2::new(size[0] as f64, size[1] as f64),
        })
    }
    fn screen(self, point: DVec3) -> Option<DVec2> {
        let c = self.clip * point.extend(1.);
        if !c.is_finite() || c.w <= 0. || c.z < 0. || c.z > c.w {
            return None;
        }
        let ndc = c.truncate().truncate() / c.w;
        Some((ndc * DVec2::new(0.5, -0.5) + DVec2::splat(0.5)) * self.pixels)
    }
    fn ray(self, pixel: DVec2) -> Option<(DVec3, DVec3)> {
        let xy = (pixel / self.pixels - DVec2::splat(0.5)) * DVec2::new(2., -2.);
        let near = self.inverse.project_point3(xy.extend(0.));
        let mid = self.inverse.project_point3(xy.extend(0.5));
        Some((near, (mid - near).try_normalize()?))
    }
}

#[derive(Clone)]
struct Target {
    id: EntityRef,
    parent: Option<Entity>,
    local: Transform,
    world: Mat4,
}
impl Target {
    fn new(scene: &Scene, entity: Entity) -> Option<Self> {
        Some(Self {
            id: scene.entity_ref(entity)?,
            parent: scene.parent(entity),
            local: scene.local_transform(entity)?,
            world: Mat4::from_cols_array_2d(&scene.world_matrix(entity)?),
        })
    }
    fn unchanged(&self, scene: &Scene) -> Option<Entity> {
        let entity = self.id.resolved(scene)?;
        (scene.parent(entity) == self.parent
            && scene.local_transform(entity) == Some(self.local)
            && scene.world_matrix(entity) == Some(self.world.to_cols_array_2d()))
        .then_some(entity)
    }
}
struct Segment {
    axis: usize,
    a: DVec2,
    b: DVec2,
}
struct Handles {
    target: Target,
    view: View,
    segments: Vec<Segment>,
    tolerance: f64,
}
impl Handles {
    fn build(target: Target, view: View, mode: Mode, pivot: DVec3, ppp: f64) -> Option<Self> {
        let center = view.screen(pivot)?;
        let clip = view.clip * pivot.extend(1.);
        let length = clip.w * 150. * ppp / (view.pixels.y * view.clip.row(1).truncate().length());
        if !length.is_finite() || length <= 0. {
            return None;
        }
        let (_, dir) = view.ray(center)?;
        let mut segments = Vec::new();
        for (i, axis) in DVec3::AXES.into_iter().enumerate() {
            let mut segment = |a, b| {
                if let (Some(a), Some(b)) = (view.screen(a), view.screen(b)) {
                    segments.push(Segment { axis: i, a, b });
                }
            };
            match mode {
                Mode::Move => {
                    if axis.cross(dir).length() > 0.12 {
                        segment(pivot + axis * length * 0.16, pivot + axis * length);
                    }
                }
                Mode::Rotate => {
                    if axis.dot(dir).abs() < 0.07 {
                        continue;
                    }
                    let u = DVec3::AXES[(i + 1) % 3] * length * 0.8;
                    let v = DVec3::AXES[(i + 2) % 3] * length * 0.8;
                    let mut previous = pivot + u;
                    for step in 1..=48 {
                        let (s, c) = (std::f64::consts::TAU * f64::from(step) / 48.).sin_cos();
                        let next = pivot + u * c + v * s;
                        segment(previous, next);
                        previous = next;
                    }
                }
            }
        }
        Some(Self {
            target,
            view,
            segments,
            tolerance: 6. * ppp,
        })
    }
    fn hit(&self, p: DVec2) -> Option<usize> {
        self.segments
            .iter()
            .filter_map(|s| {
                let line = s.b - s.a;
                let t = ((p - s.a).dot(line) / line.length_squared()).clamp(0., 1.);
                let d = p.distance(s.a + line * t);
                (d <= self.tolerance).then_some((d, s.axis))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, axis)| axis)
    }
}

pub(super) struct Drag {
    targets: Vec<Target>,
    pivot: DVec3,
    mode: Mode,
    view: View,
    axis: DVec3,
    normal: DVec3,
    anchor: DVec3,
    delta: Mat4,
    // Exact scene and proposed world matrices for the gesture's affected subtree.
    members: HashMap<Entity, (Mat4, Option<Mat4>)>,
    traversal: Vec<(Entity, Option<Mat4>)>,
    valid: bool,
}
fn intersect(view: View, p: DVec2, pivot: DVec3, normal: DVec3) -> Option<DVec3> {
    let (origin, dir) = view.ray(p)?;
    let denominator = dir.dot(normal);
    if denominator.abs() < 1e-7 {
        return None;
    }
    let t = (pivot - origin).dot(normal) / denominator;
    let hit = origin + t * dir;
    (t >= 0. && hit.is_finite()).then_some(hit)
}
impl Drag {
    fn start(frame: &Handles, scene: &Scene, mode: Mode, axis: DVec3, p: DVec2) -> Option<Self> {
        frame.target.unchanged(scene)?;
        let pivot = frame.target.world.w_axis.truncate().as_dvec3();
        let (_, dir) = frame.view.ray(p)?;
        let normal = match mode {
            Mode::Move => (dir - axis * dir.dot(axis)).try_normalize()?,
            Mode::Rotate => axis,
        };
        let anchor = intersect(frame.view, p, pivot, normal)?;
        Some(Self {
            targets: vec![frame.target.clone()],
            pivot,
            mode,
            view: frame.view,
            axis,
            normal,
            anchor,
            delta: Mat4::IDENTITY,
            members: HashMap::new(),
            traversal: Vec::new(),
            valid: true,
        })
    }
    fn update(&mut self, position: DVec2) -> Option<()> {
        let pivot = self.pivot;
        let point = intersect(self.view, position, pivot, self.normal)?;
        let delta = match self.mode {
            Mode::Move => DMat4::from_translation(self.axis * (point - self.anchor).dot(self.axis)),
            Mode::Rotate => {
                let a = (self.anchor - pivot).try_normalize()?;
                let b = (point - pivot).try_normalize()?;
                let angle = self.axis.dot(a.cross(b)).atan2(a.dot(b));
                DMat4::from_translation(pivot)
                    * DMat4::from_axis_angle(self.axis, angle)
                    * DMat4::from_translation(-pivot)
            }
        };
        let delta = delta.as_mat4();
        if !delta.is_finite() {
            return None;
        }
        self.delta = delta;
        Some(())
    }
}

#[derive(Default)]
pub(super) struct Gizmo {
    mode: Mode,
    frame: Option<Handles>,
    pub(super) drag: Option<Drag>,
}
impl Gizmo {
    pub(super) fn clear(&mut self) {
        self.frame = None;
        self.drag = None;
    }
}

impl DebugInspector {
    pub(crate) fn interrupt_drag(&mut self) {
        self.gizmo.clear();
    }
    pub(super) fn handle_hint(&self) -> &'static str {
        match self.gizmo.mode {
            Mode::Move => "World move | R rotate | Esc cancel drag",
            Mode::Rotate => "World rotation | G move | Esc cancel drag",
        }
    }
    pub(crate) fn handle_mode(&mut self, command: DebugCommand) {
        self.gizmo.mode = match command {
            DebugCommand::RotateHandles => Mode::Rotate,
            _ => Mode::Move,
        };
    }
    // A child can stream out or be reparented while its parent is being dragged.
    pub(crate) fn refresh_drag(&mut self, scene: &Scene) {
        let Some(drag) = &mut self.gizmo.drag else {
            return;
        };
        drag.members.clear();
        let mut selected = HashSet::with_capacity(drag.targets.len());
        for target in &drag.targets {
            let Some(entity) = target.unchanged(scene) else {
                self.gizmo.clear();
                self.set_status("Drag canceled because a selected target changed");
                return;
            };
            selected.insert(entity);
        }
        for entity in selected.iter().copied() {
            if super::history::selected_ancestor(scene, entity, &selected).is_some() {
                continue;
            }
            let Some(current) = scene.world_matrix(entity) else {
                continue;
            };
            let requested = drag.delta * Mat4::from_cols_array_2d(&current);
            let preview = scene
                .local_transform_for_world_matrix(entity, requested.to_cols_array_2d())
                .ok()
                .map(|local| {
                    let local = Mat4::from_cols_array_2d(&local.to_matrix());
                    scene
                        .parent(entity)
                        .and_then(|p| scene.world_matrix(p))
                        .map_or(local, |p| Mat4::from_cols_array_2d(&p) * local)
                });
            drag.traversal.push((entity, preview));
        }
        while let Some((entity, preview)) = drag.traversal.pop() {
            let Some(current) = scene.world_matrix(entity) else {
                continue;
            };
            drag.members
                .insert(entity, (Mat4::from_cols_array_2d(&current), preview));
            for &child in scene.children(entity).unwrap_or_default() {
                let child_preview = preview.and_then(|parent| {
                    scene
                        .local_transform(child)
                        .map(|local| parent * Mat4::from_cols_array_2d(&local.to_matrix()))
                });
                drag.traversal.push((child, child_preview));
            }
        }
    }
    pub(crate) fn show_handles(
        &mut self,
        ctx: &egui::Context,
        scene: &Scene,
        camera: &Camera,
        size: [u32; 2],
    ) {
        self.refresh_drag(scene);
        let Some(view) = View::new(camera, size) else {
            self.gizmo.clear();
            return;
        };
        let ppp = ctx.pixels_per_point();
        let painter = ctx.layer_painter(egui::LayerId::background());
        let point = |p: DVec2| egui::pos2(p.x as f32 / ppp, p.y as f32 / ppp);
        let delta = self.gizmo.drag.as_ref().map_or(Mat4::IDENTITY, |d| d.delta);
        if self.selected.len() > 1 {
            for reference in &self.selected {
                if let Some(world) = reference
                    .resolved(scene)
                    .and_then(|e| scene.world_matrix(e))
                    && let Some(pixel) = view.screen(
                        (delta * Mat4::from_cols_array_2d(&world))
                            .w_axis
                            .truncate()
                            .as_dvec3(),
                    )
                {
                    painter.circle_stroke(
                        point(pixel),
                        5.,
                        egui::Stroke::new(1.5, egui::Color32::WHITE),
                    );
                }
            }
        }
        if let Some(d) = &mut self.gizmo.drag {
            d.view = view;
        }
        self.gizmo.frame = self.selected_entity(scene).and_then(|entity| {
            let target = Target::new(scene, entity)?;
            let pivot = delta.transform_point3(target.world.w_axis.truncate());
            Handles::build(
                target,
                view,
                self.gizmo.mode,
                pivot.as_dvec3(),
                f64::from(ppp),
            )
        });
        let Some(frame) = &self.gizmo.frame else {
            return;
        };
        let colors = [
            egui::Color32::LIGHT_RED,
            egui::Color32::LIGHT_GREEN,
            egui::Color32::LIGHT_BLUE,
        ];
        for segment in &frame.segments {
            let color = colors[segment.axis];
            let b = point(segment.b);
            painter.line_segment([point(segment.a), b], egui::Stroke::new(2., color));
            if self.gizmo.mode == Mode::Move {
                painter.circle_filled(b, 4., color);
                painter.text(
                    b + egui::vec2(5., -5.),
                    egui::Align2::LEFT_BOTTOM,
                    ["X", "Y", "Z"][segment.axis],
                    egui::FontId::monospace(12.),
                    color,
                );
            }
        }
    }
    pub(crate) fn start_drag(&mut self, scene: &Scene, position: [f64; 2]) -> bool {
        if self.viewport.is_none() {
            return false;
        }
        let Some(frame) = &self.gizmo.frame else {
            return false;
        };
        let p = DVec2::from(position);
        let Some(axis) = frame.hit(p) else {
            return false;
        };
        self.gizmo.drag = Drag::start(frame, scene, self.gizmo.mode, DVec3::AXES[axis], p);
        if self.gizmo.drag.is_some() && self.selected.len() > 1 {
            match self.group_targets(scene) {
                Ok(targets) => self.gizmo.drag.as_mut().unwrap().targets = targets,
                Err(error) => {
                    self.gizmo.clear();
                    self.set_status(error);
                }
            }
            // A rejected handle press must not fall through to ordinary picking.
            return true;
        }
        self.gizmo.drag.is_some()
    }
    pub(crate) fn dragging(&self) -> bool {
        self.gizmo.drag.is_some()
    }
    pub(crate) fn move_drag(&mut self, p: [f64; 2]) {
        if let Some(d) = &mut self.gizmo.drag {
            d.valid = d.update(p.into()).is_some();
        }
    }
    pub(crate) fn preview_drag(&self, items: &mut [crate::simulation::SceneModel<'_>]) {
        let Some(d) = &self.gizmo.drag else {
            return;
        };
        for item in items {
            if let Some(&(current, preview)) = d.members.get(&item.entity) {
                let rendered = Mat4::from_cols_array_2d(&item.transform);
                // Keep interpolation on moving objects. For authored poses draw precisely
                // the local transforms that releasing the gesture would install.
                item.transform = match preview {
                    Some(world) if rendered == current => world,
                    _ => d.delta * rendered,
                }
                .to_cols_array_2d();
            }
        }
    }
    pub(crate) fn finish_drag(
        &mut self,
        scene: &mut Scene,
    ) -> Result<Option<(Entity, Transform)>, String> {
        let Some(d) = self.gizmo.drag.take() else {
            return Ok(None);
        };
        self.gizmo.frame = None;
        if !d.valid {
            return Err("Drag ended outside the handle plane".into());
        }
        if d.delta == Mat4::IDENTITY {
            return Ok(None);
        }
        self.publish_group_delta(scene, &d.targets, d.delta)
            .map(Some)
    }

    fn group_targets(&self, scene: &Scene) -> Result<Vec<Target>, String> {
        self.selected
            .iter()
            .map(|r| {
                r.resolved(scene)
                    .and_then(|e| Target::new(scene, e))
                    .ok_or_else(|| "A selected entity is no longer in the scene".into())
            })
            .collect()
    }
    pub(super) fn edit_group(
        &mut self,
        scene: &mut Scene,
        edit: super::DebugEdit,
    ) -> Result<(Entity, Transform), String> {
        let targets = self.group_targets(scene)?;
        let pivot = targets
            .last()
            .expect("group has an active member")
            .world
            .w_axis
            .truncate();
        let around = |m| Mat4::from_translation(pivot) * m * Mat4::from_translation(-pivot);
        let delta = match edit {
            super::DebugEdit::Translate(offset) => Mat4::from_translation(offset.into()),
            super::DebugEdit::RotateY(angle) => around(Mat4::from_rotation_y(angle)),
            super::DebugEdit::MultiplyScale(factor) => {
                if !factor.is_finite() || factor <= 0. {
                    return Err("Invalid group scale".into());
                }
                let selected: HashSet<_> = targets
                    .iter()
                    .filter_map(|t| t.id.resolved(scene))
                    .collect();
                let mut bounded = factor;
                for t in &targets {
                    let e = t.id.resolved(scene).expect("captured group member");
                    if super::history::selected_ancestor(scene, e, &selected).is_some() {
                        continue;
                    }
                    for axis in t.local.scale {
                        if factor > 1. {
                            bounded = bounded.min((10. / axis).max(1.));
                        } else {
                            bounded = bounded.max((0.1 / axis).min(1.));
                        }
                    }
                }
                around(Mat4::from_scale(glam::Vec3::splat(bounded)))
            }
        };
        self.publish_group_delta(scene, &targets, delta)
    }

    fn publish_group_delta(
        &mut self,
        scene: &mut Scene,
        targets: &[Target],
        delta: Mat4,
    ) -> Result<(Entity, Transform), String> {
        let before = targets
            .iter()
            .map(|t| {
                t.unchanged(scene)
                    .map(|e| (e, t.local))
                    .ok_or("A selected target changed during the edit")
            })
            .collect::<Result<Vec<_>, _>>()?;
        let selected: HashSet<_> = before.iter().map(|&(entity, _)| entity).collect();
        let mut edits = Vec::new();
        for ((entity, _), target) in before.iter().zip(targets) {
            let world = delta * target.world;
            if !world.is_finite()
                || world.w_axis.truncate().abs().max_element() > engine_scene::MAX_COORDINATE
            {
                return Err("A selected world transform exceeds scene bounds".into());
            }
            // A selected ancestor already carries this object through the same world delta.
            if super::history::selected_ancestor(scene, *entity, &selected).is_none() {
                let local = scene
                    .local_transform_for_world_matrix(*entity, world.to_cols_array_2d())
                    .map_err(|e| e.to_string())?;
                edits.push((*entity, local));
            }
        }
        scene
            .try_set_disjoint_local_transforms(&edits)
            .map_err(|e| e.to_string())?;
        self.history.record(scene, &before);
        self.set_status("Transform applied");
        let entity = before.last().expect("transform group is nonempty").0;
        Ok((
            entity,
            scene
                .local_transform(entity)
                .expect("published selected transform"),
        ))
    }
}

#[cfg(test)]
mod tests;
