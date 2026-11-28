use super::{AudioStreamInfo, Input, StreamError, format};
use std::io::{Read, Seek, SeekFrom};

pub(super) struct Wave {
    pub input: Input,
    info: AudioStreamInfo,
    start: u64,
    align: usize,
    bits: u16,
    float: bool,
    position: u64,
}

fn u16le(bytes: &[u8]) -> u16 {
    u16::from_le_bytes([bytes[0], bytes[1]])
}
fn u32le(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}
impl Wave {
    pub fn new(mut input: Input, len: u64) -> Result<Self, StreamError> {
        let mut header = [0; 12];
        input.read_exact(&mut header)?;
        if &header[..4] != b"RIFF"
            || &header[8..] != b"WAVE"
            || u64::from(u32le(&header[4..8])) + 8 != len
        {
            return Err(format("WAV RIFF length/header mismatch"));
        }
        let mut cursor = 12;
        let mut spec = None;
        let mut data = None;
        while cursor < len {
            if len - cursor < 8 {
                return Err(format("truncated WAV chunk header"));
            }
            let mut chunk = [0; 8];
            input.read_exact(&mut chunk)?;
            let size = u64::from(u32le(&chunk[4..]));
            let start = cursor + 8;
            let end = start
                .checked_add(size)
                .ok_or_else(|| format("WAV chunk overflow"))?;
            if end > len || end + (size & 1) > len {
                return Err(format("truncated WAV chunk/padding"));
            }
            match &chunk[..4] {
                b"fmt " => {
                    if spec.is_some() || size < 16 {
                        return Err(format("duplicate/short WAV format"));
                    }
                    let mut fmt = [0; 40];
                    let take = (size as usize).min(fmt.len());
                    input.read_exact(&mut fmt[..take])?;
                    let mut kind = u16le(&fmt);
                    let channels = u16le(&fmt[2..]);
                    let rate = u32le(&fmt[4..]);
                    let bytes_per_second = u32le(&fmt[8..]);
                    let align = u16le(&fmt[12..]);
                    let bits = u16le(&fmt[14..]);
                    if kind == 0xfffe {
                        if size < 40
                            || u16le(&fmt[16..]) < 22
                            || u16le(&fmt[18..]) != bits
                            || fmt[28..40] != [0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]
                        {
                            return Err(format("unsupported extensible WAV format"));
                        }
                        kind = u32le(&fmt[24..])
                            .try_into()
                            .map_err(|_| format("unsupported WAV subtype"))?;
                    }
                    if !(1..=8).contains(&channels)
                        || !(1..=384000).contains(&rate)
                        || ![1, 3].contains(&kind)
                        || kind == 1 && ![8, 16, 24, 32].contains(&bits)
                        || kind == 3 && bits != 32
                        || u32::from(align) != u32::from(channels) * u32::from(bits) / 8
                        || rate.checked_mul(u32::from(align)) != Some(bytes_per_second)
                    {
                        return Err(format("unsupported/invalid WAV PCM format"));
                    }
                    spec = Some((channels, rate, usize::from(align), bits, kind == 3));
                }
                b"data" if data.replace((start, size)).is_some() => {
                    return Err(format("multiple WAV data chunks"));
                }
                _ => {}
            }
            cursor = end + (size & 1);
            input.seek(SeekFrom::Start(cursor))?;
        }
        let (channels, sample_rate, align, bits, float) =
            spec.ok_or_else(|| format("WAV format missing"))?;
        let (start, size) = data.ok_or_else(|| format("WAV data missing"))?;
        if size == 0 || !size.is_multiple_of(align as u64) {
            return Err(format("WAV data empty/incomplete frame"));
        }
        let total_frames = Some(size / align as u64);
        input.seek(SeekFrom::Start(start))?;
        Ok(Self {
            input,
            info: AudioStreamInfo {
                channels,
                sample_rate,
                total_frames,
            },
            start,
            align,
            bits,
            float,
            position: 0,
        })
    }
    pub fn info(&self) -> AudioStreamInfo {
        self.info
    }
    pub fn seek(&mut self, frame: u64) -> Result<u64, StreamError> {
        let frame = frame.min(self.info.total_frames.unwrap_or(0));
        let offset = self.start + frame * self.align as u64;
        self.input.seek(SeekFrom::Start(offset))?;
        self.position = frame;
        Ok(frame)
    }
    pub fn frame(&mut self) -> Result<Option<[f32; 2]>, StreamError> {
        if Some(self.position) == self.info.total_frames {
            return Ok(None);
        }
        let mut bytes = [0; 32];
        self.input.read_exact(&mut bytes[..self.align])?;
        let width = usize::from(self.bits / 8);
        let mut stereo = [0.; 2];
        for c in 0..usize::from(self.info.channels) {
            let b = &bytes[c * width..(c + 1) * width];
            let value = if self.float {
                f32::from_le_bytes(b.try_into().map_err(|_| format("float width"))?)
            } else {
                match self.bits {
                    8 => (f32::from(b[0]) - 128.) / 128.,
                    16 => f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.,
                    24 => {
                        let value = i32::from_le_bytes([
                            b[0],
                            b[1],
                            b[2],
                            if b[2] & 128 != 0 { 255 } else { 0 },
                        ]);
                        value as f32 / 8388608.
                    }
                    32 => {
                        i32::from_le_bytes(b.try_into().map_err(|_| format("PCM width"))?) as f32
                            / 2147483648.
                    }
                    _ => return Err(format("PCM width")),
                }
            };
            if !value.is_finite() {
                return Err(format("nonfinite streamed WAV sample"));
            }
            if c < 2 {
                stereo[c] = value;
            }
        }
        if self.info.channels == 1 {
            stereo[1] = stereo[0];
        }
        self.position += 1;
        Ok(Some(stereo))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn decoder(kind: u16, bits: u16, data: &[u8], extensible: bool) -> Wave {
        let align = 2 * bits / 8;
        let mut fmt = Vec::new();
        fmt.extend((if extensible { 0xfffeu16 } else { kind }).to_le_bytes());
        fmt.extend(2u16.to_le_bytes());
        fmt.extend(48000u32.to_le_bytes());
        fmt.extend((48000 * u32::from(align)).to_le_bytes());
        fmt.extend(align.to_le_bytes());
        fmt.extend(bits.to_le_bytes());
        if extensible {
            fmt.extend(22u16.to_le_bytes());
            fmt.extend(bits.to_le_bytes());
            fmt.extend(3u32.to_le_bytes());
            fmt.extend(u32::from(kind).to_le_bytes());
            fmt.extend([0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]);
        }
        let mut b = Vec::new();
        b.extend(b"RIFF");
        b.extend((20 + fmt.len() as u32 + data.len() as u32).to_le_bytes());
        b.extend(b"WAVEfmt ");
        b.extend((fmt.len() as u32).to_le_bytes());
        b.extend(fmt);
        b.extend(b"data");
        b.extend((data.len() as u32).to_le_bytes());
        b.extend(data);
        let len = b.len() as u64;
        let input: Input = std::io::BufReader::new(Box::new(std::io::Cursor::new(b)));
        Wave::new(input, len).unwrap()
    }
    #[test]
    fn supported_pcm_float_and_extensible_widths_have_independent_sample_values() {
        for (bits, raw, want) in [
            (8, vec![0, 255], [-1., 127. / 128.]),
            (16, vec![0, 128, 255, 127], [-1., 32767. / 32768.]),
            (
                24,
                vec![0, 0, 128, 255, 255, 127],
                [-1., 8388607. / 8388608.],
            ),
            (32, vec![0, 0, 0, 128, 255, 255, 255, 127], [-1., 1.]),
        ] {
            let mut d = decoder(1, bits, &raw, false);
            assert_eq!(d.frame().unwrap(), Some(want));
            assert!(d.frame().unwrap().is_none());
        }
        let bytes = [0.25f32.to_le_bytes(), (-0.5f32).to_le_bytes()].concat();
        assert_eq!(
            decoder(3, 32, &bytes, false).frame().unwrap(),
            Some([0.25, -0.5])
        );
        assert_eq!(
            decoder(1, 16, &[0, 32, 0, 192], true).frame().unwrap(),
            Some([0.25, -0.5])
        );
        assert!(
            decoder(
                3,
                32,
                &[f32::NAN.to_le_bytes(), 0f32.to_le_bytes()].concat(),
                false
            )
            .frame()
            .is_err()
        );
    }
}
