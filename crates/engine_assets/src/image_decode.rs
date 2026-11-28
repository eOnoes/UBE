//! One bounded PNG/JPEG path for standalone and model-owned images.
use crate::TextureData;
use image::{ColorType, ImageDecoder, ImageFormat, ImageReader};
use std::io::Cursor;

pub(crate) const MAX_IMAGE_INPUT: usize = 64 * 1024 * 1024;
pub(crate) const MAX_IMAGE_SIDE: u32 = 16_384;

pub(crate) fn rgba8(
    encoded: &[u8],
    hint: Option<ImageFormat>,
    limit: usize,
    only_8_bit: bool,
) -> Result<TextureData, String> {
    if encoded.len() > limit.min(MAX_IMAGE_INPUT) {
        return Err(format!(
            "encoded image input exceeds {} bytes",
            limit.min(MAX_IMAGE_INPUT)
        ));
    }
    let mut reader = ImageReader::new(Cursor::new(encoded));
    if let Some(format) = hint {
        reader.set_format(format);
    } else {
        reader = reader.with_guessed_format().map_err(|e| e.to_string())?;
    }
    if !matches!(reader.format(), Some(ImageFormat::Png | ImageFormat::Jpeg)) {
        return Err("textures require PNG or JPEG data".into());
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_SIDE);
    limits.max_image_height = Some(MAX_IMAGE_SIDE);
    limits.max_alloc = Some(limit as u64);
    // Apply limits while constructing the decoder too, before header/metadata parsing.
    reader.limits(limits);
    let decoder = reader.into_decoder().map_err(|e| e.to_string())?;
    let (width, height) = decoder.dimensions();
    let bytes = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4));
    if width == 0
        || height == 0
        || width > MAX_IMAGE_SIDE
        || height > MAX_IMAGE_SIDE
        || bytes.is_none_or(|n| n > limit)
        || TextureData::generated_pixel_bytes(width, height).is_none_or(|n| n > limit)
        || decoder.total_bytes() > limit as u64
    {
        return Err("decoded image dimensions/bytes exceed limit".into());
    }
    if only_8_bit
        && !matches!(
            decoder.color_type(),
            ColorType::L8 | ColorType::La8 | ColorType::Rgb8 | ColorType::Rgba8
        )
    {
        return Err(format!(
            "unsupported decoded image format {:?}; model importer supports 8-bit channels",
            decoder.color_type()
        ));
    }
    let rgba = image::DynamicImage::from_decoder(decoder)
        .map_err(|e| e.to_string())?
        .into_rgba8();
    TextureData {
        compressed: None,
        mips: Vec::new(),
        width,
        height,
        rgba8: rgba.into_raw(),
    }
    .generate_mips(limit)
}
