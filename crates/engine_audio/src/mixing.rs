//! Pure, bounded bus and stereo spatial policy; no device or asset access.
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum AudioBus {
    Master = 0,
    Music = 1,
    #[default]
    Sfx = 2,
    Ambient = 3,
    Ui = 4,
    Voice = 5,
}
impl AudioBus {
    pub(crate) fn from_index(index: u8) -> Self {
        match index {
            0 => Self::Master,
            1 => Self::Music,
            3 => Self::Ambient,
            4 => Self::Ui,
            5 => Self::Voice,
            _ => Self::Sfx,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DuckingSettings {
    pub enabled: bool,
    pub music_gain: f32,
    pub attack: Duration,
    pub release: Duration,
}
impl Default for DuckingSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            music_gain: 0.35,
            attack: Duration::from_millis(80),
            release: Duration::from_millis(300),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioMixSettings {
    pub master: f32,
    pub music: f32,
    pub sfx: f32,
    pub ambient: f32,
    pub ui: f32,
    pub voice: f32,
    pub ducking: DuckingSettings,
}
impl Default for AudioMixSettings {
    fn default() -> Self {
        Self {
            master: 1.,
            music: 1.,
            sfx: 1.,
            ambient: 1.,
            ui: 1.,
            voice: 1.,
            ducking: Default::default(),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AudioMixError {
    #[error("bus levels must be finite in 0..=1")]
    Level,
    #[error("ducked music gain must be finite in 0..=1")]
    DuckGain,
    #[error("duck attack/release must be at most 5s/10s")]
    DuckDuration,
}
fn unit(value: f32) -> bool {
    value.is_finite() && (0.0..=1.).contains(&value)
}
impl AudioMixSettings {
    pub fn validate(self) -> Result<(), AudioMixError> {
        if !self.levels().iter().copied().all(unit) {
            return Err(AudioMixError::Level);
        }
        if !unit(self.ducking.music_gain) {
            return Err(AudioMixError::DuckGain);
        }
        if self.ducking.attack > Duration::from_secs(5)
            || self.ducking.release > Duration::from_secs(10)
        {
            return Err(AudioMixError::DuckDuration);
        }
        Ok(())
    }
    pub fn level(self, bus: AudioBus) -> f32 {
        self.levels()[bus as usize]
    }
    pub fn with_level(mut self, bus: AudioBus, value: f32) -> Result<Self, AudioMixError> {
        if !unit(value) {
            return Err(AudioMixError::Level);
        }
        match bus {
            AudioBus::Master => self.master = value,
            AudioBus::Music => self.music = value,
            AudioBus::Sfx => self.sfx = value,
            AudioBus::Ambient => self.ambient = value,
            AudioBus::Ui => self.ui = value,
            AudioBus::Voice => self.voice = value,
        }
        self.validate()?;
        Ok(self)
    }
    pub(crate) fn levels(self) -> [f32; 6] {
        [
            self.master,
            self.music,
            self.sfx,
            self.ambient,
            self.ui,
            self.voice,
        ]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioListener {
    pub position: [f32; 3],
    pub forward: [f32; 3],
    pub up: [f32; 3],
}
impl Default for AudioListener {
    fn default() -> Self {
        Self {
            position: [0.; 3],
            forward: [0., 0., -1.],
            up: [0., 1., 0.],
        }
    }
}
pub use engine_core::audio::DistanceRolloff;
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpatialSettings {
    pub position: [f32; 3],
    pub min_distance: f32,
    pub max_distance: f32,
    pub rolloff: DistanceRolloff,
}
impl Default for SpatialSettings {
    fn default() -> Self {
        Self {
            position: [0.; 3],
            min_distance: 1.,
            max_distance: 40.,
            rolloff: Default::default(),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SpatialError {
    #[error("audio coordinates must be finite within +/-1e6")]
    Position,
    #[error("listener forward/up must be finite, nonzero and nonparallel")]
    Basis,
    #[error("spatial distances require 0 < min < max <= 1e6")]
    Distance,
}
pub(crate) fn position(value: [f32; 3]) -> Result<(), SpatialError> {
    if value.iter().all(|v| v.is_finite() && v.abs() <= 1e6) {
        Ok(())
    } else {
        Err(SpatialError::Position)
    }
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a.into_iter().zip(b).map(|(a, b)| a * b).sum()
}
fn normalized(a: [f32; 3]) -> Result<[f64; 3], SpatialError> {
    if !a.iter().all(|v| v.is_finite()) {
        return Err(SpatialError::Basis);
    }
    let a = a.map(f64::from);
    let length = dot(a, a).sqrt();
    if length <= 1e-12 {
        return Err(SpatialError::Basis);
    }
    Ok(a.map(|v| v / length))
}
#[derive(Clone, Copy)]
pub(crate) struct ListenerBasis {
    pub position: [f64; 3],
    right: [f64; 3],
}
impl AudioListener {
    pub fn validate(self) -> Result<(), SpatialError> {
        self.basis().map(|_| ())
    }
    pub(crate) fn basis(self) -> Result<ListenerBasis, SpatialError> {
        position(self.position)?;
        let f = normalized(self.forward)?;
        let u = normalized(self.up)?;
        let right = [
            f[1] * u[2] - f[2] * u[1],
            f[2] * u[0] - f[0] * u[2],
            f[0] * u[1] - f[1] * u[0],
        ];
        let len = dot(right, right).sqrt();
        if len <= 1e-12 {
            return Err(SpatialError::Basis);
        }
        Ok(ListenerBasis {
            position: self.position.map(f64::from),
            right: right.map(|v| v / len),
        })
    }
}
impl SpatialSettings {
    pub fn validate(self) -> Result<(), SpatialError> {
        position(self.position)?;
        if !engine_core::audio::valid_distance_range(self.min_distance, self.max_distance) {
            return Err(SpatialError::Distance);
        }
        Ok(())
    }
    pub(crate) fn gains(self, listener: ListenerBasis) -> [f64; 2] {
        let p = self.position.map(f64::from);
        let delta = std::array::from_fn(|i| p[i] - listener.position[i]);
        let distance = dot(delta, delta).sqrt();
        let min = f64::from(self.min_distance);
        let max = f64::from(self.max_distance);
        let gain = if distance <= min {
            1.
        } else if distance >= max {
            0.
        } else {
            match self.rolloff {
                DistanceRolloff::Linear => (max - distance) / (max - min),
                DistanceRolloff::InverseSquare => {
                    let floor = (min / max).powi(2);
                    ((min / distance).powi(2) - floor) / (1. - floor)
                }
            }
        };
        let pan = if distance <= 1e-12 {
            0.
        } else {
            (dot(delta, listener.right) / distance).clamp(-1., 1.)
        };
        [
            ((1. - pan) * 0.5).sqrt() * gain,
            ((1. + pan) * 0.5).sqrt() * gain,
        ]
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioMixStats {
    pub settings: AudioMixSettings,
    pub listener: AudioListener,
    pub music_duck_gain: f32,
}
impl Default for AudioMixStats {
    fn default() -> Self {
        Self {
            settings: Default::default(),
            listener: Default::default(),
            music_duck_gain: 1.,
        }
    }
}
pub(crate) struct MixState {
    pub settings: AudioMixSettings,
    pub listener: AudioListener,
    pub basis: ListenerBasis,
    gain: f64,
    target: f64,
    step: f64,
    remaining: u64,
    retarget: bool,
}
impl Default for MixState {
    fn default() -> Self {
        Self {
            settings: Default::default(),
            listener: Default::default(),
            basis: ListenerBasis {
                position: [0.; 3],
                right: [1., 0., 0.],
            },
            gain: 1.,
            target: 1.,
            step: 0.,
            remaining: 0,
            retarget: false,
        }
    }
}
impl MixState {
    pub fn configure(&mut self, settings: AudioMixSettings) {
        self.retarget |= self.settings.ducking != settings.ducking;
        self.settings = settings;
    }
    pub fn stats(&self) -> AudioMixStats {
        AudioMixStats {
            settings: self.settings,
            listener: self.listener,
            music_duck_gain: self.gain as f32,
        }
    }
    pub fn target(&mut self, voice: bool) {
        let d = self.settings.ducking;
        let target = if voice && d.enabled {
            f64::from(d.music_gain)
        } else {
            1.
        };
        if target != self.target || self.retarget {
            self.retarget = false;
            let duration = if target < self.gain {
                d.attack
            } else {
                d.release
            };
            self.remaining = super::voices::frames(duration);
            self.target = target;
            if self.remaining == 0 {
                self.gain = target;
                self.step = 0.;
            } else {
                self.step = (target - self.gain) / self.remaining as f64;
            }
        }
    }
    pub fn gain(&self) -> f64 {
        self.gain
    }
    pub fn advance(&mut self, count: u64) {
        let n = count.min(self.remaining);
        self.gain += self.step * n as f64;
        self.remaining -= n;
        if self.remaining == 0 {
            self.gain = self.target;
        }
    }
}
