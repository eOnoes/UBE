use crate::{RenderError, mesh::Mesh, pipeline::GeometryPipeline};
use engine_assets::{
    AlphaMode, MaterialData, SamplerSettings, StaticModel, TextureFilter, WrapMode,
};
use std::{cell::Cell, num::NonZeroU64, rc::Rc, sync::Weak};
use wgpu::{BindGroup, Buffer, Device, Queue, Sampler, Texture, TextureView};

/// GPU resources are shared within this model, including across different primitives/materials.
pub struct TexturedModel {
    pub(crate) character: Option<crate::skinning::Character>,
    pub instances: Vec<engine_assets::ModelInstance>,
    pub layout: u64,
    pub primitives: Vec<ModelPrimitive>,
    pub gpu_bytes: usize,
    pub resources: ModelResourceStats,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct ModelResourceStats {
    pub images: usize,
    pub samplers: usize,
    pub materials: usize,
    pub primitives: usize,
}
#[derive(Clone)]
pub struct ModelPrimitive {
    pub uv_sets: u8,
    pub mesh: Mesh,
    pub material: Rc<GpuMaterial>,
    pub center: [f32; 3],
    pub bounds: crate::culling::LocalAabb,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MaterialToken(pub(crate) NonZeroU64);
pub struct GpuMaterial {
    pub required_uv_sets: u8,
    pub token: MaterialToken,
    pub(crate) uploaded: Cell<usize>,
    pub(crate) ready: Cell<bool>,
    pub(crate) failed: Cell<bool>,
    pub(crate) _cpu: Weak<MaterialData>,
    pub bind_group: BindGroup,
    pub alpha_mode: AlphaMode,
    pub double_sided: bool,
    pub(crate) _textures: [Rc<GpuTexture>; engine_assets::MATERIAL_TEXTURE_SLOTS],
    pub(crate) _samplers: [Rc<Sampler>; engine_assets::MATERIAL_TEXTURE_SLOTS],
    pub(crate) _uniform: Buffer,
}
pub(crate) struct GpuTexture {
    pub compressed: bool,
    pub id: u64,
    pub bytes: usize,
    pub uploaded: Cell<usize>,
    pub ready: Cell<bool>,
    pub failed: Cell<bool>,
    pub _cpu: Weak<engine_assets::TextureData>,
    pub texture: Texture,
    pub view: TextureView,
}
impl TexturedModel {
    pub(crate) fn from_asset(
        device: &Device,
        queue: &Queue,
        geometry: &GeometryPipeline,
        asset: &StaticModel,
        resources: &mut crate::shared_resources::ResourcePool,
    ) -> Result<Self, RenderError> {
        let mut upload = crate::upload::ModelUpload::new(asset, device)?;
        while !upload.complete() {
            upload.step(
                device,
                queue,
                geometry,
                Some(asset),
                resources,
                engine_assets::UploadAllowance {
                    bytes: usize::MAX,
                    deadline: std::time::Instant::now() + std::time::Duration::from_secs(3600),
                },
            )?;
        }
        Ok(upload.finish())
    }
}
pub(crate) fn sampler(device: &Device, settings: SamplerSettings) -> Sampler {
    let wrap = |v| match v {
        WrapMode::Clamp => wgpu::AddressMode::ClampToEdge,
        WrapMode::Mirror => wgpu::AddressMode::MirrorRepeat,
        WrapMode::Repeat => wgpu::AddressMode::Repeat,
    };
    let filter = |v| match v {
        TextureFilter::Nearest => wgpu::FilterMode::Nearest,
        TextureFilter::Linear => wgpu::FilterMode::Linear,
    };
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("Shared glTF sampler"),
        address_mode_u: wrap(settings.wrap_u),
        address_mode_v: wrap(settings.wrap_v),
        mag_filter: filter(settings.mag),
        min_filter: filter(settings.min),
        mipmap_filter: if settings.mip == Some(TextureFilter::Linear) {
            wgpu::MipmapFilterMode::Linear
        } else {
            wgpu::MipmapFilterMode::Nearest
        },
        lod_max_clamp: if settings.mip.is_some() { 32. } else { 0. },
        ..Default::default()
    })
}
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct MaterialUniform {
    pub base: [f32; 4],
    pub emissive_cutoff: [f32; 4],
    pub flags: [u32; 4],
    pub surface: [f32; 4],
    pub map_uv: [u32; 4],
}
impl From<&MaterialData> for MaterialUniform {
    fn from(m: &MaterialData) -> Self {
        Self {
            base: m.base_color_factor,
            emissive_cutoff: [
                m.emissive_factor[0],
                m.emissive_factor[1],
                m.emissive_factor[2],
                m.alpha_cutoff,
            ],
            flags: [
                match m.alpha_mode {
                    AlphaMode::Opaque => 0,
                    AlphaMode::Mask => 1,
                    AlphaMode::Blend => 2,
                },
                m.base_color_texture.as_ref().map_or(0, |t| t.tex_coord),
                m.emissive_texture.as_ref().map_or(0, |t| t.tex_coord),
                u32::from(m.double_sided),
            ],
            surface: [
                m.metallic_factor,
                m.roughness_factor,
                m.normal_scale,
                m.occlusion_strength,
            ],
            map_uv: [
                m.metallic_roughness_texture
                    .as_ref()
                    .map_or(2, |t| t.tex_coord),
                m.normal_texture.as_ref().map_or(0, |t| t.tex_coord),
                m.occlusion_texture.as_ref().map_or(2, |t| t.tex_coord),
                m.normal_texture.as_ref().map_or(0, |t| {
                    if t.image
                        .compressed
                        .as_ref()
                        .is_some_and(|c| c.format() == engine_assets::DdsFormat::Bc5)
                    {
                        2
                    } else {
                        1
                    }
                }),
            ],
        }
    }
}
pub(crate) fn check_texture_size(
    mesh: &str,
    width: u32,
    height: u32,
    limit: u32,
) -> Result<(), RenderError> {
    if width == 0 || height == 0 {
        return Err(RenderError::Gpu(format!(
            "mesh {mesh} texture dimensions must be positive"
        )));
    }
    if width > limit || height > limit {
        return Err(RenderError::TextureTooLarge {
            mesh: mesh.to_owned(),
            width,
            height,
            limit,
        });
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn material_layout_and_device_texture_limits() {
        assert_eq!(
            size_of::<MaterialUniform>(),
            engine_assets::MATERIAL_UNIFORM_BYTES
        );
        assert!(check_texture_size("valid", 8192, 4, 8192).is_ok());
        assert!(matches!(
            check_texture_size("wide", 8200, 4, 8192),
            Err(RenderError::TextureTooLarge { width: 8200, .. })
        ));
        assert!(check_texture_size("tall", 4, 8200, 8192).is_err());
        assert!(check_texture_size("empty", 0, 4, 8192).is_err());
    }
}
