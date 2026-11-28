//! Write each native presentation during the run. Quantiles are computed after the timer stops.
use super::Frame;
use std::{
    fs::File,
    io::{self, BufRead, BufReader, BufWriter, Write},
    path::{Path, PathBuf},
};

pub(super) struct NativeTrace {
    path: PathBuf,
    writer: BufWriter<File>,
    pub frames: usize,
    pub min_skinned: Option<usize>,
    pub max_skinned: Option<usize>,
    pub complete_geometry: bool,
}

impl NativeTrace {
    pub fn create(folder: &Path) -> io::Result<Self> {
        let path = folder.join("native-frames.csv");
        let mut writer = BufWriter::with_capacity(256 * 1024, File::create_new(&path)?);
        writeln!(
            writer,
            "tick,interval_ns,west,east,residency_changes,draw_calls,triangles,visible_skinned_primitives"
        )?;
        Ok(Self {
            path,
            writer,
            frames: 0,
            min_skinned: None,
            max_skinned: None,
            complete_geometry: true,
        })
    }

    pub fn record(&mut self, frame: Frame) -> io::Result<()> {
        writeln!(
            self.writer,
            "{},{},{},{},{},{},{},{}",
            frame.tick,
            frame.elapsed.as_nanos(),
            u8::from(frame.resident[0]),
            u8::from(frame.resident[1]),
            frame.changes,
            frame.draws,
            frame.triangles,
            frame.skinned
        )?;
        self.frames += 1;
        self.min_skinned = Some(
            self.min_skinned
                .map_or(frame.skinned, |n| n.min(frame.skinned)),
        );
        self.max_skinned = Some(
            self.max_skinned
                .map_or(frame.skinned, |n| n.max(frame.skinned)),
        );
        self.complete_geometry &= frame.draws != 0 && frame.triangles != 0;
        Ok(())
    }

    pub fn intervals(&mut self) -> io::Result<(Vec<f64>, Vec<f64>)> {
        self.writer.flush()?;
        let reader = BufReader::new(File::open(&self.path)?);
        let mut all = Vec::with_capacity(self.frames);
        let mut crossings = Vec::new();
        for line in reader.lines().skip(1) {
            let line = line?;
            let mut fields = line.split(',');
            let nanos = fields.nth(1).and_then(|s| s.parse::<u64>().ok());
            let changes = fields.nth(2).and_then(|s| s.parse::<usize>().ok());
            let (Some(nanos), Some(changes)) = (nanos, changes) else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid native frame trace",
                ));
            };
            let ms = nanos as f64 / 1_000_000.;
            all.push(ms);
            if changes > 0 {
                crossings.push(ms);
            }
        }
        if all.len() != self.frames {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "incomplete native frame trace",
            ));
        }
        Ok((all, crossings))
    }
}
