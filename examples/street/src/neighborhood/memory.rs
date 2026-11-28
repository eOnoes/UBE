//! Memory measurements shared by the windowed and offscreen district routes.
use super::*;
use engine::headless_game::process_memory;

pub(super) fn tracked_pools(counters: [engine::MemoryCounter; 3]) -> [serde_json::Value; 3] {
    counters.map(|counter| {
        serde_json::json!({
            "pool": counter.pool,
            "used_bytes": counter.used_bytes,
            "budget_bytes": counter.budget_bytes,
            "over_budget": counter.over_budget(),
        })
    })
}

#[derive(Clone, Copy, Serialize)]
pub(super) struct MemorySample {
    pub seconds: f64,
    private_bytes: usize,
    working_set_bytes: usize,
    assets_live: usize,
    assets_cached: usize,
    asset_cpu_bytes: usize,
    asset_gpu_bytes: usize,
}

impl MemorySample {
    pub(super) fn capture(seconds: f64, a: engine::AssetStats) -> Result<Self, String> {
        let memory = process_memory()?;
        Ok(Self {
            seconds,
            private_bytes: memory.private,
            working_set_bytes: memory.working,
            assets_live: a.live,
            assets_cached: a.cached,
            asset_cpu_bytes: a.cpu_bytes,
            asset_gpu_bytes: a.gpu_bytes,
        })
    }
}

/// Compare late residency to warmed-up high-water marks. Both files use the same model set.
/// The process thresholds follow the resource-churn check's driver/allocator tolerance.
pub(super) fn memory_plateau(
    rows: &[MemorySample],
    duration: Duration,
) -> Option<serde_json::Value> {
    memory_plateau_with_bounds(rows, duration, None)
}

pub(super) fn memory_plateau_with_bounds(
    rows: &[MemorySample],
    duration: Duration,
    tick_bounds: Option<([usize; 4], bool)>,
) -> Option<serde_json::Value> {
    if duration.as_secs() < 900 {
        return None;
    }
    let warm = rows.iter().filter(|r| (60.0..180.0).contains(&r.seconds));
    let late: Vec<_> = rows
        .iter()
        .filter(|r| r.seconds >= duration.as_secs_f64() - 180.)
        .collect();
    let baseline = warm.clone().map(|r| r.private_bytes).max()?;
    let high = late.iter().map(|r| r.private_bytes).max()?;
    let low = late.iter().map(|r| r.private_bytes).min()?;
    let mean_t = late.iter().map(|r| r.seconds).sum::<f64>() / late.len() as f64;
    let mean_b = late.iter().map(|r| r.private_bytes as f64).sum::<f64>() / late.len() as f64;
    let variance = late
        .iter()
        .map(|r| (r.seconds - mean_t).powi(2))
        .sum::<f64>();
    let slope = late
        .iter()
        .map(|r| (r.seconds - mean_t) * (r.private_bytes as f64 - mean_b))
        .sum::<f64>()
        / variance;
    let counters = |s: &MemorySample| {
        [
            s.assets_live,
            s.assets_cached,
            s.asset_cpu_bytes,
            s.asset_gpu_bytes,
        ]
    };
    let sampled_ceiling = warm.fold([0; 4], |acc, r| {
        std::array::from_fn(|i| acc[i].max(counters(r)[i]))
    });
    let (ceiling, assets_bounded) = tick_bounds.unwrap_or_else(|| {
        let bounded = late.iter().all(|r| {
            counters(r)
                .iter()
                .zip(sampled_ceiling)
                .all(|(v, max)| *v <= max)
        });
        (sampled_ceiling, bounded)
    });
    let peak_ok = rows
        .iter()
        .all(|r| r.private_bytes <= baseline + 128 * 1024 * 1024);
    let passed = late.len() >= 18
        && assets_bounded
        && peak_ok
        && high - low <= 32 * 1024 * 1024
        && slope <= 64. * 1024.;
    Some(
        serde_json::json!({"passed":passed,"warm_private_peak":baseline,"late_private_range":high-low,
        "late_private_slope_bytes_per_second":slope,"within_warm_peak_plus_128_mib":peak_ok,"asset_counters_bounded":assets_bounded,"warm_asset_ceiling":ceiling}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plateau_requires_flat_private_commit_and_bounded_asset_ownership() {
        let duration = Duration::from_secs(900);
        let mut samples: Vec<_> = (1..=90)
            .map(|n| MemorySample {
                seconds: (10 * n) as f64,
                private_bytes: 350 * 1024 * 1024,
                working_set_bytes: 0,
                assets_live: 3,
                assets_cached: 8,
                asset_cpu_bytes: 2032,
                asset_gpu_bytes: 6000,
            })
            .collect();
        let passes =
            |rows: &[MemorySample]| memory_plateau(rows, duration).unwrap()["passed"] == true;
        assert!(passes(&samples));
        assert!(memory_plateau(&samples[..3], Duration::from_secs(30)).is_none());
        samples[89].asset_gpu_bytes += 32;
        assert!(!passes(&samples));
        samples[89].asset_gpu_bytes -= 32;
        for (i, row) in samples.iter_mut().skip(71).enumerate() {
            row.private_bytes += i * 10 * 80 * 1024;
        }
        // This drift stays under the byte-range limit but exceeds the late growth-rate limit.
        assert!(!passes(&samples));
    }
}
