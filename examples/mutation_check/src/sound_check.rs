use engine::{AppConfig, AudioStats, GameFeedback, GamePlugin, PlayerSnapshot, Scene};
use std::{error::Error, path::PathBuf, time::Duration};
struct Probe {
    signals: PathBuf,
    good: bool,
    stage: u8,
    requests: usize,
}
impl GamePlugin for Probe {
    fn on_audio_stats(&mut self, stats: AudioStats) {
        if self.stage == 0 && (stats.ready_bindings > 0 || stats.failed_bindings > 0) {
            self.stage = 1;
            eprintln!(
                "SOUND_ASSET ready={} failed={}",
                stats.ready_bindings, stats.failed_bindings
            );
        }
        let playback = stats.playback;
        if self.stage == 2 {
            if self.good
                && playback.completed_voices > 0
                && playback.background_nonzero_samples > 0
                && playback.active_voices == 0
                && stats.retained_voice_leases == 0
            {
                self.stage = 3;
                eprintln!(
                    "SOUND_RENDERED queued={} completed={} samples={} background={} signal={} background_signal={} leases={}",
                    playback.queued_voices,
                    playback.completed_voices,
                    playback.consumed_samples,
                    playback.background_consumed_samples,
                    playback.nonzero_samples,
                    playback.background_nonzero_samples,
                    stats.retained_voice_leases
                );
            } else if !self.good && stats.skipped_not_ready >= 5 {
                assert_eq!(playback.queued_voices, 0);
                assert_eq!(playback.consumed_samples, 0);
                assert_eq!(stats.retained_voice_leases, 0);
                self.stage = 3;
                eprintln!(
                    "SOUND_SILENT skipped={} queued=0 samples=0 leases=0",
                    stats.skipped_not_ready
                );
            }
        }
    }
    fn fixed_update(&mut self, _: &mut Scene, _: Duration, _: PlayerSnapshot) -> GameFeedback {
        if matches!(self.stage, 1 | 2)
            && self.signals.join("play.signal").exists()
            && self.requests < if self.good { 1 } else { 5 }
        {
            self.stage = 2;
            self.requests += 1;
            return GameFeedback {
                sound_effects: vec!["probe".into()],
                ..Default::default()
            };
        }
        GameFeedback::default()
    }
}
pub fn run() -> Result<(), Box<dyn Error>> {
    let mode = std::env::var("UBE_SOUND_MODE")?;
    let path = match mode.as_str() {
        "good" => "audio/footstep.wav",
        "missing" => "audio/no-such-sound.wav",
        "invalid" => "test/generated/invalid-sound.wav",
        _ => return Err("unknown sound mode".into()),
    };
    engine::run(
        AppConfig::new(format!("UBE Sound Assets - {mode}"))
            .with_scene(Scene::new())
            .without_audio()
            .with_sound_effect("probe", path)
            .with_game_plugin(Probe {
                signals: PathBuf::from(std::env::var("UBE_SOUND_SIGNALS")?),
                good: mode == "good",
                stage: 0,
                requests: 0,
            }),
    )?;
    Ok(())
}
