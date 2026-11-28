//! Deterministic bounded Ogg Vorbis producer; no filesystem or output-device access.
use crate::{AudioClip, MAX_AUDIO_INPUT};
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use vorbis_rs::{VorbisBitrateManagementStrategy, VorbisEncoderBuilder};

pub const AUDIO_COOK_VERSION: &str = "ube-audio-1/vorbis_rs-0.5.6/aotuv-0.1.6/lewton-0.10.2/ogg-1";
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AudioCookOptions {
    /// None preserves validated Ogg verbatim; WAV uses quality 0.4.
    /// Some explicitly requests encoding/re-encoding at this quality.
    pub quality: Option<f32>,
}
impl AudioCookOptions {
    pub fn validate(self) -> Result<(), String> {
        if self
            .quality
            .is_some_and(|q| !q.is_finite() || !(-0.1..=1.).contains(&q))
        {
            return Err("audio quality must be finite and between -0.1 and 1".into());
        }
        Ok(())
    }
}
struct Output {
    bytes: Vec<u8>,
    limit: usize,
}
impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.limit.saturating_sub(self.bytes.len()) {
            return Err(io::Error::other("encoded Ogg exceeds output limit"));
        }
        self.bytes
            .try_reserve_exact(bytes.len())
            .map_err(io::Error::other)?;
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
pub fn cook_audio(
    bytes: &[u8],
    options: AudioCookOptions,
    decoded_limit: usize,
    output_limit: usize,
) -> Result<Vec<u8>, String> {
    options.validate()?;
    if output_limit == 0 || output_limit > MAX_AUDIO_INPUT {
        return Err("audio output limit must be 1..=64 MiB".into());
    }
    let ogg = bytes.starts_with(b"OggS");
    if !ogg && !(bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WAVE")) {
        return Err("audio cook requires WAV or Ogg Vorbis".into());
    }
    let clip = AudioClip::decode_bytes_limited(bytes, "captured-audio", decoded_limit)
        .map_err(|e| e.to_string())?;
    if ogg && options.quality.is_none() {
        if bytes.len() > output_limit {
            return Err("encoded Ogg exceeds output limit".into());
        }
        return Ok(bytes.to_vec());
    }
    let channels = clip.channels();
    let rate = clip.sample_rate();
    if !(1..=2).contains(&channels) || !(8000..=192000).contains(&rate) {
        return Err("Ogg cooker supports mono/stereo at 8000..=192000 Hz".into());
    }
    let mut builder = VorbisEncoderBuilder::new_with_serial(
        rate.try_into().unwrap(),
        (channels as u8).try_into().unwrap(),
        Output {
            bytes: Vec::new(),
            limit: output_limit,
        },
        0x55424531,
    );
    builder.bitrate_management_strategy(VorbisBitrateManagementStrategy::QualityVbr {
        target_quality: options.quality.unwrap_or(0.4),
    });
    let mut encoder = builder.build().map_err(|e| e.to_string())?;
    let mut source = clip.buffer.clone();
    loop {
        let mut block = vec![Vec::with_capacity(2048); channels as usize];
        for _ in 0..2048 {
            let Some(first) = source.next() else { break };
            block[0].push(first);
            if channels == 2 {
                block[1].push(source.next().ok_or("incomplete PCM frame")?);
            }
        }
        if block[0].is_empty() {
            break;
        }
        encoder
            .encode_audio_block(&block)
            .map_err(|e| e.to_string())?;
    }
    let bytes = encoder.finish().map_err(|e| e.to_string())?.bytes;
    let decoded = AudioClip::decode_bytes_limited(&bytes, "cooked-audio", decoded_limit)
        .map_err(|e| e.to_string())?;
    if decoded.frames() != clip.frames()
        || decoded.channels() != channels
        || decoded.sample_rate() != rate
    {
        return Err("Ogg output changed frame/channel/rate semantics".into());
    }
    Ok(bytes)
}

#[cfg(test)]
#[path = "cook_tests.rs"]
mod tests;
