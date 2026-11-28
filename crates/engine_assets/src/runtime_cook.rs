//! Optional development cook bridge. Built-in loaders keep source identities.
use std::{
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};
#[derive(Clone, Copy, Debug)]
pub enum CookAssetKind {
    Model,
    Texture,
    Material,
    Audio,
}
/// Cumulative saturating event counters. Concurrent snapshots are not transactional.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DevelopmentCookStats {
    pub cache_evictions: usize,
    pub cache_evicted_bytes: usize,
    pub cache_temporary_reclaimed: usize,
    /// Last successful observation, not a global filesystem measurement.
    pub cache_objects: usize,
    pub cache_bytes: usize,
    pub requests: usize,
    pub hits: usize,
    pub builds: usize,
    pub repairs: usize,
    pub raced: usize,
    pub producers: usize,
    pub failures: usize,
}
#[derive(Default)]
struct Counters {
    cache_evictions: AtomicUsize,
    cache_evicted_bytes: AtomicUsize,
    cache_temporary_reclaimed: AtomicUsize,
    cache_objects: AtomicUsize,
    cache_bytes: AtomicUsize,
    requests: AtomicUsize,
    hits: AtomicUsize,
    builds: AtomicUsize,
    repairs: AtomicUsize,
    raced: AtomicUsize,
    producers: AtomicUsize,
    failures: AtomicUsize,
}
pub(crate) struct RuntimeCook {
    #[cfg(feature = "development-cook")]
    directory: PathBuf,
    #[cfg(feature = "development-cook")]
    policy: crate::CookCachePolicy,
    counters: Counters,
}
impl RuntimeCook {
    pub(crate) fn new(_directory: PathBuf, _policy: crate::CookCachePolicy) -> Self {
        Self {
            #[cfg(feature = "development-cook")]
            directory: _directory,
            #[cfg(feature = "development-cook")]
            policy: _policy,
            counters: Counters::default(),
        }
    }
    pub(crate) fn stats(&self) -> DevelopmentCookStats {
        let c = &self.counters;
        DevelopmentCookStats {
            cache_evictions: c.cache_evictions.load(Ordering::Relaxed),
            cache_evicted_bytes: c.cache_evicted_bytes.load(Ordering::Relaxed),
            cache_temporary_reclaimed: c.cache_temporary_reclaimed.load(Ordering::Relaxed),
            cache_objects: c.cache_objects.load(Ordering::Relaxed),
            cache_bytes: c.cache_bytes.load(Ordering::Relaxed),
            requests: c.requests.load(Ordering::Relaxed),
            hits: c.hits.load(Ordering::Relaxed),
            builds: c.builds.load(Ordering::Relaxed),
            repairs: c.repairs.load(Ordering::Relaxed),
            raced: c.raced.load(Ordering::Relaxed),
            producers: c.producers.load(Ordering::Relaxed),
            failures: c.failures.load(Ordering::Relaxed),
        }
    }
    #[cfg(not(feature = "development-cook"))]
    pub(crate) fn prepare(
        &self,
        _context: &crate::LoadContext,
        _kind: CookAssetKind,
        _limit: usize,
    ) -> Result<Option<Vec<u8>>, String> {
        Err("development cooking requires the development-cook Cargo feature".into())
    }
}
#[cfg(feature = "development-cook")]
fn inc(value: &AtomicUsize) {
    let _ = value.try_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
        Some(v.saturating_add(1))
    });
}
#[cfg(feature = "development-cook")]
fn active(context: &crate::LoadContext) -> Result<(), String> {
    if context.is_cancelled() {
        Err("asset request cancelled".into())
    } else {
        Ok(())
    }
}
#[cfg(feature = "development-cook")]
impl RuntimeCook {
    pub(crate) fn prepare(
        &self,
        context: &crate::LoadContext,
        kind: CookAssetKind,
        limit: usize,
    ) -> Result<Option<Vec<u8>>, String> {
        let path = context.path.as_str().to_ascii_lowercase();
        if matches!(kind, CookAssetKind::Model) && path.ends_with(".ubem")
            || matches!(kind, CookAssetKind::Material) && path.ends_with(".ubemat")
        {
            return Ok(None);
        }
        inc(&self.counters.requests);
        let result = self.inner(context, kind, limit);
        if result.is_err() {
            inc(&self.counters.failures);
        }
        result.map(Some)
    }
    fn cached(
        &self,
        context: &crate::LoadContext,
        snapshot: &crate::cook_cache::CookSnapshot,
        producer: impl FnOnce(&crate::cook_cache::CookSnapshot) -> Result<Vec<u8>, String>,
    ) -> Result<Vec<u8>, String> {
        use crate::cook_cache::{self, CacheStatus};
        active(context)?;
        context.track_snapshot(snapshot)?;
        let output =
            cook_cache::get_or_build_with_policy(&self.directory, snapshot, &self.policy, |s| {
                active(context)?;
                inc(&self.counters.producers);
                let bytes = producer(s)?;
                active(context)?;
                Ok(bytes)
            })?;
        let report = &output.maintenance;
        let add = |counter: &AtomicUsize, n: u64| {
            let n = usize::try_from(n).unwrap_or(usize::MAX);
            let _ = counter.try_update(Ordering::Relaxed, Ordering::Relaxed, |v| {
                Some(v.saturating_add(n))
            });
        };
        add(
            &self.counters.cache_evictions,
            report.evicted_objects as u64,
        );
        add(&self.counters.cache_evicted_bytes, report.evicted_bytes);
        add(
            &self.counters.cache_temporary_reclaimed,
            report.reclaimed_temporaries as u64,
        );
        self.counters
            .cache_objects
            .store(report.objects_after, Ordering::Relaxed);
        self.counters.cache_bytes.store(
            usize::try_from(report.bytes_after).unwrap_or(usize::MAX),
            Ordering::Relaxed,
        );
        match output.status {
            CacheStatus::Hit => inc(&self.counters.hits),
            CacheStatus::Built => inc(&self.counters.builds),
            CacheStatus::RebuiltCorrupt => inc(&self.counters.repairs),
            CacheStatus::RaceReused => inc(&self.counters.raced),
        }
        tracing::debug!(path=context.path.as_str(),key=snapshot.key(),status=?output.status,worker=std::thread::current().name(),"development asset cooked/cache consumed");
        active(context)?;
        Ok(output.bytes)
    }
    fn inner(
        &self,
        context: &crate::LoadContext,
        kind: CookAssetKind,
        limit: usize,
    ) -> Result<Vec<u8>, String> {
        use crate::cook_cache::{self, CookLimits, CookSnapshot};
        active(context)?;
        let source = context.path.as_str();
        let lower = source.to_ascii_lowercase();
        let options = context
            .metadata
            .as_ref()
            .and_then(|m| m.settings.get("cook"))
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        let limits = CookLimits {
            output_bytes: limit.min(512 * 1024 * 1024),
            ..Default::default()
        };
        let capture = |version| {
            CookSnapshot::capture(
                &context.root,
                &context.registry,
                source,
                options.clone(),
                version,
                limits,
            )
        };
        match kind {
            CookAssetKind::Model => {
                if !lower.ends_with(".glb") && !lower.ends_with(".gltf") {
                    return Err("development model cook requires glTF/GLB".into());
                }
                let (config, _) = crate::model_codec::parse_cook_settings(&options)?;
                let snapshot = CookSnapshot::capture_selected_model(
                    &context.root,
                    &context.registry,
                    source,
                    options.clone(),
                    crate::model_codec::MODEL_COOK_VERSION,
                    limits,
                )?;
                self.cached(context, &snapshot, |s| {
                    crate::model_codec::cook_model(s, config, limits.output_bytes)
                })
            }
            CookAssetKind::Material => {
                if !lower.ends_with(".material.json") {
                    return Err("development material cook requires .material.json".into());
                }
                if !options.as_object().is_some_and(|o| o.is_empty()) {
                    return Err("unsupported material settings.cook; expected empty object".into());
                }
                let snapshot = capture(crate::material_codec::MATERIAL_COOK_VERSION)?;
                self.cached(context, &snapshot, |s| {
                    crate::material_codec::cook_material(s, limits.output_bytes)
                })
            }
            CookAssetKind::Texture => {
                if ![".png", ".jpg", ".jpeg", ".dds"]
                    .iter()
                    .any(|e| lower.ends_with(e))
                {
                    return Err("development image cook requires PNG/JPEG/DDS".into());
                }
                let snapshot = capture(cook_cache::COOK_VERSION)?;
                let config = cook_cache::TextureCookOptions::for_source(
                    options.clone(),
                    snapshot.source_bytes(),
                    limits.output_bytes,
                )?;
                let bytes =
                    self.cached(context, &snapshot, |s| cook_cache::cook_texture(s, config))?;
                let texture = crate::DdsTexture::parse(&bytes, limits.output_bytes)?;
                if texture.format != config.format || texture.color_space != config.color_space {
                    return Err("cached texture format/space conflicts with recipe".into());
                }
                Ok(bytes)
            }
            CookAssetKind::Audio => {
                if !lower.ends_with(".wav") && !lower.ends_with(".ogg") {
                    return Err("development audio cook requires WAV/Ogg".into());
                }
                let config: engine_audio::cook::AudioCookOptions =
                    serde_json::from_value(options.clone())
                        .map_err(|e| format!("audio settings.cook: {e}"))?;
                config.validate()?;
                let limits = CookLimits {
                    file_bytes: engine_audio::MAX_AUDIO_INPUT,
                    input_bytes: engine_audio::MAX_AUDIO_INPUT + 64 * 1024,
                    output_bytes: limits.output_bytes.min(engine_audio::MAX_AUDIO_INPUT),
                    ..limits
                };
                let snapshot = CookSnapshot::capture(
                    &context.root,
                    &context.registry,
                    source,
                    options.clone(),
                    engine_audio::cook::AUDIO_COOK_VERSION,
                    limits,
                )?;
                let bytes = self.cached(context, &snapshot, |s| {
                    engine_audio::cook::cook_audio(
                        s.source_bytes(),
                        config,
                        limit,
                        limits.output_bytes,
                    )
                })?;
                if !bytes.starts_with(b"OggS") {
                    return Err("cached audio is not Ogg".into());
                }
                Ok(bytes)
            }
        }
    }
}
#[cfg(all(test, feature = "development-cook"))]
#[path = "runtime_cook_tests.rs"]
mod tests;

#[cfg(test)]
mod configuration_tests {
    #[test]
    fn unavailable_or_invalid_cache_policy_fails_before_worker_creation() {
        let config = crate::AssetServerConfig {
            development_cook_cache: Some(std::path::PathBuf::from("target/cache")),
            ..Default::default()
        };
        if cfg!(feature = "development-cook") {
            assert!(config.validate().is_ok());
        } else {
            assert!(
                config
                    .validate()
                    .unwrap_err()
                    .to_string()
                    .contains("development-cook")
            );
        }
        for path in [String::new(), "x".repeat(4097)] {
            assert!(
                crate::AssetServerConfig {
                    development_cook_cache: Some(path.into()),
                    ..Default::default()
                }
                .validate()
                .is_err()
            );
        }
    }
}
