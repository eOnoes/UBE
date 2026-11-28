//! Prepared normal-AppConfig material flow. Run only during an owner-authorized idle period.
use engine::{
    AppConfig, AssetServerConfig, AssetState, AssetStats, BoxCollider, CommitBudget, CommitReport,
    Entity, FrameDrawStats, GameContext, GameFeedback, GamePlugin, MaterialBindingStats,
    MaterialReference, ModelReference, Scene, Transform,
};
use std::{error::Error, path::PathBuf, time::Duration};
// Two generated four-vertex/six-index quads, one full 128x128 mip chain and one shared material.
// Independently budget the five 16-byte shader records for each bound material.
const MATERIAL_BYTES: usize = 5 * 16;
const BASE_GPU_BYTES: usize =
    2 * (4 * size_of::<engine::ModelVertex>() + 6 * size_of::<u32>()) + 87380 + MATERIAL_BYTES;
struct Probe {
    signals: PathBuf,
    left: Entity,
    right: Entity,
    stage: u8,
    assets: AssetStats,
    bindings: MaterialBindingStats,
    pending_seen: bool,
    max_upload: usize,
    player_y: Option<f32>,
}
impl GamePlugin for Probe {
    fn on_asset_stats(&mut self, stats: AssetStats, commit: CommitReport) {
        self.assets = stats;
        self.max_upload = self.max_upload.max(commit.uploaded_bytes);
        assert!(commit.uploaded_bytes <= 128);
    }
    fn on_material_stats(&mut self, stats: MaterialBindingStats) {
        self.pending_seen |= stats.pending > 0;
        self.bindings = stats;
    }
    fn fixed_update_with_context(
        &mut self,
        scene: &mut Scene,
        _: Duration,
        context: &GameContext<'_>,
    ) -> GameFeedback {
        if self.stage > 0 && self.stage < 12 {
            let y = context.player().position[1];
            if let Some(expected) = self.player_y {
                assert!((expected - y).abs() < 0.01);
            } else {
                self.player_y = Some(y);
            }
        }
        if self.stage == 1 && self.signals.join("clear.signal").exists() {
            assert!(context.assets().validate_material(scene, self.left).is_ok());
            assert_eq!(
                context
                    .assets()
                    .with_material(self.left, |m| m.base_color_factor),
                Some([0.1, 1., 0.1, 1.])
            );
            scene.try_set_material(self.left, None).unwrap();
            self.stage = 2;
        }
        if self.stage == 5 && self.signals.join("incompatible.signal").exists() {
            scene
                .try_set_material(
                    self.left,
                    Some(MaterialReference::new("uv.material.json").unwrap()),
                )
                .unwrap();
            self.stage = 6;
        }
        if self.stage == 6 && self.bindings.failed == 1 {
            assert!(matches!(
                context.assets().material_state(self.left),
                Some(AssetState::Failed(_))
            ));
            assert!(
                context
                    .assets()
                    .validate_material(scene, self.left)
                    .is_err()
            );
            assert!(context.assets().with_material(self.left, |_| ()).is_none());
            self.stage = 7;
        }
        if self.stage == 8 && self.signals.join("recover.signal").exists() {
            scene
                .try_set_material(
                    self.left,
                    Some(MaterialReference::new("green.material.json").unwrap()),
                )
                .unwrap();
            self.stage = 9;
        }
        if self.stage == 10 && self.signals.join("drop.signal").exists() {
            scene.despawn(self.left);
            scene.despawn(self.right);
            self.stage = 11;
        }
        GameFeedback::default()
    }
    fn on_scene_replaced(&mut self, scene: &mut Scene) {
        assert_eq!(self.stage, 3, "invalid candidate must not publish");
        for entity in scene.entities() {
            if scene.model(entity).is_some() {
                if scene.local_transform(entity).unwrap().translation[0] < 0. {
                    self.left = entity;
                } else {
                    self.right = entity;
                }
            }
        }
        assert!(scene.material(self.left).is_some());
        assert!(scene.material(self.right).is_none());
        self.stage = 4;
    }
    fn on_render_stats(&mut self, stats: FrameDrawStats) {
        if !stats.presented {
            return;
        }
        match self.stage {
            0 if self.bindings.ready == 1 && self.assets.ready == 3 && self.assets.pending == 0 => {
                assert!(self.pending_seen);
                assert_eq!(stats.staged_draws, 2);
                assert_eq!(self.assets.gpu_bytes, BASE_GPU_BYTES + MATERIAL_BYTES);
                self.stage = 1;
                eprintln!(
                    "SCENE_MATERIAL_READY gpu={} pending_seen=true",
                    BASE_GPU_BYTES + MATERIAL_BYTES
                );
            }
            2 if self.bindings.requested == 0 && self.assets.ready == 2 => {
                assert_eq!(self.assets.gpu_bytes, BASE_GPU_BYTES);
                self.stage = 3;
                eprintln!("SCENE_MATERIAL_CLEARED");
            }
            4 if self.bindings.ready == 1 && self.assets.ready == 3 => {
                assert_eq!(self.assets.gpu_bytes, BASE_GPU_BYTES + MATERIAL_BYTES);
                self.stage = 5;
                eprintln!("SCENE_MATERIAL_RELOADED");
            }
            7 => {
                self.stage = 8;
                eprintln!("SCENE_MATERIAL_INCOMPATIBLE");
            }
            9 if self.bindings.ready == 1 && self.assets.pending == 0 => {
                self.stage = 10;
                eprintln!("SCENE_MATERIAL_RECOVERED");
            }
            11 if self.assets.ready == 0 && self.assets.pending == 0 => {
                assert_eq!(
                    (
                        self.assets.cpu_bytes,
                        self.assets.gpu_bytes,
                        self.bindings.requested
                    ),
                    (0, 0, 0)
                );
                self.stage = 12;
                eprintln!(
                    "SCENE_MATERIAL_RELEASED cpu=0 gpu=0 max_upload={}",
                    self.max_upload
                );
            }
            _ => {}
        }
    }
}
pub fn run() -> Result<(), Box<dyn Error>> {
    let signals = PathBuf::from(std::env::var("UBE_SCENE_MATERIAL_SIGNALS")?);
    let mut scene = Scene::new();
    let floor = scene.spawn(Transform::default().with_translation([0., -0.5, 0.]));
    scene.set_collider(floor, Some(BoxCollider::new([50., 0.5, 50.])?));
    let left = scene.spawn(Transform::default().with_translation([-1.2, 1.2, 0.]));
    let right = scene.spawn(Transform::default().with_translation([1.2, 1.2, 0.]));
    scene.set_model(left, Some(ModelReference::new("a.glb")?));
    scene.set_model(right, Some(ModelReference::new("b.glb")?));
    scene.try_set_material(left, Some(MaterialReference::new("green.material.json")?))?;
    let plugin = Probe {
        signals: signals.clone(),
        left,
        right,
        stage: 0,
        assets: Default::default(),
        bindings: Default::default(),
        pending_seen: false,
        max_upload: 0,
        player_y: None,
    };
    engine::run(
        AppConfig::new("UBE Scene Material Check")
            .with_scene(scene)
            .without_audio()
            .with_workspace_scene_path(signals.join("saved.scene.json"))
            .with_asset_server_config(AssetServerConfig {
                cache_bytes: 0,
                ..Default::default()
            })
            .with_asset_commit_budget(CommitBudget {
                bytes: 128,
                time: Duration::from_millis(2),
            })
            .with_game_plugin(plugin),
    )?;
    Ok(())
}
