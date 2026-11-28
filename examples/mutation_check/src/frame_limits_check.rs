//! Application-facing configuration and post-render callback proof.
use engine::{
    AppConfig, AssetStats, BoxCollider, CommitReport, FrameDrawLimits, FrameDrawStats, GamePlugin,
    ModelReference, Scene, Transform,
};
use std::error::Error;
struct Probe {
    ready: bool,
    warm: usize,
    reported: bool,
}
impl GamePlugin for Probe {
    fn on_asset_stats(&mut self, stats: AssetStats, _: CommitReport) {
        self.ready = stats.ready == 1 && stats.pending == 0;
    }
    fn on_render_stats(&mut self, stats: FrameDrawStats) {
        if !stats.presented || !self.ready {
            return;
        }
        self.warm += 1;
        assert!(
            stats.truncated
                && stats.examined_instances == stats.draw_limit
                && stats.staged_draws <= stats.draw_limit
                && stats.draw_limit > 0
                && stats.draw_limit < 64
        );
        assert!(
            stats.retained_staging_bytes <= 1024
                && stats.retained_uniform_bytes <= 4096
                && stats.gpu_uniform_bytes <= 4096
        );
        if self.warm >= 12 && !self.reported {
            assert_eq!(stats.staging_growths, 0);
            assert_eq!(stats.uniform_growths, 0);
            self.reported = true;
            eprintln!(
                "FACADE_LIMITS_READY draws={} limit={} cpu={} uniform={} gpu={} growths=0/0",
                stats.staged_draws,
                stats.draw_limit,
                stats.retained_staging_bytes,
                stats.retained_uniform_bytes,
                stats.gpu_uniform_bytes
            );
        }
    }
}
pub fn run() -> Result<(), Box<dyn Error>> {
    let mut scene = Scene::new();
    let floor = scene.spawn(Transform::default().with_translation([0., -0.5, 0.]));
    assert!(scene.set_collider(floor, Some(BoxCollider::new([50., 0.5, 50.])?)));
    let model = ModelReference::new("models/BoxTextured.glb")?;
    for _ in 0..64 {
        let entity = scene.spawn(Transform::default().with_translation([0., 1., 0.]));
        assert!(scene.set_model(entity, Some(model.clone())));
    }
    engine::run(
        AppConfig::new("UBE Frame Limits Facade")
            .with_scene(scene)
            .without_audio()
            .with_frame_draw_limits(FrameDrawLimits {
                staging_bytes: 1024,
                uniform_bytes: 4096,
            })
            .with_game_plugin(Probe {
                ready: false,
                warm: 0,
                reported: false,
            }),
    )?;
    Ok(())
}
