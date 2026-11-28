//! Bounded engine-owned voices. PCM is shared, controls are atomic, retirement is deferred.
use crate::{
    AudioBus, AudioClip, AudioListener, AudioMixSettings, AudioMixStats, SpatialSettings,
    mixing::{ListenerBasis, MixState},
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
pub const MIX_RATE: u32 = 48000;
mod stream_input;
use crate::streaming::{AudioStreamHandle, AudioStreamSettings, AudioStreamStats, StreamAsset};
use stream_input::{Cleanup, StreamVoice};
pub use stream_input::{StreamLimits, StreamLimitsError};
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceLimits {
    pub max_voices: usize,
    pub max_groups: usize,
    pub max_source_bytes: usize,
}
impl Default for VoiceLimits {
    fn default() -> Self {
        Self {
            max_voices: 64,
            max_groups: 1024,
            max_source_bytes: 256 * 1024 * 1024,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("voice limits require 1..256 voices, 1..4096 sound groups and 1..2GiB source bytes")]
pub struct VoiceLimitsError;
impl VoiceLimits {
    pub fn validate(self) -> Result<(), VoiceLimitsError> {
        if !(1..=256).contains(&self.max_voices)
            || !(1..=4096).contains(&self.max_groups)
            || !(1..=2 * 1024 * 1024 * 1024).contains(&self.max_source_bytes)
        {
            Err(VoiceLimitsError)
        } else {
            Ok(())
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundId(pub u64);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundPolicy {
    pub cooldown: Duration,
    pub max_instances: usize,
}
impl Default for SoundPolicy {
    fn default() -> Self {
        Self {
            cooldown: Duration::ZERO,
            max_instances: 8,
        }
    }
}
impl SoundPolicy {
    pub fn validate(self) -> Result<(), VoiceError> {
        if self.cooldown > Duration::from_secs(60) || !(1..=256).contains(&self.max_instances) {
            Err(VoiceError::Policy)
        } else {
            Ok(())
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VoiceSettings {
    pub bus: AudioBus,
    pub spatial: Option<SpatialSettings>,
    pub gain: f32,
    pub pitch: f32,
    pub looping: bool,
    pub paused: bool,
    pub priority: i16,
}
impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            bus: AudioBus::Sfx,
            spatial: None,
            gain: 1.,
            pitch: 1.,
            looping: false,
            paused: false,
            priority: 0,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum VoiceError {
    #[error(transparent)]
    Stream(#[from] crate::streaming::StreamError),
    #[error("resident stream limit reached, including workers awaiting cleanup")]
    Streams,
    #[error("this voice is not a stream")]
    NotStream,
    #[error("Master is an output control, not a voice destination")]
    Bus,
    #[error(transparent)]
    Spatial(#[from] crate::SpatialError),
    #[error(transparent)]
    Mix(#[from] crate::AudioMixError),
    #[error("voice gain must be finite in 0..=4")]
    Gain,
    #[error("voice pitch must be finite in 0.25..=4")]
    Pitch,
    #[error("sound policy requires 1..256 instances and cooldown at most60s")]
    Policy,
    #[error("stop fade must be at most60s")]
    Fade,
    #[error("voice is already finished or stopping")]
    Finished,
    #[error("sound is cooling down")]
    Cooldown,
    #[error("sound instance limit reached")]
    Instances,
    #[error("all voices have higher priority")]
    Priority,
    #[error("voice source retention budget reached")]
    Memory,
    #[error("sound group history limit reached")]
    Groups,
    #[error("voice mixer is disabled or unavailable")]
    Unavailable,
    #[error("voice identifier space exhausted")]
    Identifiers,
    #[error("invalid offline stereo buffer or active device owns the mixer")]
    Render,
    #[error("could not allocate voice storage: {0}")]
    Allocation(String),
    #[error("sound is not registered or not ready")]
    NotReady,
    #[error("sound attachment does not name a live, finite scene transform")]
    Attachment,
}
impl VoiceSettings {
    pub fn validate(self) -> Result<(), VoiceError> {
        if self.bus == AudioBus::Master {
            return Err(VoiceError::Bus);
        }
        if let Some(spatial) = self.spatial {
            spatial.validate()?;
        }
        gain(self.gain)?;
        pitch(self.pitch)?;
        Ok(())
    }
}
fn gain(v: f32) -> Result<(), VoiceError> {
    if engine_core::audio::valid_voice_gain(v) {
        Ok(())
    } else {
        Err(VoiceError::Gain)
    }
}
fn pitch(v: f32) -> Result<(), VoiceError> {
    if v.is_finite() && (0.25..=4.).contains(&v) {
        Ok(())
    } else {
        Err(VoiceError::Pitch)
    }
}
pub(crate) fn frames(d: Duration) -> u64 {
    ((d.as_nanos() * u128::from(MIX_RATE)).div_ceil(1_000_000_000)).min(u128::from(u64::MAX)) as u64
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum VoiceEnd {
    Completed = 1,
    Stopped = 2,
    Stolen = 3,
    DeviceLost = 4,
    Shutdown = 5,
    SourceFailed = 6,
}
fn end(v: u8) -> Option<VoiceEnd> {
    match v {
        1 => Some(VoiceEnd::Completed),
        2 => Some(VoiceEnd::Stopped),
        3 => Some(VoiceEnd::Stolen),
        4 => Some(VoiceEnd::DeviceLost),
        5 => Some(VoiceEnd::Shutdown),
        6 => Some(VoiceEnd::SourceFailed),
        _ => None,
    }
}
struct Control {
    stream_error: std::sync::OnceLock<Arc<str>>,
    stream: Option<AudioStreamHandle>,
    stream_position: AtomicU64,
    stream_rate: u32,
    bus: AtomicU8,
    spatial: Mutex<Option<SpatialSettings>>,
    id: u64,
    gain: AtomicU32,
    pitch: AtomicU32,
    looping: AtomicBool,
    paused: AtomicBool,
    stop: AtomicU64,
    end: AtomicU8,
}
#[derive(Clone)]
pub struct VoiceHandle(Arc<Control>);
impl std::fmt::Debug for VoiceHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VoiceHandle")
            .field("id", &self.id())
            .field("end", &self.end_reason())
            .finish()
    }
}
impl VoiceHandle {
    pub fn last_stream_error(&self) -> Option<Arc<str>> {
        self.0.stream_error.get().cloned()
    }
    pub fn stream_stats(&self) -> Result<AudioStreamStats, VoiceError> {
        Ok(self
            .0
            .stream
            .as_ref()
            .ok_or(VoiceError::NotStream)?
            .stats()?)
    }
    pub fn seek(&self, position: Duration) -> Result<u64, VoiceError> {
        self.live()?;
        let source = self.0.stream.as_ref().ok_or(VoiceError::NotStream)?;
        let target = (position.as_nanos() * u128::from(self.0.stream_rate) / 1_000_000_000)
            .min(u128::from(u64::MAX)) as u64;
        Ok(source.seek_frame(target)?)
    }
    pub fn set_bus(&self, bus: AudioBus) -> Result<(), VoiceError> {
        if bus == AudioBus::Master {
            return Err(VoiceError::Bus);
        }
        self.live()?;
        self.0.bus.store(bus as u8, Ordering::Relaxed);
        Ok(())
    }
    pub fn spatial(&self) -> Result<Option<SpatialSettings>, VoiceError> {
        self.0
            .spatial
            .lock()
            .map(|v| *v)
            .map_err(|_| VoiceError::Unavailable)
    }
    pub fn set_spatial(&self, spatial: Option<SpatialSettings>) -> Result<(), VoiceError> {
        if let Some(s) = spatial {
            s.validate()?;
        }
        self.live()?;
        *self.0.spatial.lock().map_err(|_| VoiceError::Unavailable)? = spatial;
        Ok(())
    }
    pub fn id(&self) -> u64 {
        self.0.id
    }
    pub fn is_finished(&self) -> bool {
        self.0.end.load(Ordering::Acquire) != 0
    }
    pub fn end_reason(&self) -> Option<VoiceEnd> {
        end(self.0.end.load(Ordering::Acquire))
    }
    pub fn is_paused(&self) -> bool {
        self.0.paused.load(Ordering::Relaxed)
    }
    pub fn is_stopping(&self) -> bool {
        !self.is_finished() && self.0.stop.load(Ordering::Acquire) != 0
    }
    fn live(&self) -> Result<(), VoiceError> {
        if self.is_finished() || self.is_stopping() {
            Err(VoiceError::Finished)
        } else {
            Ok(())
        }
    }
    pub fn set_gain(&self, v: f32) -> Result<(), VoiceError> {
        gain(v)?;
        self.live()?;
        self.0.gain.store(v.to_bits(), Ordering::Relaxed);
        Ok(())
    }
    pub fn set_pitch(&self, v: f32) -> Result<(), VoiceError> {
        pitch(v)?;
        self.live()?;
        self.0.pitch.store(v.to_bits(), Ordering::Relaxed);
        Ok(())
    }
    pub fn set_paused(&self, v: bool) -> Result<(), VoiceError> {
        self.live()?;
        self.0.paused.store(v, Ordering::Relaxed);
        Ok(())
    }
    pub fn set_looping(&self, v: bool) -> Result<(), VoiceError> {
        self.live()?;
        if let Some(stream) = &self.0.stream {
            stream.set_looping_at(v, self.0.stream_position.load(Ordering::Relaxed))?;
        }
        self.0.looping.store(v, Ordering::Relaxed);
        Ok(())
    }
    pub fn stop(&self, fade: Duration) -> Result<(), VoiceError> {
        if fade > Duration::from_secs(60) {
            return Err(VoiceError::Fade);
        }
        self.live()?;
        let word = ((VoiceEnd::Stopped as u64) << 32) | frames(fade);
        self.0
            .stop
            .compare_exchange(0, word, Ordering::Release, Ordering::Relaxed)
            .map_err(|_| VoiceError::Finished)?;
        Ok(())
    }
}
struct Voice {
    stream: Option<Box<StreamVoice>>,
    bus: AudioBus,
    spatial: bool,
    gains: [f64; 2],
    control: Arc<Control>,
    data: Arc<[f32]>,
    channels: usize,
    rate: u32,
    input_frames: usize,
    group: SoundId,
    priority: i16,
    cursor: f64,
    stop_word: u64,
    fade_total: u64,
    fade_left: u64,
    cost: usize,
}
impl Voice {
    fn prepare(&mut self, listener: ListenerBasis, render: bool) -> Result<(), VoiceError> {
        if let Some(stream) = &mut self.stream {
            if stream.prepare(render).is_err() {
                stream.fail();
            }
            if let Some(error) = stream.error() {
                let _ = self.control.stream_error.set(error);
            }
            self.cursor = stream.position;
            self.control
                .stream_position
                .store(self.cursor as u64, Ordering::Relaxed);
        }
        self.bus = AudioBus::from_index(self.control.bus.load(Ordering::Relaxed));
        let spatial = *self
            .control
            .spatial
            .lock()
            .map_err(|_| VoiceError::Unavailable)?;
        self.spatial = spatial.is_some();
        self.gains = spatial.map_or([1.; 2], |s| s.gains(listener));
        Ok(())
    }
    fn audible(&self) -> bool {
        let stop = self.control.stop.load(Ordering::Acquire);
        self.control.end.load(Ordering::Acquire) == 0
            && !self.control.paused.load(Ordering::Relaxed)
            && f32::from_bits(self.control.gain.load(Ordering::Relaxed)) > 0.
            && self.gains.iter().any(|g| *g > 0.)
            && self.stream.as_ref().is_none_or(|s| s.audible())
            && (stop == 0
                || if stop != self.stop_word {
                    stop & u64::from(u32::MAX) > 0
                } else {
                    self.fade_left > 0
                })
    }
    fn remaining(&mut self) -> u64 {
        if self.stopped().is_some() {
            return 0;
        }
        let natural = if self.control.paused.load(Ordering::Relaxed)
            || self.control.looping.load(Ordering::Relaxed)
        {
            u64::MAX
        } else {
            let step = f64::from(self.rate) / f64::from(MIX_RATE)
                * f64::from(f32::from_bits(self.control.pitch.load(Ordering::Relaxed)));
            ((self.input_frames as f64 - self.cursor - 1e-7) / step)
                .ceil()
                .max(0.) as u64
        };
        natural.min(if self.stop_word == 0 {
            u64::MAX
        } else {
            self.fade_left
        })
    }
    fn stopped(&mut self) -> Option<VoiceEnd> {
        let word = self.control.stop.load(Ordering::Acquire);
        if word != self.stop_word {
            self.stop_word = word;
            self.fade_total = word & u64::from(u32::MAX);
            self.fade_left = self.fade_total;
        }
        if word != 0 && self.fade_left == 0 {
            Some(VoiceEnd::Stopped)
        } else {
            None
        }
    }
    fn tick(&mut self) -> ([f64; 2], Option<VoiceEnd>) {
        if let Some(reason) = self.stopped() {
            return ([0.; 2], Some(reason));
        }
        if self.stream.as_ref().is_some_and(|s| s.failed()) {
            return ([0.; 2], Some(VoiceEnd::SourceFailed));
        }
        let paused = self.control.paused.load(Ordering::Relaxed);
        let looping = self.control.looping.load(Ordering::Relaxed);
        let mut value = [0.; 2];
        if !paused {
            if let Some(stream) = &mut self.stream {
                let (samples, reason) = stream.sample(
                    f32::from_bits(self.control.pitch.load(Ordering::Relaxed)),
                    looping,
                );
                if let Some(error) = stream.error() {
                    let _ = self.control.stream_error.set(error);
                }
                let volume = f64::from(f32::from_bits(self.control.gain.load(Ordering::Relaxed)))
                    * if self.stop_word == 0 {
                        1.
                    } else {
                        self.fade_left as f64 / self.fade_total as f64
                    };
                value = samples.map(|s| s * volume);
                self.cursor = stream.position;
                self.control
                    .stream_position
                    .store(self.cursor as u64, Ordering::Relaxed);
                if self.stop_word != 0 {
                    self.fade_left = self.fade_left.saturating_sub(1);
                    if self.fade_left == 0 {
                        return (value, Some(VoiceEnd::Stopped));
                    }
                }
                return (value, reason);
            }
            let frame = (self.cursor.floor() as usize).min(self.input_frames - 1);
            let next = if frame + 1 < self.input_frames {
                frame + 1
            } else if looping {
                0
            } else {
                frame
            };
            let blend = self.cursor.fract();
            let volume = f64::from(f32::from_bits(self.control.gain.load(Ordering::Relaxed)))
                * if self.stop_word == 0 {
                    1.
                } else {
                    self.fade_left as f64 / self.fade_total as f64
                };
            for (channel, sample) in value.iter_mut().enumerate() {
                let channel = channel.min(self.channels - 1);
                let a = f64::from(self.data[frame * self.channels + channel]);
                let b = f64::from(self.data[next * self.channels + channel]);
                *sample = (a + (b - a) * blend) * volume;
            }
            self.cursor += f64::from(self.rate) / f64::from(MIX_RATE)
                * f64::from(f32::from_bits(self.control.pitch.load(Ordering::Relaxed)));
            if looping {
                self.cursor = self.cursor.rem_euclid(self.input_frames as f64);
            }
        }
        if self.stop_word != 0 {
            self.fade_left = self.fade_left.saturating_sub(1);
            if self.fade_left == 0 {
                return (value, Some(VoiceEnd::Stopped));
            }
        }
        if !paused && !looping && self.cursor + 1e-7 >= self.input_frames as f64 {
            return (value, Some(VoiceEnd::Completed));
        }
        (value, None)
    }
    fn skip(&mut self, count: u64) -> Option<VoiceEnd> {
        if self.stream.as_ref().is_some_and(|s| s.failed()) {
            return Some(VoiceEnd::SourceFailed);
        }
        if let Some(reason) = self.stopped() {
            return Some(reason);
        }
        let paused = self.control.paused.load(Ordering::Relaxed);
        let looping = self.control.looping.load(Ordering::Relaxed);
        let step = f64::from(self.rate) / f64::from(MIX_RATE)
            * f64::from(f32::from_bits(self.control.pitch.load(Ordering::Relaxed)));
        let natural = if paused || looping {
            u64::MAX
        } else {
            ((self.input_frames as f64 - self.cursor - 1e-7) / step)
                .ceil()
                .max(0.) as u64
        };
        let stopping = if self.stop_word == 0 {
            u64::MAX
        } else {
            self.fade_left
        };
        let advance = count.min(natural).min(stopping);
        if !paused {
            if let Some(stream) = &mut self.stream {
                stream.skip(
                    advance,
                    f32::from_bits(self.control.pitch.load(Ordering::Relaxed)),
                    looping,
                );
                self.cursor = stream.position;
                self.control
                    .stream_position
                    .store(self.cursor as u64, Ordering::Relaxed);
            } else {
                self.cursor += advance as f64 * step;
                if looping {
                    self.cursor = self.cursor.rem_euclid(self.input_frames as f64);
                }
            }
        }
        if self.stop_word != 0 {
            self.fade_left = self.fade_left.saturating_sub(advance);
        }
        if self.stop_word != 0 && stopping <= count && stopping <= natural {
            Some(VoiceEnd::Stopped)
        } else if !paused && !looping && natural <= count {
            Some(VoiceEnd::Completed)
        } else {
            None
        }
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct VoiceStats {
    pub resident_streams: usize,
    pub stream_reserved_bytes: usize,
    pub stream_cleanup_failures: u64,
    pub synchronization_errors: u64,
    pub active: usize,
    pub retired: usize,
    pub resident_sources: usize,
    pub source_bytes_upper_bound: usize,
    pub queued: u64,
    pub completed: u64,
    pub cancelled: u64,
    pub stolen: u64,
    pub rejected: u64,
    pub clock_frames: u64,
    pub mixed_source_samples: u64,
    pub nonzero_source_samples: u64,
    pub background_source_samples: u64,
    pub background_nonzero_source_samples: u64,
}
struct Group {
    id: SoundId,
    next: u64,
    policy: SoundPolicy,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Silent,
    Offline,
    Device(u64),
    Disabled,
}
struct Inner {
    mix: MixState,
    limits: VoiceLimits,
    voices: Vec<Option<Voice>>,
    retired: Vec<Voice>,
    groups: Vec<Group>,
    stats: VoiceStats,
    mode: Mode,
    generation: u64,
    last_silent: Instant,
    fraction: f64,
}
impl Inner {
    fn finish(&mut self, index: usize, reason: VoiceEnd) {
        if let Some(v) = &self.voices[index]
            && v.control
                .end
                .compare_exchange(0, reason as u8, Ordering::Release, Ordering::Relaxed)
                .is_ok()
        {
            if reason == VoiceEnd::Completed {
                self.stats.completed += 1;
            } else {
                self.stats.cancelled += 1;
            }
        }
        if self.retired.len() < self.limits.max_voices
            && let Some(v) = self.voices[index].take()
        {
            self.retired.push(v);
        }
    }
    fn cancel(&mut self, reason: VoiceEnd) {
        for i in 0..self.voices.len() {
            self.finish(i, reason);
        }
    }
    fn snapshot(&self) -> VoiceStats {
        let mut stats = self.stats;
        stats.active = self
            .voices
            .iter()
            .flatten()
            .filter(|v| v.control.end.load(Ordering::Acquire) == 0)
            .count();
        stats.retired = self.retired.len()
            + self
                .voices
                .iter()
                .flatten()
                .filter(|v| v.control.end.load(Ordering::Acquire) != 0)
                .count();
        stats
    }
    fn skip(&mut self, count: u64) {
        let mut left = count;
        // Each stable voice can end once. Bound extra rounds if concurrent
        // handle edits keep changing an otherwise predicted end boundary.
        let mut boundaries = self.voices.len();
        loop {
            let mut step = left;
            let mut duck = false;
            let basis = self.mix.basis;
            let levels = self.mix.settings.levels();
            for v in self
                .voices
                .iter_mut()
                .flatten()
                .filter(|v| v.control.end.load(Ordering::Acquire) == 0)
            {
                if v.prepare(basis, false).is_err() {
                    continue;
                }
                if boundaries != 0 {
                    step = step.min(v.remaining());
                }
                duck |= v.bus == AudioBus::Voice && v.audible() && levels[0] > 0. && levels[5] > 0.;
            }
            self.mix.target(duck);
            self.mix.advance(step);
            for i in 0..self.voices.len() {
                if let Some(v) = &mut self.voices[i]
                    && v.control.end.load(Ordering::Acquire) == 0
                    && let Some(reason) = v.skip(step)
                {
                    self.finish(i, reason);
                }
            }
            left -= step;
            boundaries = boundaries.saturating_sub(1);
            if left == 0 {
                break;
            }
        }
        self.stats.clock_frames = self.stats.clock_frames.saturating_add(count);
    }
}
#[derive(Clone)]
pub(crate) struct VoiceMixer {
    inner: Arc<Mutex<Inner>>,
    next: Arc<AtomicU64>,
    cleanup: Arc<Cleanup>,
}
impl VoiceMixer {
    pub(crate) fn new(limits: VoiceLimits, offline: bool) -> Result<Self, VoiceError> {
        Self::new_with_streams(limits, StreamLimits::default(), offline)
    }
    pub(crate) fn new_with_streams(
        limits: VoiceLimits,
        streams: StreamLimits,
        offline: bool,
    ) -> Result<Self, VoiceError> {
        limits
            .validate()
            .map_err(|e| VoiceError::Allocation(e.to_string()))?;
        let mut voices = Vec::new();
        voices
            .try_reserve_exact(limits.max_voices)
            .map_err(|e| VoiceError::Allocation(e.to_string()))?;
        voices.resize_with(limits.max_voices, || None);
        let mut retired = Vec::new();
        retired
            .try_reserve_exact(limits.max_voices)
            .map_err(|e| VoiceError::Allocation(e.to_string()))?;
        let mut groups = Vec::new();
        groups
            .try_reserve_exact(limits.max_groups)
            .map_err(|e| VoiceError::Allocation(e.to_string()))?;
        Ok(Self {
            inner: Arc::new(Mutex::new(Inner {
                mix: Default::default(),
                limits,
                voices,
                retired,
                groups,
                stats: Default::default(),
                mode: if offline { Mode::Offline } else { Mode::Silent },
                generation: 0,
                last_silent: Instant::now(),
                fraction: 0.,
            })),
            next: Arc::new(AtomicU64::new(1)),
            cleanup: Arc::new(Cleanup::new(streams)?),
        })
    }
    pub(crate) fn reap(&self) -> Result<(), VoiceError> {
        loop {
            let retired = {
                let mut inner = self.inner.lock().map_err(|_| VoiceError::Unavailable)?;
                inner.retired.pop().or_else(|| {
                    let i = inner.voices.iter().position(|v| {
                        v.as_ref()
                            .is_some_and(|v| v.control.end.load(Ordering::Acquire) != 0)
                    })?;
                    inner.voices[i].take()
                })
            };
            let Some(v) = retired else {
                return Ok(());
            };
            let cost = v.cost;
            drop(v);
            let mut inner = self.inner.lock().map_err(|_| VoiceError::Unavailable)?;
            inner.stats.source_bytes_upper_bound -= cost;
            inner.stats.resident_sources -= 1;
        }
    }
    pub(crate) fn maintain(&self) {
        if let Ok(mut inner) = self.inner.lock()
            && inner.mode == Mode::Silent
        {
            let now = Instant::now();
            let count = now.duration_since(inner.last_silent).as_secs_f64() * f64::from(MIX_RATE)
                + inner.fraction;
            inner.last_silent = now;
            inner.fraction = count.fract();
            inner.skip(count.floor() as u64);
        }
        let _ = self.reap();
    }
    pub(crate) fn play(
        &self,
        clip: &AudioClip,
        group: SoundId,
        settings: VoiceSettings,
        policy: SoundPolicy,
    ) -> Result<VoiceHandle, VoiceError> {
        self.admit(Some(clip), None, group, settings, policy)
    }
    pub(crate) fn play_stream(
        &self,
        asset: &StreamAsset,
        config: AudioStreamSettings,
        group: SoundId,
        settings: VoiceSettings,
        policy: SoundPolicy,
    ) -> Result<VoiceHandle, VoiceError> {
        settings.validate()?;
        policy.validate()?;
        self.maintain();
        if self.inner.lock().map_err(|_| VoiceError::Unavailable)?.mode == Mode::Disabled {
            return Err(VoiceError::Unavailable);
        }
        let stream = StreamVoice::start(asset, config, settings.looping, self.cleanup.clone())?;
        self.admit(None, Some(Box::new(stream)), group, settings, policy)
    }
    fn admit(
        &self,
        clip: Option<&AudioClip>,
        stream: Option<Box<StreamVoice>>,
        group: SoundId,
        settings: VoiceSettings,
        policy: SoundPolicy,
    ) -> Result<VoiceHandle, VoiceError> {
        settings.validate()?;
        policy.validate()?;
        self.maintain();
        let id = self
            .next
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_add(1))
            .map_err(|_| VoiceError::Identifiers)?;
        let control = Arc::new(Control {
            stream_error: std::sync::OnceLock::new(),
            stream: stream.as_ref().map(|s| s.handle.clone()),
            stream_position: AtomicU64::new(0),
            stream_rate: stream.as_ref().map_or(0, |s| s.info.sample_rate),
            bus: AtomicU8::new(settings.bus as u8),
            spatial: Mutex::new(settings.spatial),
            id,
            gain: AtomicU32::new(settings.gain.to_bits()),
            pitch: AtomicU32::new(settings.pitch.to_bits()),
            looping: AtomicBool::new(settings.looping),
            paused: AtomicBool::new(settings.paused),
            stop: AtomicU64::new(0),
            end: AtomicU8::new(0),
        });
        let (data, channels, rate, input_frames) = if let Some(clip) = clip {
            (
                clip.buffer.data.clone(),
                usize::from(clip.channels()),
                clip.sample_rate(),
                clip.frames(),
            )
        } else {
            let s = stream.as_ref().ok_or(VoiceError::NotReady)?;
            (
                Arc::<[f32]>::from([]),
                2,
                s.info.sample_rate,
                usize::try_from(s.info.total_frames.ok_or(VoiceError::NotReady)?)
                    .map_err(|_| VoiceError::Memory)?,
            )
        };
        let cost = data
            .len()
            .checked_mul(4)
            .and_then(|v| {
                v.checked_add(size_of::<Voice>() + size_of::<Control>() + 4 * size_of::<usize>())
            })
            .ok_or(VoiceError::Memory)?;
        let mut inner = self.inner.lock().map_err(|_| VoiceError::Unavailable)?;
        let result = (|| {
            if inner.mode == Mode::Disabled {
                return Err(VoiceError::Unavailable);
            }
            let now = inner.stats.clock_frames;
            if let Some(g) = inner.groups.iter().find(|g| g.id == group) {
                if g.policy != policy {
                    return Err(VoiceError::Policy);
                }
                if now < g.next {
                    return Err(VoiceError::Cooldown);
                }
            }
            let active = |v: &&Voice| v.control.end.load(Ordering::Acquire) == 0;
            if inner
                .voices
                .iter()
                .flatten()
                .filter(active)
                .filter(|v| v.group == group)
                .count()
                >= policy.max_instances
            {
                return Err(VoiceError::Instances);
            }
            if inner.stats.resident_sources >= 2 * inner.limits.max_voices
                || cost
                    > inner
                        .limits
                        .max_source_bytes
                        .saturating_sub(inner.stats.source_bytes_upper_bound)
            {
                return Err(VoiceError::Memory);
            }
            let free = inner.voices.iter().position(Option::is_none);
            let index = if let Some(i) = free {
                i
            } else {
                inner
                    .voices
                    .iter()
                    .enumerate()
                    .filter_map(|(i, v)| {
                        v.as_ref()
                            .filter(|v| v.priority <= settings.priority)
                            .map(|v| (i, v.priority, v.control.id))
                    })
                    .min_by_key(|(_, p, id)| (*p, *id))
                    .map(|(i, _, _)| i)
                    .ok_or(VoiceError::Priority)?
            };
            if !inner.groups.iter().any(|g| g.id == group)
                && inner.groups.len() == inner.limits.max_groups
            {
                let removable =
                    inner.groups.iter().position(|g| {
                        g.next <= now
                            && !inner.voices.iter().flatten().any(|v| {
                                v.group == g.id && v.control.end.load(Ordering::Acquire) == 0
                            })
                    });
                if let Some(i) = removable {
                    inner.groups.swap_remove(i);
                } else {
                    return Err(VoiceError::Groups);
                }
            }
            if let Some(g) = inner.groups.iter_mut().find(|g| g.id == group) {
                g.next = now.saturating_add(frames(policy.cooldown));
            } else {
                inner.groups.push(Group {
                    id: group,
                    next: now.saturating_add(frames(policy.cooldown)),
                    policy,
                });
            }
            let old = inner.voices[index].take();
            if let Some(v) = &old {
                v.control
                    .end
                    .store(VoiceEnd::Stolen as u8, Ordering::Release);
                inner.stats.stolen += 1;
                inner.stats.cancelled += 1;
            }
            inner.voices[index] = Some(Voice {
                stream,
                bus: settings.bus,
                spatial: settings.spatial.is_some(),
                gains: [1.; 2],
                control: control.clone(),
                data,
                channels,
                rate,
                input_frames,
                group,
                priority: settings.priority,
                cursor: 0.,
                stop_word: 0,
                fade_total: 0,
                fade_left: 0,
                cost,
            });
            inner.stats.queued += 1;
            inner.stats.source_bytes_upper_bound += cost;
            inner.stats.resident_sources += 1;
            Ok(old)
        })();
        match result {
            Err(error) => {
                inner.stats.rejected += 1;
                Err(error)
            }
            Ok(old) => {
                drop(inner);
                if let Some(v) = old {
                    let cost = v.cost;
                    drop(v);
                    let mut inner = self.inner.lock().map_err(|_| VoiceError::Unavailable)?;
                    inner.stats.source_bytes_upper_bound -= cost;
                    inner.stats.resident_sources -= 1;
                }
                Ok(VoiceHandle(control))
            }
        }
    }
    pub(crate) fn stats(&self) -> VoiceStats {
        let mut stats = self
            .inner
            .lock()
            .map(|v| v.snapshot())
            .unwrap_or(VoiceStats {
                synchronization_errors: 1,
                ..Default::default()
            });
        let (count, bytes, failures) = self.cleanup.stats();
        stats.resident_streams = count;
        stats.stream_reserved_bytes = bytes;
        stats.stream_cleanup_failures = failures;
        stats
    }
    pub(crate) fn set_mix(&self, settings: AudioMixSettings) -> Result<(), VoiceError> {
        settings.validate()?;
        self.inner
            .lock()
            .map_err(|_| VoiceError::Unavailable)?
            .mix
            .configure(settings);
        Ok(())
    }
    pub(crate) fn set_listener(&self, listener: AudioListener) -> Result<(), VoiceError> {
        let basis = listener.basis()?;
        let mut inner = self.inner.lock().map_err(|_| VoiceError::Unavailable)?;
        inner.mix.listener = listener;
        inner.mix.basis = basis;
        Ok(())
    }
    pub(crate) fn mix_stats(&self) -> AudioMixStats {
        self.inner.lock().map(|v| v.mix.stats()).unwrap_or_default()
    }
    fn render(&self, output: &mut [f32], access: Mode, background: bool) -> Result<(), VoiceError> {
        if !output.len().is_multiple_of(2) {
            return Err(VoiceError::Render);
        }
        for block in output.chunks_mut(256) {
            let mut inner = self.inner.lock().map_err(|_| VoiceError::Unavailable)?;
            if inner.mode != access {
                block.fill(0.);
                continue;
            }
            let basis = inner.mix.basis;
            let levels = inner.mix.settings.levels();
            for v in inner.voices.iter_mut().flatten() {
                v.prepare(basis, true)?;
            }
            for pair in block.as_chunks_mut::<2>().0 {
                let mut buses = [[0f64; 2]; 6];
                let mut duck = false;
                for i in 0..inner.voices.len() {
                    let Some(v) = &mut inner.voices[i] else {
                        continue;
                    };
                    if v.control.end.load(Ordering::Acquire) != 0 {
                        continue;
                    }
                    duck |=
                        v.bus == AudioBus::Voice && v.audible() && levels[0] > 0. && levels[5] > 0.;
                    let bus = v.bus as usize;
                    let spatial = v.spatial;
                    let gains = v.gains;
                    let (mut sample, finished) = v.tick();
                    if spatial {
                        sample = [(sample[0] + sample[1]) * 0.5; 2];
                    }
                    for c in 0..2 {
                        sample[c] *= gains[c] * f64::from(levels[bus]) * f64::from(levels[0]);
                    }
                    let nonzero = sample.iter().filter(|v| **v != 0.).count() as u64;
                    buses[bus][0] += sample[0];
                    buses[bus][1] += sample[1];
                    inner.stats.mixed_source_samples += 2;
                    inner.stats.nonzero_source_samples += nonzero;
                    if background {
                        inner.stats.background_source_samples += 2;
                        inner.stats.background_nonzero_source_samples += nonzero;
                    }
                    if let Some(reason) = finished {
                        inner.finish(i, reason);
                    }
                }
                inner.mix.target(duck);
                let music = inner.mix.gain();
                inner.mix.advance(1);
                buses[AudioBus::Music as usize]
                    .iter_mut()
                    .for_each(|s| *s *= music);
                let mix = [
                    buses.iter().map(|v| v[0]).sum::<f64>(),
                    buses.iter().map(|v| v[1]).sum::<f64>(),
                ];
                pair[0] = mix[0].clamp(-1., 1.) as f32;
                pair[1] = mix[1].clamp(-1., 1.) as f32;
                inner.stats.clock_frames = inner.stats.clock_frames.saturating_add(1);
            }
        }
        Ok(())
    }
    pub(crate) fn attach(&self) -> Result<MixerSource, VoiceError> {
        self.reap()?;
        let mut inner = self.inner.lock().map_err(|_| VoiceError::Unavailable)?;
        if inner.mode == Mode::Disabled {
            return Err(VoiceError::Unavailable);
        }
        inner.cancel(VoiceEnd::DeviceLost);
        inner.generation = inner
            .generation
            .checked_add(1)
            .ok_or(VoiceError::Identifiers)?;
        let generation = inner.generation;
        inner.mode = Mode::Device(generation);
        Ok(MixerSource {
            mixer: self.clone(),
            generation,
            buffer: [0.; 256],
            cursor: 256,
            owner: std::thread::current().id(),
        })
    }
    pub(crate) fn detach(&self) {
        if let Ok(mut inner) = self.inner.lock()
            && matches!(inner.mode, Mode::Device(_))
        {
            inner.cancel(VoiceEnd::DeviceLost);
            inner.mode = Mode::Silent;
            inner.last_silent = Instant::now();
            inner.fraction = 0.;
        }
        let _ = self.reap();
    }
    pub(crate) fn shutdown(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            inner.cancel(VoiceEnd::Shutdown);
            inner.mode = Mode::Disabled;
        }
        let _ = self.reap();
        self.cleanup.shutdown();
    }
}
pub(crate) struct MixerSource {
    mixer: VoiceMixer,
    generation: u64,
    buffer: [f32; 256],
    cursor: usize,
    owner: std::thread::ThreadId,
}
impl Iterator for MixerSource {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        if self.cursor == 256 {
            if self
                .mixer
                .render(
                    &mut self.buffer,
                    Mode::Device(self.generation),
                    std::thread::current().id() != self.owner,
                )
                .is_err()
            {
                self.buffer.fill(0.);
            }
            self.cursor = 0;
        }
        let value = self.buffer[self.cursor];
        self.cursor += 1;
        Some(value)
    }
}
impl rodio::Source for MixerSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        std::num::NonZeroU16::MIN.saturating_add(1)
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        std::num::NonZeroU32::MIN.saturating_add(MIX_RATE - 1)
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}
impl Drop for MixerSource {
    fn drop(&mut self) {
        if let Ok(mut inner) = self.mixer.inner.lock()
            && inner.mode == Mode::Device(self.generation)
        {
            inner.cancel(VoiceEnd::DeviceLost);
            inner.mode = Mode::Silent;
            inner.last_silent = Instant::now();
            inner.fraction = 0.;
        }
    }
}
/// Same voice engine rendered into caller-owned stereo48kHz samples, without any device.
pub struct OfflineVoiceMixer {
    mixer: VoiceMixer,
}
impl OfflineVoiceMixer {
    pub fn with_stream_limits(
        limits: VoiceLimits,
        streams: StreamLimits,
    ) -> Result<Self, VoiceError> {
        Ok(Self {
            mixer: VoiceMixer::new_with_streams(limits, streams, true)?,
        })
    }
    pub fn play_stream(
        &self,
        asset: &StreamAsset,
        config: AudioStreamSettings,
        sound: SoundId,
        settings: VoiceSettings,
        policy: SoundPolicy,
    ) -> Result<VoiceHandle, VoiceError> {
        self.mixer
            .play_stream(asset, config, sound, settings, policy)
    }
    pub fn set_mix(&self, settings: AudioMixSettings) -> Result<(), VoiceError> {
        self.mixer.set_mix(settings)
    }
    pub fn set_listener(&self, listener: AudioListener) -> Result<(), VoiceError> {
        self.mixer.set_listener(listener)
    }
    pub fn mix_stats(&self) -> AudioMixStats {
        self.mixer.mix_stats()
    }
    pub fn new(limits: VoiceLimits) -> Result<Self, VoiceError> {
        Ok(Self {
            mixer: VoiceMixer::new(limits, true)?,
        })
    }
    pub fn play(
        &self,
        clip: &AudioClip,
        sound: SoundId,
        settings: VoiceSettings,
        policy: SoundPolicy,
    ) -> Result<VoiceHandle, VoiceError> {
        self.mixer.play(clip, sound, settings, policy)
    }
    pub fn render(&self, output: &mut [f32]) -> Result<(), VoiceError> {
        self.mixer.render(output, Mode::Offline, false)?;
        self.mixer.reap()
    }
    pub fn advance_silent(&self, count: u64) -> Result<(), VoiceError> {
        let mut inner = self
            .mixer
            .inner
            .lock()
            .map_err(|_| VoiceError::Unavailable)?;
        inner.skip(count);
        drop(inner);
        self.mixer.reap()
    }
    pub fn stats(&self) -> VoiceStats {
        self.mixer.stats()
    }
    pub fn shutdown(&self) {
        self.mixer.shutdown();
    }
}
impl Drop for OfflineVoiceMixer {
    fn drop(&mut self) {
        self.shutdown();
    }
}
#[cfg(test)]
mod spatial_tests;
#[cfg(test)]
mod stream_tests;
#[cfg(test)]
mod tests;
