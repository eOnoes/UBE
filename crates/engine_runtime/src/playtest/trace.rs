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
    Header(Header),
    Tick(Frame),
    End(End),
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Header {
    version: u32,
    engine_version: String,
    build: String,
    scenario: String,
    step_nanos: u64,
    frames: usize,
    seed: u64,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Frame {
    pub tick: u64,
    pub input: ReplayInput,
    pub player: RecordedPlayer,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct End {
    frames: usize,
    sha256: String,
}
pub(super) struct Writer {
    file: BufWriter<std::fs::File>,
    hash: Sha256,
    bytes: usize,
    count: usize,
    expected: usize,
}
impl Writer {
    pub fn new(
        path: &Path,
        build: &str,
        scenario: &str,
        frames: usize,
        seed: u64,
    ) -> Result<Self, PlaytestError> {
        let file = OpenOptions::new().write(true).create_new(true).open(path)?;
        let mut s = Self {
            file: BufWriter::new(file),
            hash: Sha256::new(),
            bytes: 0,
            count: 0,
            expected: frames,
        };
        s.write(
            &Record::Header(Header {
                version: PLAYTEST_VERSION,
                engine_version: env!("CARGO_PKG_VERSION").into(),
                build: build.into(),
                scenario: scenario.into(),
                step_nanos: PLAYTEST_STEP_NANOS,
                frames,
                seed,
            }),
            true,
        )?;
        Ok(s)
    }
    fn write(&mut self, value: &Record, hashed: bool) -> Result<(), PlaytestError> {
        let mut line = serde_json::to_vec(value)?;
        line.push(b'\n');
        if line.len() > MAX_LINE || line.len() > MAX_PLAYTEST_BYTES.saturating_sub(self.bytes) {
            return Err(invalid("trace line/file budget exceeded"));
        }
        self.file.write_all(&line)?;
        self.bytes += line.len();
        if hashed {
            self.hash.update(&line);
        }
        Ok(())
    }
    pub fn tick(
        &mut self,
        tick: u64,
        input: &ReplayInput,
        player: &RecordedPlayer,
    ) -> Result<(), PlaytestError> {
        if tick != self.count as u64 + 1 || self.count >= self.expected {
            return Err(invalid("non-contiguous recording"));
        }
        self.write(
            &Record::Tick(Frame {
                tick,
                input: input.clone(),
                player: player.clone(),
            }),
            true,
        )?;
        self.count += 1;
        Ok(())
    }
    pub fn finish(mut self) -> Result<String, PlaytestError> {
        if self.count != self.expected {
            return Err(invalid("incomplete recording"));
        }
        let digest = format!("{:x}", self.hash.clone().finalize());
        self.write(
            &Record::End(End {
                frames: self.count,
                sha256: digest.clone(),
            }),
            false,
        )?;
        let mut footer = serde_json::to_vec(&Record::End(End {
            frames: self.count,
            sha256: digest,
        }))?;
        footer.push(b'\n');
        self.hash.update(&footer);
        self.file.flush()?;
        self.file.get_ref().sync_all()?;
        Ok(format!("{:x}", self.hash.finalize()))
    }
}
pub(super) struct Tape {
    pub frames: Vec<Frame>,
    pub digest: String,
}
pub(super) fn load(
    path: &Path,
    build: &str,
    scenario: &str,
    count: usize,
    seed: u64,
) -> Result<Tape, PlaytestError> {
    let bytes = read_limited(path)?;
    if bytes.last() != Some(&b'\n') {
        return Err(invalid("trace missing complete final line"));
    }
    let mut lines = bytes.split_inclusive(|b| *b == b'\n');
    let first = lines
        .next()
        .ok_or_else(|| invalid("trace header missing"))?;
    if first.len() > MAX_LINE {
        return Err(invalid("trace line too long"));
    }
    let Record::Header(header) = serde_json::from_slice(first)? else {
        return Err(invalid("first record must be header"));
    };
    if header.version != PLAYTEST_VERSION
        || header.engine_version != env!("CARGO_PKG_VERSION")
        || header.step_nanos != PLAYTEST_STEP_NANOS
        || header.build != build
        || header.scenario != scenario
        || header.frames != count
        || header.seed != seed
        || count == 0
        || count > MAX_PLAYTEST_TICKS
    {
        return Err(invalid(
            "trace version/build/scenario/settings/tick-count identity mismatch",
        ));
    }
    let mut hash = Sha256::new();
    hash.update(first);
    let mut frames = Vec::new();
    let mut ended = None;
    for line in lines {
        if line.len() > MAX_LINE {
            return Err(invalid("trace line too long"));
        }
        if ended.is_some() {
            return Err(invalid("records after trace footer"));
        }
        match serde_json::from_slice::<Record>(line)? {
            Record::Tick(frame) => {
                if frame.tick != frames.len() as u64 + 1 || frames.len() >= count {
                    return Err(invalid("non-contiguous/excess trace tick"));
                }
                frame.input.validate()?;
                frame.player.validate()?;
                hash.update(line);
                frames.push(frame);
            }
            Record::End(end) => {
                let got = format!("{:x}", hash.clone().finalize());
                if frames.len() != count || end.frames != count || end.sha256 != got {
                    return Err(invalid("incomplete trace or SHA256 mismatch"));
                }
                hash.update(line);
                ended = Some(format!("{:x}", hash.clone().finalize()));
            }
            Record::Header(_) => return Err(invalid("duplicate trace header")),
        }
    }
    let digest = ended.ok_or_else(|| invalid("trace footer missing"))?;
    Ok(Tape { frames, digest })
}
