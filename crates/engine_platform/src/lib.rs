use engine_core::{WindowMode, WindowSettings};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use raw_window_handle::{
    DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WindowHandle,
};
use thiserror::Error;
use tracing::info;
use winit::application::ApplicationHandler;
use winit::event::{
    DeviceEvent, ElementState, MouseButton as NativeMouseButton, MouseScrollDelta, WindowEvent,
};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Window, WindowId};

/// Show a native error after the render loop exits. Works without a GPU device.
#[cfg(target_os = "windows")]
pub fn show_error_dialog(title: &str, message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let wide = |s: &str| {
        s.encode_utf16()
            .map(|c| if c == 0 { 0xfffd } else { c })
            .chain([0])
            .collect::<Vec<_>>()
    };
    let title = wide(title);
    let message = wide(message);
    // SAFETY: Both strings are NUL-terminated and remain alive for the modal call.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// Configuration required to create the application's native window.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WindowConfig {
    title: String,
    settings: WindowSettings,
}

impl WindowConfig {
    pub fn with_settings(mut self, settings: WindowSettings) -> Self {
        self.settings = settings;
        self
    }
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            settings: WindowSettings::default(),
        }
    }
}

fn window_attributes(config: &WindowConfig) -> winit::window::WindowAttributes {
    let s = config.settings;
    Window::default_attributes()
        .with_title(config.title.clone())
        .with_inner_size(winit::dpi::LogicalSize::new(s.width, s.height))
        .with_resizable(s.resizable)
        .with_maximized(s.mode == WindowMode::Maximized)
        .with_fullscreen(if s.mode == WindowMode::BorderlessFullscreen {
            Some(winit::window::Fullscreen::Borderless(None))
        } else {
            None
        })
}

/// An owned, cloneable handle to the native application window.
#[derive(Clone, Debug)]
pub struct NativeWindow(Arc<Window>, Arc<AtomicBool>);

impl NativeWindow {
    /// Apply a saved logical window size when returning from a desktop-sized mode.
    pub fn apply_window_settings(&self, previous: WindowSettings, next: WindowSettings) {
        if previous == next {
            return;
        }
        if previous.resizable != next.resizable {
            self.0.set_resizable(next.resizable);
        }
        if previous.mode != next.mode {
            if self.0.fullscreen().is_some() {
                self.0.set_fullscreen(None);
            }
            self.0.set_maximized(next.mode == WindowMode::Maximized);
            if next.mode == WindowMode::BorderlessFullscreen {
                self.0
                    .set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
            }
        }
        if next.mode == WindowMode::Windowed
            && (previous.mode != next.mode
                || previous.width != next.width
                || previous.height != next.height)
        {
            let _ = self
                .0
                .request_inner_size(winit::dpi::LogicalSize::new(next.width, next.height));
        }
        self.0.request_redraw();
    }
    pub fn scale_factor(&self) -> f64 {
        self.0.scale_factor()
    }

    pub fn has_focus(&self) -> bool {
        self.0.has_focus()
    }

    pub fn request_redraw(&self) {
        self.0.request_redraw();
    }

    pub fn size(&self) -> WindowSize {
        let size = self.0.inner_size();
        WindowSize {
            width: size.width,
            height: size.height,
        }
    }

    pub fn set_cursor_captured(&self, captured: bool) -> Result<(), PlatformError> {
        let result = if captured {
            self.0
                .set_cursor_grab(CursorGrabMode::Confined)
                .or_else(|_| self.0.set_cursor_grab(CursorGrabMode::Locked))
        } else {
            self.0.set_cursor_grab(CursorGrabMode::None)
        };
        result.map_err(|error| PlatformError::CursorGrab(error.to_string()))?;
        self.1.store(captured, Ordering::Release);
        self.0.set_cursor_visible(!captured);
        tracing::debug!(captured, "cursor capture changed");
        Ok(())
    }

    pub fn cursor_captured(&self) -> bool {
        self.1.load(Ordering::Acquire)
    }
}

impl HasWindowHandle for NativeWindow {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        self.0.window_handle()
    }
}

impl HasDisplayHandle for NativeWindow {
    fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
        self.0.display_handle()
    }
}

/// Drawable window dimensions in physical pixels.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WindowSize {
    pub width: u32,
    pub height: u32,
}

impl WindowSize {
    pub fn is_empty(self) -> bool {
        self.width == 0 || self.height == 0
    }
}

/// Engine-owned keyboard keys currently consumed by the runtime.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Ord, PartialOrd)]
pub enum Key {
    A,
    B,
    C,
    D,
    E,
    F,
    G,
    H,
    I,
    J,
    K,
    L,
    M,
    N,
    O,
    P,
    Q,
    R,
    S,
    T,
    U,
    V,
    W,
    X,
    Y,
    Z,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    Space,
    ShiftLeft,
    ShiftRight,
    ControlLeft,
    ControlRight,
    AltLeft,
    AltRight,
    Enter,
    Backspace,
    Delete,
    Insert,
    Home,
    End,
    Escape,
    Tab,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    ArrowLeft,
    ArrowRight,
    ArrowUp,
    ArrowDown,
    PageUp,
    PageDown,
    BracketLeft,
    BracketRight,
    Minus,
    Equal,
    Comma,
    Period,
    Slash,
    Backslash,
    Semicolon,
    Quote,
    Backquote,
}

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Ord, PartialOrd)]
pub enum InputMouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
    Other(u16),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KeyInput {
    pub key: Key,
    pub pressed: bool,
    /// True for an operating-system repeat of a held key.
    pub repeat: bool,
}

/// Engine-owned events emitted by the native platform layer.
pub enum PlatformEvent<'a> {
    Resumed(&'a NativeWindow),
    CloseRequested,
    Resized(WindowSize),
    ScaleFactorChanged(f64),
    KeyboardInput(KeyInput),
    MouseButton {
        button: InputMouseButton,
        pressed: bool,
    },
    MouseWheel {
        horizontal: f32,
        vertical: f32,
    },
    MouseMotion {
        delta_x: f32,
        delta_y: f32,
    },
    Focused(bool),
    RedrawRequested,
    AboutToWait,
    Exiting,
}

/// An instruction returned to the native event loop after an event.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LoopControl {
    Continue,
    Exit,
}

/// Receives native events without exposing winit to the runtime.
pub trait EventHandler {
    fn on_event(&mut self, event: PlatformEvent<'_>) -> LoopControl;
    /// Text produced by the native keyboard layout, including committed Unicode input.
    fn on_text_input(&mut self, _text: &str) {}
    /// Uncaptured physical cursor movement. Leaving the client area clears the position.
    fn on_cursor_position(&mut self, _position: Option<[f64; 2]>) {}
    /// Uncaptured client position in physical pixels, when known for this click.
    fn on_mouse_button_at(
        &mut self,
        button: InputMouseButton,
        pressed: bool,
        _position: Option<[f64; 2]>,
    ) -> LoopControl {
        self.on_event(PlatformEvent::MouseButton { button, pressed })
    }
}

/// An engine-owned description of a native platform failure.
#[derive(Debug, Error, Eq, PartialEq)]
pub enum PlatformError {
    #[error("native event loop failed: {0}")]
    EventLoop(String),
    #[error("failed to create native window: {0}")]
    Window(String),
    #[error("failed to change cursor capture: {0}")]
    CursorGrab(String),
}

/// Runs the native event loop and dispatches engine-owned events.
pub fn run_event_loop(
    config: WindowConfig,
    handler: &mut dyn EventHandler,
) -> Result<(), PlatformError> {
    config
        .settings
        .validate()
        .map_err(|e| PlatformError::Window(e.to_string()))?;
    let event_loop =
        EventLoop::new().map_err(|error| PlatformError::EventLoop(error.to_string()))?;
    event_loop.set_control_flow(ControlFlow::Wait);

    let mut application = NativeApplication {
        config,
        window: None,
        error: None,
        last_cursor_position: None,
        handler,
    };

    event_loop
        .run_app(&mut application)
        .map_err(|error| PlatformError::EventLoop(error.to_string()))?;

    if let Some(error) = application.error {
        return Err(error);
    }

    Ok(())
}

struct NativeApplication<'a> {
    config: WindowConfig,
    window: Option<NativeWindow>,
    error: Option<PlatformError>,
    last_cursor_position: Option<(f64, f64)>,
    handler: &'a mut dyn EventHandler,
}

impl NativeApplication<'_> {
    fn dispatch(&mut self, event_loop: &ActiveEventLoop, event: PlatformEvent<'_>) {
        if self.handler.on_event(event) == LoopControl::Exit {
            event_loop.exit();
        }
    }
}

impl ApplicationHandler for NativeApplication<'_> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let attributes = window_attributes(&self.config);
        match event_loop.create_window(attributes) {
            Ok(window) => {
                info!(title = %window.title(), "native window created");
                info!(requested_width=self.config.settings.width,requested_height=self.config.settings.height,
                    width=window.inner_size().width,height=window.inner_size().height,
                    resizable=window.is_resizable(), mode=?self.config.settings.mode,
                    borderless=window.fullscreen().is_some(),maximized=window.is_maximized(),"window settings applied");
                let window = NativeWindow(Arc::new(window), Arc::new(AtomicBool::new(false)));
                self.window = Some(window.clone());
                self.dispatch(event_loop, PlatformEvent::Resumed(&window));
            }
            Err(error) => {
                self.error = Some(PlatformError::Window(error.to_string()));
                event_loop.exit();
            }
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        let belongs_to_window = self
            .window
            .as_ref()
            .is_some_and(|window| window.0.id() == window_id);
        if !belongs_to_window {
            return;
        }

        if matches!(
            &event,
            WindowEvent::Focused(false) | WindowEvent::CursorLeft { .. }
        ) {
            self.last_cursor_position = None;
            self.handler.on_cursor_position(None);
        }
        let event = match event {
            WindowEvent::CloseRequested => {
                info!("native window close requested");
                PlatformEvent::CloseRequested
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                PlatformEvent::ScaleFactorChanged(scale_factor)
            }
            WindowEvent::Resized(size) => PlatformEvent::Resized(WindowSize {
                width: size.width,
                height: size.height,
            }),
            WindowEvent::KeyboardInput { event, .. } => {
                // Deliver text before shortcuts so the key opening an editor is never inserted.
                if event.state == ElementState::Pressed
                    && let Some(text) = event.text.as_deref()
                {
                    self.handler.on_text_input(text);
                }
                let Some(key) = map_key(event.physical_key) else {
                    return;
                };
                PlatformEvent::KeyboardInput(KeyInput {
                    key,
                    pressed: event.state == ElementState::Pressed,
                    repeat: event.repeat,
                })
            }
            WindowEvent::Ime(winit::event::Ime::Commit(text)) => {
                self.handler.on_text_input(&text);
                return;
            }
            WindowEvent::MouseInput { state, button, .. } => PlatformEvent::MouseButton {
                button: match button {
                    NativeMouseButton::Left => InputMouseButton::Left,
                    NativeMouseButton::Right => InputMouseButton::Right,
                    NativeMouseButton::Middle => InputMouseButton::Middle,
                    NativeMouseButton::Back => InputMouseButton::Back,
                    NativeMouseButton::Forward => InputMouseButton::Forward,
                    NativeMouseButton::Other(id) => InputMouseButton::Other(id),
                },
                pressed: state == ElementState::Pressed,
            },
            WindowEvent::MouseWheel { delta, .. } => {
                let (horizontal, vertical) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x, y),
                    MouseScrollDelta::PixelDelta(p) => (p.x as f32 / 48.0, p.y as f32 / 48.0),
                };
                PlatformEvent::MouseWheel {
                    horizontal,
                    vertical,
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                if self
                    .window
                    .as_ref()
                    .is_some_and(NativeWindow::cursor_captured)
                {
                    self.last_cursor_position = None;
                    return;
                }
                self.handler
                    .on_cursor_position(Some([position.x, position.y]));
                let (delta_x, delta_y) =
                    cursor_delta(&mut self.last_cursor_position, (position.x, position.y));
                PlatformEvent::MouseMotion { delta_x, delta_y }
            }
            WindowEvent::Focused(focused) => PlatformEvent::Focused(focused),
            WindowEvent::RedrawRequested => PlatformEvent::RedrawRequested,
            _ => return,
        };

        if let PlatformEvent::MouseButton { button, pressed } = event {
            let position = self
                .last_cursor_position
                .filter(|_| self.window.as_ref().is_some_and(|w| !w.cursor_captured()))
                .map(|(x, y)| [x, y]);
            if self.handler.on_mouse_button_at(button, pressed, position) == LoopControl::Exit {
                event_loop.exit();
            }
        } else {
            self.dispatch(event_loop, event);
        }
    }

    fn device_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: DeviceEvent,
    ) {
        if let DeviceEvent::MouseMotion { delta } = event
            && self
                .window
                .as_ref()
                .is_some_and(NativeWindow::cursor_captured)
        {
            self.dispatch(
                event_loop,
                PlatformEvent::MouseMotion {
                    delta_x: delta.0 as f32,
                    delta_y: delta.1 as f32,
                },
            );
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.dispatch(event_loop, PlatformEvent::AboutToWait);
    }

    fn exiting(&mut self, event_loop: &ActiveEventLoop) {
        self.dispatch(event_loop, PlatformEvent::Exiting);
        self.window.take();
        info!("native event loop exited");
    }
}

fn cursor_delta(previous: &mut Option<(f64, f64)>, current: (f64, f64)) -> (f32, f32) {
    let delta = previous
        .map(|previous| (current.0 - previous.0, current.1 - previous.1))
        .unwrap_or((0.0, 0.0));
    *previous = Some(current);
    (delta.0 as f32, delta.1 as f32)
}

fn map_key(key: PhysicalKey) -> Option<Key> {
    match key {
        PhysicalKey::Code(KeyCode::KeyA) => Some(Key::A),
        PhysicalKey::Code(KeyCode::KeyB) => Some(Key::B),
        PhysicalKey::Code(KeyCode::KeyC) => Some(Key::C),
        PhysicalKey::Code(KeyCode::KeyD) => Some(Key::D),
        PhysicalKey::Code(KeyCode::KeyE) => Some(Key::E),
        PhysicalKey::Code(KeyCode::KeyF) => Some(Key::F),
        PhysicalKey::Code(KeyCode::KeyG) => Some(Key::G),
        PhysicalKey::Code(KeyCode::KeyH) => Some(Key::H),
        PhysicalKey::Code(KeyCode::KeyI) => Some(Key::I),
        PhysicalKey::Code(KeyCode::KeyJ) => Some(Key::J),
        PhysicalKey::Code(KeyCode::KeyK) => Some(Key::K),
        PhysicalKey::Code(KeyCode::KeyL) => Some(Key::L),
        PhysicalKey::Code(KeyCode::KeyM) => Some(Key::M),
        PhysicalKey::Code(KeyCode::KeyN) => Some(Key::N),
        PhysicalKey::Code(KeyCode::KeyO) => Some(Key::O),
        PhysicalKey::Code(KeyCode::KeyP) => Some(Key::P),
        PhysicalKey::Code(KeyCode::KeyQ) => Some(Key::Q),
        PhysicalKey::Code(KeyCode::KeyR) => Some(Key::R),
        PhysicalKey::Code(KeyCode::KeyS) => Some(Key::S),
        PhysicalKey::Code(KeyCode::KeyT) => Some(Key::T),
        PhysicalKey::Code(KeyCode::KeyU) => Some(Key::U),
        PhysicalKey::Code(KeyCode::KeyV) => Some(Key::V),
        PhysicalKey::Code(KeyCode::KeyW) => Some(Key::W),
        PhysicalKey::Code(KeyCode::KeyX) => Some(Key::X),
        PhysicalKey::Code(KeyCode::KeyY) => Some(Key::Y),
        PhysicalKey::Code(KeyCode::KeyZ) => Some(Key::Z),
        PhysicalKey::Code(KeyCode::Digit0) => Some(Key::Digit0),
        PhysicalKey::Code(KeyCode::Digit1) => Some(Key::Digit1),
        PhysicalKey::Code(KeyCode::Digit2) => Some(Key::Digit2),
        PhysicalKey::Code(KeyCode::Digit3) => Some(Key::Digit3),
        PhysicalKey::Code(KeyCode::Digit4) => Some(Key::Digit4),
        PhysicalKey::Code(KeyCode::Digit5) => Some(Key::Digit5),
        PhysicalKey::Code(KeyCode::Digit6) => Some(Key::Digit6),
        PhysicalKey::Code(KeyCode::Digit7) => Some(Key::Digit7),
        PhysicalKey::Code(KeyCode::Digit8) => Some(Key::Digit8),
        PhysicalKey::Code(KeyCode::Digit9) => Some(Key::Digit9),
        PhysicalKey::Code(KeyCode::Space) => Some(Key::Space),
        PhysicalKey::Code(KeyCode::ShiftLeft) => Some(Key::ShiftLeft),
        PhysicalKey::Code(KeyCode::ShiftRight) => Some(Key::ShiftRight),
        PhysicalKey::Code(KeyCode::ControlLeft) => Some(Key::ControlLeft),
        PhysicalKey::Code(KeyCode::ControlRight) => Some(Key::ControlRight),
        PhysicalKey::Code(KeyCode::AltLeft) => Some(Key::AltLeft),
        PhysicalKey::Code(KeyCode::AltRight) => Some(Key::AltRight),
        PhysicalKey::Code(KeyCode::Enter) => Some(Key::Enter),
        PhysicalKey::Code(KeyCode::Backspace) => Some(Key::Backspace),
        PhysicalKey::Code(KeyCode::Delete) => Some(Key::Delete),
        PhysicalKey::Code(KeyCode::Insert) => Some(Key::Insert),
        PhysicalKey::Code(KeyCode::Home) => Some(Key::Home),
        PhysicalKey::Code(KeyCode::End) => Some(Key::End),
        PhysicalKey::Code(KeyCode::Escape) => Some(Key::Escape),
        PhysicalKey::Code(KeyCode::Tab) => Some(Key::Tab),
        PhysicalKey::Code(KeyCode::F1) => Some(Key::F1),
        PhysicalKey::Code(KeyCode::F2) => Some(Key::F2),
        PhysicalKey::Code(KeyCode::F3) => Some(Key::F3),
        PhysicalKey::Code(KeyCode::F4) => Some(Key::F4),
        PhysicalKey::Code(KeyCode::F5) => Some(Key::F5),
        PhysicalKey::Code(KeyCode::F6) => Some(Key::F6),
        PhysicalKey::Code(KeyCode::F7) => Some(Key::F7),
        PhysicalKey::Code(KeyCode::F8) => Some(Key::F8),
        PhysicalKey::Code(KeyCode::F9) => Some(Key::F9),
        PhysicalKey::Code(KeyCode::F10) => Some(Key::F10),
        PhysicalKey::Code(KeyCode::F11) => Some(Key::F11),
        PhysicalKey::Code(KeyCode::F12) => Some(Key::F12),
        PhysicalKey::Code(KeyCode::ArrowLeft) => Some(Key::ArrowLeft),
        PhysicalKey::Code(KeyCode::ArrowRight) => Some(Key::ArrowRight),
        PhysicalKey::Code(KeyCode::ArrowUp) => Some(Key::ArrowUp),
        PhysicalKey::Code(KeyCode::ArrowDown) => Some(Key::ArrowDown),
        PhysicalKey::Code(KeyCode::PageUp) => Some(Key::PageUp),
        PhysicalKey::Code(KeyCode::PageDown) => Some(Key::PageDown),
        PhysicalKey::Code(KeyCode::BracketLeft) => Some(Key::BracketLeft),
        PhysicalKey::Code(KeyCode::BracketRight) => Some(Key::BracketRight),
        PhysicalKey::Code(KeyCode::Minus) => Some(Key::Minus),
        PhysicalKey::Code(KeyCode::Equal) => Some(Key::Equal),
        PhysicalKey::Code(KeyCode::Comma) => Some(Key::Comma),
        PhysicalKey::Code(KeyCode::Period) => Some(Key::Period),
        PhysicalKey::Code(KeyCode::Slash) => Some(Key::Slash),
        PhysicalKey::Code(KeyCode::Backslash) => Some(Key::Backslash),
        PhysicalKey::Code(KeyCode::Semicolon) => Some(Key::Semicolon),
        PhysicalKey::Code(KeyCode::Quote) => Some(Key::Quote),
        PhysicalKey::Code(KeyCode::Backquote) => Some(Key::Backquote),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_motion_is_relative_after_first_position() {
        let mut previous = None;
        assert_eq!(cursor_delta(&mut previous, (100.0, 100.0)), (0.0, 0.0));
        assert_eq!(cursor_delta(&mut previous, (112.0, 95.0)), (12.0, -5.0));
    }

    #[test]
    fn movement_keys_use_physical_key_codes() {
        assert_eq!(map_key(PhysicalKey::Code(KeyCode::KeyW)), Some(Key::W));
        assert_eq!(map_key(PhysicalKey::Code(KeyCode::KeyV)), Some(Key::V));
        assert_eq!(map_key(PhysicalKey::Code(KeyCode::KeyE)), Some(Key::E));
        assert_eq!(map_key(PhysicalKey::Code(KeyCode::Space)), Some(Key::Space));
        assert_eq!(
            map_key(PhysicalKey::Code(KeyCode::ShiftLeft)),
            Some(Key::ShiftLeft)
        );
        assert_eq!(
            map_key(PhysicalKey::Code(KeyCode::ControlLeft)),
            Some(Key::ControlLeft)
        );
        assert_eq!(map_key(PhysicalKey::Code(KeyCode::KeyZ)), Some(Key::Z));
        assert_eq!(
            map_key(PhysicalKey::Code(KeyCode::Escape)),
            Some(Key::Escape)
        );
        assert_eq!(
            map_key(PhysicalKey::Unidentified(
                winit::keyboard::NativeKeyCode::Unidentified
            )),
            None
        );
    }
}

#[cfg(test)]
mod settings_tests {
    use super::*;
    #[test]
    fn requested_values_reach_native_attributes_without_backend_api_in_game_types() {
        let a = window_attributes(&WindowConfig::new("My game").with_settings(WindowSettings {
            width: 960,
            height: 540,
            resizable: false,
            mode: WindowMode::BorderlessFullscreen,
        }));
        assert_eq!(a.title, "My game");
        assert!(!a.resizable);
        assert!(a.fullscreen.is_some());
        assert_eq!(
            a.inner_size,
            Some(winit::dpi::Size::Logical(winit::dpi::LogicalSize::new(
                960.0, 540.0
            )))
        );
        let a = window_attributes(&WindowConfig::new("Max").with_settings(WindowSettings {
            mode: WindowMode::Maximized,
            ..Default::default()
        }));
        assert!(a.maximized);
    }
}
