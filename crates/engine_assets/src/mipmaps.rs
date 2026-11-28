//! Worker-side area filtering. CPU color-space aliases share base and both lower chains.
use crate::{TextureColorSpace, TextureData};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct TextureMip {
    pub width: u32,
    pub height: u32,
    pub srgb: Vec<u8>,
    pub linear: Vec<u8>,
}
pub struct TextureLevel<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba8: &'a [u8],
}
impl TextureData {
    pub fn level(&self, index: usize, space: TextureColorSpace) -> Option<TextureLevel<'_>> {
        if index == 0 {
            return Some(TextureLevel {
                width: self.width,
                height: self.height,
                rgba8: &self.rgba8,
            });
        }
        let m = self.mips.get(index - 1)?;
        Some(TextureLevel {
            width: m.width,
            height: m.height,
            rgba8: if space == TextureColorSpace::Srgb {
                &m.srgb
            } else {
                &m.linear
            },
        })
    }
    pub fn upload_bytes(&self) -> usize {
        self.rgba8.len() + self.mips.iter().map(|m| m.srgb.len()).sum::<usize>()
    }
    pub fn pixel_storage_bytes(&self) -> usize {
        self.rgba8.len()
            + self
                .mips
                .iter()
                .map(|m| m.srgb.len() + m.linear.len())
                .sum::<usize>()
    }
    pub fn stored_pixel_and_block_bytes(&self) -> usize {
        self.pixel_storage_bytes() + self.compressed.as_ref().map_or(0, |c| c.bytes())
    }
    pub fn retained_bytes(&self) -> usize {
        size_of::<Self>()
            + self.compressed.as_ref().map_or(0, |c| c.heap_bytes())
            + self.rgba8.capacity()
            + self.mips.capacity() * size_of::<TextureMip>()
            + self
                .mips
                .iter()
                .map(|m| m.srgb.capacity() + m.linear.capacity())
                .sum::<usize>()
    }
    /// Both lower chains plus one shared base; excludes metadata, decoder scratch and capacity.
    pub fn generated_pixel_bytes(width: u32, height: u32) -> Option<usize> {
        if width == 0 || height == 0 {
            return None;
        }
        let mut w = width;
        let mut h = height;
        let mut bytes = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
        while w > 1 || h > 1 {
            w = (w / 2).max(1);
            h = (h / 2).max(1);
            bytes = bytes.checked_add((w as usize).checked_mul(h as usize)?.checked_mul(8)?)?;
        }
        Some(bytes)
    }
    pub fn validate(&self) -> Result<(), String> {
        fn valid(w: u32, h: u32, n: usize) -> bool {
            w > 0
                && h > 0
                && (w as usize)
                    .checked_mul(h as usize)
                    .and_then(|n| n.checked_mul(4))
                    == Some(n)
        }
        if !valid(self.width, self.height, self.rgba8.len()) {
            return Err("invalid RGBA8 base image".into());
        }
        let (mut w, mut h) = (self.width, self.height);
        for m in &self.mips {
            if w == 1 && h == 1 {
                return Err("mip chain extends beyond 1x1".into());
            }
            w = (w / 2).max(1);
            h = (h / 2).max(1);
            if m.width != w
                || m.height != h
                || !valid(w, h, m.srgb.len())
                || !valid(w, h, m.linear.len())
            {
                return Err("invalid mip dimensions or RGBA8 length".into());
            }
        }
        if !self.mips.is_empty() && (w != 1 || h != 1) {
            return Err("incomplete mip chain".into());
        }
        if let Some(c) = &self.compressed
            && (c.width() != self.width
                || c.height() != self.height
                || c.level_count() != self.mips.len() + 1)
        {
            return Err("compressed representation conflicts with fallback layout".into());
        }
        Ok(())
    }
    /// Replace lower levels with deterministic full chains. Call on a loader/cook worker.
    pub fn generate_mips(mut self, limit: usize) -> Result<Self, String> {
        if Self::generated_pixel_bytes(self.width, self.height).is_none_or(|n| n > limit) {
            return Err("base and mip pixel storage exceed limit".into());
        }
        self.compressed = None;
        self.mips.clear();
        self.validate()?;
        let lut: [f32; 256] = std::array::from_fn(|i| {
            let s = i as f32 / 255.;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        });
        let (mut w, mut h) = (self.width, self.height);
        while w > 1 || h > 1 {
            let next_w = (w / 2).max(1);
            let next_h = (h / 2).max(1);
            let previous = self.mips.last();
            let srgb = reduce(
                previous.map_or(&self.rgba8, |m| &m.srgb),
                w,
                h,
                next_w,
                next_h,
                Some(&lut),
            );
            let linear = reduce(
                previous.map_or(&self.rgba8, |m| &m.linear),
                w,
                h,
                next_w,
                next_h,
                None,
            );
            self.mips.push(TextureMip {
                width: next_w,
                height: next_h,
                srgb,
                linear,
            });
            w = next_w;
            h = next_h;
        }
        Ok(self)
    }
}
fn reduce(source: &[u8], w: u32, h: u32, nw: u32, nh: u32, lut: Option<&[f32; 256]>) -> Vec<u8> {
    let mut out = vec![0; nw as usize * nh as usize * 4];
    for y in 0..nh {
        let top = y as f64 * h as f64 / nh as f64;
        let bottom = (y + 1) as f64 * h as f64 / nh as f64;
        for x in 0..nw {
            let left = x as f64 * w as f64 / nw as f64;
            let right = (x + 1) as f64 * w as f64 / nw as f64;
            let mut color = [0f64; 3];
            let mut alpha = 0.;
            for sy in top.floor() as u32..(bottom.ceil() as u32).min(h) {
                let wy = (bottom.min((sy + 1) as f64) - top.max(sy as f64)).max(0.);
                for sx in left.floor() as u32..(right.ceil() as u32).min(w) {
                    let weight = wy * (right.min((sx + 1) as f64) - left.max(sx as f64)).max(0.);
                    let p = &source[(sy as usize * w as usize + sx as usize) * 4..][..4];
                    let a = p[3] as f64 / 255. * weight;
                    alpha += a;
                    for c in 0..3 {
                        color[c] +=
                            lut.map_or(p[c] as f64 / 255., |l| l[p[c] as usize] as f64) * weight;
                    }
                }
            }
            let i = (y as usize * nw as usize + x as usize) * 4;
            for c in 0..3 {
                let linear = (color[c] / ((right - left) * (bottom - top))).clamp(0., 1.);
                let value = if lut.is_some() {
                    if linear <= 0.0031308 {
                        linear * 12.92
                    } else {
                        1.055 * linear.powf(1. / 2.4) - 0.055
                    }
                } else {
                    linear
                };
                out[i + c] = (value * 255.).round().clamp(0., 255.) as u8;
            }
            out[i + 3] = (alpha / ((right - left) * (bottom - top)) * 255.)
                .round()
                .clamp(0., 255.) as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn data(w: u32, h: u32, rgba8: Vec<u8>) -> TextureData {
        TextureData {
            compressed: None,
            width: w,
            height: h,
            rgba8,
            mips: Vec::new(),
        }
    }
    #[test]
    fn linear_light_and_linear_data_have_different_correct_mips() {
        let t = data(2, 1, vec![0, 0, 0, 255, 255, 255, 255, 255])
            .generate_mips(16)
            .unwrap();
        assert_eq!(t.mips[0].srgb, [188, 188, 188, 255]);
        assert_eq!(t.mips[0].linear, [128, 128, 128, 255]);
        assert_eq!((t.upload_bytes(), t.pixel_storage_bytes()), (12, 16));
        assert!(t.validate().is_ok());
    }
    #[test]
    fn odd_and_narrow_chains_cover_the_whole_source() {
        let t = data(3, 1, vec![0, 0, 0, 255, 0, 0, 0, 255, 255, 255, 255, 255])
            .generate_mips(20)
            .unwrap();
        assert_eq!(t.mips[0].linear, [85, 85, 85, 255]);
        let t = data(1, 5, vec![255; 20]).generate_mips(44).unwrap();
        assert_eq!(
            t.mips
                .iter()
                .map(|m| (m.width, m.height))
                .collect::<Vec<_>>(),
            [(1, 2), (1, 1)]
        );
        assert!(t.mips.iter().all(|m| m.linear.iter().all(|b| *b == 255)));
    }
    #[test]
    fn color_alpha_channels_and_storage_limits_are_independent() {
        let t = data(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 0])
            .generate_mips(16)
            .unwrap();
        assert_eq!(t.mips[0].srgb, [188, 0, 188, 128]);
        assert_eq!(t.mips[0].linear, [128, 0, 128, 128]);
        assert!(
            data(2, 1, vec![0; 8])
                .generate_mips(15)
                .unwrap_err()
                .contains("limit")
        );
        assert!(TextureData::generated_pixel_bytes(u32::MAX, u32::MAX).is_none());
    }
    #[test]
    fn malformed_custom_mips_reject_and_raw_procedural_images_remain_usable() {
        let mut t = data(4, 2, vec![255; 32]);
        assert!(t.validate().is_ok());
        assert_eq!(t.upload_bytes(), 32);
        t = t.generate_mips(56).unwrap();
        assert!(t.validate().is_ok());
        t.mips[0].linear.pop();
        assert!(t.validate().is_err());
        t.mips.clear();
        t.mips.push(TextureMip {
            width: 1,
            height: 1,
            srgb: vec![0; 4],
            linear: vec![0; 4],
        });
        assert!(t.validate().is_err());
    }
}

#[cfg(test)]
mod opaque_tests {
    use super::*;
    #[test]
    fn zero_alpha_does_not_destroy_opaque_or_emissive_color_mips() {
        let t = TextureData {
            compressed: None,
            width: 2,
            height: 1,
            rgba8: vec![0, 255, 0, 0, 0, 255, 0, 0],
            mips: Vec::new(),
        }
        .generate_mips(16)
        .unwrap();
        assert_eq!(t.mips[0].srgb, [0, 255, 0, 0]);
        assert_eq!(t.mips[0].linear, [0, 255, 0, 0]);
    }
}
