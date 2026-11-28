use crate::{
    AlphaMode, MaterialData, SamplerSettings, TextureBinding, TextureData, TextureFilter, WrapMode,
};
use std::{collections::HashMap, sync::Arc};

const DDS_EXTENSION: &str = "MSFT_texture_dds";
const EMISSIVE_STRENGTH: &str = "KHR_materials_emissive_strength";

pub(crate) fn supports_required_extension(name: &str) -> bool {
    matches!(name, DDS_EXTENSION | EMISSIVE_STRENGTH)
}

fn linear_emission(material: &gltf::Material<'_>) -> Result<[f32; 3], String> {
    let factor = material.emissive_factor();
    if !factor.iter().all(|v| (0.0..=1.0).contains(v)) {
        return Err("glTF emissiveFactor components must be in [0, 1]".into());
    }
    let Some(strength) = material.emissive_strength() else {
        return Ok(factor);
    };
    if !strength.is_finite() || strength < 0.0 {
        return Err("glTF emissiveStrength must be finite and nonnegative".into());
    }
    if material.extension_value("KHR_materials_unlit").is_some() {
        return Err("glTF emissive strength cannot be combined with an unlit material".into());
    }
    Ok(factor.map(|channel| channel * strength))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ImageEncoding {
    Standard,
    Dds,
}

fn source(texture: &gltf::Texture<'_>) -> Result<(usize, ImageEncoding), String> {
    if let Some(ext) = texture.extension_value(DDS_EXTENSION) {
        let index = ext
            .get("source")
            .and_then(|v| v.as_u64())
            .and_then(|v| usize::try_from(v).ok())
            .ok_or("MSFT_texture_dds needs an integer image source")?;
        return Ok((index, ImageEncoding::Dds));
    }
    texture
        .source()
        .map(|i| (i.index(), ImageEncoding::Standard))
        .ok_or_else(|| "texture has no supported image source".into())
}

pub(crate) fn select_images(
    material: &gltf::Material<'_>,
    image_count: usize,
    selected: &mut HashMap<usize, ImageEncoding>,
) -> Result<(), String> {
    let pbr = material.pbr_metallic_roughness();
    for texture in [
        pbr.base_color_texture().map(|t| t.texture()),
        material.emissive_texture().map(|t| t.texture()),
        pbr.metallic_roughness_texture().map(|t| t.texture()),
        material.normal_texture().map(|t| t.texture()),
        material.occlusion_texture().map(|t| t.texture()),
    ]
    .into_iter()
    .flatten()
    {
        let (index, encoding) = source(&texture)?;
        if index >= image_count {
            return Err(format!(
                "texture image source {index} exceeds image count {image_count}"
            ));
        }
        if selected
            .insert(index, encoding)
            .is_some_and(|old| old != encoding)
        {
            return Err(
                "one image is declared as both a standard texture and a DDS texture".into(),
            );
        }
    }
    Ok(())
}
fn sampler(s: gltf::texture::Sampler<'_>) -> SamplerSettings {
    use gltf::texture::{MagFilter, MinFilter, WrappingMode};
    let wrap = |w| match w {
        WrappingMode::ClampToEdge => WrapMode::Clamp,
        WrappingMode::MirroredRepeat => WrapMode::Mirror,
        WrappingMode::Repeat => WrapMode::Repeat,
    };
    let (min, mip) = match s.min_filter() {
        Some(MinFilter::Nearest) => (TextureFilter::Nearest, None),
        Some(MinFilter::Linear) => (TextureFilter::Linear, None),
        Some(MinFilter::NearestMipmapNearest) => {
            (TextureFilter::Nearest, Some(TextureFilter::Nearest))
        }
        Some(MinFilter::LinearMipmapNearest) => {
            (TextureFilter::Linear, Some(TextureFilter::Nearest))
        }
        Some(MinFilter::NearestMipmapLinear) => {
            (TextureFilter::Nearest, Some(TextureFilter::Linear))
        }
        Some(MinFilter::LinearMipmapLinear) | None => {
            (TextureFilter::Linear, Some(TextureFilter::Linear))
        }
    };
    SamplerSettings {
        wrap_u: wrap(s.wrap_s()),
        wrap_v: wrap(s.wrap_t()),
        mag: if s.mag_filter() == Some(MagFilter::Nearest) {
            TextureFilter::Nearest
        } else {
            TextureFilter::Linear
        },
        min,
        mip,
    }
}
pub(crate) fn decode(
    material: gltf::Material<'_>,
    images: &HashMap<usize, Arc<TextureData>>,
) -> Result<MaterialData, String> {
    let slot = |texture: gltf::Texture<'_>, tex_coord| -> Result<TextureBinding, String> {
        Ok(TextureBinding {
            image: images
                .get(&source(&texture)?.0)
                .ok_or("missing selected material image")?
                .clone(),
            tex_coord,
            sampler: sampler(texture.sampler()),
        })
    };
    let info = |t: gltf::texture::Info<'_>| slot(t.texture(), t.tex_coord());
    let pbr = material.pbr_metallic_roughness();
    let normal = material.normal_texture();
    let occlusion = material.occlusion_texture();
    let result = MaterialData {
        base_color_factor: pbr.base_color_factor(),
        base_color_texture: pbr.base_color_texture().map(info).transpose()?,
        alpha_mode: match material.alpha_mode() {
            gltf::material::AlphaMode::Opaque => AlphaMode::Opaque,
            gltf::material::AlphaMode::Mask => AlphaMode::Mask,
            gltf::material::AlphaMode::Blend => AlphaMode::Blend,
        },
        alpha_cutoff: material.alpha_cutoff().unwrap_or(0.5),
        double_sided: material.double_sided(),
        emissive_factor: linear_emission(&material)?,
        emissive_texture: material.emissive_texture().map(info).transpose()?,
        metallic_factor: pbr.metallic_factor(),
        roughness_factor: pbr.roughness_factor(),
        metallic_roughness_texture: pbr.metallic_roughness_texture().map(info).transpose()?,
        normal_texture: normal
            .as_ref()
            .map(|t| slot(t.texture(), t.tex_coord()))
            .transpose()?,
        normal_scale: normal.map_or(1., |t| t.scale()),
        occlusion_texture: occlusion
            .as_ref()
            .map(|t| slot(t.texture(), t.tex_coord()))
            .transpose()?,
        occlusion_strength: occlusion.map_or(1., |t| t.strength()),
    };
    result.validate()?;
    Ok(result)
}
