use super::*;
use std::io::BufWriter;
const MAX_LINE: usize = 256 * 1024;
#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "data",
    rename_all = "snake_case",
    deny_unknown_fields
)]
enum Record {
    #[serde(rename = "live_header")]
    Header(Header),
    #[serde(rename = "live_tick")]
    Tick(Frame),
    #[serde(rename = "live_end")]
    End { ticks: usize, sha256: String },
}
pub(super) struct Writer {
    file: BufWriter<File>,
    hash: Sha256,
    bytes: usize,
}
impl Writer {
    pub fn new(path: &Path) -> Result<Self, PlaytestError> {
        Ok(Self {
            file: BufWriter::new(OpenOptions::new().write(true).create_new(true).open(path)?),
            hash: Sha256::new(),
            bytes: 0,
        })
    }
    fn write(&mut self, record: &Record) -> Result<(), PlaytestError> {
        let mut bytes = serde_json::to_vec(record)?;
        bytes.push(b'\n');
        if bytes.len() > MAX_LINE || bytes.len() > MAX_PLAYTEST_BYTES.saturating_sub(self.bytes) {
            return Err(invalid("live trace line/file budget exceeded"));
        }
        self.file.write_all(&bytes)?;
        self.hash.update(&bytes);
        self.bytes += bytes.len();
        Ok(())
    }
    pub fn header(&mut self, header: &Header) -> Result<(), PlaytestError> {
        self.write(&Record::Header(header.clone()))
    }
    pub fn tick(&mut self, frame: &Frame) -> Result<(), PlaytestError> {
        self.write(&Record::Tick(frame.clone()))
    }
    pub fn finish(mut self, ticks: usize) -> Result<String, PlaytestError> {
        self.write(&Record::End {
            ticks,
            sha256: format!("{:x}", self.hash.clone().finalize()),
        })?;
        self.file.flush()?;
        self.file.get_ref().sync_all()?;
        Ok(format!("{:x}", self.hash.finalize()))
    }
}
pub(super) struct Tape {
    pub header: Header,
    pub frames: Vec<Frame>,
    pub digest: String,
}
pub(super) fn load(path: &Path, identity: &Identity) -> Result<Tape, PlaytestError> {
    let bytes = read_limited(path)?;
    if bytes.last() != Some(&b'\n') {
        return Err(invalid("incomplete live trace"));
    }
    let mut lines = bytes.split_inclusive(|b| *b == b'\n');
    let first = lines.next().ok_or_else(|| invalid("missing live header"))?;
    if first.len() > MAX_LINE {
        return Err(invalid("live trace line budget exceeded"));
    }
    let Record::Header(header) = serde_json::from_slice(first)? else {
        return Err(invalid("missing live header"));
    };
    if header.version != VERSION
        || header.step_nanos != PLAYTEST_STEP_NANOS
        || header.sample_version != crate::SimulationTick::ALGORITHM_VERSION
        || header.identity != *identity
        || header.ticks == 0
        || header.ticks > MAX_PLAYTEST_TICKS
    {
        return Err(invalid(
            "live trace version/build/assets/settings/seed identity mismatch",
        ));
    }
    header.initial.validate()?;
    let mut hash = Sha256::new();
    hash.update(first);
    let mut frames = Vec::new();
    let mut ended = false;
    for line in lines {
        if ended || line.len() > MAX_LINE {
            return Err(invalid("live trace extra record or oversized line"));
        }
        match serde_json::from_slice::<Record>(line)? {
            Record::Tick(frame) => {
                if frames.len() >= header.ticks || frame.tick != frames.len() as u64 + 1 {
                    return Err(invalid("noncontiguous live ticks"));
                }
                super::validate_viewport_aspect(frame.viewport_aspect)?;
                frame.input.validate()?;
                frame.after.validate()?;
                hash.update(line);
                frames.push(frame);
            }
            Record::End { ticks, sha256 } => {
                if ticks != header.ticks
                    || frames.len() != ticks
                    || sha256 != format!("{:x}", hash.clone().finalize())
                {
                    return Err(invalid("live footer count/hash mismatch"));
                }
                ended = true;
            }
            Record::Header(_) => return Err(invalid("duplicate live header")),
        }
    }
    if !ended {
        return Err(invalid("live footer missing"));
    }
    Ok(Tape {
        header,
        frames,
        digest: digest(&bytes),
    })
}
