//! Public-facade proof of ordinary runtime streaming, failure recovery and despawn.
use engine::{
    AppConfig, AssetServerConfig, AssetStats, CommitBudget, CommitReport, Entity, GameFeedback,
    GamePlugin, ModelReference, PlayerSnapshot, Scene, Transform,
};
use std::{error::Error, path::PathBuf, time::Duration};
struct Probe {
    signals: PathBuf,
    mode: String,
    stage: u8,
    entity: Option<Entity>,
    maximum: usize,
    partial: bool,
}
impl GamePlugin for Probe {
    fn on_asset_stats(&mut self, stats: AssetStats, report: CommitReport) {
        assert!(report.uploaded_bytes <= 1024);
        self.maximum = self.maximum.max(report.uploaded_bytes);
        if stats.pending > 0 && !self.partial {
            self.partial = true;
            eprintln!(
                "RUNTIME_PENDING gpu={} cpu={}",
                stats.gpu_bytes, stats.cpu_bytes
            );
        }
        if stats.ready > 0 && matches!(self.stage, 1 | 5) {
            self.stage = if self.stage == 1 { 2 } else { 6 };
            eprintln!(
                "RUNTIME_READY gpu={} ready={} max_upload={}",
                stats.gpu_bytes, stats.ready, self.maximum
            );
        }
        if stats.failed > 0 && self.stage == 3 {
            self.stage = 4;
            eprintln!(
                "RUNTIME_FAILED gpu={} failed={}",
                stats.gpu_bytes, stats.failed
            );
        }
        if self.stage == 7
            && stats.live == 0
            && stats.cpu_bytes == 0
            && stats.gpu_bytes == 0
            && stats.pending == 0
        {
            self.stage = 8;
            eprintln!(
                "RUNTIME_EMPTY gpu=0 cpu=0 live=0 max_upload={}",
                self.maximum
            );
        }
    }
    fn fixed_update(&mut self, scene: &mut Scene, _: Duration, _: PlayerSnapshot) -> GameFeedback {
        if self.stage == 0 && self.signals.join("request.signal").exists() {
            let e = scene.spawn(
                Transform::default()
                    .with_translation([0., 1.4, 0.])
                    .with_scale(1.6),
            );
            scene.set_model(
                e,
                Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
            );
            self.entity = Some(e);
            self.stage = 1;
            eprintln!("RUNTIME_REQUESTED");
        }
        if self.stage == 2 && self.signals.join("fail.signal").exists() {
            scene.set_model(
                self.entity.unwrap(),
                Some(ModelReference::new("models/runtime-missing.glb").unwrap()),
            );
            self.stage = 3;
        }
        if self.stage == 4 && self.signals.join("recover.signal").exists() {
            scene.set_model(
                self.entity.unwrap(),
                Some(ModelReference::new("models/BoxTextured.glb").unwrap()),
            );
            self.stage = 5;
        }
        if (self.stage == 6 && self.signals.join("drop.signal").exists())
            || (self.mode == "cancel"
                && self.stage == 1
                && self.signals.join("drop.signal").exists())
        {
            scene.despawn(self.entity.take().unwrap());
            self.stage = 7;
        }
        GameFeedback::default()
    }
}
pub fn run() -> Result<(), Box<dyn Error>> {
    let signals = PathBuf::from(std::env::var("UBE_RUNTIME_ASSET_SIGNALS")?);
    let mode = std::env::var("UBE_RUNTIME_ASSET_MODE")?;
    let mut scene = Scene::new();
    let floor = scene.spawn(Transform::default().with_translation([0., -0.1, 0.]));
    scene.set_collider(floor, Some(engine::BoxCollider::new([12., 0.1, 12.])?));
    engine::run(
        AppConfig::new(format!("UBE Runtime Assets - {mode}"))
            .with_scene(scene)
            .without_audio()
            .with_asset_server_config(AssetServerConfig {
                cache_bytes: 0,
                ..Default::default()
            })
            .with_asset_commit_budget(CommitBudget {
                bytes: 1024,
                time: Duration::from_millis(2),
            })
            .with_game_plugin(Probe {
                signals,
                mode,
                stage: 0,
                entity: None,
                maximum: 0,
                partial: false,
            }),
    )?;
    Ok(())
}
