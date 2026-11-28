use crate::game::{HudColorRole, HudModel, HudPanel};
use egui::{Color32, FontId, Pos2, Rect, Vec2};
use std::collections::{BTreeMap, BTreeSet};

const MAX_PANELS: usize = 8;
const MAX_SLOTS: usize = 16;
const MAX_TOASTS: usize = 8;

/// One shared-atlas presenter; notifications advance even while the inspector hides the HUD.
#[derive(Default)]
pub(crate) struct GameHudPresenter {
    first_seen: BTreeMap<u64, f64>,
    active: Vec<crate::game::HudToast>,
}
impl GameHudPresenter {
    pub fn update(&mut self, hud: &HudModel, now: f64) {
        let present: BTreeSet<_> = hud.toasts.iter().take(MAX_TOASTS).map(|t| t.id).collect();
        self.first_seen.retain(|id, _| present.contains(id));
        self.active.clear();
        let mut unique = BTreeSet::new();
        for toast in hud.toasts.iter().take(MAX_TOASTS) {
            if !unique.insert(toast.id) {
                continue;
            }
            let first = *self.first_seen.entry(toast.id).or_insert(now);
            if now - first < toast.duration.as_secs_f64() && !toast.duration.is_zero() {
                self.active.push(toast.clone());
            }
        }
    }
    pub fn draw(&self, context: &egui::Context, hud: &HudModel) {
        let screen = context.content_rect();
        let painter = context
            .layer_painter(egui::LayerId::new(
                egui::Order::Middle,
                egui::Id::unique("engine_hud"),
            ))
            .with_clip_rect(screen);
        let layout = HudLayout::new(screen, hud, self.active.len(), |panel| {
            let text_width = |value: &str, size| {
                painter
                    .layout_no_wrap(
                        value.chars().take(512).collect(),
                        FontId::proportional(size),
                        Color32::WHITE,
                    )
                    .size()
                    .x
            };
            panel
                .lines
                .iter()
                .take(6)
                .map(|line| text_width(line, 12.0))
                .fold(text_width(&panel.title, 16.0), f32::max)
                .ceil()
                + 20.0
        });
        for (rect, panel) in layout.panels.iter().zip(&hud.panels) {
            frame(&painter, *rect, HudColorRole::Neutral);
            let p = painter.with_clip_rect(rect.shrink(6.0));
            let inner = rect.shrink(9.0);
            let mut y = inner.top();
            text(
                &p,
                Rect::from_min_size(Pos2::new(inner.left(), y), Vec2::new(inner.width(), 22.0)),
                &panel.title,
                16.0,
                HudColorRole::Accent,
                1,
            );
            y += 23.0;
            if layout.compact {
                continue;
            }
            let mut overflow = false;
            for line in panel.lines.iter().take(6) {
                if y + 16.0 > inner.bottom() {
                    overflow = true;
                    break;
                }
                text(
                    &p,
                    Rect::from_min_size(Pos2::new(inner.left(), y), Vec2::new(inner.width(), 16.0)),
                    line,
                    12.0,
                    HudColorRole::Neutral,
                    1,
                );
                y += 16.0;
            }
            for meter in panel.meters.iter().take(4) {
                if y + 30.0 > inner.bottom() {
                    overflow = true;
                    break;
                }
                let label = if meter.value.is_finite()
                    && meter.maximum.is_finite()
                    && meter.maximum > 0.0
                {
                    format!(
                        "{}   {:.0} / {:.0}",
                        meter.label,
                        meter.value.clamp(0.0, meter.maximum),
                        meter.maximum
                    )
                } else {
                    format!("{}   --", meter.label)
                };
                text(
                    &p,
                    Rect::from_min_size(Pos2::new(inner.left(), y), Vec2::new(inner.width(), 16.0)),
                    &label,
                    11.0,
                    meter.role,
                    1,
                );
                let bar = Rect::from_min_size(
                    Pos2::new(inner.left(), y + 18.0),
                    Vec2::new(inner.width(), 8.0),
                );
                p.rect_filled(bar, 2.0, Color32::from_rgb(34, 45, 47));
                let filled = Rect::from_min_size(
                    bar.min,
                    Vec2::new(bar.width() * meter.fraction(), bar.height()),
                );
                p.rect_filled(filled, 2.0, color(meter.role));
                y += 30.0;
            }
            if overflow || panel.lines.len() > 6 || panel.meters.len() > 4 {
                text(
                    &p,
                    Rect::from_min_size(
                        Pos2::new(inner.left(), inner.bottom() - 12.0),
                        Vec2::new(inner.width(), 12.0),
                    ),
                    "…",
                    10.0,
                    HudColorRole::Warning,
                    1,
                );
            }
        }
        let offset = slot_offset(hud, layout.slots.len());
        for (i, (rect, slot)) in layout
            .slots
            .iter()
            .zip(hud.slots.iter().skip(offset))
            .enumerate()
        {
            let role = if slot.selected {
                HudColorRole::Accent
            } else {
                HudColorRole::Neutral
            };
            frame(&painter, *rect, role);
            let inner = rect.shrink(6.0);
            let label = format!(
                "{}{}{}",
                if i == 0 && offset > 0 { "‹ " } else { "" },
                slot.label,
                if i + 1 == layout.slots.len() && offset + layout.slots.len() < hud.slots.len() {
                    " ›"
                } else {
                    ""
                }
            );
            text(
                &painter,
                Rect::from_min_size(inner.min, Vec2::new(inner.width(), 16.0)),
                &label,
                12.0,
                role,
                1,
            );
            text(
                &painter,
                Rect::from_min_size(
                    inner.min + Vec2::new(0.0, 18.0),
                    Vec2::new(inner.width(), 14.0),
                ),
                &slot.detail,
                10.0,
                HudColorRole::Neutral,
                1,
            );
        }
        if let Some(rect) = layout.prompt {
            frame(&painter, rect, HudColorRole::Neutral);
            text(
                &painter,
                rect.shrink(5.0),
                &hud.prompt,
                12.0,
                HudColorRole::Accent,
                1,
            );
        }
        for (rect, toast) in layout.toasts.iter().zip(&self.active) {
            frame(&painter, *rect, toast.role);
            text(&painter, rect.shrink(5.0), &toast.text, 12.0, toast.role, 1);
        }
        if hud.crosshair && !layout.compact {
            let center = screen.center();
            let stroke = egui::Stroke::new(2.0, color(HudColorRole::Neutral));
            for axis in [Vec2::X, Vec2::Y] {
                painter.line_segment([center - axis * 8.0, center - axis * 3.0], stroke);
                painter.line_segment([center + axis * 3.0, center + axis * 8.0], stroke);
            }
        }
    }
}
fn slot_offset(hud: &HudModel, visible: usize) -> usize {
    let selected = hud.slots.iter().position(|s| s.selected).unwrap_or(0);
    selected
        .saturating_add(1)
        .saturating_sub(visible)
        .min(hud.slots.len().saturating_sub(visible))
}
fn color(role: HudColorRole) -> Color32 {
    match role {
        HudColorRole::Neutral => Color32::from_rgb(219, 235, 218),
        HudColorRole::Accent => Color32::from_rgb(100, 202, 230),
        HudColorRole::Positive => Color32::from_rgb(85, 184, 154),
        HudColorRole::Warning => Color32::from_rgb(239, 202, 112),
        HudColorRole::Danger => Color32::from_rgb(221, 88, 76),
    }
}
fn frame(p: &egui::Painter, rect: Rect, role: HudColorRole) {
    p.rect_filled(rect, 5.0, Color32::from_rgba_unmultiplied(8, 18, 24, 225));
    p.rect_stroke(
        rect,
        5.0,
        egui::Stroke::new(1.0, color(role)),
        egui::StrokeKind::Inside,
    );
}
fn text(p: &egui::Painter, rect: Rect, value: &str, size: f32, role: HudColorRole, rows: usize) {
    if !rect.is_positive() {
        return;
    }
    let value: String = value.chars().take(512).collect();
    let mut job =
        egui::text::LayoutJob::simple(value, FontId::proportional(size), color(role), rect.width());
    job.wrap.max_rows = rows;
    job.wrap.break_anywhere = true;
    let galley = p.layout_job(job);
    p.with_clip_rect(p.clip_rect().intersect(rect))
        .galley(rect.min, galley, color(role));
}

/// All rectangles are logical points; renderer applies FullOutput pixels_per_point once.
struct HudLayout {
    panels: Vec<Rect>,
    slots: Vec<Rect>,
    prompt: Option<Rect>,
    toasts: Vec<Rect>,
    compact: bool,
}
impl HudLayout {
    fn new(
        screen: Rect,
        hud: &HudModel,
        toast_count: usize,
        preferred_width: impl Fn(&HudPanel) -> f32,
    ) -> Self {
        let mut result = Self {
            panels: vec![],
            slots: vec![],
            prompt: None,
            toasts: vec![],
            compact: false,
        };
        let margin = 12.0_f32
            .min(screen.width() * 0.05)
            .min(screen.height() * 0.05);
        let safe = screen.shrink(margin);
        if safe.width() < 180.0 || safe.height() < 160.0 {
            result.compact = true;
            if !hud.panels.is_empty() {
                result.panels.push(safe);
            }
            return result;
        }
        let gap = 8.0;
        let requested = hud.slots.len().min(MAX_SLOTS);
        let columns = ((safe.width() + gap) / 110.0).floor().max(1.0) as usize;
        let columns = columns.min(requested.max(1));
        let prompt_height = if hud.prompt.is_empty() { 0.0 } else { 36.0 };
        let max_bottom = safe.height() * 0.4;
        let capacity_rows = ((max_bottom - prompt_height) / (46.0 + gap))
            .floor()
            .max(1.0) as usize;
        let count = requested.min(columns * capacity_rows);
        let rows = count.div_ceil(columns);
        let row_height = if rows == 0 {
            0.0
        } else {
            ((max_bottom - prompt_height - gap * rows as f32) / rows as f32).clamp(12.0, 46.0)
        };
        let bottom_height = rows as f32 * (row_height + gap) + prompt_height;
        let bottom_top = safe.bottom() - bottom_height;
        let slot_width = ((safe.width() - gap * (columns - 1) as f32) / columns as f32).min(110.0);
        for i in 0..count {
            let row = i / columns;
            let col = i % columns;
            let in_row = (count - row * columns).min(columns);
            let width = in_row as f32 * slot_width + (in_row - 1) as f32 * gap;
            let x = safe.center().x - width * 0.5 + col as f32 * (slot_width + gap);
            result.slots.push(Rect::from_min_size(
                Pos2::new(
                    x,
                    bottom_top + prompt_height + row as f32 * (row_height + gap),
                ),
                Vec2::new(slot_width, row_height),
            ));
        }
        if prompt_height > 0.0 {
            result.prompt = Some(Rect::from_min_size(
                Pos2::new(safe.left(), bottom_top),
                Vec2::new(safe.width(), prompt_height - gap),
            ));
        }
        let toast_count = toast_count.min(3);
        let toast_height = toast_count as f32 * 30.0;
        let toast_top = bottom_top - toast_height - gap;
        for i in 0..toast_count {
            let width = safe.width().min(340.0);
            result.toasts.push(Rect::from_min_size(
                Pos2::new(safe.center().x - width * 0.5, toast_top + i as f32 * 30.0),
                Vec2::new(width, 28.0),
            ));
        }
        let count = hud.panels.len().min(MAX_PANELS);
        let cols = if safe.width() >= 480.0 && count > 1 {
            2
        } else {
            1
        };
        let rows = count.div_ceil(cols);
        let desired = hud
            .panels
            .iter()
            .take(MAX_PANELS)
            .map(|p| {
                46.0 + p.lines.len().min(6) as f32 * 16.0 + p.meters.len().min(4) as f32 * 30.0
            })
            .fold(0.0_f32, f32::max);
        let room = (toast_top - safe.top() - gap)
            .max(0.0)
            .min(safe.height() * 0.56);
        let height = if rows == 0 {
            0.0
        } else {
            ((room - gap * (rows - 1) as f32) / rows as f32)
                .max(1.0)
                .min(desired)
        };
        let available = (safe.width() - gap * (cols - 1) as f32) / cols as f32;
        for (i, panel) in hud.panels.iter().take(count).enumerate() {
            let width = if available <= 300.0 {
                available
            } else {
                preferred_width(panel).clamp(300.0, available.min(560.0))
            };
            let x = if i % cols == 0 {
                safe.left()
            } else {
                safe.right() - width
            };
            result.panels.push(Rect::from_min_size(
                Pos2::new(x, safe.top() + (i / cols) as f32 * (height + gap)),
                Vec2::new(width, height),
            ));
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{HudMeter, HudPanel, HudSlot, HudToast};
    use std::time::Duration;
    fn fixture() -> HudModel {
        HudModel {
            panels: vec![
                HudPanel {
                    title: "Calibration".into(),
                    lines: vec!["application label".into()],
                    meters: vec![HudMeter {
                        label: "Voltage".into(),
                        value: 62.0,
                        maximum: 100.0,
                        role: HudColorRole::Accent,
                    }],
                },
                HudPanel {
                    title: "Session".into(),
                    lines: vec!["local".into()],
                    ..Default::default()
                },
            ],
            slots: (0..4)
                .map(|i| HudSlot {
                    label: format!("Slot {i}"),
                    detail: "fixture".into(),
                    selected: i == 1,
                })
                .collect(),
            prompt: "Application prompt".into(),
            crosshair: true,
            toasts: vec![HudToast {
                id: 1,
                text: "Notice".into(),
                duration: Duration::from_secs(2),
                role: HudColorRole::Warning,
            }],
        }
    }
    #[test]
    fn layout_keeps_normal_and_enlarged_regions_inside_without_overlap() {
        let model = fixture();
        for (w, h, scale) in [
            (800.0, 600.0, 1.0),
            (800.0, 600.0, 1.5),
            (1280.0, 720.0, 1.5),
            (360.0, 640.0, 1.0),
        ] {
            let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(w / scale, h / scale));
            let l = HudLayout::new(screen, &model, 1, |_| 510.0);
            assert_eq!(l.panels.len(), 2);
            assert_eq!(l.slots.len(), 4);
            let rectangles: Vec<_> = l
                .panels
                .iter()
                .chain(&l.slots)
                .chain(&l.toasts)
                .chain(l.prompt.iter())
                .collect();
            for (i, r) in rectangles.iter().enumerate() {
                assert!(
                    r.is_positive() && screen.contains_rect(**r),
                    "{w}/{scale}: {r:?}"
                );
                for other in &rectangles[i + 1..] {
                    assert!(
                        !r.intersects(**other),
                        "overlap at {w}/{scale}: {r:?} {other:?}"
                    );
                }
            }
        }
    }
    #[test]
    fn tiny_and_excessive_huds_are_bounded() {
        let mut m = fixture();
        m.panels = vec![m.panels[0].clone(); 100];
        m.slots = vec![m.slots[0].clone(); 100];
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0));
        let l = HudLayout::new(screen, &m, 100, |_| 800.0);
        assert_eq!(l.panels.len(), 8);
        assert_eq!(l.slots.len(), 16);
        assert_eq!(l.toasts.len(), 3);
        assert!(
            l.panels
                .iter()
                .chain(&l.slots)
                .chain(&l.toasts)
                .all(|r| screen.contains_rect(*r))
        );
        let screen = Rect::from_min_size(Pos2::ZERO, Vec2::new(1.0, 1.0));
        let l = HudLayout::new(screen, &m, 100, |_| 800.0);
        assert!(l.compact && l.panels.len() == 1 && l.slots.is_empty());
        assert!(screen.contains_rect(l.panels[0]));
    }
    #[test]
    fn overflow_slots_keep_selection_visible_and_narrow_bounds_finite() {
        let mut m = fixture();
        m.slots = vec![m.slots[0].clone(); 100];
        m.slots[82].selected = true;
        assert_eq!(slot_offset(&m, 8), 75);
        for size in [Vec2::new(200.0, 200.0), Vec2::new(320.0, 240.0)] {
            let screen = Rect::from_min_size(Pos2::ZERO, size);
            let l = HudLayout::new(screen, &m, 3, |_| 1500.0);
            assert!(
                l.slots
                    .iter()
                    .chain(&l.panels)
                    .chain(&l.toasts)
                    .all(|r| r.is_positive() && screen.contains_rect(*r))
            );
        }
    }
    #[test]
    fn meters_reject_nan_and_invalid_range_and_clamp_values() {
        let mut meter = fixture().panels.remove(0).meters.remove(0);
        assert!((meter.fraction() - 0.62).abs() < 0.00001);
        meter.value = -1.0;
        assert_eq!(meter.fraction(), 0.0);
        meter.value = 200.0;
        assert_eq!(meter.fraction(), 1.0);
        for v in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            meter.maximum = v;
            assert_eq!(meter.fraction(), 0.0);
        }
        meter.maximum = 100.0;
        meter.value = f32::NAN;
        assert_eq!(meter.fraction(), 0.0);
    }
    #[test]
    fn toast_ids_expire_while_hidden_and_readd_starts_new_timer() {
        let mut p = GameHudPresenter::default();
        let mut m = fixture();
        p.update(&m, 10.0);
        assert_eq!(p.active.len(), 1);
        p.update(&m, 11.9);
        assert_eq!(p.active.len(), 1);
        p.update(&m, 12.0);
        assert!(p.active.is_empty());
        p.update(&m, 50.0);
        assert!(p.active.is_empty());
        let toast = m.toasts.pop().unwrap();
        p.update(&m, 51.0);
        m.toasts = vec![toast.clone(), toast];
        p.update(&m, 52.0);
        assert_eq!(p.active.len(), 1);
        m.toasts[0].duration = Duration::ZERO;
        p.update(&m, 52.1);
        assert!(p.active.is_empty());
        m.toasts = (0..100)
            .map(|i| HudToast {
                id: i,
                ..m.toasts[0].clone()
            })
            .collect();
        p.update(&m, 53.0);
        assert!(p.first_seen.len() <= 8);
    }
    #[test]
    fn long_control_hints_use_available_space_and_stay_bounded_on_narrow_screens() {
        let font = include_bytes!("../../../assets/fonts/IBMPlexMono-Regular.ttf");
        let mut ui = crate::ui::UiContext::with_scale_and_font(1.0, Some(font.to_vec()));
        let row = "WASD move | RMB look | V camera | Space jump | Shift sprint";
        let mut model = HudModel::default();
        model.panels.push(HudPanel {
            title: "Controls".into(),
            lines: vec![row.into()],
            ..Default::default()
        });
        let presenter = GameHudPresenter::default();
        for (width, height, scale, expect_elided) in [
            (640, 360, 1.0, false),
            (800, 600, 1.5, false),
            (1280, 720, 1.0, false),
            (320, 240, 1.0, true),
        ] {
            let (_, mut output) = ui.frame(width, height, scale, |ctx| presenter.draw(ctx, &model));
            output.textures_delta.clear();
            let (clip, glyphs) = output
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == row => Some((s.clip_rect, t)),
                    _ => None,
                })
                .expect("control row must be drawn");
            assert_eq!(
                glyphs.galley.elided, expect_elided,
                "{width}x{height} at {scale}"
            );
            assert!(clip.contains_rect(glyphs.galley.rect.translate(glyphs.pos.to_vec2())));
        }
    }

    #[test]
    fn actual_egui_output_contains_game_labels_and_keeps_atlas_on_dpi_change() {
        let mut ui = crate::ui::UiContext::default();
        let m = fixture();
        let mut p = GameHudPresenter::default();
        p.update(&m, 0.0);
        for scale in [1.0, 1.5, 1.0] {
            let (ctx, mut output) = ui.frame(800, 600, scale, |ctx| p.draw(ctx, &m));
            assert_eq!(output.pixels_per_point, scale);
            assert!(!output.shapes.is_empty());
            let labels: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                    _ => None,
                })
                .collect();
            assert!(labels.iter().any(|t| t.contains("Voltage")));
            assert!(labels.iter().any(|t| t.contains("Application prompt")));
            for shape in &output.shapes {
                if let egui::Shape::Text(t) = &shape.shape
                    && ["Application prompt", "Notice"].contains(&t.galley.job.text.as_str())
                {
                    assert!(
                        shape
                            .clip_rect
                            .contains_rect(t.galley.rect.translate(t.pos.to_vec2())),
                        "prompt/notice glyph line clipped"
                    );
                }
            }
            assert!(labels.iter().all(|t| !t.contains("SURVIVING ORNITH")));
            let meshes =
                ctx.tessellate(std::mem::take(&mut output.shapes), output.pixels_per_point);
            assert!(!meshes.is_empty());
            assert!(meshes.iter().all(|p| p.clip_rect.is_finite()));
            output.textures_delta.clear();
        }
    }
}
