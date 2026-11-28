use crate::AudioStats;
use engine_assets::AssetStats;

/// Advisory limits for the engine-managed pools reported by the inspector.
/// Zero warns on any use of that pool. These limits never reject an allocation.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MemoryBudgets {
    pub cpu_bytes: u64,
    pub gpu_bytes: u64,
    pub audio_bytes: u64,
}

impl Default for MemoryBudgets {
    fn default() -> Self {
        Self {
            cpu_bytes: 512 << 20,
            gpu_bytes: 512 << 20,
            audio_bytes: 64 << 20,
        }
    }
}

/// One accounting pool. Audio sources can share CPU assets, so do not add the pools.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MemoryCounter {
    pub pool: &'static str,
    pub used_bytes: u64,
    pub budget_bytes: u64,
}

impl MemoryCounter {
    pub fn over_budget(self) -> bool {
        self.used_bytes > self.budget_bytes
    }
}

impl MemoryBudgets {
    /// CPU counts decoded and queued assets plus retained draw and shadow staging.
    /// GPU counts managed assets, draw uniforms, render targets and shadow resources. Audio counts
    /// the controlled voice source upper bound plus stream reservations.
    pub fn measure(
        self,
        assets: AssetStats,
        draw: engine_render::DrawMemory,
        audio: AudioStats,
    ) -> [MemoryCounter; 3] {
        let cpu = (assets.cpu_bytes as u64)
            .saturating_add(assets.queued_cpu_bytes as u64)
            .saturating_add(draw.cpu_bytes);
        let gpu = (assets.gpu_bytes as u64).saturating_add(draw.gpu_bytes);
        let audio = (audio.voices.source_bytes_upper_bound as u64)
            .saturating_add(audio.voices.stream_reserved_bytes as u64);
        [
            MemoryCounter {
                pool: "CPU",
                used_bytes: cpu,
                budget_bytes: self.cpu_bytes,
            },
            MemoryCounter {
                pool: "GPU",
                used_bytes: gpu,
                budget_bytes: self.gpu_bytes,
            },
            MemoryCounter {
                pool: "Audio",
                used_bytes: audio,
                budget_bytes: self.audio_bytes,
            },
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separate_pools_count_retained_draw_storage_and_handle_overflow() {
        let mut draw = crate::FrameDrawStats {
            retained_staging_bytes: 2,
            retained_uniform_bytes: 3,
            gpu_uniform_bytes: 11,
            gpu_attachment_bytes: 47,
            ..Default::default()
        };
        draw.sun_shadow.retained_cpu_bytes = 5;
        draw.sun_shadow.gpu_bytes = 13;
        draw.flashlight_shadow.gpu_bytes = 17;
        let assets = AssetStats {
            cpu_bytes: 19,
            queued_cpu_bytes: 23,
            gpu_bytes: 29,
            cached_bytes: 31,
            pack_mapped_bytes: 37,
            ..Default::default()
        };
        let mut audio = AudioStats::default();
        audio.voices.source_bytes_upper_bound = 41;
        audio.voices.stream_reserved_bytes = 43;
        let budgets = MemoryBudgets::default();
        assert_eq!(
            budgets
                .measure(assets, draw.memory(), audio)
                .map(|r| r.used_bytes),
            [52, 117, 84]
        );
        draw.gpu_uniform_bytes = u64::MAX;
        assert_eq!(
            budgets.measure(assets, draw.memory(), audio)[1].used_bytes,
            u64::MAX
        );
    }
}
