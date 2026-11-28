use engine::{
    AppConfig, AssetRoot, CameraMode, GameFeedback, GamePlugin, GameplayContext, HudModel,
    HudPanel, InputBinding, InputKey, InputMap, RenderSettings, SceneLight,
};
use std::{error::Error, path::Path};

const SCENE: &str = "scenes/lookdev.scene.json";
const TOGGLE: &str = "lookdev.flashlight";
#[derive(Default)]
struct Flashlight {
    previous_intensity: Option<f32>,
    error: Option<String>,
}
impl GamePlugin for Flashlight {
    fn playtest_state(&self) -> Option<String> {
        Some(format!(
            "lookdev-v1/{:?}/{:?}",
            self.previous_intensity.map(f32::to_bits),
            self.error
        ))
    }
    fn fixed_update_gameplay(&mut self, ctx: &mut GameplayContext<'_>) -> Option<GameFeedback> {
        if ctx.actions().just_pressed(TOGGLE) {
            let lamp = ctx.scene().lights().find_map(|(entity, light)| {
                matches!(
                    light,
                    SceneLight::Spot {
                        camera_relative: true,
                        ..
                    }
                )
                .then(|| (ctx.scene().entity_ref(entity).unwrap(), *light))
            });
            if let Some((target, mut light)) = lamp
                && let SceneLight::Spot {
                    ref mut intensity, ..
                } = light
            {
                let old = *intensity;
                *intensity = if old > 0. {
                    0.
                } else {
                    self.previous_intensity.unwrap_or(18.)
                };
                match ctx.set_light(&target, Some(light)) {
                    Ok(()) => {
                        if old > 0. {
                            self.previous_intensity = Some(old);
                        }
                    }
                    Err(e) => self.error = Some(e.to_string()),
                }
            }
        }
        Some(GameFeedback::default())
    }
    fn hud(&self) -> HudModel {
        let mut lines = vec![
            "WASD move | RMB look".into(),
            "E flashlight | V camera".into(),
            "F2 settings".into(),
        ];
        if let Some(error) = &self.error {
            lines.push(error.clone());
        }
        HudModel {
            panels: vec![HudPanel {
                title: "Dusk street".into(),
                lines,
                ..Default::default()
            }],
            ..Default::default()
        }
    }
}
fn controls() -> Result<InputMap, Box<dyn Error>> {
    let mut map = InputMap::default();
    map.bind(TOGGLE, InputBinding::Key(InputKey::E))?;
    Ok(map)
}
fn config(root: &Path) -> Result<AppConfig, Box<dyn Error>> {
    Ok(AppConfig::new("UBE lighting study")
        .with_asset_root(root)
        .with_scene_asset(SCENE)
        .with_render_settings(RenderSettings {
            anti_aliasing: engine::AntiAliasing::Msaa4,
            gradient_sky: true,
            flashlight_shadow: true,
            sun_shadow: Some(engine::SunShadowSettings {
                cascades: true,
                distance: 96.,
                ..Default::default()
            }),
            clear_color: [0.045, 0.07, 0.13, 1.],
            ..Default::default()
        })
        .with_player_start([-4., 0.91, 8.], 0., 0.)?
        .with_camera_mode(CameraMode::FirstPerson)
        .with_input_map(controls()?)
        .with_game_plugin(Flashlight::default())
        .with_workspace_scene_path("artifacts/runtime/lookdev.scene.json")
        .without_audio())
}
fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let path = match args.next() {
        Some(flag) if flag == "--root" => {
            Some(args.next().ok_or("missing asset directory or pack")?)
        }
        None => None,
        _ => return Err("usage: engine-lookdev [--root ASSET_DIR_OR_PACK]".into()),
    };
    if args.next().is_some() {
        return Err("unexpected argument".into());
    }
    let root = AssetRoot::discover(path.as_deref().map(Path::new))?;
    let game = config(root.path())?
        .with_identity("ube-examples", "lookdev")?
        .with_game_settings_menu(InputKey::F2);
    engine::run(game)?;
    Ok(())
}
#[cfg(test)]
mod tests;
