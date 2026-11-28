//! Complete single-data-chunk PCM/float RIFF validation before iterator decoding.
pub(super) fn frames(bytes: &[u8]) -> Result<usize, &'static str> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("expected PCM/float RIFF WAV or single-stream Ogg Vorbis");
    }
    if u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize + 8 != bytes.len() {
        return Err("WAV RIFF length mismatch/truncated input");
    }
    let mut pos = 12usize;
    let mut align = None;
    let mut data = None;
    while pos < bytes.len() {
        let header = bytes
            .get(pos..pos + 8)
            .ok_or("truncated WAV chunk header")?;
        let n = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
        let end = pos
            .checked_add(8)
            .and_then(|p| p.checked_add(n))
            .ok_or("WAV chunk overflow")?;
        let chunk = bytes.get(pos + 8..end).ok_or("truncated WAV chunk")?;
        match &header[..4] {
            b"fmt " => {
                if align.is_some() || n < 16 {
                    return Err("invalid/duplicate WAV format");
                }
                let format = u16::from_le_bytes(chunk[..2].try_into().unwrap());
                if ![1, 3, 0xfffe].contains(&format) {
                    return Err("WAV cook/runtime supports PCM and float formats");
                }
                let a = u16::from_le_bytes(chunk[12..14].try_into().unwrap()) as usize;
                if a == 0 {
                    return Err("zero WAV frame size");
                }
                align = Some(a);
            }
            b"data" if data.is_some() => return Err("multiple WAV data chunks unsupported"),
            b"data" => data = Some(n),
            _ => {}
        }
        pos = end.checked_add(n & 1).ok_or("WAV padding overflow")?;
        if pos > bytes.len() {
            return Err("WAV chunk padding missing");
        }
    }
    let align = align.ok_or("WAV format missing")?;
    let data = data.ok_or("WAV data missing")?;
    if data == 0 || !data.is_multiple_of(align) {
        return Err("WAV data empty/incomplete frame");
    }
    Ok(data / align)
}
