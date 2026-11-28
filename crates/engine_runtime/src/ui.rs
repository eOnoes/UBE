/// One atlas-owning context shared by all runtime UI views.
pub(crate) struct UiContext {
    pub context: egui::Context,
    started: std::time::Instant,
    scale: f32,
    events: Vec<egui::Event>,
    pointer: Option<[f64; 2]>,
    primary_down: bool,
    pub(crate) pointer_layout_ready: bool,
}
impl Default for UiContext {
    fn default() -> Self {
        let context = egui::Context::default();
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "IBM Plex Mono".into(),
            std::sync::Arc::new(egui::FontData::from_static(include_bytes!(
                "../../../assets/fonts/IBMPlexMono-Regular.ttf"
            ))),
        );
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            fonts
                .families
                .entry(family)
                .or_default()
                .insert(0, "IBM Plex Mono".into());
        }
        context.set_fonts(fonts);
        Self {
            context,
            started: std::time::Instant::now(),
            scale: 1.0,
            events: Vec::new(),
            pointer: None,
            primary_down: false,
            pointer_layout_ready: false,
        }
    }
}
/// Validate optional runtime font bytes before giving them to egui.
pub(crate) fn load_asset_font(
    root: &engine_assets::AssetRoot,
    explicit: Option<&str>,
) -> Result<Option<Vec<u8>>, crate::RuntimeError> {
    let path = explicit.unwrap_or("fonts/IBMPlexMono-Regular.ttf");
    if root.is_packed()
        && root
            .resource_kind(path)
            .map_err(crate::RuntimeError::asset_path)?
            .is_some_and(|k| k != engine_assets::pack::PackKind::Font)
    {
        return Err(crate::RuntimeError::asset_path(
            engine_assets::AssetPathError::Invalid {
                path: path.into(),
                reason: "packed resource is not a font",
            },
        ));
    }
    let bytes = match root.read_limited(path, 16 * 1024 * 1024) {
        Ok(bytes) => bytes,
        Err(error) if explicit.is_none() && error.is_not_found() => {
            tracing::info!("using embedded UI font");
            return Ok(None);
        }
        Err(error) => return Err(crate::RuntimeError::asset_path(error)),
    };
    ab_glyph::FontRef::try_from_slice(&bytes).map_err(|_| {
        crate::RuntimeError::font(format!(
            "invalid UI font {path} in root {}",
            root.path().display()
        ))
    })?;
    tracing::info!(root=%root.path().display(),path,bytes=bytes.len(),"UI font loaded from asset root");
    Ok(Some(bytes))
}

impl UiContext {
    pub fn with_scale_and_font(scale: f32, bytes: Option<Vec<u8>>) -> Self {
        let ui = Self::with_scale(scale);
        if let Some(bytes) = bytes {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "IBM Plex Mono".into(),
                std::sync::Arc::new(egui::FontData::from_owned(bytes)),
            );
            for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts
                    .families
                    .entry(family)
                    .or_default()
                    .insert(0, "IBM Plex Mono".into());
            }
            ui.context.set_fonts(fonts);
        }
        ui
    }
    fn points(&self, position: [f64; 2]) -> egui::Pos2 {
        egui::pos2(position[0] as f32, position[1] as f32) / self.context.pixels_per_point()
    }

    pub(crate) fn pointer_moved(&mut self, position: Option<[f64; 2]>) {
        self.pointer = position;
        if position.is_some() && !self.pointer_layout_ready {
            // Keep physical coordinates until the next frame establishes the new scale.
            return;
        }
        let event = match position {
            Some(p) => egui::Event::PointerMoved(self.points(p)),
            None => egui::Event::PointerGone,
        };
        if matches!(self.events.last(), Some(egui::Event::PointerMoved(_))) {
            self.events.pop();
        }
        self.events.push(event);
    }

    pub(crate) fn primary_button(&mut self, position: Option<[f64; 2]>, pressed: bool) -> bool {
        if pressed && !position.is_some_and(|p| self.covers_pixel(p))
            || !pressed && !self.primary_down
        {
            return false;
        }
        self.primary_down = pressed;
        self.pointer_moved(position);
        self.events.push(egui::Event::PointerButton {
            pos: position.map_or(egui::pos2(-10000., -10000.), |p| self.points(p)),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        });
        true
    }

    pub(crate) fn cancel_pointer(&mut self) {
        self.events.clear();
        // End even a press already consumed in a previous frame outside every widget.
        let pos = egui::pos2(-10000., -10000.);
        self.events.push(egui::Event::PointerMoved(pos));
        self.events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::default(),
        });
        self.pointer_moved(None);
        self.primary_down = false;
        self.pointer_layout_ready = false;
    }

    pub(crate) fn scroll(&mut self, horizontal: f32, vertical: f32) -> bool {
        if !self.pointer.is_some_and(|p| self.covers_pixel(p)) {
            return false;
        }
        self.events.push(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            delta: egui::vec2(horizontal, vertical),
            modifiers: egui::Modifiers::default(),
        });
        true
    }

    pub(crate) fn covers_pixel(&self, position: [f64; 2]) -> bool {
        if !self.pointer_layout_ready {
            return false;
        }
        let points = self.points(position);
        self.context
            .layer_id_at(points)
            .is_some_and(|layer| layer.order != egui::Order::Background)
    }

    pub fn with_scale(scale: f32) -> Self {
        let ui = Self {
            scale,
            ..Self::default()
        };
        // Initialize before the first pass. A scheduled zoom change uses the prior
        // viewport rectangle, which does not exist yet at startup.
        ui.context
            .options_mut(|options| options.zoom_factor = scale);
        ui
    }
    pub fn time(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }
    pub fn frame(
        &mut self,
        width: u32,
        height: u32,
        native_scale: f32,
        draw: impl FnMut(&egui::Context),
    ) -> (egui::Context, egui::FullOutput) {
        self.frame_at(width, height, native_scale, self.time(), draw)
    }
    fn frame_at(
        &mut self,
        width: u32,
        height: u32,
        native_scale: f32,
        time: f64,
        draw: impl FnMut(&egui::Context),
    ) -> (egui::Context, egui::FullOutput) {
        let native_scale = if native_scale.is_finite() && native_scale > 0.0 {
            native_scale
        } else {
            1.0
        };
        let effective_scale = native_scale * self.scale;
        if !self.pointer_layout_ready
            && let Some([x, y]) = self.pointer
        {
            self.events.push(egui::Event::PointerMoved(
                egui::pos2(x as f32, y as f32) / effective_scale,
            ));
        }
        let mut input = egui::RawInput {
            time: Some(time),
            events: std::mem::take(&mut self.events),
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width.max(1) as f32, height.max(1) as f32) / effective_scale,
            )),
            ..Default::default()
        };
        input
            .viewports
            .get_mut(&egui::ViewportId::ROOT)
            .expect("default root viewport")
            .native_pixels_per_point = Some(native_scale);
        let output = self.context.run_pass(input, draw);
        self.pointer_layout_ready = true;
        (self.context.clone(), output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_dpi_and_user_zoom_are_applied_once_and_time_is_explicit() {
        for zoom in [1.0, 1.5] {
            let mut ui = UiContext::with_scale(zoom);
            for (n, native) in [1.0, 1.5, 2.0, 1.0].into_iter().enumerate() {
                let time = 5.0 + n as f64 * 0.01;
                let (_, mut output) = ui.frame_at(1200, 900, native, time, |ctx| {
                    // Context::content_rect rounds to egui grid; assert raw viewport dimensions exactly.
                    let rect = ctx.input(|i| i.content_rect());
                    assert!((rect.width() - 1200.0 / (native * zoom)).abs() < 0.001);
                    assert!((rect.height() - 900.0 / (native * zoom)).abs() < 0.001);
                    assert_eq!(ctx.input(|i| i.time), time);
                });
                assert!((output.pixels_per_point - native * zoom).abs() < 0.001);
                output.textures_delta.clear();
            }
        }
    }
    #[test]
    fn inspector_window_intercepts_physical_pixels_with_dpi_and_zoom() {
        let mut ui = UiContext::with_scale(1.25);
        let mut rect = egui::Rect::NOTHING;
        let mut scale = 0.;
        for _ in 0..2 {
            let (_, mut output) = ui.frame(1200, 800, 1.5, |ctx| {
                rect = egui::Window::new("Pick blocker")
                    .fixed_pos(egui::pos2(20., 20.))
                    .show(ctx, |ui| ui.label("Select in the viewport"))
                    .unwrap()
                    .response
                    .rect;
            });
            scale = output.pixels_per_point;
            output.textures_delta.clear();
        }
        let inside = rect.center() * scale;
        assert!(ui.covers_pixel([inside.x as f64, inside.y as f64]));
        assert!(!ui.covers_pixel([1100., 750.]));
    }

    #[test]
    fn inspector_uses_scaled_native_click_and_cancels_interrupted_press() {
        let mut ui = UiContext::with_scale(1.25);
        let mut checked = false;
        let mut center = egui::Pos2::ZERO;
        let mut draw = |ui: &mut UiContext, checked: &mut bool| {
            let (_, mut output) = ui.frame(1000, 800, 1.5, |ctx| {
                egui::Window::new("Inspector")
                    .fixed_pos(egui::pos2(30., 30.))
                    .show(ctx, |ui| {
                        center = ui.checkbox(checked, "Navigation cells").rect.center();
                    });
            });
            output.textures_delta.clear();
            let px = center * ui.context.pixels_per_point();
            [f64::from(px.x), f64::from(px.y)]
        };
        draw(&mut ui, &mut checked);
        let p = Some(draw(&mut ui, &mut checked));
        assert!(ui.primary_button(p, true));
        draw(&mut ui, &mut checked);
        assert!(ui.primary_button(p, false));
        draw(&mut ui, &mut checked);
        assert!(checked);
        assert!(ui.primary_button(p, true));
        draw(&mut ui, &mut checked);
        ui.cancel_pointer();
        ui.pointer_moved(p);
        assert!(!ui.primary_button(p, true));
        assert!(!ui.scroll(0., 1.));
        draw(&mut ui, &mut checked);
        assert!(checked);
        assert!(ui.scroll(0., 1.));
        ui.pointer_moved(Some([990., 790.]));
        assert!(!ui.scroll(0., 1.));
    }

    #[test]
    fn pointer_move_between_display_change_and_redraw_uses_new_scale() {
        let mut ui = UiContext::with_scale(1.25);
        ui.frame(800, 600, 1., |_| {}).1.textures_delta.clear();
        ui.cancel_pointer();
        ui.pointer_moved(Some([150., 225.]));
        let (_, mut output) = ui.frame(800, 600, 1.5, |ctx| {
            assert_eq!(
                ctx.input(|i| i.pointer.hover_pos()),
                Some(egui::pos2(80., 120.))
            );
        });
        output.textures_delta.clear();
    }

    #[test]
    fn malformed_native_dpi_uses_one_and_zero_size_stays_finite() {
        let mut ui = UiContext::default();
        for native in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            let (_, mut out) = ui.frame_at(0, 0, native, 0.0, |ctx| {
                assert_eq!(ctx.content_rect().size(), egui::vec2(1.0, 1.0))
            });
            assert_eq!(out.pixels_per_point, 1.0);
            out.textures_delta.clear();
        }
    }
}

#[cfg(test)]
mod asset_font_tests {
    use super::*;
    #[test]
    fn root_font_fallback_explicit_errors_and_valid_bytes_are_checked_before_ui() {
        let dir = std::env::temp_dir().join(format!(
            "ube-font-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&dir).unwrap();
        let root = engine_assets::AssetRoot::select(Some(&dir), None, &dir, &dir).unwrap();
        assert!(load_asset_font(&root, None).unwrap().is_none());
        assert!(load_asset_font(&root, Some("missing.ttf")).is_err());
        std::fs::write(dir.join("font.ttf"), b"bad font").unwrap();
        let error = load_asset_font(&root, Some("font.ttf")).unwrap_err();
        assert!(
            std::error::Error::source(&error)
                .unwrap()
                .to_string()
                .contains("invalid UI font")
        );
        let data = include_bytes!("../../../assets/fonts/IBMPlexMono-Regular.ttf");
        std::fs::write(dir.join("font.ttf"), data).unwrap();
        assert_eq!(
            load_asset_font(&root, Some("font.ttf"))
                .unwrap()
                .unwrap()
                .as_slice(),
            data
        );
        let file = std::fs::File::create(dir.join("large.ttf")).unwrap();
        file.set_len(16 * 1024 * 1024 + 1).unwrap();
        drop(file);
        assert!(load_asset_font(&root, Some("large.ttf")).is_err());
        std::fs::remove_file(dir.join("font.ttf")).unwrap();
        std::fs::remove_file(dir.join("large.ttf")).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
