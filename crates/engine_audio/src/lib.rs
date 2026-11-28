//! Engine-owned audio clip loading and output playback.

use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;
mod clip_source;
mod mixing;
pub use mixing::{
    AudioBus, AudioListener, AudioMixError, AudioMixSettings, AudioMixStats, DistanceRolloff,
    DuckingSettings, SpatialError, SpatialSettings,
};
#[cfg(feature = "audio-cook")]
pub mod cook;
mod device;
mod voices;
pub use voices::{
    OfflineVoiceMixer, SoundId, SoundPolicy, StreamLimits, StreamLimitsError, VoiceEnd, VoiceError,
    VoiceHandle, VoiceLimits, VoiceLimitsError, VoiceSettings, VoiceStats,
};
mod playback;
pub use device::{
    AudioDeviceState, AudioDeviceStats, AudioOutput, AudioOutputPolicy, AudioOutputSettings,
    AudioOutputSettingsError,
};
pub mod streaming;
mod vorbis;
mod wav;
pub const MAX_AUDIO_INPUT: usize = 64 * 1024 * 1024;
pub use playback::{AudioPlaybackStats, PlaybackTicket};

use clip_source::ClipSource;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Source};
use thiserror::Error;

/// A fully decoded, reusable in-memory audio clip.
#[derive(Clone, Debug)]
pub struct AudioClip {
    buffer: ClipSource,
    duration: Duration,
    frames: usize,
    sample_bytes: usize,
}

impl AudioClip {
    /// Loads and validates one audio file without opening an output device.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, AudioError> {
        Self::load_limited(path, 256 * 1024 * 1024)
    }
    /// Bound retained decoded PCM before each allocation; decoder working buffers are separate.
    pub fn load_limited(path: impl AsRef<Path>, limit: usize) -> Result<Self, AudioError> {
        let path = path.as_ref();
        let file = File::open(path).map_err(|source| AudioError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        let mut bytes = Vec::new();
        file.take(MAX_AUDIO_INPUT as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|source| AudioError::Read {
                path: path.to_path_buf(),
                source,
            })?;
        Self::decode_bytes_limited(&bytes, path, limit)
    }

    /// Decode captured bytes without filesystem access or opening an output device.
    pub fn decode_bytes_limited(
        bytes: &[u8],
        path: impl AsRef<Path>,
        limit: usize,
    ) -> Result<Self, AudioError> {
        let path = path.as_ref();
        if bytes.len() > MAX_AUDIO_INPUT {
            return Err(AudioError::TooLarge {
                path: path.to_path_buf(),
                limit: MAX_AUDIO_INPUT,
            });
        }
        if bytes.starts_with(b"OggS") {
            return vorbis::decode(bytes, path, limit);
        }
        let expected_frames = wav::frames(bytes).map_err(|details| AudioError::Container {
            path: path.to_path_buf(),
            details: details.into(),
        })?;
        let decoder =
            Decoder::try_from(std::io::Cursor::new(bytes.to_vec())).map_err(|source| {
                AudioError::Decode {
                    path: path.to_path_buf(),
                    source,
                }
            })?;
        let channels = decoder.channels();
        let sample_rate = decoder.sample_rate();
        let clip = Self::from_samples(decoder, channels, sample_rate, path, limit)?;
        if clip.frames() != expected_frames {
            return Err(AudioError::Container {
                path: path.to_path_buf(),
                details: "WAV decoder frame count differs from data chunk".into(),
            });
        }
        Ok(clip)
    }

    fn from_samples(
        samples: impl IntoIterator<Item = f32>,
        channels: rodio::ChannelCount,
        sample_rate: rodio::SampleRate,
        path: &Path,
        limit: usize,
    ) -> Result<Self, AudioError> {
        let overhead = size_of::<Self>() + 2 * size_of::<usize>();
        let max_samples = limit.saturating_sub(overhead) / size_of::<rodio::Sample>();
        let max_samples = max_samples.min((u64::MAX / 1_000_000_000) as usize);
        let input = samples;
        let mut samples = Vec::new();
        for sample in input {
            if samples.len() == max_samples {
                return Err(AudioError::TooLarge {
                    path: path.to_path_buf(),
                    limit,
                });
            }
            if !sample.is_finite() {
                return Err(AudioError::InvalidSamples(path.to_path_buf()));
            }
            if samples.len() == samples.capacity() {
                let extra = (max_samples - samples.len()).min(16384);
                samples
                    .try_reserve_exact(extra)
                    .map_err(|source| AudioError::Allocation {
                        path: path.to_path_buf(),
                        details: source.to_string(),
                    })?;
            }
            samples.push(sample);
        }
        Self::from_pcm(samples, channels, sample_rate, path, limit)
    }

    fn from_pcm(
        samples: Vec<f32>,
        channels: rodio::ChannelCount,
        sample_rate: rodio::SampleRate,
        path: &Path,
        limit: usize,
    ) -> Result<Self, AudioError> {
        if samples.len() > limit.saturating_sub(size_of::<Self>() + 2 * size_of::<usize>()) / 4 {
            return Err(AudioError::TooLarge {
                path: path.to_path_buf(),
                limit,
            });
        }
        if samples.is_empty() {
            return Err(AudioError::Empty(path.to_path_buf()));
        }
        if !samples.len().is_multiple_of(channels.get() as usize)
            || samples.iter().any(|sample| !sample.is_finite())
        {
            return Err(AudioError::InvalidSamples(path.to_path_buf()));
        }
        let frames = samples.len() / channels.get() as usize;
        let duration = Duration::from_secs_f64(frames as f64 / sample_rate.get() as f64);
        let sample_bytes = samples.len() * size_of::<rodio::Sample>();
        Ok(Self {
            sample_bytes,
            buffer: ClipSource::new(channels, sample_rate, samples),
            duration,
            frames,
        })
    }

    pub fn retained_bytes(&self) -> usize {
        self.sample_bytes + size_of::<Self>() + 2 * size_of::<usize>()
    }
    pub fn sample_count(&self) -> usize {
        self.sample_bytes / size_of::<rodio::Sample>()
    }
    pub fn duration(&self) -> Duration {
        self.duration
    }

    pub fn channels(&self) -> u16 {
        self.buffer.channels().get()
    }
    pub fn sample_rate(&self) -> u32 {
        self.buffer.sample_rate().get()
    }

    pub fn frames(&self) -> usize {
        self.frames
    }
}

/// Output-stream properties exposed without leaking the audio backend.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct AudioOutputInfo {
    pub channels: u16,
    pub sample_rate: u32,
}

/// Owns the operating-system output stream and its mixer of active voices.
pub struct AudioSystem {
    default_route: Option<Option<rodio::cpal::DeviceId>>,
    output: MixerDeviceSink,
    progress: std::sync::Arc<playback::OutputProgress>,
}

impl AudioSystem {
    /// Opens the default output device, falling back to another available output if necessary.
    pub fn new() -> Result<Self, AudioError> {
        let mut output = DeviceSinkBuilder::open_default_sink()
            .map_err(|error| AudioError::Output(error.to_string()))?;
        output.log_on_drop(false);
        Ok(Self {
            default_route: device::default_device_id().ok(),
            output,
            progress: Default::default(),
        })
    }

    fn open_observed(
        progress: std::sync::Arc<playback::OutputProgress>,
        failed: std::sync::Arc<std::sync::atomic::AtomicBool>,
        wake: std::sync::Arc<device::Wake>,
    ) -> Result<Self, AudioError> {
        use rodio::cpal::traits::{DeviceTrait, HostTrait};
        let route = device::default_device_id().ok();
        fn attempt(
            builder: DeviceSinkBuilder,
            wake: std::sync::Arc<device::Wake>,
        ) -> Result<(MixerDeviceSink, std::sync::Arc<device::AttemptSignal>), rodio::DeviceSinkError>
        {
            let signal = std::sync::Arc::new(device::AttemptSignal::new(wake));
            let callback = signal.clone();
            let output = builder
                .with_error_callback(move |_| callback.fail())
                .open_stream()?;
            Ok((output, signal))
        }
        fn try_device(
            d: rodio::Device,
            wake: std::sync::Arc<device::Wake>,
        ) -> Result<(MixerDeviceSink, std::sync::Arc<device::AttemptSignal>), rodio::DeviceSinkError>
        {
            let original = match DeviceSinkBuilder::from_device(d.clone())
                .and_then(|builder| attempt(builder, wake.clone()))
            {
                Ok(output) => return Ok(output),
                Err(error) => error,
            };
            // Keep supported-format fallback, but give every stream its own fault
            // signal; a rejected candidate cannot poison the selected stream.
            for config in rodio::stream::supported_output_configs(&d)?.take(64) {
                let builder = DeviceSinkBuilder::default()
                    .with_device(d.clone())
                    .with_supported_config(&config);
                if let Ok(output) = attempt(builder, wake.clone()) {
                    return Ok(output);
                }
            }
            Err(original)
        }
        let host = rodio::cpal::default_host();
        let result = match host.default_output_device() {
            Some(d) => try_device(d, wake.clone()),
            None => Err(rodio::DeviceSinkError::NoDevice),
        };
        let (mut output, signal) = match result {
            Ok(output) => output,
            Err(original) => {
                let mut fallback = None;
                if let Ok(devices) = host.output_devices() {
                    for d in devices.take(32).filter(|d| {
                        d.description()
                            .map(|v| v.driver().is_some_and(|s| s != "null"))
                            .unwrap_or(false)
                    }) {
                        if let Ok(output) = try_device(d, wake.clone()) {
                            fallback = Some(output);
                            break;
                        }
                    }
                }
                fallback.ok_or_else(|| AudioError::Output(original.to_string()))?
            }
        };
        signal.activate(failed);
        output.log_on_drop(false);
        Ok(Self {
            output,
            progress,
            default_route: route,
        })
    }

    pub fn output_info(&self) -> AudioOutputInfo {
        AudioOutputInfo {
            channels: self.output.config().channel_count().get(),
            sample_rate: self.output.config().sample_rate().get(),
        }
    }

    /// Queues one independent playback of a previously validated clip.
    pub fn play(&self, clip: &AudioClip) {
        let _ = self.play_tracked(clip);
    }
    pub fn play_tracked(&self, clip: &AudioClip) -> PlaybackTicket {
        let (source, ticket) = playback::tracked(clip.buffer.clone(), self.progress.clone());
        self.output.mixer().add(source);
        ticket
    }
    pub fn playback_stats(&self) -> AudioPlaybackStats {
        self.progress.snapshot()
    }
}

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("invalid audio output settings: {0}")]
    OutputSettings(String),
    #[error("required audio output unavailable: {0}")]
    RequiredOutput(String),
    #[error("audio clip {path} exceeds decoded retention limit {limit} bytes")]
    TooLarge { path: PathBuf, limit: usize },
    #[error("could not allocate decoded audio for {path}: {details}")]
    Allocation { path: PathBuf, details: String },
    #[error("failed to open an audio output device: {0}")]
    Output(String),
    #[error("failed to read audio clip {path}: {source}")]
    Read {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("failed to decode audio clip {path}: {source}")]
    Decode {
        path: PathBuf,
        #[source]
        source: rodio::decoder::DecoderError,
    },
    #[error("invalid audio container {path}: {details}")]
    Container { path: PathBuf, details: String },
    #[error("invalid Ogg Vorbis clip {path}: {details}")]
    Vorbis { path: PathBuf, details: String },
    #[error("audio clip {0} contains no samples")]
    Empty(PathBuf),
    #[error("audio clip {0} contains incomplete frames or non-finite samples")]
    InvalidSamples(PathBuf),
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn asset_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/audio/footstep.wav")
    }

    #[test]
    fn wav_clip_decodes_and_can_be_replayed() {
        let clip = AudioClip::load(asset_path()).unwrap();
        assert!(clip.frames() > 1_000);
        assert!(clip.duration() > Duration::from_millis(50));
        let first = clip.buffer.clone().take(8).collect::<Vec<_>>();
        let second = clip.buffer.clone().take(8).collect::<Vec<_>>();
        assert_eq!(first, second);
        assert!(first.iter().any(|sample| sample.abs() > 0.0));
    }

    #[test]
    fn decoded_pcm_retention_is_bounded_before_buffer_construction() {
        let clip = AudioClip::load(asset_path()).unwrap();
        assert!(clip.retained_bytes() > clip.sample_count() * size_of::<rodio::Sample>());
        for limit in [1, 1024, clip.retained_bytes() - 1] {
            assert!(matches!(
                AudioClip::load_limited(asset_path(), limit),
                Err(AudioError::TooLarge { .. })
            ));
        }
        let exact = AudioClip::load_limited(asset_path(), clip.retained_bytes()).unwrap();
        assert_eq!(exact.frames(), clip.frames());
        assert_eq!(exact.retained_bytes(), clip.retained_bytes());
    }
    #[test]
    fn missing_clip_has_path_context() {
        let path = asset_path().with_file_name("does-not-exist.wav");
        let error = AudioClip::load(&path).unwrap_err();
        assert!(error.to_string().contains("does-not-exist.wav"));
    }

    #[test]
    fn invalid_clip_has_path_context() {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../artifacts/test-audio");
        fs::create_dir_all(&directory).unwrap();
        let path = directory.join(format!("invalid-{}.wav", std::process::id()));
        fs::write(&path, b"not a wave file").unwrap();

        let error = AudioClip::load(&path).unwrap_err();
        assert!(matches!(error, AudioError::Container { .. }));
        assert!(error.to_string().contains("invalid-"));
        fs::remove_file(path).unwrap();
    }
}

#[cfg(all(test, target_os = "windows"))]
mod test_alloc;
