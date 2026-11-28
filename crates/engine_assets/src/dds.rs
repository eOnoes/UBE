//! Deliberately bounded DDS/DX10 subset: one 2D image, RGBA8 or unsigned BC4/5/7.
#[cfg(test)]
#[path = "dds_tests.rs"]
mod tests;
use crate::{TextureColorSpace, TextureData};
use serde::Serialize;

pub const DDS_INPUT_LIMIT: usize = 256 * 1024 * 1024;
const HEADER: usize = 148;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DdsFormat {
    Rgba8,
    Bc4,
    Bc5,
    Bc7,
}
impl DdsFormat {
    pub fn level_bytes(self, width: u32, height: u32) -> Option<usize> {
        let (extent, bytes) = match self {
            Self::Rgba8 => (1, 4),
            Self::Bc4 => (4, 8),
            _ => (4, 16),
        };
        (width.div_ceil(extent) as usize)
            .checked_mul(height.div_ceil(extent) as usize)?
            .checked_mul(bytes)
    }
    #[cfg(feature = "texture-cook")]
    fn dxgi(self, space: TextureColorSpace) -> Result<u32, String> {
        match (self, space) {
            (Self::Rgba8, TextureColorSpace::Linear) => Ok(28),
            (Self::Rgba8, TextureColorSpace::Srgb) => Ok(29),
            (Self::Bc4, TextureColorSpace::Linear) => Ok(80),
            (Self::Bc5, TextureColorSpace::Linear) => Ok(83),
            (Self::Bc7, TextureColorSpace::Linear) => Ok(98),
            (Self::Bc7, TextureColorSpace::Srgb) => Ok(99),
            _ => Err("BC4/BC5 require linear data; use BC7 for sRGB color".into()),
        }
    }
}
#[derive(Debug)]
pub struct DdsTexture<'a> {
    pub width: u32,
    pub height: u32,
    pub format: DdsFormat,
    pub color_space: TextureColorSpace,
    pub levels: Vec<&'a [u8]>,
    opaque: bool,
}
impl<'a> DdsTexture<'a> {
    pub fn parse(bytes: &'a [u8], limit: usize) -> Result<Self, String> {
        if bytes.len() < HEADER || bytes.len() > limit.min(DDS_INPUT_LIMIT) {
            return Err("DDS header/input length exceeds limits or is truncated".into());
        }
        let word = |offset| u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
        if &bytes[..4] != b"DDS "
            || word(4) != 124
            || word(76) != 32
            || word(80) & 4 == 0
            || &bytes[84..88] != b"DX10"
        {
            return Err("DDS requires a standard 124-byte header and DX10 pixel format".into());
        }
        if word(24) > 1
            || word(8) & 0x800000 != 0
            || word(112) != 0
            || word(132) != 3
            || word(136) != 0
            || word(140) != 1
        {
            return Err("DDS supports one 2D image; arrays/cubes/volumes are unsupported".into());
        }
        let alpha = word(144);
        if !matches!(alpha, 0 | 1 | 3 | 4) {
            return Err("unsupported DDS alpha mode; straight/opaque/custom only".into());
        }
        let width = word(16);
        let height = word(12);
        if width == 0
            || height == 0
            || width > 16_384
            || height > 16_384
            || TextureData::generated_pixel_bytes(width, height).is_none_or(|n| n > limit)
        {
            return Err("DDS dimensions or fallback pixel storage exceed limit".into());
        }
        let (format, color_space) = match word(128) {
            28 => (DdsFormat::Rgba8, TextureColorSpace::Linear),
            29 => (DdsFormat::Rgba8, TextureColorSpace::Srgb),
            80 => (DdsFormat::Bc4, TextureColorSpace::Linear),
            83 => (DdsFormat::Bc5, TextureColorSpace::Linear),
            98 => (DdsFormat::Bc7, TextureColorSpace::Linear),
            99 => (DdsFormat::Bc7, TextureColorSpace::Srgb),
            _ => {
                return Err(
                    "unsupported DDS DXGI format; require RGBA8, BC4/5 UNORM or BC7".into(),
                );
            }
        };
        let count = word(28).max(1);
        let full = width.max(height).ilog2() + 1;
        if count != 1 && count != full {
            return Err("DDS requires a base-only or complete mip chain".into());
        }
        let (mut w, mut h, mut offset) = (width, height, HEADER);
        let mut levels = Vec::with_capacity(count as usize);
        for _ in 0..count {
            let n = format.level_bytes(w, h).ok_or("DDS level size overflow")?;
            let end = offset
                .checked_add(n)
                .filter(|end| *end <= bytes.len())
                .ok_or("DDS mip payload truncated/overflowed")?;
            let data = &bytes[offset..end];
            if format == DdsFormat::Bc7 && data.as_chunks::<16>().0.iter().any(|b| b[0] == 0) {
                return Err("invalid BC7 block mode".into());
            }
            levels.push(data);
            offset = end;
            w = (w / 2).max(1);
            h = (h / 2).max(1);
        }
        if offset != bytes.len() {
            return Err("DDS has unexpected trailing payload".into());
        }
        Ok(Self {
            width,
            height,
            format,
            color_space,
            levels,
            opaque: alpha == 3,
        })
    }
    /// CPU fallback. BC4 is replicated RGB; BC5 is RG/0/1 (normal Z is a material policy).
    pub fn to_rgba8(&self, limit: usize) -> Result<TextureData, String> {
        // Public fields may have been changed since parse; validate all lengths again.
        if self.width == 0
            || self.height == 0
            || self.width > 16_384
            || self.height > 16_384
            || TextureData::generated_pixel_bytes(self.width, self.height).is_none_or(|n| n > limit)
        {
            return Err("DDS fallback pixel storage exceeds limit".into());
        }
        let full = self.width.max(self.height).ilog2() as usize + 1;
        if self.levels.len() != 1 && self.levels.len() != full {
            return Err("invalid DDS mip count".into());
        }
        let (mut w, mut h) = (self.width, self.height);
        for data in &self.levels {
            if Some(data.len()) != self.format.level_bytes(w, h) {
                return Err("invalid DDS level length".into());
            }
            if self.format == DdsFormat::Bc7 && data.as_chunks::<16>().0.iter().any(|b| b[0] == 0) {
                return Err("invalid BC7 block mode".into());
            }
            w = (w / 2).max(1);
            h = (h / 2).max(1);
        }
        let keep_blocks = self.format != DdsFormat::Rgba8
            && self.levels.len() == full
            && self.width.is_multiple_of(4)
            && self.height.is_multiple_of(4)
            && !(self.opaque && self.format == DdsFormat::Bc7);
        let block_bytes = if keep_blocks {
            self.levels.iter().map(|l| l.len()).sum::<usize>()
        } else {
            0
        };
        if TextureData::generated_pixel_bytes(self.width, self.height)
            .and_then(|n| n.checked_add(block_bytes))
            .is_none_or(|n| n > limit)
        {
            return Err("DDS fallback and retained blocks exceed limit".into());
        }
        let mut image = TextureData {
            compressed: None,
            width: self.width,
            height: self.height,
            rgba8: self.decode_level(0, self.width, self.height),
            mips: Vec::new(),
        }
        .generate_mips(limit)?;
        let (mut w, mut h) = (self.width, self.height);
        for i in 1..self.levels.len() {
            w = (w / 2).max(1);
            h = (h / 2).max(1);
            let data = self.decode_level(i, w, h);
            if self.color_space == TextureColorSpace::Srgb {
                image.mips[i - 1].srgb = data;
            } else {
                image.mips[i - 1].linear = data;
            }
        }
        if keep_blocks {
            image.compressed = Some(crate::CompressedTexture {
                format: self.format,
                color_space: self.color_space,
                width: self.width,
                height: self.height,
                levels: self.levels.iter().map(|data| data.to_vec()).collect(),
            });
        }
        Ok(image)
    }
    fn decode_level(&self, index: usize, w: u32, h: u32) -> Vec<u8> {
        let source = self.levels[index];
        let mut out = if self.format == DdsFormat::Rgba8 {
            source.to_vec()
        } else {
            vec![0; w as usize * h as usize * 4]
        };
        if self.format != DdsFormat::Rgba8 {
            let block_size = if self.format == DdsFormat::Bc4 { 8 } else { 16 };
            for by in 0..h.div_ceil(4) {
                for bx in 0..w.div_ceil(4) {
                    let n = (by * w.div_ceil(4) + bx) as usize * block_size;
                    let block = &source[n..n + block_size];
                    let mut rgba = [0u8; 64];
                    match self.format {
                        DdsFormat::Bc7 => bcdec_rs::bc7(block, &mut rgba, 16),
                        DdsFormat::Bc4 => {
                            let mut r = [0u8; 16];
                            bcdec_rs::bc4(block, &mut r, 4, false);
                            for p in 0..16 {
                                rgba[p * 4..p * 4 + 4].copy_from_slice(&[r[p], r[p], r[p], 255]);
                            }
                        }
                        DdsFormat::Bc5 => {
                            let mut rg = [0u8; 32];
                            bcdec_rs::bc5(block, &mut rg, 8, false);
                            for p in 0..16 {
                                rgba[p * 4..p * 4 + 4].copy_from_slice(&[
                                    rg[p * 2],
                                    rg[p * 2 + 1],
                                    0,
                                    255,
                                ]);
                            }
                        }
                        _ => unreachable!(),
                    }
                    for y in 0..4 {
                        for x in 0..4 {
                            let dx = bx * 4 + x;
                            let dy = by * 4 + y;
                            if dx < w && dy < h {
                                let i = (dy * w + dx) as usize * 4;
                                let p = (y * 4 + x) as usize * 4;
                                out[i..i + 4].copy_from_slice(&rgba[p..p + 4]);
                            }
                        }
                    }
                }
            }
        }
        if self.opaque {
            for p in out.as_chunks_mut::<4>().0 {
                p[3] = 255;
            }
        }
        out
    }
}

/// Cook is optional: runtime-only builds use only the safe Rust decoder.
#[cfg(feature = "texture-cook")]
pub fn encode_dds(
    image: &TextureData,
    format: DdsFormat,
    space: TextureColorSpace,
    limit: usize,
) -> Result<Vec<u8>, String> {
    image.validate()?;
    if image.width > 16_384 || image.height > 16_384 || image.pixel_storage_bytes() > limit {
        return Err("DDS cook pixel storage exceeds limit".into());
    }
    let dxgi = format.dxgi(space)?;
    let count = 1 + image.mips.len();
    let mut total = HEADER;
    for i in 0..count {
        let l = image.level(i, space).unwrap();
        total = total
            .checked_add(
                format
                    .level_bytes(l.width, l.height)
                    .ok_or("DDS cook level overflow")?,
            )
            .filter(|n| *n <= limit.min(DDS_INPUT_LIMIT))
            .ok_or("DDS cook output exceeds limit")?;
    }
    let mut out = vec![0u8; HEADER];
    let mut word =
        |offset: usize, value: u32| out[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    word(4, 124);
    word(
        8,
        0x1007
            | if count > 1 { 0x20000 } else { 0 }
            | if format == DdsFormat::Rgba8 {
                8
            } else {
                0x80000
            },
    );
    word(12, image.height);
    word(16, image.width);
    word(
        20,
        if format == DdsFormat::Rgba8 {
            image.width * 4
        } else {
            format.level_bytes(image.width, image.height).unwrap() as u32
        },
    );
    word(28, count as u32);
    word(76, 32);
    word(80, 4);
    word(108, 0x1000 | if count > 1 { 0x400008 } else { 0 });
    word(128, dxgi);
    word(132, 3);
    word(140, 1);
    word(
        144,
        if matches!(format, DdsFormat::Bc4 | DdsFormat::Bc5) {
            4
        } else {
            1
        },
    );
    out[..4].copy_from_slice(b"DDS ");
    out[84..88].copy_from_slice(b"DX10");
    out.reserve_exact(total - HEADER);
    for i in 0..count {
        let level = image.level(i, space).unwrap();
        if format == DdsFormat::Rgba8 {
            out.extend_from_slice(level.rgba8);
            continue;
        }
        let w = level.width.next_multiple_of(4);
        let h = level.height.next_multiple_of(4);
        let components = match format {
            DdsFormat::Bc4 => 1,
            DdsFormat::Bc5 => 2,
            _ => 4,
        };
        let size = (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(components))
            .filter(|n| *n <= limit)
            .ok_or("DDS encoder scratch exceeds limit")?;
        // Intel kernels require whole blocks; clamp edges explicitly, including tiny mips.
        let mut padded = vec![0; size];
        for y in 0..h {
            for x in 0..w {
                let from =
                    (y.min(level.height - 1) * level.width + x.min(level.width - 1)) as usize * 4;
                let to = (y * w + x) as usize * components;
                padded[to..to + components].copy_from_slice(&level.rgba8[from..from + components]);
            }
        }
        let encoded = match format {
            DdsFormat::Bc4 => intel_tex_2::bc4::compress_blocks(&intel_tex_2::RSurface {
                data: &padded,
                width: w,
                height: h,
                stride: w,
            }),
            DdsFormat::Bc5 => intel_tex_2::bc5::compress_blocks(&intel_tex_2::RgSurface {
                data: &padded,
                width: w,
                height: h,
                stride: w * 2,
            }),
            DdsFormat::Bc7 => intel_tex_2::bc7::compress_blocks(
                &intel_tex_2::bc7::alpha_basic_settings(),
                &intel_tex_2::RgbaSurface {
                    data: &padded,
                    width: w,
                    height: h,
                    stride: w * 4,
                },
            ),
            _ => unreachable!(),
        };
        if Some(encoded.len()) != format.level_bytes(level.width, level.height) {
            return Err("DDS encoder returned wrong byte count".into());
        }
        out.extend_from_slice(&encoded);
    }
    Ok(out)
}

/// Blocking cook helper; callers must use a worker outside the render thread.
#[cfg(feature = "texture-cook")]
pub fn cook_dds(
    root: &crate::AssetRoot,
    path: &str,
    format: DdsFormat,
    space: TextureColorSpace,
    limit: usize,
) -> Result<Vec<u8>, String> {
    let bytes = root
        .read_limited(path, limit.min(crate::image_decode::MAX_IMAGE_INPUT) as u64)
        .map_err(|e| e.to_string())?;
    let image = crate::image_decode::rgba8(&bytes, None, limit, false)?;
    encode_dds(&image, format, space, limit)
}
