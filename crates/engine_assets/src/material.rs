//! Backend-independent glTF material data. Images and materials are shared by identity.
use crate::TextureData;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    sync::{Arc, OnceLock},
};

pub const MATERIAL_UNIFORM_BYTES: usize = 80;
pub const MATERIAL_TEXTURE_SLOTS: usize = 5;
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WrapMode {
    Clamp,
    Mirror,
    #[default]
    Repeat,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextureFilter {
    Nearest,
    #[default]
    Linear,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SamplerSettings {
    pub wrap_u: WrapMode,
    pub wrap_v: WrapMode,
    pub mag: TextureFilter,
    pub min: TextureFilter,
    /// None clamps sampling to level zero, even when a texture has mips.
    pub mip: Option<TextureFilter>,
}
impl Default for SamplerSettings {
    fn default() -> Self {
        Self {
            wrap_u: WrapMode::Repeat,
            wrap_v: WrapMode::Repeat,
            mag: TextureFilter::Linear,
            min: TextureFilter::Linear,
            mip: Some(TextureFilter::Linear),
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct TextureBinding {
    pub image: Arc<TextureData>,
    pub tex_coord: u32,
    pub sampler: SamplerSettings,
}
impl TextureBinding {
    pub fn new(image: Arc<TextureData>) -> Self {
        Self {
            image,
            tex_coord: 0,
            sampler: Default::default(),
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlphaMode {
    #[default]
    Opaque,
    Mask,
    Blend,
}
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialData {
    pub base_color_factor: [f32; 4],
    pub base_color_texture: Option<TextureBinding>,
    pub alpha_mode: AlphaMode,
    pub alpha_cutoff: f32,
    pub double_sided: bool,
    /// Linear emissive RGB, including any authored glTF emissive strength.
    pub emissive_factor: [f32; 3],
    pub emissive_texture: Option<TextureBinding>,
    pub metallic_factor: f32,
    pub roughness_factor: f32,
    pub metallic_roughness_texture: Option<TextureBinding>,
    pub normal_texture: Option<TextureBinding>,
    pub normal_scale: f32,
    pub occlusion_texture: Option<TextureBinding>,
    pub occlusion_strength: f32,
}
impl Default for MaterialData {
    fn default() -> Self {
        Self {
            base_color_factor: [1.; 4],
            base_color_texture: None,
            alpha_mode: AlphaMode::Opaque,
            alpha_cutoff: 0.5,
            double_sided: false,
            emissive_factor: [0.; 3],
            emissive_texture: None,
            metallic_factor: 1.,
            roughness_factor: 1.,
            metallic_roughness_texture: None,
            normal_texture: None,
            normal_scale: 1.,
            occlusion_texture: None,
            occlusion_strength: 1.,
        }
    }
}
impl MaterialData {
    pub fn textured(image: Arc<TextureData>) -> Self {
        Self {
            base_color_texture: Some(TextureBinding::new(image)),
            ..Default::default()
        }
    }
    pub fn textures(&self) -> impl Iterator<Item = &TextureBinding> {
        [
            self.base_color_texture.as_ref(),
            self.emissive_texture.as_ref(),
            self.metallic_roughness_texture.as_ref(),
            self.normal_texture.as_ref(),
            self.occlusion_texture.as_ref(),
        ]
        .into_iter()
        .flatten()
    }
    /// The two sRGB color bindings, in base and emissive order.
    pub fn shaded_textures(&self) -> [TextureBinding; 2] {
        [
            self.base_color_texture
                .clone()
                .unwrap_or_else(|| TextureBinding::new(white_texture())),
            self.emissive_texture
                .clone()
                .unwrap_or_else(|| TextureBinding::new(white_texture())),
        ]
    }
    /// Base, emissive, metallic-roughness, normal and occlusion bindings in shader order.
    pub fn gpu_textures(
        &self,
    ) -> [(TextureBinding, crate::TextureColorSpace); MATERIAL_TEXTURE_SLOTS] {
        use crate::TextureColorSpace::{Linear, Srgb};
        let [base, emissive] = self.shaded_textures();
        // The shader skips absent maps. Alias the base binding to avoid an extra upload.
        let data = |map: &Option<TextureBinding>| match map {
            Some(binding) => (binding.clone(), Linear),
            None => (base.clone(), Srgb),
        };
        [
            (base.clone(), Srgb),
            (emissive, Srgb),
            data(&self.metallic_roughness_texture),
            data(&self.normal_texture),
            data(&self.occlusion_texture),
        ]
    }
    pub fn required_uv_sets(&self) -> u8 {
        self.textures().fold(0, |mask, t| {
            mask | (1u8.checked_shl(t.tex_coord).unwrap_or(u8::MAX))
        })
    }
    pub fn validate(&self) -> Result<(), String> {
        let unit = |v: f32| v.is_finite() && (0. ..=1.).contains(&v);
        if !self.base_color_factor.iter().copied().all(unit)
            || self
                .emissive_factor
                .iter()
                .any(|v| !v.is_finite() || *v < 0.)
            || !unit(self.metallic_factor)
            || !unit(self.roughness_factor)
            || !unit(self.occlusion_strength)
            || !self.normal_scale.is_finite()
            || !self.alpha_cutoff.is_finite()
            || self.alpha_cutoff < 0.
        {
            return Err("nonfinite or out-of-range material factor".into());
        }
        for slot in self.textures() {
            if slot.tex_coord > 1 {
                return Err(format!(
                    "unsupported UV set {}; supported sets are 0 and 1",
                    slot.tex_coord
                ));
            }
            let image = &slot.image;
            image.validate()?;
            if image.width == 0
                || image.height == 0
                || (image.width as usize)
                    .checked_mul(image.height as usize)
                    .and_then(|n| n.checked_mul(4))
                    != Some(image.rgba8.len())
            {
                return Err("invalid RGBA8 image dimensions/data length".into());
            }
        }
        Ok(())
    }
}
pub fn white_texture() -> Arc<TextureData> {
    static WHITE: OnceLock<Arc<TextureData>> = OnceLock::new();
    WHITE
        .get_or_init(|| {
            Arc::new(TextureData {
                compressed: None,
                mips: Vec::new(),
                width: 1,
                height: 1,
                rgba8: vec![255; 4],
            })
        })
        .clone()
}
impl crate::StaticModel {
    /// Actual shaded image/material payload plus unique geometry; no driver allocation claim.
    pub fn upload_bytes(&self) -> usize {
        let mut materials = HashSet::new();
        let mut images = HashSet::new();
        self.meshes
            .iter()
            .map(|m| {
                let mut bytes =
                    m.vertices.len() * size_of::<crate::ModelVertex>() + m.indices.len() * 4;
                if materials.insert(Arc::as_ptr(&m.material)) {
                    bytes += MATERIAL_UNIFORM_BYTES;
                    for (slot, space) in m.material.gpu_textures() {
                        if images.insert((Arc::as_ptr(&slot.image), space)) {
                            bytes += slot.image.upload_bytes();
                        }
                    }
                }
                bytes
            })
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn malformed_programmatic_materials_reject_before_gpu_allocation() {
        for factor in [f32::NAN, -0.1, 1.1] {
            let m = MaterialData {
                base_color_factor: [factor; 4],
                ..Default::default()
            };
            assert!(m.validate().is_err());
        }
        let mut m = MaterialData::textured(Arc::new(TextureData {
            compressed: None,
            mips: Vec::new(),
            width: 2,
            height: 1,
            rgba8: vec![255; 4],
        }));
        assert!(m.validate().is_err());
        m.base_color_texture = Some(TextureBinding {
            image: white_texture(),
            tex_coord: 2,
            sampler: Default::default(),
        });
        assert!(m.validate().is_err());
    }
}
