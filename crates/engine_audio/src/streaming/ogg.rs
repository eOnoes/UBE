//! Validate bounded page/packet snapshots before codec-owned allocations.
use super::{AudioStreamInfo, Input, PACKET_LIMIT, PAGE_LIMIT, StreamError, format};
use lewton::{
    audio::{PreviousWindowRight, read_audio_packet_generic},
    header::{IdentHeader, SetupHeader, read_header_ident, read_header_setup},
    samples::InterleavedSamples,
};
use std::io::{Read, Seek, SeekFrom};
pub(super) const CRC: [u32; 256] = {
    let mut a = [0; 256];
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
        a[i] = r;
        i += 1;
    }
    a
};
struct Packet<'a> {
    data: &'a [u8],
    eos: bool,
    granule: u64,
}
struct Pages {
    input: Input,
    len: u64,
    position: u64,
    page: Vec<u8>,
    packet: Vec<u8>,
    lace: usize,
    body: usize,
    serial: Option<u32>,
    sequence: u32,
    continued: bool,
    eos: bool,
    granule: u64,
    last_granule: u64,
}
pub(super) fn inspect(input: Input, len: u64) -> Result<(Input, AudioStreamInfo), StreamError> {
    let mut pages = Pages::new(input, len)?;
    let raw = pages
        .next()?
        .ok_or_else(|| format("Vorbis identification missing"))?;
    if raw.data.len() != 30
        || !raw.data.starts_with(b"\x01vorbis")
        || !(1..=8).contains(&raw.data[11])
    {
        return Err(format("Vorbis identification unsupported"));
    }
    let ident = read_header_ident(raw.data).map_err(format)?;
    if !(1..=384000).contains(&ident.audio_sample_rate) {
        return Err(format("Vorbis sample rate unsupported"));
    }
    comment(
        pages
            .next()?
            .ok_or_else(|| format("Vorbis comments missing"))?
            .data,
    )?;
    let setup = pages
        .next()?
        .ok_or_else(|| format("Vorbis setup missing"))?;
    setup_resources(setup.data)?;
    let _validated = read_header_setup(
        setup.data,
        ident.audio_channels,
        (ident.blocksize_0, ident.blocksize_1),
    )
    .map_err(format)?;
    let mut total = None;
    while let Some(packet) = pages.next()? {
        if packet.eos {
            total = Some(packet.granule);
        }
    }
    let total = total.ok_or_else(|| format("Vorbis audio EOS missing"))?;
    Ok((
        pages.input,
        AudioStreamInfo {
            channels: u16::from(ident.audio_channels),
            sample_rate: ident.audio_sample_rate,
            total_frames: Some(total),
        },
    ))
}
impl Pages {
    fn new(mut input: Input, len: u64) -> Result<Self, StreamError> {
        input.seek(SeekFrom::Start(0))?;
        let mut page = Vec::new();
        page.try_reserve_exact(PAGE_LIMIT).map_err(format)?;
        let mut packet = Vec::new();
        packet.try_reserve_exact(PACKET_LIMIT).map_err(format)?;
        Ok(Self {
            input,
            len,
            position: 0,
            page,
            packet,
            lace: 0,
            body: 0,
            serial: None,
            sequence: 0,
            continued: false,
            eos: false,
            granule: 0,
            last_granule: 0,
        })
    }
    fn load(&mut self) -> Result<bool, StreamError> {
        if self.position == self.len {
            if !self.eos {
                return Err(format("Ogg EOS missing"));
            }
            return Ok(false);
        }
        if self.eos || self.len - self.position < 27 {
            return Err(format("truncated/chained Ogg header"));
        }
        let mut header = [0; 27];
        self.input.read_exact(&mut header)?;
        if &header[..4] != b"OggS" || header[4] != 0 || header[5] & !7 != 0 || header[26] == 0 {
            return Err(format("invalid Ogg page header"));
        }
        let flags = header[5];
        let serial = u32::from_le_bytes(header[14..18].try_into().map_err(format)?);
        if u32::from_le_bytes(header[18..22].try_into().map_err(format)?) != self.sequence {
            return Err(format("Ogg sequence gap"));
        }
        if let Some(old) = self.serial {
            if old != serial || flags & 2 != 0 {
                return Err(format("Ogg serial/chaining changed"));
            }
        } else {
            if flags & 2 == 0 {
                return Err(format("Ogg BOS missing"));
            }
            self.serial = Some(serial);
        }
        if (flags & 1 != 0) != self.continued {
            return Err(format("Ogg continuation mismatch"));
        }
        let n = usize::from(header[26]);
        self.page.clear();
        self.page.extend(header);
        self.page.resize(27 + n, 0);
        self.input.read_exact(&mut self.page[27..])?;
        let body: usize = self.page[27..].iter().map(|v| usize::from(*v)).sum();
        let size = 27 + n + body;
        if size > PAGE_LIMIT || self.position + size as u64 > self.len {
            return Err(format("truncated/oversized Ogg page"));
        }
        self.page.resize(size, 0);
        self.input.read_exact(&mut self.page[27 + n..])?;
        let mut crc = 0u32;
        for (i, &value) in self.page.iter().enumerate() {
            let v = if (22..26).contains(&i) { 0 } else { value };
            crc = (crc << 8) ^ CRC[((crc >> 24) as u8 ^ v) as usize];
        }
        if crc != u32::from_le_bytes(header[22..26].try_into().map_err(format)?) {
            return Err(format("Ogg checksum mismatch"));
        }
        self.granule = u64::from_le_bytes(header[6..14].try_into().map_err(format)?);
        if self.granule != u64::MAX {
            if self.granule < self.last_granule {
                return Err(format("Ogg granule regressed"));
            }
            self.last_granule = self.granule;
        }
        self.continued = self.page[27 + n - 1] == 255;
        self.eos = flags & 4 != 0;
        self.position += size as u64;
        if self.eos
            && (self.continued
                || self.granule == 0
                || self.granule == u64::MAX
                || self.position != self.len)
        {
            return Err(format("invalid Ogg EOS"));
        }
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or(StreamError::Limit("Ogg sequence overflow"))?;
        self.lace = 0;
        self.body = 27 + n;
        Ok(true)
    }
    fn next(&mut self) -> Result<Option<Packet<'_>>, StreamError> {
        self.packet.clear();
        loop {
            if (self.page.is_empty() || self.lace == usize::from(self.page[26])) && !self.load()? {
                if !self.packet.is_empty() {
                    return Err(format("unfinished Ogg packet"));
                }
                return Ok(None);
            }
            let n = usize::from(self.page[27 + self.lace]);
            if self.packet.len() + n > PACKET_LIMIT {
                return Err(StreamError::Limit("Ogg packet exceeds1MiB"));
            }
            self.packet
                .extend_from_slice(&self.page[self.body..self.body + n]);
            self.body += n;
            self.lace += 1;
            if n < 255 {
                return Ok(Some(Packet {
                    data: &self.packet,
                    eos: self.eos && self.lace == usize::from(self.page[26]),
                    granule: self.granule,
                }));
            }
        }
    }
}

// Comment lengths are checked without allocating vendor/comment vectors.
fn comment(data: &[u8]) -> Result<(), StreamError> {
    if !data.starts_with(b"\x03vorbis") {
        return Err(format("invalid Vorbis comment header"));
    }
    let mut cursor = 7;
    let read = |p: &mut usize| -> Result<usize, StreamError> {
        let b = data
            .get(*p..*p + 4)
            .ok_or_else(|| format("truncated Vorbis comment"))?;
        *p += 4;
        Ok(u32::from_le_bytes(b.try_into().map_err(format)?) as usize)
    };
    let vendor = read(&mut cursor)?;
    cursor = cursor
        .checked_add(vendor)
        .ok_or_else(|| format("comment overflow"))?;
    if cursor > data.len() {
        return Err(format("truncated vendor"));
    }
    let count = read(&mut cursor)?;
    if count > 4096 {
        return Err(StreamError::Limit("Vorbis comments"));
    }
    for _ in 0..count {
        let n = read(&mut cursor)?;
        cursor = cursor
            .checked_add(n)
            .ok_or_else(|| format("comment overflow"))?;
        if cursor > data.len() {
            return Err(format("truncated comment"));
        }
    }
    if data.get(cursor) != Some(&1) {
        return Err(format("Vorbis comment framing"));
    }
    Ok(())
}
struct Bits<'a> {
    data: &'a [u8],
    position: usize,
}
impl Bits<'_> {
    fn take(&mut self, n: usize) -> Result<u32, StreamError> {
        if n > 32 || self.position + n > self.data.len() * 8 {
            return Err(format("truncated Vorbis setup"));
        }
        let mut v = 0;
        for i in 0..n {
            v |= u32::from((self.data[(self.position + i) / 8] >> ((self.position + i) % 8)) & 1)
                << i;
        }
        self.position += n;
        Ok(v)
    }
    fn skip(&mut self, n: usize) -> Result<(), StreamError> {
        if n > self.data.len() * 8 - self.position {
            return Err(format("truncated Vorbis lookup"));
        }
        self.position += n;
        Ok(())
    }
}
fn lookup_values(entries: u32, dimensions: u32) -> u32 {
    let mut lo = 1u32;
    let mut hi = entries;
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        let mut power = 1u64;
        for _ in 0..dimensions {
            power = power.saturating_mul(u64::from(mid));
            if power > u64::from(entries) {
                break;
            }
        }
        if power <= u64::from(entries) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    lo
}
/// Guard codebook expansion before the codec reserves lengths, Huffman/VQ tables.
fn setup_resources(data: &[u8]) -> Result<(), StreamError> {
    if !data.starts_with(b"\x05vorbis") {
        return Err(format("invalid Vorbis setup"));
    }
    let mut b = Bits { data, position: 56 };
    let books = b.take(8)? + 1;
    let mut entries_sum = 0u64;
    let mut expanded = 0u64;
    for _ in 0..books {
        if b.take(24)? != 0x564342 {
            return Err(format("Vorbis codebook sync"));
        }
        let dim = b.take(16)?;
        let entries = b.take(24)?;
        if dim == 0 || dim > 64 || entries == 0 {
            return Err(StreamError::Limit("Vorbis codebook dimensions/entries"));
        }
        entries_sum += u64::from(entries);
        if entries_sum > 131072 {
            return Err(StreamError::Limit("Vorbis total codebook entries"));
        }
        if b.take(1)? == 0 {
            let sparse = b.take(1)? != 0;
            for _ in 0..entries {
                if !sparse || b.take(1)? != 0 {
                    b.take(5)?;
                }
            }
        } else {
            let mut length = b.take(5)? + 1;
            let mut current = 0;
            while current < entries {
                if length > 32 {
                    return Err(format("Vorbis ordered codeword length"));
                }
                let remain = entries - current;
                let bits = (u32::BITS - remain.leading_zeros()) as usize;
                let n = b.take(bits)?;
                if n > remain {
                    return Err(format("Vorbis ordered entries"));
                }
                current += n;
                length += 1;
            }
        }
        let kind = b.take(4)?;
        if kind > 2 {
            return Err(format("Vorbis lookup type"));
        }
        if kind != 0 {
            b.skip(64)?;
            let width = b.take(4)? + 1;
            b.take(1)?;
            expanded += u64::from(entries) * u64::from(dim);
            if expanded > 2 * 1024 * 1024 {
                return Err(StreamError::Limit("Vorbis expanded lookup scalars"));
            }
            let values = if kind == 1 {
                lookup_values(entries, dim)
            } else {
                entries * dim
            };
            b.skip(values as usize * width as usize)?;
        }
    }
    Ok(())
}

pub(super) struct Vorbis {
    pages: Pages,
    ident: IdentHeader,
    setup: SetupHeader,
    previous: PreviousWindowRight,
    packet: Vec<f32>,
    cursor: usize,
    decoded: u64,
    total: Option<u64>,
    pub peak_packet_bytes: usize,
}
impl Vorbis {
    pub fn new(input: Input, len: u64) -> Result<Self, StreamError> {
        let mut pages = Pages::new(input, len)?;
        let raw = pages
            .next()?
            .ok_or_else(|| format("Vorbis ident missing"))?;
        if raw.data.len() != 30
            || !raw.data.starts_with(b"\x01vorbis")
            || !(1..=8).contains(&raw.data[11])
            || !(1..=384000).contains(&u32::from_le_bytes(
                raw.data[12..16].try_into().map_err(format)?,
            ))
        {
            return Err(format("Vorbis channels/rate/header unsupported"));
        }
        let ident = read_header_ident(raw.data).map_err(format)?;
        comment(
            pages
                .next()?
                .ok_or_else(|| format("Vorbis comment missing"))?
                .data,
        )?;
        let raw = pages
            .next()?
            .ok_or_else(|| format("Vorbis setup missing"))?;
        setup_resources(raw.data)?;
        let setup = read_header_setup(
            raw.data,
            ident.audio_channels,
            (ident.blocksize_0, ident.blocksize_1),
        )
        .map_err(format)?;
        Ok(Self {
            pages,
            ident,
            setup,
            previous: PreviousWindowRight::new(),
            packet: Vec::new(),
            cursor: 0,
            decoded: 0,
            total: None,
            peak_packet_bytes: 0,
        })
    }
    pub fn info(&self) -> AudioStreamInfo {
        AudioStreamInfo {
            channels: u16::from(self.ident.audio_channels),
            sample_rate: self.ident.audio_sample_rate,
            total_frames: self.total,
        }
    }
    pub fn into_input(self) -> Input {
        self.pages.input
    }
    pub fn frame(&mut self) -> Result<Option<[f32; 2]>, StreamError> {
        let channels = usize::from(self.ident.audio_channels);
        loop {
            if self.cursor < self.packet.len() {
                let first = self.packet[self.cursor];
                let second = if channels == 1 {
                    first
                } else {
                    self.packet[self.cursor + 1]
                };
                self.cursor += channels;
                return Ok(Some([first, second]));
            }
            let Some(raw) = self.pages.next()? else {
                if self.total != Some(self.decoded) {
                    return Err(format("Vorbis final frame count mismatch"));
                }
                return Ok(None);
            };
            let decoded: InterleavedSamples<f32> =
                read_audio_packet_generic(&self.ident, &self.setup, raw.data, &mut self.previous)
                    .map_err(format)?;
            if decoded.channel_count != channels
                || !decoded.samples.len().is_multiple_of(channels)
                || decoded.samples.len() > 8192 * channels
                || decoded.samples.iter().any(|v| !v.is_finite())
            {
                return Err(format("invalid/oversized Vorbis decoded packet"));
            }
            self.peak_packet_bytes = self
                .peak_packet_bytes
                .max(decoded.samples.capacity() * size_of::<f32>());
            self.packet = decoded.samples;
            self.cursor = 0;
            if raw.eos {
                let remain = raw
                    .granule
                    .checked_sub(self.decoded)
                    .ok_or_else(|| format("Vorbis EOS before decoded frames"))?;
                if remain > (self.packet.len() / channels) as u64 {
                    return Err(format("Vorbis EOS beyond decoded frames"));
                }
                self.packet.truncate(remain as usize * channels);
                self.total = Some(raw.granule);
            }
            self.decoded += (self.packet.len() / channels) as u64;
        }
    }
}

#[cfg(test)]
mod tests;
