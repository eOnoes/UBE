use engine_assets::{DdsFormat, TextureColorSpace, TextureData};
use wgpu::{Device, Features, TextureFormat};
pub(crate) struct ImageLayout {
    pub format: TextureFormat,
    pub compressed: bool,
    pub bytes: usize,
}
pub(crate) fn layout(
    image: &TextureData,
    space: TextureColorSpace,
    device: &Device,
) -> ImageLayout {
    if device.features().contains(Features::TEXTURE_COMPRESSION_BC)
        && let Some(c) = &image.compressed
        && c.color_space() == space
        && c.level_count() == image.mips.len() + 1
    {
        let format = match c.format() {
            DdsFormat::Bc4 => TextureFormat::Bc4RUnorm,
            DdsFormat::Bc5 => TextureFormat::Bc5RgUnorm,
            DdsFormat::Bc7 if space == TextureColorSpace::Srgb => TextureFormat::Bc7RgbaUnormSrgb,
            DdsFormat::Bc7 => TextureFormat::Bc7RgbaUnorm,
            DdsFormat::Rgba8 => unreachable!("worker never retains uncompressed DDS blocks"),
        };
        return ImageLayout {
            format,
            compressed: true,
            bytes: c.bytes(),
        };
    }
    ImageLayout {
        format: if space == TextureColorSpace::Srgb {
            TextureFormat::Rgba8UnormSrgb
        } else {
            TextureFormat::Rgba8Unorm
        },
        compressed: false,
        bytes: image.upload_bytes(),
    }
}
pub(crate) fn level(
    image: &TextureData,
    space: TextureColorSpace,
    index: usize,
    compressed: bool,
) -> Option<(u32, u32, &[u8])> {
    if compressed {
        let c = image.compressed.as_ref()?;
        Some((
            (image.width >> index).max(1),
            (image.height >> index).max(1),
            c.level(index)?,
        ))
    } else {
        let l = image.level(index, space)?;
        Some((l.width, l.height, l.rgba8))
    }
}
