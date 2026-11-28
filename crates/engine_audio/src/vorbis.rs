//! Single-stream Ogg validation and fallible pure-Rust Vorbis packet decoding.
use crate::{AudioClip, AudioError};
use lewton::{inside_ogg::OggStreamReader, samples::InterleavedSamples};
use std::{io::Cursor, path::Path};

const CRC: [u32; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut r = (i as u32) << 24;
        let mut n = 0;
        while n < 8 {
            r = if r & 0x80000000 != 0 {
                (r << 1) ^ 0x04c11db7
            } else {
                r << 1
            };
            n += 1;
        }
        table[i] = r;
        i += 1;
    }
    table
};
fn err(path: &Path, details: impl ToString) -> AudioError {
    AudioError::Vorbis {
        path: path.to_path_buf(),
        details: details.to_string(),
    }
}
/// Enforce complete CRC-checked pages, one serial, continuous sequence and final EOS.
/// Return final granule/frame count. Packet parsing/codec validation follows in lewton.
fn envelope(bytes: &[u8]) -> Result<u64, &'static str> {
    let mut pos = 0usize;
    let mut serial = None;
    let mut sequence = 0u32;
    let mut continued = false;
    let mut eos = false;
    let mut last_granule = 0u64;
    let mut packet_bytes = 0usize;
    while pos < bytes.len() {
        let h = bytes.get(pos..pos + 27).ok_or("truncated Ogg header")?;
        if &h[..4] != b"OggS" || h[4] != 0 || h[5] & !7 != 0 || eos {
            return Err("invalid/chained Ogg page");
        }
        let flags = h[5];
        let id = u32::from_le_bytes(h[14..18].try_into().unwrap());
        if u32::from_le_bytes(h[18..22].try_into().unwrap()) != sequence {
            return Err("Ogg sequence gap");
        }
        if let Some(prior) = serial {
            if prior != id || flags & 2 != 0 {
                return Err("multiplexed/chained Ogg unsupported");
            }
        } else {
            if flags & 2 == 0 {
                return Err("Ogg BOS missing");
            }
            serial = Some(id);
        }
        if (flags & 1 != 0) != continued {
            return Err("Ogg continuation mismatch");
        }
        let n = h[26] as usize;
        if n == 0 {
            return Err("empty Ogg page unsupported");
        }
        let laces = bytes
            .get(pos + 27..pos + 27 + n)
            .ok_or("truncated Ogg lacing")?;
        let body: usize = laces.iter().map(|&v| v as usize).sum();
        let end = pos + 27 + n + body;
        let page = bytes.get(pos..end).ok_or("truncated Ogg body")?;
        let mut crc = 0u32;
        for (i, &b) in page.iter().enumerate() {
            let b = if (22..26).contains(&i) { 0 } else { b };
            crc = (crc << 8) ^ CRC[((crc >> 24) as u8 ^ b) as usize];
        }
        if crc != u32::from_le_bytes(h[22..26].try_into().unwrap()) {
            return Err("Ogg checksum mismatch");
        }
        for &lace in laces {
            packet_bytes += lace as usize;
            if packet_bytes > 1024 * 1024 {
                return Err("Ogg packet exceeds 1 MiB");
            }
            if lace != 255 {
                packet_bytes = 0;
            }
        }
        continued = laces[n - 1] == 255;
        let granule = u64::from_le_bytes(h[6..14].try_into().unwrap());
        if granule != u64::MAX {
            if granule < last_granule {
                return Err("Ogg granule goes backwards");
            }
            last_granule = granule;
        }
        eos = flags & 4 != 0;
        if eos && (continued || granule == u64::MAX || granule == 0 || end != bytes.len()) {
            return Err("invalid Ogg EOS");
        }
        sequence = sequence.checked_add(1).ok_or("too many Ogg pages")?;
        pos = end;
    }
    if !eos {
        return Err("Ogg EOS missing");
    }
    Ok(last_granule)
}

pub(super) fn decode(bytes: &[u8], path: &Path, limit: usize) -> Result<AudioClip, AudioError> {
    let frames = envelope(bytes).map_err(|e| err(path, e))?;
    let mut decoder = OggStreamReader::new(Cursor::new(bytes)).map_err(|e| err(path, e))?;
    let channels = decoder.ident_hdr.audio_channels as usize;
    let rate = decoder.ident_hdr.audio_sample_rate;
    // Retained PCM limit is checked before reserving or decoding audio packets.
    let overhead = size_of::<AudioClip>() + 2 * size_of::<usize>();
    let samples64 = frames
        .checked_mul(channels as u64)
        .ok_or_else(|| err(path, "sample count overflow"))?;
    if samples64 > limit.saturating_sub(overhead) as u64 / 4 {
        return Err(AudioError::TooLarge {
            path: path.to_path_buf(),
            limit,
        });
    }
    let count = usize::try_from(samples64).map_err(|e| err(path, e))?;
    let mut samples = Vec::new();
    samples.try_reserve_exact(count).map_err(|e| err(path, e))?;
    let mut trimmed_final = false;
    while let Some(packet) = decoder
        .read_dec_packet_generic::<InterleavedSamples<f32>>()
        .map_err(|e| err(path, e))?
    {
        if trimmed_final
            || packet.channel_count != channels
            || !packet.samples.len().is_multiple_of(channels)
        {
            return Err(err(path, "invalid Ogg packet channel/frame sequence"));
        }
        let remaining = count - samples.len();
        let take = packet.samples.len().min(remaining);
        if packet.samples.len() > remaining {
            // lewton cannot trim EOS when all audio packets occupy one page: its
            // running granule remains None until that page ends. Apply the checked
            // final granule here, only on the final packet/page, then require EOF.
            if decoder.get_last_absgp() != Some(frames) {
                return Err(err(path, "Ogg decoded frames exceed final granule"));
            }
            trimmed_final = true;
        }
        if packet.samples.iter().any(|v| !v.is_finite()) {
            return Err(AudioError::InvalidSamples(path.to_path_buf()));
        }
        samples.extend_from_slice(&packet.samples[..take]);
    }
    if samples.len() != count {
        return Err(err(path, "Ogg decoded frames do not match final granule"));
    }
    let channels =
        rodio::ChannelCount::new(channels as u16).ok_or_else(|| err(path, "zero channels"))?;
    let rate = rodio::SampleRate::new(rate).ok_or_else(|| err(path, "zero sample rate"))?;
    // Reuse the same fully-accounted buffer construction as the WAV path.
    AudioClip::from_pcm(samples, channels, rate, path, limit)
}
