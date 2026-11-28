use engine::{
    AppConfig, BoxCollider, CameraConfig, CameraMode, GamePlugin, ModelReference,
    PresentPreference, PresentationStatus, RenderSettings, Scene, Transform, WindowMode,
    WindowSettings,
};
use std::error::Error;
struct SettingsCheck;
impl GamePlugin for SettingsCheck {
    fn on_presentation_ready(&mut self, status: PresentationStatus) {
        eprintln!(
            "SETTINGS_PRESENT requested={:?} actual={:?} fallback={}",
            status.requested, status.actual, status.fallback
        );
    }
}
pub fn run() -> Result<(), Box<dyn Error>> {
    let profile = std::env::var("UBE_FIXTURE_SETTINGS").unwrap_or_else(|_| "default".into());
    let mut window = WindowSettings::default();
    let mut render = RenderSettings::default();
    let mut camera = CameraConfig::default();
    let mut mode = CameraMode::FirstPerson;
    let mut position = [0.0, 1.62, 0.0];
    let mut scale = 1.0;
    match profile.as_str() {
        "default" => {}
        "custom" => {
            window.width = 960;
            window.height = 540;
            window.resizable = false;
            render.clear_color = [0.25, 0.025, 0.04, 1.0];
        }
        "borderless" => window.mode = WindowMode::BorderlessFullscreen,
        "maximized" => window.mode = WindowMode::Maximized,
        "uncapped" => render.present_mode = PresentPreference::Uncapped,
        "mailbox" => render.present_mode = PresentPreference::Mailbox,
        "fov-wide" => camera.vertical_fov_degrees = 90.0,
        "near-clipped" => camera.near_plane = 10.0,
        "far-default" | "far-clipped" => {
            position = [0.0, 1.62, -150.0];
            scale = 10.0;
            if profile == "far-clipped" {
                camera.far_plane = 100.0;
            }
        }
        "third-near" | "third-far" | "third-offset" => {
            mode = CameraMode::ThirdPerson;
            camera.third_person_distance = if profile == "third-far" { 8.0 } else { 2.0 };
            if profile == "third-offset" {
                camera.third_person_target_offset = [1.0, 1.25, 0.0];
            }
        }
        "top-low" | "top-high" => {
            mode = CameraMode::TopDown;
            position = [0.0, 1.0, 6.0];
            camera.top_down_height = if profile == "top-low" { 8.0 } else { 16.0 };
        }
        _ => return Err(std::io::Error::other("unknown settings profile").into()),
    }
    let mut scene = Scene::new();
    let entity = scene.try_spawn(
        Transform::default()
            .with_translation(position)
            .with_scale(scale),
    )?;
    scene.set_model(
        entity,
        Some(ModelReference::new("assets/models/BoxTextured.glb")?),
    );
    let floor = scene.try_spawn(Transform::default().with_translation([0.0, -0.1, 0.0]))?;
    scene.set_collider(floor, Some(BoxCollider::new([20.0, 0.1, 20.0])?));
    eprintln!("SETTINGS_PROFILE {profile}");
    engine::run(
        AppConfig::new(format!("UBE Settings Check - {profile}"))
            .with_scene(scene)
            .without_audio()
            .with_window_settings(window)
            .with_render_settings(render)
            .with_camera_config(camera)
            .with_camera_mode(mode)
            .with_game_plugin(SettingsCheck),
    )?;
    Ok(())
}
