//! Weak, bounded worker-side interning. Hash collisions are checked against full values.
use crate::{MaterialData, StaticModel, TextureData};
use std::{
    collections::{HashMap, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    sync::{Arc, Mutex, Weak},
};
const ENTRIES: usize = 16_384;
const COLLISIONS: usize = 16;
#[derive(Default)]
pub(crate) struct SharedAssets {
    images: Mutex<HashMap<u64, Vec<Weak<TextureData>>>>,
    materials: Mutex<HashMap<u64, Vec<Weak<MaterialData>>>>,
}
fn intern<T: PartialEq>(
    cache: &Mutex<HashMap<u64, Vec<Weak<T>>>>,
    hash: u64,
    value: Arc<T>,
) -> Result<Arc<T>, String> {
    let mut map = cache
        .lock()
        .map_err(|_| "shared asset cache lock poisoned")?;
    if map.len() >= ENTRIES {
        map.retain(|_, bucket| {
            bucket.retain(|w| w.strong_count() > 0);
            !bucket.is_empty()
        });
    }
    if !map.contains_key(&hash) && map.len() >= ENTRIES {
        return Err("shared asset cache entry limit exceeded".into());
    }
    let bucket = map.entry(hash).or_default();
    bucket.retain(|w| w.strong_count() > 0);
    for existing in bucket.iter().filter_map(Weak::upgrade) {
        if *existing == *value {
            return Ok(existing);
        }
    }
    if bucket.len() >= COLLISIONS {
        return Err("shared asset hash collision bucket limit exceeded".into());
    }
    bucket.push(Arc::downgrade(&value));
    Ok(value)
}
impl SharedAssets {
    pub fn image(&self, value: Arc<TextureData>) -> Result<Arc<TextureData>, String> {
        let mut h = DefaultHasher::new();
        value.hash(&mut h);
        intern(&self.images, h.finish(), value)
    }
    pub fn material(&self, mut value: MaterialData) -> Result<Arc<MaterialData>, String> {
        for slot in [
            &mut value.base_color_texture,
            &mut value.emissive_texture,
            &mut value.metallic_roughness_texture,
            &mut value.normal_texture,
            &mut value.occlusion_texture,
        ]
        .into_iter()
        .flatten()
        {
            slot.image = self.image(slot.image.clone())?;
        }
        let mut h = DefaultHasher::new();
        for f in value
            .base_color_factor
            .into_iter()
            .chain(value.emissive_factor)
            .chain([
                value.alpha_cutoff,
                value.metallic_factor,
                value.roughness_factor,
                value.normal_scale,
                value.occlusion_strength,
            ])
        {
            (if f == 0. { 0 } else { f.to_bits() }).hash(&mut h);
        }
        value.alpha_mode.hash(&mut h);
        value.double_sided.hash(&mut h);
        for slot in [
            value.base_color_texture.as_ref(),
            value.emissive_texture.as_ref(),
            value.metallic_roughness_texture.as_ref(),
            value.normal_texture.as_ref(),
            value.occlusion_texture.as_ref(),
        ] {
            slot.is_some().hash(&mut h);
            if let Some(t) = slot {
                (Arc::as_ptr(&t.image) as usize).hash(&mut h);
                t.tex_coord.hash(&mut h);
                t.sampler.hash(&mut h);
            }
        }
        intern(&self.materials, h.finish(), Arc::new(value))
    }
    pub fn model(&self, model: &mut StaticModel) -> Result<(), String> {
        let mut seen = HashMap::new();
        for mesh in &mut model.meshes {
            let key = Arc::as_ptr(&mesh.material);
            mesh.material = if let Some(m) = seen.get(&key) {
                Arc::clone(m)
            } else {
                let m = self.material((*mesh.material).clone())?;
                seen.insert(key, m.clone());
                m
            };
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colliding_keys_compare_values_and_weak_entries_do_not_pin_images() {
        let cache = Mutex::new(HashMap::new());
        let a = Arc::new(1);
        let b = Arc::new(2);
        assert!(Arc::ptr_eq(&a, &intern(&cache, 0, a.clone()).unwrap()));
        assert!(Arc::ptr_eq(&b, &intern(&cache, 0, b.clone()).unwrap()));
        let weak = Arc::downgrade(&a);
        drop(a);
        assert!(weak.upgrade().is_none());
    }
}
