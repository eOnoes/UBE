//! Compare warmed and late asset ownership at the same point in the district cycle.
use std::{
    fs::File,
    io::{self, BufWriter, Write},
    path::Path,
};

#[derive(Default)]
struct Peaks {
    ticks: [usize; 8],
    usage: [[usize; 4]; 8],
}

impl Peaks {
    fn observe(&mut self, phase: usize, usage: [usize; 4]) {
        self.ticks[phase] += 1;
        for (peak, current) in self.usage[phase].iter_mut().zip(usage) {
            *peak = (*peak).max(current);
        }
    }
}

pub(super) struct AssetTrace {
    log: BufWriter<File>,
    ticks: usize,
    changes: usize,
    warm: Peaks,
    late: Peaks,
}

impl AssetTrace {
    pub fn create(folder: &Path) -> io::Result<Self> {
        let mut log = BufWriter::with_capacity(
            64 * 1024,
            File::create_new(folder.join("native-assets.csv"))?,
        );
        writeln!(log, "tick,seconds,changes,live,cached,cpu_bytes,gpu_bytes")?;
        Ok(Self {
            log,
            ticks: 0,
            changes: 0,
            warm: Peaks::default(),
            late: Peaks::default(),
        })
    }

    pub fn observe(
        &mut self,
        tick: u64,
        seconds: f64,
        duration: f64,
        changes: usize,
        stats: &engine::AssetStats,
    ) -> io::Result<()> {
        let usage = [stats.live, stats.cached, stats.cpu_bytes, stats.gpu_bytes];
        // Each of four ordered changes has a transition tick and subsequent steady ticks.
        let phase = changes % 4 * 2 + usize::from(changes != self.changes);
        if (60.0..180.0).contains(&seconds) {
            self.warm.observe(phase, usage);
        }
        if seconds >= duration - 180.0 {
            self.late.observe(phase, usage);
        }
        writeln!(
            self.log,
            "{tick},{seconds},{changes},{},{},{},{}",
            usage[0], usage[1], usage[2], usage[3]
        )?;
        self.changes = changes;
        self.ticks += 1;
        Ok(())
    }

    pub fn finish(&mut self) -> io::Result<()> {
        self.log.flush()
    }

    pub fn ticks(&self) -> usize {
        self.ticks
    }

    pub fn bounds(&self) -> ([usize; 4], bool) {
        let mut ceiling = [0usize; 4];
        let mut bounded = true;
        for phase in 0..8 {
            bounded &= self.warm.ticks[phase] > 0 && self.late.ticks[phase] > 0;
            for (i, high) in ceiling.iter_mut().enumerate() {
                *high = (*high).max(self.warm.usage[phase][i]);
                bounded &= self.late.usage[phase][i] <= self.warm.usage[phase][i];
            }
        }
        (ceiling, bounded)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn peaks_compare_each_steady_and_transition_tick_separately() {
        let folder = std::env::temp_dir().join(format!(
            "ube-asset-peaks-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&folder).unwrap();
        let mut trace = AssetTrace::create(&folder).unwrap();
        for phase in 0..8 {
            let usage = [3, phase % 2, 100 + 32 * (phase % 2), 64];
            trace.warm.observe(phase, usage);
            trace.late.observe(phase, usage);
        }
        assert_eq!(trace.bounds(), ([3, 1, 132, 64], true));
        trace.late.observe(2, [3, 1, 132, 64]);
        assert!(!trace.bounds().1);
        drop(trace);
        std::fs::remove_file(folder.join("native-assets.csv")).unwrap();
        std::fs::remove_dir(folder).unwrap();
    }
}
