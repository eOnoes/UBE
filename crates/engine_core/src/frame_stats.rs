use std::{collections::BTreeMap, time::Duration};

/// Upper inclusive bin edges. The last bin in the report contains all slower frames.
pub const FRAME_BUDGET_LIMITS_US: [u64; 4] = [8_300, 16_700, 33_300, 50_000];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameTimeDistribution {
    pub samples: u64,
    pub p50: Duration,
    pub p95: Duration,
    pub p99: Duration,
    pub maximum: Duration,
    pub bins: [u64; 5],
}

/// Count exact durations, including repeated zero-duration clock samples. With a
/// one-second reporting interval the number of distinct nanosecond durations
/// is bounded by their sum, even when a synthetic clock repeatedly returns zero.
#[derive(Clone, Debug, Default)]
pub struct FrameTimeHistogram {
    counts: BTreeMap<Duration, u64>,
    samples: u64,
    elapsed: Duration,
}

impl FrameTimeHistogram {
    pub fn record(&mut self, duration: Duration) {
        *self.counts.entry(duration).or_default() += 1;
        self.samples += 1;
        self.elapsed = self.elapsed.saturating_add(duration);
    }

    pub fn mean_ms(&self) -> Option<f64> {
        (self.samples > 0).then(|| self.elapsed.as_secs_f64() * 1000. / self.samples as f64)
    }

    /// Use the existing stress benchmark's upper order statistic for each percentile.
    pub fn distribution(&self) -> Option<FrameTimeDistribution> {
        let maximum = *self.counts.last_key_value()?.0;
        let ranks = [50_u128, 95, 99]
            .map(|p| ((u128::from(self.samples) * p / 100) as u64).min(self.samples - 1));
        let mut values = [Duration::ZERO; 3];
        let mut bins = [0; 5];
        let mut seen = 0;
        for (&duration, &count) in &self.counts {
            let next = seen + count;
            for (i, &rank) in ranks.iter().enumerate() {
                if (seen..next).contains(&rank) {
                    values[i] = duration;
                }
            }
            let bin =
                FRAME_BUDGET_LIMITS_US.partition_point(|&us| duration > Duration::from_micros(us));
            bins[bin] += count;
            seen = next;
        }
        Some(FrameTimeDistribution {
            samples: self.samples,
            p50: values[0],
            p95: values[1],
            p99: values[2],
            maximum,
            bins,
        })
    }
}

/// Aggregate measurements for one completed reporting interval.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameStatistics {
    pub frames: u32,
    pub frames_per_second: f64,
    pub average_frame_ms: f64,
    pub maximum_frame_ms: f64,
}

/// Collects frame timings without depending on a renderer or native clock.
#[derive(Clone, Debug)]
pub struct FrameStats {
    interval: Duration,
    histogram: FrameTimeHistogram,
    latest: Option<FrameTimeDistribution>,
}

impl FrameStats {
    /// Creates a collector with a nonzero reporting interval.
    ///
    /// # Panics
    ///
    /// Panics if `interval` is zero.
    pub fn new(interval: Duration) -> Self {
        assert!(
            !interval.is_zero(),
            "frame statistics interval must be positive"
        );
        Self {
            interval,
            histogram: FrameTimeHistogram::default(),
            latest: None,
        }
    }

    /// Records a frame and returns statistics when the interval completes.
    pub fn record(&mut self, frame_time: Duration) -> Option<FrameStatistics> {
        self.histogram.record(frame_time);
        if self.histogram.elapsed < self.interval {
            return None;
        }
        let histogram = std::mem::take(&mut self.histogram);
        let distribution = histogram.distribution()?;
        let statistics = FrameStatistics {
            frames: histogram.samples.min(u64::from(u32::MAX)) as u32,
            frames_per_second: histogram.samples as f64 / histogram.elapsed.as_secs_f64(),
            average_frame_ms: histogram.mean_ms()?,
            maximum_frame_ms: distribution.maximum.as_secs_f64() * 1000.,
        };
        self.latest = Some(distribution);
        Some(statistics)
    }

    /// Most recently completed interval, retained while the next interval fills.
    pub fn latest_distribution(&self) -> Option<FrameTimeDistribution> {
        self.latest
    }
}

impl Default for FrameStats {
    fn default() -> Self {
        Self::new(Duration::from_secs(1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_only_after_a_complete_interval() {
        let mut stats = FrameStats::new(Duration::from_secs(1));
        assert_eq!(stats.record(Duration::from_millis(250)), None);
        assert_eq!(stats.record(Duration::from_millis(250)), None);
        assert_eq!(stats.record(Duration::from_millis(250)), None);

        let report = stats.record(Duration::from_millis(250)).unwrap();

        assert_eq!(report.frames, 4);
        assert_eq!(report.frames_per_second, 4.0);
        assert_eq!(report.average_frame_ms, 250.0);
        assert_eq!(report.maximum_frame_ms, 250.0);
        assert_eq!(stats.record(Duration::from_millis(100)), None);
    }

    #[test]
    fn timings_preserve_exact_budget_edges_hitches_and_existing_percentile_convention() {
        let mut hist = FrameTimeHistogram::default();
        assert!(hist.distribution().is_none());
        assert!(hist.mean_ms().is_none());
        for us in [
            50_001, 33_300, 8_300, 50_000, 16_700, 0, 8_301, 16_701, 33_301, 9_000,
        ] {
            hist.record(Duration::from_micros(us));
        }
        let dist = hist.distribution().unwrap();
        assert_eq!(dist.samples, 10);
        assert_eq!(dist.bins, [2, 3, 2, 2, 1]);
        assert_eq!(dist.p50, Duration::from_micros(16_701));
        assert_eq!(dist.p99, Duration::from_micros(50_001));

        let mut stats = FrameStats::new(Duration::from_millis(100));
        for _ in 0..99 {
            stats.record(Duration::ZERO);
        }
        stats.record(Duration::from_millis(100)).unwrap();
        let old = stats.latest_distribution().unwrap();
        assert_eq!(old.p95, Duration::ZERO);
        assert_eq!(old.p99, Duration::from_millis(100));
        assert_eq!(stats.record(Duration::from_millis(40)), None);
        assert_eq!(stats.latest_distribution(), Some(old));
        stats.record(Duration::from_millis(60)).unwrap();
        let new = stats.latest_distribution().unwrap();
        assert_eq!(new.samples, 2);
        assert_eq!(new.bins, [0, 0, 0, 1, 1]);
    }

    #[test]
    fn tracks_maximum_and_average_independently() {
        let mut stats = FrameStats::new(Duration::from_millis(100));

        assert_eq!(stats.record(Duration::from_millis(40)), None);
        let report = stats
            .record(Duration::from_millis(60))
            .expect("the second frame should complete the interval");

        assert_eq!(report.frames, 2);
        assert_eq!(report.average_frame_ms, 50.0);
        assert_eq!(report.maximum_frame_ms, 60.0);
    }

    #[test]
    #[should_panic(expected = "frame statistics interval must be positive")]
    fn zero_interval_is_rejected() {
        let _ = FrameStats::new(Duration::ZERO);
    }
}
