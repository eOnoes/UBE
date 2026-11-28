use engine::{
    AppConfig, Entity, GameFeedback, GamePlugin, HudModel, HudPanel, ModelReference, Scene,
};
use std::{error::Error, path::PathBuf, time::Duration};
struct Probe {
    tick: u32,
    signal: PathBuf,
    empty: bool,
}
impl GamePlugin for Probe {
    fn hud(&self) -> HudModel {
        HudModel {
            panels: vec![HudPanel {
                title: "Asset root probe".into(),
                lines: vec!["Root-scoped models, sound and font".into()],
                ..Default::default()
            }],
            ..Default::default()
        }
    }
    fn on_scene_replaced(&mut self, _: &mut Scene) {
        eprintln!("ROOT_RELOADED");
    }
    fn fixed_update(
        &mut self,
        scene: &mut Scene,
        _: Duration,
        _: engine::PlayerSnapshot,
    ) -> GameFeedback {
        if !self.signal.exists() {
            return GameFeedback::default();
        }
        self.tick += 1;
        if self.tick == 16 && !self.empty {
            let entity: Option<Entity> = scene
                .entities()
                .into_iter()
                .find(|e| scene.model(*e).is_some());
            if let Some(entity) = entity {
                scene.set_model(
                    entity,
                    Some({
                        let model = ModelReference::new("models/BoxChanged.glb").unwrap();
                        match std::env::var("UBE_FIXTURE_ASSET_ID") {
                            Ok(id) => model.with_id(id.parse().unwrap()),
                            Err(_) => model,
                        }
                    }),
                );
            }
            eprintln!("ROOT_MODEL_CHANGED");
        }
        if self.tick == 38 {
            eprintln!("ROOT_FINISHED");
        }
        GameFeedback {
            sound_effects: if self.tick == 8 && !self.empty {
                vec!["probe".into()]
            } else {
                vec![]
            },
            ..Default::default()
        }
    }
}
pub fn run() -> Result<(), Box<dyn Error>> {
    let profile = std::env::var("UBE_FIXTURE_ROOT_PROFILE")?;
    let empty = profile == "asset-free";
    let mut config = AppConfig::new(format!("UBE Asset Root Check - {profile}"));
    if matches!(
        profile.as_str(),
        "explicit" | "missing-font" | "bad-font" | "bad-root" | "escape"
    ) {
        config = config.with_asset_root(std::env::var("UBE_FIXTURE_ASSET_ROOT")?);
    }
    if empty {
        config = config.with_scene(Scene::new()).without_audio();
    } else {
        config = config
            .with_scene_asset("scenes/root.scene.json")
            .with_sound_effect("probe", "assets/audio/footstep.wav");
        if profile == "bad-font" {
            config = config.with_ui_font("fonts/invalid.ttf");
        } else if profile != "missing-font" {
            config = config.with_ui_font("assets/fonts/IBMPlexMono-Regular.ttf");
        }
    }
    let signal = PathBuf::from(std::env::var("UBE_FIXTURE_SIGNAL")?);
    let config = config
        .with_workspace_scene_path(std::env::var("UBE_FIXTURE_SAVE")?)
        .with_game_plugin(Probe {
            tick: 0,
            signal,
            empty,
        });
    engine::run(config)?;
    Ok(())
}
