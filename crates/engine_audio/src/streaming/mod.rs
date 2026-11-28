//! Bounded asynchronous decoding transport. No file/codec work in read_frames.
mod ogg;
mod wave;
use std::{
    collections::VecDeque,
    fs::OpenOptions,
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

pub(super) trait ReadSeek: Read + Seek + Send {}
impl<T: Read + Seek + Send> ReadSeek for T {}
pub(super) type Input = BufReader<Box<dyn ReadSeek>>;
const IO_BYTES: usize = 64 * 1024;
pub(super) const PACKET_LIMIT: usize = 1024 * 1024;
pub(super) const PAGE_LIMIT: usize = 65307;
pub(super) const CODEC_BUDGET: usize = 128 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum StreamError {
    #[error(
        "stream configuration requires 1024..65536 ring frames, valid prefill and 1byte..2GiB input limit"
    )]
    Settings,
    #[error("audio stream input: {0}")]
    Input(String),
    #[error("audio stream container/codec: {0}")]
    Format(String),
    #[error("audio stream resource limit: {0}")]
    Limit(&'static str),
    #[error("audio stream is stopped or unavailable")]
    Stopped,
    #[error("audio stream synchronization failed")]
    Synchronization,
}
pub(super) fn format(message: impl std::fmt::Display) -> StreamError {
    StreamError::Format(message.to_string().chars().take(1024).collect())
}
fn input_error(message: impl std::fmt::Display) -> StreamError {
    StreamError::Input(message.to_string().chars().take(1024).collect())
}
impl From<io::Error> for StreamError {
    fn from(e: io::Error) -> Self {
        input_error(e)
    }
}

/// Sources are moved to the decoding worker. Shared views are retained without a full copy.
pub struct AudioStreamSource(Source);
enum Source {
    File(PathBuf),
    Shared(Arc<dyn AsRef<[u8]> + Send + Sync>),
    Reader(Box<dyn ReadSeek>),
    AccountedReader(Box<dyn ReadSeek>, u64),
}
impl AudioStreamSource {
    pub fn file(path: impl AsRef<Path>) -> Self {
        Self(Source::File(path.as_ref().to_path_buf()))
    }
    pub fn shared(bytes: impl AsRef<[u8]> + Send + Sync + 'static) -> Self {
        Self(Source::Shared(Arc::new(bytes)))
    }
    /// Provider-declared retention must include the entire backing allocation/map,
    /// even when the supplied immutable view covers only one packed blob.
    pub fn shared_accounted(
        bytes: impl AsRef<[u8]> + Send + Sync + 'static,
        retained_bytes: usize,
    ) -> Result<Self, StreamError> {
        if retained_bytes < bytes.as_ref().len() {
            return Err(StreamError::Limit("declared backing smaller than view"));
        }
        Ok(Self::accounted_reader(
            Memory {
                bytes: Arc::new(bytes),
                position: 0,
            },
            retained_bytes as u64,
        ))
    }
    pub fn reader(reader: impl Read + Seek + Send + 'static) -> Self {
        Self(Source::Reader(Box::new(reader)))
    }
    pub(crate) fn accounted_reader(
        reader: impl Read + Seek + Send + 'static,
        retained_bytes: u64,
    ) -> Self {
        Self(Source::AccountedReader(Box::new(reader), retained_bytes))
    }
    fn open(self, config: AudioStreamSettings) -> Result<(Input, u64, u64, bool), StreamError> {
        let untracked = matches!(&self.0, Source::Reader(_));
        let (reader, resident): (Box<dyn ReadSeek>, u64) = match self.0 {
            Source::File(path) => {
                let mut options = OpenOptions::new();
                options.read(true);
                #[cfg(windows)]
                {
                    use std::os::windows::fs::OpenOptionsExt;
                    options.share_mode(1 | 4);
                }
                (Box::new(options.open(path).map_err(input_error)?), 0)
            }
            Source::Shared(bytes) => {
                let len = bytes.as_ref().as_ref().len() as u64;
                (Box::new(Memory { bytes, position: 0 }), len)
            }
            Source::Reader(reader) => (reader, 0),
            Source::AccountedReader(reader, bytes) => (reader, bytes),
        };
        let mut reader = BufReader::with_capacity(IO_BYTES, reader);
        let len = reader.seek(SeekFrom::End(0))?;
        reader.seek(SeekFrom::Start(0))?;
        if len == 0 || len > config.max_input_bytes {
            return Err(StreamError::Limit("compressed input length"));
        }
        Ok((reader, len, resident, untracked))
    }
}

/// Validated/pinned source description, prepared on an asset/background worker.
/// Ogg preparation scans compressed packets, never the full decoded PCM.
#[derive(Clone)]
pub struct StreamAsset {
    input: Arc<Mutex<Input>>,
    info: AudioStreamInfo,
    length: u64,
    resident_bytes: usize,
}
impl StreamAsset {
    pub fn prepare(
        source: AudioStreamSource,
        settings: AudioStreamSettings,
    ) -> Result<Self, StreamError> {
        settings.validate()?;
        let (mut input, length, resident, untracked) = source.open(settings)?;
        if untracked {
            return Err(StreamError::Limit(
                "prepared source needs accounted backing",
            ));
        }
        let mut magic = [0; 4];
        input.read_exact(&mut magic)?;
        input.seek(SeekFrom::Start(0))?;
        let (input, info) = match &magic {
            b"RIFF" => {
                let decoder = wave::Wave::new(input, length)?;
                let info = decoder.info();
                (decoder.input, info)
            }
            b"OggS" => ogg::inspect(input, length)?,
            _ => return Err(format("expected WAV or Ogg Vorbis")),
        };
        let resident_bytes = usize::try_from(resident)
            .ok()
            .and_then(|v| v.checked_add(IO_BYTES + size_of::<Self>() + 64))
            .ok_or(StreamError::Limit("source backing overflow"))?;
        Ok(Self {
            input: Arc::new(Mutex::new(input)),
            info,
            length,
            resident_bytes,
        })
    }
    pub fn info(&self) -> AudioStreamInfo {
        self.info
    }
    pub fn retained_bytes(&self) -> usize {
        self.resident_bytes
    }
    pub(crate) fn source(&self) -> AudioStreamSource {
        AudioStreamSource::accounted_reader(
            Box::new(SharedReader {
                input: self.input.clone(),
                position: 0,
                length: self.length,
            }),
            self.resident_bytes as u64,
        )
    }
}
struct SharedReader {
    input: Arc<Mutex<Input>>,
    position: u64,
    length: u64,
}
impl Read for SharedReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let mut input = self
            .input
            .lock()
            .map_err(|_| io::Error::other("shared stream source poisoned"))?;
        input.seek(SeekFrom::Start(self.position))?;
        let count = input.read(out)?;
        self.position += count as u64;
        Ok(count)
    }
}
impl Seek for SharedReader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let target = match from {
            SeekFrom::Start(p) => i128::from(p),
            SeekFrom::Current(p) => i128::from(self.position) + i128::from(p),
            SeekFrom::End(p) => i128::from(self.length) + i128::from(p),
        };
        self.position =
            u64::try_from(target).map_err(|_| io::Error::other("invalid shared stream seek"))?;
        Ok(self.position)
    }
}
struct Memory {
    bytes: Arc<dyn AsRef<[u8]> + Send + Sync>,
    position: u64,
}
impl Read for Memory {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let bytes = self.bytes.as_ref().as_ref();
        let start = (self.position.min(bytes.len() as u64)) as usize;
        let n = out.len().min(bytes.len() - start);
        out[..n].copy_from_slice(&bytes[start..start + n]);
        self.position += n as u64;
        Ok(n)
    }
}
impl Seek for Memory {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let n = match from {
            SeekFrom::Start(n) => i128::from(n),
            SeekFrom::Current(n) => i128::from(self.position) + i128::from(n),
            SeekFrom::End(n) => self.bytes.as_ref().as_ref().len() as i128 + i128::from(n),
        };
        self.position = u64::try_from(n).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "negative/overflowing stream seek",
            )
        })?;
        Ok(self.position)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioStreamSettings {
    pub ring_frames: usize,
    pub prefill_frames: usize,
    pub max_input_bytes: u64,
    pub looping: bool,
}
impl Default for AudioStreamSettings {
    fn default() -> Self {
        Self {
            ring_frames: 16384,
            prefill_frames: 1024,
            max_input_bytes: 2 * 1024 * 1024 * 1024,
            looping: false,
        }
    }
}
impl AudioStreamSettings {
    pub fn validate(self) -> Result<(), StreamError> {
        if !(1024..=65536).contains(&self.ring_frames)
            || self.prefill_frames == 0
            || self.prefill_frames > self.ring_frames
            || !(1..=2 * 1024 * 1024 * 1024).contains(&self.max_input_bytes)
        {
            Err(StreamError::Settings)
        } else {
            Ok(())
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AudioStreamState {
    #[default]
    Opening,
    Buffering,
    Ready,
    Seeking,
    Ended,
    Failed,
    Stopped,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioStreamInfo {
    pub channels: u16,
    pub sample_rate: u32,
    pub total_frames: Option<u64>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioStreamStats {
    pub state: AudioStreamState,
    pub info: Option<AudioStreamInfo>,
    pub input_bytes: u64,
    pub shared_input_bytes: u64,
    pub reader_memory_untracked: bool,
    pub ring_capacity_frames: usize,
    pub ring_capacity_bytes: usize,
    pub buffered_frames: usize,
    pub peak_buffered_frames: usize,
    pub io_buffer_bytes: usize,
    pub compressed_packet_limit: usize,
    pub codec_working_reservation: usize,
    pub peak_decoded_packet_bytes: usize,
    pub decoded_frames: u64,
    pub produced_frames: u64,
    pub consumed_frames: u64,
    pub underflow_frames: u64,
    pub buffering_frames: u64,
    pub position_frame: u64,
    pub decoded_loops: u64,
    pub requested_epoch: u64,
    pub applied_epoch: u64,
    pub worker_exited: bool,
}
#[derive(Clone, Copy)]
struct Frame {
    value: [f32; 2],
    position: u64,
}
struct Ring {
    seek_target: u64,
    frames: VecDeque<Frame>,
    settings: AudioStreamSettings,
    stats: AudioStreamStats,
    pending: Option<(u64, u64)>,
    eof: bool,
    error: Option<Arc<str>>,
}
struct Control {
    stop: AtomicBool,
    looping: AtomicBool,
    owner: OnceLock<thread::Thread>,
}
impl Control {
    fn wake(&self) {
        if let Some(owner) = self.owner.get() {
            owner.unpark();
        }
    }
}
#[derive(Clone)]
pub struct AudioStreamHandle {
    control: Arc<Control>,
    ring: Weak<Mutex<Ring>>,
}
impl AudioStreamHandle {
    pub fn stop(&self) {
        self.control.stop.store(true, Ordering::Release);
        self.control.wake();
    }
    pub fn set_looping(&self, looping: bool) -> Result<(), StreamError> {
        self.set_looping_from(looping, None)
    }
    pub(crate) fn set_looping_at(&self, looping: bool, position: u64) -> Result<(), StreamError> {
        self.set_looping_from(looping, Some(position))
    }
    fn set_looping_from(&self, looping: bool, position: Option<u64>) -> Result<(), StreamError> {
        if self.control.stop.load(Ordering::Acquire) {
            return Err(StreamError::Stopped);
        }
        let ring = self.ring.upgrade().ok_or(StreamError::Stopped)?;
        let mut ring = ring.lock().map_err(|_| StreamError::Synchronization)?;
        if ring.stats.state == AudioStreamState::Failed {
            return Err(StreamError::Stopped);
        }
        if self.control.looping.load(Ordering::Acquire) == looping {
            return Ok(());
        }
        let epoch = ring
            .stats
            .requested_epoch
            .checked_add(1)
            .ok_or(StreamError::Limit("seek generation exhausted"))?;
        let position = if ring.stats.requested_epoch != ring.stats.applied_epoch {
            ring.seek_target
        } else {
            position.unwrap_or(ring.stats.position_frame)
        };
        ring.seek_target = position;
        ring.frames.clear();
        ring.eof = false;
        ring.pending = Some((epoch, position));
        ring.stats.requested_epoch = epoch;
        ring.stats.state = AudioStreamState::Seeking;
        self.control.looping.store(looping, Ordering::Release);
        drop(ring);
        self.control.wake();
        Ok(())
    }
    /// Supersedes an earlier seek and invalidates queued PCM before returning.
    pub fn seek_frame(&self, frame: u64) -> Result<u64, StreamError> {
        if self.control.stop.load(Ordering::Acquire) {
            return Err(StreamError::Stopped);
        }
        let ring = self.ring.upgrade().ok_or(StreamError::Stopped)?;
        let mut ring = ring.lock().map_err(|_| StreamError::Synchronization)?;
        if matches!(
            ring.stats.state,
            AudioStreamState::Failed | AudioStreamState::Stopped
        ) {
            return Err(StreamError::Stopped);
        }
        let epoch = ring
            .stats
            .requested_epoch
            .checked_add(1)
            .ok_or(StreamError::Limit("seek generation exhausted"))?;
        let target = ring
            .stats
            .info
            .and_then(|i| i.total_frames)
            .map_or(frame, |len| frame.min(len));
        ring.frames.clear();
        ring.pending = Some((epoch, target));
        ring.seek_target = target;
        ring.eof = false;
        ring.stats.requested_epoch = epoch;
        ring.stats.state = AudioStreamState::Seeking;
        drop(ring);
        self.control.wake();
        Ok(epoch)
    }
    pub fn stats(&self) -> Result<AudioStreamStats, StreamError> {
        let ring = self.ring.upgrade().ok_or(StreamError::Stopped)?;
        let ring = ring.lock().map_err(|_| StreamError::Synchronization)?;
        let mut stats = ring.stats;
        stats.buffered_frames = ring.frames.len();
        if self.control.stop.load(Ordering::Acquire) {
            stats.state = AudioStreamState::Stopped;
        }
        Ok(stats)
    }
    pub fn last_error(&self) -> Option<Arc<str>> {
        self.ring.upgrade()?.lock().ok()?.error.clone()
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AudioStreamRead {
    pub frames: usize,
    pub ended: bool,
    pub failed: bool,
    pub epoch: u64,
}
/// Owns the worker. Drop/close must run on an owner, never a PCM callback thread.
pub struct AudioStream {
    ring: Arc<Mutex<Ring>>,
    control: Arc<Control>,
    worker: Option<JoinHandle<()>>,
}
impl AudioStream {
    pub fn start(
        source: AudioStreamSource,
        settings: AudioStreamSettings,
    ) -> Result<Self, StreamError> {
        settings.validate()?;
        let mut frames = VecDeque::new();
        frames
            .try_reserve_exact(settings.ring_frames)
            .map_err(input_error)?;
        let bytes = frames.capacity() * size_of::<Frame>();
        let ring = Arc::new(Mutex::new(Ring {
            seek_target: 0,
            frames,
            settings,
            pending: None,
            eof: false,
            error: None,
            stats: AudioStreamStats {
                ring_capacity_frames: settings.ring_frames,
                ring_capacity_bytes: bytes,
                io_buffer_bytes: IO_BYTES,
                compressed_packet_limit: PACKET_LIMIT,
                codec_working_reservation: CODEC_BUDGET,
                ..Default::default()
            },
        }));
        let control = Arc::new(Control {
            stop: AtomicBool::new(false),
            looping: AtomicBool::new(settings.looping),
            owner: OnceLock::new(),
        });
        let owner_ring = ring.clone();
        let owner_control = control.clone();
        let worker = thread::Builder::new()
            .name("ube-audio-stream".into())
            .spawn(move || {
                let mut exit = WorkerExit {
                    ring: owner_ring.clone(),
                    normal: false,
                };
                let _ = owner_control.owner.set(thread::current());
                let result = run(source, settings, &owner_ring, &owner_control);
                if let Ok(mut ring) = owner_ring.lock() {
                    if let Err(error) = result {
                        ring.frames.clear();
                        ring.stats.state = AudioStreamState::Failed;
                        ring.error = Some(
                            error
                                .to_string()
                                .chars()
                                .take(1024)
                                .collect::<String>()
                                .into(),
                        );
                    }
                    if owner_control.stop.load(Ordering::Acquire) {
                        ring.frames.clear();
                        ring.stats.state = AudioStreamState::Stopped;
                    }
                    ring.stats.worker_exited = true;
                }
                exit.normal = true;
            })
            .map_err(input_error)?;
        Ok(Self {
            ring,
            control,
            worker: Some(worker),
        })
    }
    pub fn handle(&self) -> AudioStreamHandle {
        AudioStreamHandle {
            ring: Arc::downgrade(&self.ring),
            control: self.control.clone(),
        }
    }
    pub fn stats(&self) -> Result<AudioStreamStats, StreamError> {
        self.handle().stats()
    }
    /// Fills missing frames with silence; underflow does not advance source position.
    pub fn read_frames(&self, output: &mut [[f32; 2]]) -> Result<AudioStreamRead, StreamError> {
        output.fill([0.; 2]);
        let mut result = AudioStreamRead::default();
        for block in output.chunks_mut(256) {
            if self.control.stop.load(Ordering::Acquire) {
                result.ended = true;
                break;
            }
            let mut ring = self.ring.lock().map_err(|_| StreamError::Synchronization)?;
            result.epoch = ring.stats.applied_epoch;
            if ring.stats.state == AudioStreamState::Failed {
                result.failed = true;
                result.ended = true;
                break;
            }
            if matches!(
                ring.stats.state,
                AudioStreamState::Opening | AudioStreamState::Buffering | AudioStreamState::Seeking
            ) {
                ring.stats.buffering_frames = ring
                    .stats
                    .buffering_frames
                    .saturating_add(block.len() as u64);
                continue;
            }
            let mut count = 0;
            for target in block.iter_mut() {
                let Some(frame) = ring.frames.pop_front() else {
                    break;
                };
                *target = frame.value;
                ring.stats.position_frame = frame.position + 1;
                count += 1;
            }
            result.frames += count;
            ring.stats.consumed_frames = ring.stats.consumed_frames.saturating_add(count as u64);
            result.ended = ring.eof && ring.frames.is_empty();
            if result.ended {
                ring.stats.state = AudioStreamState::Ended;
            } else {
                ring.stats.underflow_frames = ring
                    .stats
                    .underflow_frames
                    .saturating_add((block.len() - count) as u64);
            }
            drop(ring);
            self.control.wake();
        }
        Ok(result)
    }
    pub fn close(&mut self) -> Result<(), StreamError> {
        self.handle().stop();
        if let Some(worker) = self.worker.take() {
            worker
                .join()
                .map_err(|_| format("stream worker panicked"))?;
        }
        Ok(())
    }
}
impl Drop for AudioStream {
    fn drop(&mut self) {
        if let Err(error) = self.close() {
            tracing::error!(%error,"audio stream shutdown failed");
        }
    }
}
struct WorkerExit {
    ring: Arc<Mutex<Ring>>,
    normal: bool,
}
impl Drop for WorkerExit {
    fn drop(&mut self) {
        if !self.normal
            && let Ok(mut ring) = self.ring.lock()
        {
            ring.frames.clear();
            ring.stats.state = AudioStreamState::Failed;
            ring.stats.worker_exited = true;
            ring.error = Some("audio stream worker stopped unexpectedly".into());
        }
    }
}

enum Decoder {
    Wave(wave::Wave),
    Ogg(Box<ogg::Vorbis>),
}
impl Decoder {
    fn new(mut input: Input, len: u64) -> Result<Self, StreamError> {
        input.seek(SeekFrom::Start(0))?;
        let mut magic = [0; 4];
        input.read_exact(&mut magic)?;
        input.seek(SeekFrom::Start(0))?;
        match &magic {
            b"RIFF" => Ok(Self::Wave(wave::Wave::new(input, len)?)),
            b"OggS" => Ok(Self::Ogg(Box::new(ogg::Vorbis::new(input, len)?))),
            _ => Err(format("expected WAV or single-stream Ogg Vorbis")),
        }
    }
    fn info(&self) -> AudioStreamInfo {
        match self {
            Self::Wave(v) => v.info(),
            Self::Ogg(v) => v.info(),
        }
    }
    fn frame(&mut self) -> Result<Option<[f32; 2]>, StreamError> {
        match self {
            Self::Wave(v) => v.frame(),
            Self::Ogg(v) => v.frame(),
        }
    }
    fn packet_bytes(&self) -> usize {
        match self {
            Self::Wave(_) => 0,
            Self::Ogg(v) => v.peak_packet_bytes,
        }
    }
    fn reset(self, len: u64) -> Result<Self, StreamError> {
        let input = match self {
            Self::Wave(v) => v.input,
            Self::Ogg(v) => v.into_input(),
        };
        Self::new(input, len)
    }
    fn wave_seek(&mut self, target: u64) -> Result<Option<u64>, StreamError> {
        match self {
            Self::Wave(v) => v.seek(target).map(Some),
            Self::Ogg(_) => Ok(None),
        }
    }
}
fn run(
    source: AudioStreamSource,
    settings: AudioStreamSettings,
    shared: &Mutex<Ring>,
    control: &Control,
) -> Result<(), StreamError> {
    if control.stop.load(Ordering::Acquire) {
        return Ok(());
    }
    let (input, len, resident, untracked) = source.open(settings)?;
    let mut decoder = Decoder::new(input, len)?;
    let base = decoder.info();
    {
        let mut ring = shared.lock().map_err(|_| StreamError::Synchronization)?;
        ring.stats.info = Some(base);
        ring.stats.input_bytes = len;
        ring.stats.shared_input_bytes = resident;
        ring.stats.reader_memory_untracked = untracked;
        if ring.pending.is_none() {
            ring.stats.state = AudioStreamState::Buffering;
        }
    }
    let mut epoch = 0;
    let mut position = 0;
    let mut ended = false;
    let mut known_total = base.total_frames;
    loop {
        if control.stop.load(Ordering::Acquire) {
            return Ok(());
        }
        let (pending, space) = {
            let mut ring = shared.lock().map_err(|_| StreamError::Synchronization)?;
            (
                ring.pending.take(),
                settings.ring_frames - ring.frames.len(),
            )
        };
        if let Some((next, target)) = pending {
            decoder = decoder.reset(len)?;
            if decoder.info().channels != base.channels
                || decoder.info().sample_rate != base.sample_rate
            {
                return Err(format("stream format changed during seek"));
            }
            position = 0;
            ended = false;
            epoch = next;
            if let Some(actual) = decoder.wave_seek(target)? {
                position = actual;
            } else {
                while position < target {
                    if control.stop.load(Ordering::Acquire) {
                        return Ok(());
                    }
                    if position.is_multiple_of(256) {
                        let ring = shared.lock().map_err(|_| StreamError::Synchronization)?;
                        if ring.stats.requested_epoch != epoch {
                            break;
                        }
                    }
                    if decoder.frame()?.is_none() {
                        known_total = decoder.info().total_frames.or(known_total);
                        ended = true;
                        break;
                    }
                    position += 1;
                    if position.is_multiple_of(256) {
                        let mut ring = shared.lock().map_err(|_| StreamError::Synchronization)?;
                        ring.stats.decoded_frames = ring.stats.decoded_frames.saturating_add(256);
                    }
                }
                let mut ring = shared.lock().map_err(|_| StreamError::Synchronization)?;
                ring.stats.decoded_frames =
                    ring.stats.decoded_frames.saturating_add(position % 256);
            }
            let mut ring = shared.lock().map_err(|_| StreamError::Synchronization)?;
            if ring.stats.requested_epoch != epoch {
                continue;
            }
            ring.stats.applied_epoch = epoch;
            ring.stats.position_frame = position;
            ring.stats.state = AudioStreamState::Buffering;
        }
        if space == 0 || ended && !control.looping.load(Ordering::Relaxed) {
            thread::park_timeout(Duration::from_millis(20));
            continue;
        }
        let mut batch = [Frame {
            value: [0.; 2],
            position: 0,
        }; 256];
        let mut count = 0;
        let mut decoded = 0;
        let mut loops = 0;
        while count < space.min(256) {
            if control.stop.load(Ordering::Acquire) {
                return Ok(());
            }
            if ended {
                if !control.looping.load(Ordering::Relaxed) {
                    break;
                }
                if position == 0 {
                    return Err(format("empty decoded stream cannot loop"));
                }
                decoder = decoder.reset(len)?;
                position = 0;
                ended = false;
                loops += 1;
            }
            match decoder.frame()? {
                Some(value) => {
                    batch[count] = Frame { value, position };
                    position += 1;
                    count += 1;
                    decoded += 1;
                }
                None => ended = true,
            }
        }
        let mut ring = shared.lock().map_err(|_| StreamError::Synchronization)?;
        ring.stats.decoded_frames = ring.stats.decoded_frames.saturating_add(decoded);
        ring.stats.peak_decoded_packet_bytes = ring
            .stats
            .peak_decoded_packet_bytes
            .max(decoder.packet_bytes());
        if ring.stats.requested_epoch != epoch {
            continue;
        }
        let mut info = decoder.info();
        known_total = info.total_frames.or(known_total);
        info.total_frames = known_total;
        ring.stats.info = Some(info);
        ring.eof = ended && !control.looping.load(Ordering::Relaxed);
        ring.stats.decoded_loops = ring.stats.decoded_loops.saturating_add(loops);
        ring.frames.extend(batch[..count].iter().copied());
        ring.stats.produced_frames = ring.stats.produced_frames.saturating_add(count as u64);
        ring.stats.peak_buffered_frames = ring.stats.peak_buffered_frames.max(ring.frames.len());
        if ring.eof || ring.frames.len() >= ring.settings.prefill_frames {
            ring.stats.state = if ring.eof && ring.frames.is_empty() {
                AudioStreamState::Ended
            } else {
                AudioStreamState::Ready
            };
        }
    }
}

#[cfg(test)]
mod tests;
