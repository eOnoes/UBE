//! Device ownership/recovery stays on one service worker; PCM callbacks only signal.
use crate::{
    AudioClip, AudioError, AudioListener, AudioMixError, AudioMixSettings, AudioMixStats,
    AudioOutputInfo, AudioPlaybackStats, AudioSystem, PlaybackTicket, SoundId, SoundPolicy,
    StreamLimits, StreamLimitsError, VoiceError, VoiceHandle, VoiceLimits, VoiceLimitsError,
    VoiceSettings, VoiceStats, playback, voices::VoiceMixer,
};
use rodio::mixer::Mixer;
use std::{
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AudioOutputPolicy {
    Disabled,
    #[default]
    Optional,
    Required,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioOutputSettings {
    pub policy: AudioOutputPolicy,
    pub retry_interval: Duration,
    pub voice_limits: VoiceLimits,
    pub stream_limits: StreamLimits,
    pub mix: AudioMixSettings,
}
impl Default for AudioOutputSettings {
    fn default() -> Self {
        Self {
            policy: AudioOutputPolicy::Optional,
            retry_interval: Duration::from_secs(2),
            voice_limits: VoiceLimits::default(),
            stream_limits: Default::default(),
            mix: Default::default(),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AudioOutputSettingsError {
    #[error("audio retry interval must be 100ms..60s")]
    RetryInterval,
    #[error(transparent)]
    VoiceLimits(#[from] VoiceLimitsError),
    #[error(transparent)]
    Streams(#[from] StreamLimitsError),
    #[error(transparent)]
    Mix(#[from] AudioMixError),
}
impl AudioOutputSettings {
    pub fn validate(self) -> Result<(), AudioOutputSettingsError> {
        if !(Duration::from_millis(100)..=Duration::from_secs(60)).contains(&self.retry_interval) {
            return Err(AudioOutputSettingsError::RetryInterval);
        }
        self.voice_limits.validate()?;
        self.stream_limits.validate()?;
        self.mix.validate()?;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AudioDeviceState {
    #[default]
    Disabled,
    Starting,
    Silent,
    Active,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioDeviceStats {
    pub state: AudioDeviceState,
    pub output: Option<AudioOutputInfo>,
    pub attempted_opens: u64,
    pub successful_opens: u64,
    pub failed_opens: u64,
    pub stream_losses: u64,
    pub default_route_changes: u64,
    pub selection_errors: u64,
    pub worker_errors: u64,
    pub synchronization_errors: usize,
}
pub(crate) trait OutputDevice {
    fn mixer(&self) -> Mixer;
    fn info(&self) -> AudioOutputInfo;
    fn selection_changed(&mut self) -> Result<bool, AudioError>;
}
impl OutputDevice for AudioSystem {
    fn mixer(&self) -> Mixer {
        self.output.mixer().clone()
    }
    fn info(&self) -> AudioOutputInfo {
        self.output_info()
    }
    fn selection_changed(&mut self) -> Result<bool, AudioError> {
        let current = default_device_id()?;
        if let Some(previous) = &self.default_route {
            Ok(previous != &current)
        } else {
            self.default_route = Some(current);
            Ok(false)
        }
    }
}
pub(crate) fn default_device_id() -> Result<Option<rodio::cpal::DeviceId>, AudioError> {
    use rodio::cpal::traits::{DeviceTrait, HostTrait};
    rodio::cpal::default_host()
        .default_output_device()
        .map(|d| d.id())
        .transpose()
        .map_err(|e| AudioError::Output(format!("query default audio route: {e}")))
}
#[derive(Default)]
pub(crate) struct Wake {
    stop: AtomicBool,
    owner: OnceLock<thread::Thread>,
}
impl Wake {
    pub(crate) fn notify(&self) {
        if let Some(owner) = self.owner.get() {
            owner.unpark();
        }
    }
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }
    fn wait(&self, duration: Duration) {
        if !self.stopped() {
            thread::park_timeout(duration);
        }
    }
}
struct Live<D> {
    device: D,
    failed: Arc<AtomicBool>,
}
/// Each physical stream/configuration attempt owns its signal. Only the selected
/// attempt forwards faults to the controller, including faults before activation.
pub(crate) struct AttemptSignal {
    failed: AtomicBool,
    target: OnceLock<Arc<AtomicBool>>,
    wake: Arc<Wake>,
}
impl AttemptSignal {
    pub(crate) fn new(wake: Arc<Wake>) -> Self {
        Self {
            failed: AtomicBool::new(false),
            target: OnceLock::new(),
            wake,
        }
    }
    pub(crate) fn fail(&self) {
        self.failed.store(true, Ordering::Release);
        if let Some(target) = self.target.get() {
            target.store(true, Ordering::Release);
            self.wake.notify();
        }
    }
    pub(crate) fn activate(&self, target: Arc<AtomicBool>) {
        let _ = self.target.set(target.clone());
        if self.failed.load(Ordering::Acquire) {
            target.store(true, Ordering::Release);
            self.wake.notify();
        }
    }
}
struct Controller<D> {
    settings: AudioOutputSettings,
    live: Option<Live<D>>,
    stats: AudioDeviceStats,
    error: Option<Arc<str>>,
    next_attempt: Duration,
    next_selection: Duration,
    last_time: Duration,
}
fn bounded_error(error: impl std::fmt::Display) -> Arc<str> {
    error
        .to_string()
        .chars()
        .take(1024)
        .collect::<String>()
        .into()
}
impl<D: OutputDevice> Controller<D> {
    fn new(settings: AudioOutputSettings) -> Self {
        Self {
            settings,
            live: None,
            stats: AudioDeviceStats::default(),
            error: None,
            next_attempt: Duration::ZERO,
            next_selection: Duration::ZERO,
            last_time: Duration::ZERO,
        }
    }
    fn open(
        &mut self,
        now: Duration,
        open: &mut impl FnMut(Arc<AtomicBool>) -> Result<D, AudioError>,
    ) {
        self.stats.attempted_opens = self.stats.attempted_opens.saturating_add(1);
        let failed = Arc::new(AtomicBool::new(false));
        match open(failed.clone()) {
            Ok(device) if failed.load(Ordering::Acquire) => {
                drop(device);
                self.stats.failed_opens = self.stats.failed_opens.saturating_add(1);
                self.stats.state = AudioDeviceState::Silent;
                self.stats.output = None;
                self.error = Some("audio output failed during initialization".into());
            }
            Ok(device) => {
                self.stats.successful_opens = self.stats.successful_opens.saturating_add(1);
                self.stats.output = Some(device.info());
                self.stats.state = AudioDeviceState::Active;
                self.live = Some(Live { device, failed });
                self.error = None;
            }
            Err(error) => {
                self.stats.failed_opens = self.stats.failed_opens.saturating_add(1);
                self.stats.state = AudioDeviceState::Silent;
                self.stats.output = None;
                self.error = Some(bounded_error(error));
            }
        }
        self.next_attempt = now.saturating_add(self.settings.retry_interval);
        self.next_selection = self.next_attempt;
    }
    fn start(
        &mut self,
        open: &mut impl FnMut(Arc<AtomicBool>) -> Result<D, AudioError>,
    ) -> Result<(), AudioError> {
        if self.settings.policy == AudioOutputPolicy::Disabled {
            return Ok(());
        }
        self.open(Duration::ZERO, open);
        if self.live.is_none() && self.settings.policy == AudioOutputPolicy::Required {
            return Err(AudioError::RequiredOutput(
                self.error
                    .as_deref()
                    .unwrap_or("required audio output unavailable")
                    .into(),
            ));
        }
        Ok(())
    }
    fn poll(
        &mut self,
        now: Duration,
        open: &mut impl FnMut(Arc<AtomicBool>) -> Result<D, AudioError>,
    ) -> bool {
        let mut worked = false;
        let now = now.max(self.last_time);
        self.last_time = now;
        if self.settings.policy == AudioOutputPolicy::Disabled {
            return false;
        }
        let mut lost = None;
        if let Some(live) = &mut self.live {
            if live.failed.load(Ordering::Acquire) {
                worked = true;
                self.stats.stream_losses = self.stats.stream_losses.saturating_add(1);
                lost = Some("audio output stream failed".into());
            } else if now >= self.next_selection {
                worked = true;
                self.next_selection = now.saturating_add(self.settings.retry_interval);
                match live.device.selection_changed() {
                    Ok(true) => {
                        self.stats.default_route_changes =
                            self.stats.default_route_changes.saturating_add(1);
                        lost = Some("default audio route changed".into());
                    }
                    Ok(false) => {
                        self.error = None;
                    }
                    Err(error) => {
                        self.stats.selection_errors = self.stats.selection_errors.saturating_add(1);
                        self.error = Some(bounded_error(error));
                    }
                }
            }
        }
        if let Some(error) = lost {
            self.stats.state = AudioDeviceState::Silent;
            self.stats.output = None;
            self.error = Some(error);
            self.live.take(); // OS stream closes on this service worker.
            self.next_attempt = now.saturating_add(self.settings.retry_interval);
        }
        if self.live.is_none() && now >= self.next_attempt {
            self.open(now, open);
            worked = true;
        }
        worked
    }
    fn settle(&mut self, now: Duration) {
        let now = now.max(self.last_time);
        self.last_time = now;
        self.next_attempt = now.saturating_add(self.settings.retry_interval);
        self.next_selection = self.next_attempt;
    }
    fn stop(&mut self) {
        self.live.take();
        self.stats.state = AudioDeviceState::Disabled;
        self.stats.output = None;
    }
}
#[derive(Default)]
struct Published {
    mixer: Option<Mixer>,
    stats: AudioDeviceStats,
    error: Option<Arc<str>>,
}
struct Shared {
    published: Mutex<Published>,
    sync_errors: AtomicUsize,
    progress: Arc<playback::OutputProgress>,
    voices: VoiceMixer,
}
impl Shared {
    fn sync_voices<D: OutputDevice>(
        &self,
        controller: &Controller<D>,
        attached: &mut u64,
    ) -> Result<(), VoiceError> {
        if let Some(live) = &controller.live {
            if *attached != controller.stats.successful_opens {
                live.device.mixer().add(self.voices.attach()?);
                *attached = controller.stats.successful_opens;
            }
        } else if *attached != 0 {
            self.voices.detach();
            *attached = 0;
        }
        self.voices.maintain();
        Ok(())
    }
    fn publish<D: OutputDevice>(&self, controller: &Controller<D>) -> bool {
        // Clone handles before locking; no device/driver/logging work under this lock.
        let mixer = controller.live.as_ref().map(|d| d.device.mixer());
        let old = match self.published.lock() {
            Ok(mut slot) => {
                slot.stats = controller.stats;
                slot.error = controller.error.clone();
                std::mem::replace(&mut slot.mixer, mixer)
            }
            Err(_) => {
                self.sync_errors.fetch_add(1, Ordering::Relaxed);
                return false;
            }
        };
        drop(old);
        true
    }
    fn snapshot(&self) -> AudioDeviceStats {
        let mut stats = match self.published.lock() {
            Ok(slot) => slot.stats,
            Err(_) => AudioDeviceStats {
                state: AudioDeviceState::Silent,
                worker_errors: 1,
                ..Default::default()
            },
        };
        stats.synchronization_errors = self.sync_errors.load(Ordering::Relaxed);
        stats
    }
}
/// Owns one device-service thread. Creating Disabled output opens no thread/device.
/// Optional startup returns while the service opens the device; Required waits for
/// its first result. Driver calls are not preemptible and have no hard time bound.
pub struct AudioOutput {
    shared: Arc<Shared>,
    wake: Arc<Wake>,
    worker: Option<JoinHandle<()>>,
}
impl AudioOutput {
    pub fn start(settings: AudioOutputSettings) -> Result<Self, AudioError> {
        Self::spawn(settings, |progress, failed, wake| {
            AudioSystem::open_observed(progress, failed, wake)
        })
    }
    fn spawn<D: OutputDevice + 'static, F>(
        settings: AudioOutputSettings,
        mut open: F,
    ) -> Result<Self, AudioError>
    where
        F: FnMut(
                Arc<playback::OutputProgress>,
                Arc<AtomicBool>,
                Arc<Wake>,
            ) -> Result<D, AudioError>
            + Send
            + 'static,
    {
        settings
            .validate()
            .map_err(|e| AudioError::OutputSettings(e.to_string()))?;
        let shared = Arc::new(Shared {
            published: Mutex::new(Published::default()),
            sync_errors: AtomicUsize::new(0),
            progress: Arc::default(),
            voices: VoiceMixer::new_with_streams(
                settings.voice_limits,
                settings.stream_limits,
                false,
            )
            .map_err(|e| AudioError::OutputSettings(e.to_string()))?,
        });
        let wake = Arc::new(Wake::default());
        shared
            .voices
            .set_mix(settings.mix)
            .map_err(|e| AudioError::OutputSettings(e.to_string()))?;
        if settings.policy == AudioOutputPolicy::Disabled {
            shared.voices.shutdown();
            return Ok(Self {
                shared,
                wake,
                worker: None,
            });
        }
        if let Ok(mut slot) = shared.published.lock() {
            slot.stats.state = AudioDeviceState::Starting;
        }
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
        let owner_shared = shared.clone();
        let owner_wake = wake.clone();
        let worker = thread::Builder::new().name("ube-audio-output".into()).spawn(move || {
            let _ = owner_wake.owner.set(thread::current());
            let mut exit = WorkerExit { shared: owner_shared.clone(), normal: false };
            let mut controller = Controller::new(settings);
            if owner_wake.stopped() {
                owner_shared.publish(&controller);
                let _ = ready_tx.send(Err(AudioError::Output("audio service stopped before startup".into())));
                exit.normal = true; return;
            }
            let mut opener = |signal| open(owner_shared.progress.clone(), signal, owner_wake.clone());
            let mut attached = 0;
            let result = controller.start(&mut opener).and_then(|()| {
                owner_shared.sync_voices(&controller, &mut attached)
                    .map_err(|e| AudioError::Output(format!("attach engine voice mixer: {e}")))
            });
            let start = Instant::now();
            if !owner_shared.publish(&controller) {
                let _ = ready_tx.send(Err(AudioError::Output("audio device publication lock failed".to_owned())));
                return;
            }
            let initial = result;
            let failed_required = initial.is_err();
            let _ = ready_tx.send(initial);
            let mut previous = AudioDeviceState::Starting;
            let mut healthy = true;
            if !failed_required {
                while !owner_wake.stopped() {
                    if controller.poll(start.elapsed(), &mut opener) { controller.settle(start.elapsed()); }
                    if let Err(error) = owner_shared.sync_voices(&controller, &mut attached) {
                        tracing::error!(%error,"engine voice mixer service failed"); healthy = false; break;
                    }
                    if !owner_shared.publish(&controller) {
                        tracing::error!("audio device publication lock failed"); healthy = false; break;
                    }
                    if controller.stats.state != previous {
                        match controller.stats.state {
                            AudioDeviceState::Silent => tracing::warn!(reason=?controller.error,"audio output unavailable; continuing silently and retrying"),
                            AudioDeviceState::Active => tracing::info!(output=?controller.stats.output,opens=controller.stats.successful_opens,"audio initialized"),
                            _ => {}
                        }
                        previous = controller.stats.state;
                    }
                    let mut deadline = if controller.live.is_some() { controller.next_selection } else { controller.next_attempt };
                    if owner_shared.voices.stats().resident_sources != 0 {
                        deadline = deadline.min(start.elapsed().saturating_add(Duration::from_millis(5)));
                    }
                    if !controller.live.as_ref().is_some_and(|live| live.failed.load(Ordering::Acquire)) {
                        owner_wake.wait(deadline.saturating_sub(start.elapsed()));
                    }
                }
            }
            owner_shared.voices.shutdown();
            controller.stop();
            if !healthy { controller.stats.state = AudioDeviceState::Silent; controller.stats.worker_errors = controller.stats.worker_errors.saturating_add(1); }
            owner_shared.publish(&controller); exit.normal = true;
        }).map_err(|e| AudioError::Output(format!("spawn audio output service: {e}")))?;
        let mut service = Self {
            shared,
            wake,
            worker: Some(worker),
        };
        if settings.policy == AudioOutputPolicy::Required {
            match ready_rx.recv() {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    service.shutdown();
                    return Err(error);
                }
                Err(_) => {
                    service.shutdown();
                    return Err(AudioError::Output(
                        "audio worker stopped during required startup".into(),
                    ));
                }
            }
        }
        Ok(service)
    }
    pub fn device_stats(&self) -> AudioDeviceStats {
        self.shared.snapshot()
    }
    pub fn playback_stats(&self) -> AudioPlaybackStats {
        let mut stats = self.shared.progress.snapshot();
        let voices = self.voice_stats();
        let add =
            |old: usize, new: u64| old.saturating_add(usize::try_from(new).unwrap_or(usize::MAX));
        stats.queued_voices = add(stats.queued_voices, voices.queued);
        stats.active_voices = stats.active_voices.saturating_add(voices.active);
        stats.completed_voices = add(stats.completed_voices, voices.completed);
        stats.cancelled_voices = add(stats.cancelled_voices, voices.cancelled);
        stats.consumed_samples = add(stats.consumed_samples, voices.mixed_source_samples);
        stats.nonzero_samples = add(stats.nonzero_samples, voices.nonzero_source_samples);
        stats.background_consumed_samples = add(
            stats.background_consumed_samples,
            voices.background_source_samples,
        );
        stats.background_nonzero_samples = add(
            stats.background_nonzero_samples,
            voices.background_nonzero_source_samples,
        );
        stats
    }
    /// Accepts silent/starting voices on a wall clock; recovery cancels them instead of replaying.
    pub fn play_voice(
        &self,
        clip: &AudioClip,
        sound: SoundId,
        settings: VoiceSettings,
        policy: SoundPolicy,
    ) -> Result<VoiceHandle, VoiceError> {
        let result = self.shared.voices.play(clip, sound, settings, policy);
        self.wake.notify();
        result
    }
    pub fn play_stream(
        &self,
        asset: &crate::streaming::StreamAsset,
        config: crate::streaming::AudioStreamSettings,
        sound: SoundId,
        settings: VoiceSettings,
        policy: SoundPolicy,
    ) -> Result<VoiceHandle, VoiceError> {
        let result = self
            .shared
            .voices
            .play_stream(asset, config, sound, settings, policy);
        self.wake.notify();
        result
    }
    pub fn voice_stats(&self) -> VoiceStats {
        self.shared.voices.stats()
    }
    pub fn set_mix(&self, settings: AudioMixSettings) -> Result<(), VoiceError> {
        self.shared.voices.set_mix(settings)
    }
    pub fn set_listener(&self, listener: AudioListener) -> Result<(), VoiceError> {
        self.shared.voices.set_listener(listener)
    }
    pub fn mix_stats(&self) -> AudioMixStats {
        self.shared.voices.mix_stats()
    }
    /// Also called by the frame owner so a slow device driver cannot freeze silent clocks.
    pub fn maintain_voices(&self) {
        self.shared.voices.maintain();
    }
    pub fn last_error(&self) -> Option<Arc<str>> {
        self.shared
            .published
            .lock()
            .ok()
            .and_then(|slot| slot.error.clone())
    }
    /// Returns None when output is silent/starting/disabled; no file or device work.
    /// Device loss may cancel an accepted transient voice; it is never replayed.
    pub fn play_tracked(&self, clip: &AudioClip) -> Option<PlaybackTicket> {
        let mixer = match self.shared.published.lock() {
            Ok(slot) => {
                if slot.stats.state == AudioDeviceState::Active {
                    slot.mixer.clone()
                } else {
                    None
                }
            }
            Err(_) => {
                self.shared.sync_errors.fetch_add(1, Ordering::Relaxed);
                None
            }
        }?;
        let (source, ticket) = playback::tracked(clip.buffer.clone(), self.shared.progress.clone());
        mixer.add(source);
        Some(ticket)
    }
    pub fn shutdown(&mut self) {
        self.shared.voices.shutdown();
        self.wake.stop.store(true, Ordering::Release);
        self.wake.notify();
        if let Some(worker) = self.worker.take()
            && worker.join().is_err()
        {
            tracing::error!("audio service worker panicked; output is silent");
        }
    }
}
impl Drop for AudioOutput {
    fn drop(&mut self) {
        self.shutdown();
    }
}
struct WorkerExit {
    shared: Arc<Shared>,
    normal: bool,
}
impl Drop for WorkerExit {
    fn drop(&mut self) {
        if !self.normal {
            self.shared.voices.shutdown();
            tracing::error!("audio device service stopped unexpectedly; output is silent");
            if let Ok(mut slot) = self.shared.published.lock() {
                slot.stats.state = AudioDeviceState::Silent;
                slot.stats.output = None;
                slot.stats.worker_errors = slot.stats.worker_errors.saturating_add(1);
                slot.mixer.take();
            }
        }
    }
}

#[cfg(test)]
mod tests;
