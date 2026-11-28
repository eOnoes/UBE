use super::*;
use crate::AudioError;
fn wave(channels: u16, rate: u32, frames: usize, float: bool) -> Vec<u8> {
    let size = if float { 4 } else { 2 };
    let len = frames * channels as usize * size;
    let mut b = b"RIFF".to_vec();
    b.extend_from_slice(&(36 + len as u32).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    b.extend_from_slice(&(if float { 3u16 } else { 1 }).to_le_bytes());
    b.extend_from_slice(&channels.to_le_bytes());
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * channels as u32 * size as u32).to_le_bytes());
    b.extend_from_slice(&(channels * size as u16).to_le_bytes());
    b.extend_from_slice(&(size as u16 * 8).to_le_bytes());
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(len as u32).to_le_bytes());
    for f in 0..frames {
        for ch in 0..channels {
            let value = 0.55
                * (std::f32::consts::TAU * (440. + 220. * ch as f32) * f as f32 / rate as f32)
                    .sin();
            if float {
                b.extend_from_slice(&value.to_le_bytes());
            } else {
                b.extend_from_slice(&((value * 32767.) as i16).to_le_bytes());
            }
        }
    }
    b
}
fn decode(b: &[u8]) -> AudioClip {
    AudioClip::decode_bytes_limited(b, "fixture", 256 * 1024 * 1024).unwrap()
}
fn encode(b: &[u8]) -> Vec<u8> {
    cook_audio(
        b,
        AudioCookOptions::default(),
        256 * 1024 * 1024,
        MAX_AUDIO_INPUT,
    )
    .unwrap()
}
fn pages(b: &[u8]) -> Vec<usize> {
    let mut p = 0;
    let mut v = Vec::new();
    while p < b.len() {
        v.push(p);
        let n = b[p + 26] as usize;
        p += 27
            + n
            + b[p + 27..p + 27 + n]
                .iter()
                .map(|&x| x as usize)
                .sum::<usize>();
    }
    v
}
// Independent bitwise checksum regeneration allows attacks past the CRC guard.
fn checksum(b: &mut [u8], start: usize) {
    let n = b[start + 26] as usize;
    let end = start
        + 27
        + n
        + b[start + 27..start + 27 + n]
            .iter()
            .map(|&x| x as usize)
            .sum::<usize>();
    b[start + 22..start + 26].fill(0);
    let mut r = 0u32;
    for &x in &b[start..end] {
        r ^= (x as u32) << 24;
        for _ in 0..8 {
            r = if r & 0x80000000 != 0 {
                (r << 1) ^ 0x04c11db7
            } else {
                r << 1
            };
        }
    }
    b[start + 22..start + 26].copy_from_slice(&r.to_le_bytes());
}
#[test]
fn deterministic_roundtrip_preserves_channels_rates_frames_and_signal() {
    for (channels, rate, frames, float) in [
        (1, 8000, 17, false),
        (1, 44100, 5292, false),
        (2, 48000, 96001, false),
        (2, 44100, 22050, true),
    ] {
        let input = wave(channels, rate, frames, float);
        let original = decode(&input);
        let output = encode(&input);
        assert_eq!(output, encode(&input));
        let clip = decode(&output);
        assert_eq!(
            (clip.channels(), clip.sample_rate(), clip.frames()),
            (channels, rate, frames)
        );
        assert_eq!(
            clip.buffer.clone().collect::<Vec<_>>(),
            clip.buffer.clone().collect::<Vec<_>>()
        );
        if frames > 10000 {
            let signal: f64 = original.buffer.clone().map(|v| (v * v) as f64).sum();
            let error: f64 = original
                .buffer
                .clone()
                .zip(clip.buffer.clone())
                .map(|(a, b)| ((a - b) * (a - b)) as f64)
                .sum();
            let snr = 10. * (signal / error).log10();
            assert!(snr > 25., "SNR {snr}");
        }
    }
    let original = include_bytes!("../../../assets/audio/footstep.wav");
    assert_eq!(
        decode(&encode(original)).frames(),
        decode(original).frames()
    );
}
#[test]
fn ogg_passthrough_is_lossless_and_quality_requires_explicit_transcode() {
    let input = wave(2, 48000, 32000, false);
    let ogg = encode(&input);
    assert_eq!(encode(&ogg), ogg);
    let different = cook_audio(
        &ogg,
        AudioCookOptions { quality: Some(0.8) },
        256 * 1024 * 1024,
        MAX_AUDIO_INPUT,
    )
    .unwrap();
    assert_ne!(different, ogg);
    assert_eq!(decode(&different).frames(), 32000);
    for q in [f32::NAN, f32::INFINITY, -0.11, 1.01] {
        assert!(
            cook_audio(
                &input,
                AudioCookOptions { quality: Some(q) },
                1 << 24,
                MAX_AUDIO_INPUT
            )
            .is_err()
        );
    }
}
#[test]
fn encoded_decoded_and_configuration_bounds_are_enforced() {
    let input = wave(1, 44100, 5292, false);
    let ogg = encode(&input);
    let clip = decode(&ogg);
    let exact = clip.retained_bytes();
    assert!(matches!(
        AudioClip::decode_bytes_limited(&ogg, "limited", exact - 1),
        Err(AudioError::TooLarge { .. })
    ));
    assert_eq!(
        AudioClip::decode_bytes_limited(&ogg, "limited", exact)
            .unwrap()
            .retained_bytes(),
        exact
    );
    assert!(
        cook_audio(
            &input,
            AudioCookOptions::default(),
            exact - 1,
            MAX_AUDIO_INPUT
        )
        .is_err()
    );
    assert!(cook_audio(&input, AudioCookOptions::default(), exact, ogg.len() - 1).is_err());
    assert_eq!(
        cook_audio(&input, AudioCookOptions::default(), exact, ogg.len()).unwrap(),
        ogg
    );
    for limit in [0, MAX_AUDIO_INPUT + 1] {
        assert!(cook_audio(&input, AudioCookOptions::default(), exact, limit).is_err());
    }
    assert!(serde_json::from_str::<AudioCookOptions>(r#"{"unknown":1}"#).is_err());
    for input in [wave(3, 44100, 512, false), wave(1, 4000, 512, false)] {
        assert!(
            cook_audio(
                &input,
                AudioCookOptions::default(),
                1 << 24,
                MAX_AUDIO_INPUT
            )
            .is_err()
        );
    }
}
#[test]
fn truncated_and_crc_valid_malformed_ogg_never_become_partial_clips() {
    let ogg = encode(&wave(2, 48000, 96001, false));
    let positions = pages(&ogg);
    assert!(positions.len() >= 3);
    for n in [0, 1, 26, ogg.len() - 1, positions[positions.len() - 1]] {
        assert!(AudioClip::decode_bytes_limited(&ogg[..n], "truncated", 1 << 24).is_err());
    }
    let mut variants = Vec::new();
    let last = *positions.last().unwrap();
    let mut b = ogg.clone();
    b[last + 5] &= !4;
    checksum(&mut b, last);
    variants.push(b);
    let mut b = ogg.clone();
    b[last + 18] ^= 1;
    checksum(&mut b, last);
    variants.push(b);
    let mut b = ogg.clone();
    b[last + 14] ^= 1;
    checksum(&mut b, last);
    variants.push(b);
    let mut b = ogg.clone();
    b[last + 5] |= 1;
    checksum(&mut b, last);
    variants.push(b);
    let mut b = ogg.clone();
    b[last + 6..last + 14].copy_from_slice(&u64::MAX.to_le_bytes());
    checksum(&mut b, last);
    variants.push(b);
    let mut b = ogg.clone();
    b[last + 6..last + 14].copy_from_slice(&192000u64.to_le_bytes());
    checksum(&mut b, last);
    variants.push(b);
    let mut b = ogg.clone();
    b[last + 6..last + 14].copy_from_slice(&(u64::MAX - 1).to_le_bytes());
    checksum(&mut b, last);
    variants.push(b);
    let mut b = ogg.clone();
    b[28] ^= 1;
    checksum(&mut b, 0);
    variants.push(b);
    let mut b = ogg.clone();
    let header = positions[1];
    let packet = header + 27 + b[header + 26] as usize;
    b[packet] ^= 0x80;
    checksum(&mut b, header);
    variants.push(b);
    let mut b = ogg.clone();
    b[last + 22] ^= 1;
    variants.push(b);
    let mut b = ogg.clone();
    b.extend_from_slice(&ogg);
    variants.push(b);
    for (i, b) in variants.iter().enumerate() {
        assert!(
            AudioClip::decode_bytes_limited(b, "malformed", 1 << 24).is_err(),
            "variant {i}"
        );
    }
}
#[test]
fn wav_container_and_nonfinite_samples_reject_before_publication() {
    let input = wave(1, 44100, 512, true);
    let mut cases = Vec::new();
    let mut b = input.clone();
    b.pop();
    cases.push(b);
    let mut b = input.clone();
    b[4..8].copy_from_slice(&0u32.to_le_bytes());
    cases.push(b);
    let mut b = input.clone();
    b[44..48].copy_from_slice(&f32::NAN.to_le_bytes());
    cases.push(b);
    let mut b = input.clone();
    b[44..48].copy_from_slice(&f32::INFINITY.to_le_bytes());
    cases.push(b);
    let mut b = input.clone();
    b[32..34].copy_from_slice(&3u16.to_le_bytes());
    cases.push(b);
    cases.push(wave(1, 44100, 0, false));
    cases.push(b"not audio".to_vec());
    for b in cases {
        assert!(cook_audio(&b, AudioCookOptions::default(), 1 << 24, MAX_AUDIO_INPUT).is_err());
    }
}
