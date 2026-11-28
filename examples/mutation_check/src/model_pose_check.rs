//! Two high-level scene objects share one asset while only the left object is posed.
use engine::{
    AppConfig, AssetServerConfig, AssetStats, BoxCollider, CommitReport, Entity, FrameDrawStats,
    GameContext, GameFeedback, GamePlugin, ModelPose, ModelPoseStats, ModelReference, Scene,
    Transform,
};
use std::{error::Error, path::PathBuf, time::Duration};
struct Probe {
    signals: PathBuf,
    left: Entity,
    right: Entity,
    stage: u8,
    assets: AssetStats,
    poses: ModelPoseStats,
    uploaded: usize,
    base_cpu: usize,
    base_gpu: usize,
    player_y: Option<f32>,
}
impl Probe {
    fn resources_unchanged(&self) {
        assert_eq!(self.assets.ready, 1);
        assert_eq!(self.assets.cpu_bytes, self.base_cpu);
        assert_eq!(self.assets.gpu_bytes, self.base_gpu);
        assert_eq!(self.uploaded, 0);
    }
}
impl GamePlugin for Probe {
    fn on_asset_stats(&mut self, stats: AssetStats, commit: CommitReport) {
        self.assets = stats;
        self.uploaded = commit.uploaded_bytes;
    }
    fn on_model_pose_stats(&mut self, stats: ModelPoseStats) {
        self.poses = stats;
    }
    fn fixed_update_with_context(
        &mut self,
        scene: &mut Scene,
        _: Duration,
        context: &GameContext<'_>,
    ) -> GameFeedback {
        if self.stage > 0 && self.stage < 8 {
            let y = context.player().position[1];
            if let Some(expected) = self.player_y {
                assert!((y - expected).abs() < 0.01);
            } else {
                self.player_y = Some(y);
            }
        }
        if self.stage == 1 && self.signals.join("edit.signal").exists() {
            let before = context
                .assets()
                .node_world(scene, self.right, "Mirror")
                .unwrap();
            let mut local = context
                .assets()
                .with_model(self.left, |m| {
                    m.graph.nodes()[m.graph.node_named("Mirror").unwrap()].local
                })
                .unwrap();
            local[3][1] += 1.4;
            context
                .assets()
                .try_set_node_local(scene, self.left, "Mirror", local)
                .unwrap();
            let good = scene.model_pose(self.left).unwrap().clone();
            assert!(
                context
                    .assets()
                    .try_set_node_local(scene, self.left, "missing-node", local)
                    .is_err()
            );
            assert!(
                context
                    .assets()
                    .try_set_node_local(scene, self.left, "Mirror", [[0.; 4]; 4])
                    .is_err()
            );
            assert_eq!(scene.model_pose(self.left), Some(&good));
            assert!(scene.model_pose(self.right).unwrap().is_empty());
            assert_eq!(
                before,
                context
                    .assets()
                    .node_world(scene, self.right, "Mirror")
                    .unwrap()
            );
            self.stage = 2;
        }
        if self.stage == 3 && self.signals.join("clear.signal").exists() {
            context
                .assets()
                .try_set_model_pose(scene, self.left, ModelPose::new())
                .unwrap();
            self.stage = 4;
        }
        if self.stage == 7 && self.signals.join("drop.signal").exists() {
            scene.despawn(self.left);
            scene.despawn(self.right);
            self.stage = 8;
        }
        GameFeedback::default()
    }
    fn on_render_stats(&mut self, stats: FrameDrawStats) {
        if !stats.presented {
            return;
        }
        match self.stage {
            0 if self.assets.ready == 1 && self.assets.pending == 0 && self.uploaded == 0 => {
                self.base_cpu = self.assets.cpu_bytes;
                self.base_gpu = self.assets.gpu_bytes;
                assert!(self.base_gpu > 0);
                self.stage = 1;
                eprintln!("POSE_READY cpu={} gpu={}", self.base_cpu, self.base_gpu);
            }
            2 if self.poses.resolved == 1 => {
                self.resources_unchanged();
                assert_eq!(self.poses.failed, 0);
                assert_eq!(stats.examined_instances, 12);
                assert_eq!(stats.invalid_instances, 0);
                assert_eq!(stats.staged_draws + stats.culled_instances, 12);
                assert!(stats.staged_draws > 0);
                assert!(self.poses.retained_bytes > 0);
                self.stage = 3;
                eprintln!(
                    "POSE_EDITED gpu={} pose_bytes={} uploaded=0",
                    self.base_gpu, self.poses.retained_bytes
                );
            }
            4 if self.poses.requested == 0 => {
                self.resources_unchanged();
                assert_eq!(self.poses.retained_bytes, 0);
                self.stage = 5;
                eprintln!("POSE_CLEARED");
            }
            6 if self.poses.resolved == 1 => {
                self.resources_unchanged();
                self.stage = 7;
                eprintln!("POSE_RELOADED");
            }
            8 if self.assets.ready == 0 && self.assets.pending == 0 => {
                assert_eq!(self.assets.cpu_bytes, 0);
                assert_eq!(self.assets.gpu_bytes, 0);
                assert_eq!(self.poses.retained_bytes, 0);
                assert_eq!(self.poses.diagnostic_bytes, 0);
                self.stage = 9;
                eprintln!("POSE_RELEASED cpu=0 gpu=0 pose=0");
            }
            _ => {}
        }
    }
    fn on_scene_replaced(&mut self, scene: &mut Scene) {
        assert_eq!(self.stage, 5);
        for entity in scene.entities() {
            if scene.model(entity).is_some() {
                if scene.local_transform(entity).unwrap().translation[0] < 0. {
                    self.left = entity;
                } else {
                    self.right = entity;
                }
            }
        }
        assert!(!scene.model_pose(self.left).unwrap().is_empty());
        assert!(scene.model_pose(self.right).unwrap().is_empty());
        self.stage = 6;
    }
}
pub fn run() -> Result<(), Box<dyn Error>> {
    let signals = PathBuf::from(std::env::var("UBE_POSE_SIGNALS")?);
    let mut scene = Scene::new();
    let floor = scene.spawn(Transform::default().with_translation([0., -0.5, 0.]));
    scene.set_collider(floor, Some(BoxCollider::new([50., 0.5, 50.])?));
    let left = scene.spawn(
        Transform::default()
            .with_translation([-2.3, 1., 0.])
            .with_scale(0.65),
    );
    let right = scene.spawn(
        Transform::default()
            .with_translation([2.3, 1., 0.])
            .with_scale(0.65),
    );
    for entity in [left, right] {
        scene.set_model(
            entity,
            Some(ModelReference::new("test/generated/graph.glb")?),
        );
    }
    let probe = Probe {
        signals: signals.clone(),
        left,
        right,
        stage: 0,
        assets: Default::default(),
        poses: Default::default(),
        uploaded: 0,
        base_cpu: 0,
        base_gpu: 0,
        player_y: None,
    };
    engine::run(
        AppConfig::new("UBE Independent Model Poses")
            .with_scene(scene)
            .without_audio()
            .with_workspace_scene_path(signals.join("saved.scene.json"))
            .with_asset_server_config(AssetServerConfig {
                cache_bytes: 0,
                ..Default::default()
            })
            .with_game_plugin(probe),
    )?;
    Ok(())
}
