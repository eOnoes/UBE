use super::*;
use crate::streaming::{
    AudioStream, AudioStreamHandle, AudioStreamSettings, AudioStreamState, StreamAsset,
};
use std::{
    sync::mpsc::{self, SyncSender, TrySendError},
    thread::{self, JoinHandle},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StreamLimits {
    pub max_streams: usize,
    pub max_reserved_bytes: usize,
}
impl Default for StreamLimits {
    fn default() -> Self {
        Self {
            max_streams: 4,
            max_reserved_bytes: 768 * 1024 * 1024,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("stream limits require 1..16 streams and 1byte..2GiB reservation budget")]
pub struct StreamLimitsError;
impl StreamLimits {
    pub fn validate(self) -> Result<(), StreamLimitsError> {
        if !(1..=16).contains(&self.max_streams)
            || !(1..=2 * 1024 * 1024 * 1024).contains(&self.max_reserved_bytes)
        {
            Err(StreamLimitsError)
        } else {
            Ok(())
        }
    }
}
#[derive(Default)]
struct BudgetState {
    closed: bool,
    count: usize,
    bytes: usize,
    failures: u64,
}
struct Budget {
    limits: StreamLimits,
    state: Mutex<BudgetState>,
}
struct Reservation {
    budget: Arc<Budget>,
    bytes: usize,
}
impl Drop for Reservation {
    fn drop(&mut self) {
        if let Ok(mut b) = self.budget.state.lock() {
            b.count = b.count.saturating_sub(1);
            b.bytes = b.bytes.saturating_sub(self.bytes);
        }
    }
}
struct Job {
    stream: AudioStream,
    _reservation: Reservation,
}
struct Worker {
    sender: SyncSender<Job>,
    join: JoinHandle<()>,
}
pub(super) struct Cleanup {
    shutdown_gate: Mutex<()>,
    budget: Arc<Budget>,
    worker: Mutex<Option<Worker>>,
    emergency: Mutex<Vec<Job>>,
}
impl Cleanup {
    pub fn new(limits: StreamLimits) -> Result<Self, VoiceError> {
        limits
            .validate()
            .map_err(|e| VoiceError::Allocation(e.to_string()))?;
        let mut emergency = Vec::new();
        emergency
            .try_reserve_exact(limits.max_streams)
            .map_err(|e| VoiceError::Allocation(e.to_string()))?;
        Ok(Self {
            shutdown_gate: Mutex::new(()),
            budget: Arc::new(Budget {
                limits,
                state: Mutex::new(Default::default()),
            }),
            worker: Mutex::new(None),
            emergency: Mutex::new(emergency),
        })
    }
    pub fn stats(&self) -> (usize, usize, u64) {
        self.budget
            .state
            .lock()
            .map(|s| (s.count, s.bytes, s.failures))
            .unwrap_or((0, 0, 1))
    }
    fn reserve(&self, bytes: usize) -> Result<Reservation, VoiceError> {
        let mut b = self
            .budget
            .state
            .lock()
            .map_err(|_| VoiceError::Unavailable)?;
        if b.closed {
            return Err(VoiceError::Unavailable);
        }
        if b.count >= self.budget.limits.max_streams {
            return Err(VoiceError::Streams);
        }
        if bytes
            > self
                .budget
                .limits
                .max_reserved_bytes
                .saturating_sub(b.bytes)
        {
            return Err(VoiceError::Memory);
        }
        b.count += 1;
        b.bytes += bytes;
        Ok(Reservation {
            budget: self.budget.clone(),
            bytes,
        })
    }
    fn ensure(&self) -> Result<(), VoiceError> {
        let mut worker = self.worker.lock().map_err(|_| VoiceError::Unavailable)?;
        if self
            .budget
            .state
            .lock()
            .map_err(|_| VoiceError::Unavailable)?
            .closed
        {
            return Err(VoiceError::Unavailable);
        }
        if let Some(w) = worker.as_ref() {
            return if w.join.is_finished() {
                Err(VoiceError::Unavailable)
            } else {
                Ok(())
            };
        }
        let (sender, receiver) = mpsc::sync_channel::<Job>(self.budget.limits.max_streams);
        let budget = self.budget.clone();
        let join = thread::Builder::new()
            .name("ube-audio-retire".into())
            .spawn(move || {
                while let Ok(mut job) = receiver.recv() {
                    if job.stream.close().is_err()
                        && let Ok(mut b) = budget.state.lock()
                    {
                        b.failures = b.failures.saturating_add(1);
                    }
                    drop(job); // AudioStream is dropped/joined before its reservation.
                }
            })
            .map_err(|e| VoiceError::Allocation(format!("spawn stream retirement worker: {e}")))?;
        *worker = Some(Worker { sender, join });
        Ok(())
    }
    fn retire(&self, stream: AudioStream, reservation: Reservation) {
        stream.handle().stop();
        let job = Job {
            stream,
            _reservation: reservation,
        };
        let result = match self.worker.lock() {
            Ok(worker) => {
                if let Some(worker) = worker.as_ref() {
                    worker.sender.try_send(job)
                } else {
                    Err(TrySendError::Disconnected(job))
                }
            }
            Err(_) => Err(TrySendError::Disconnected(job)),
        };
        match result {
            Ok(()) => {}
            Err(TrySendError::Full(job) | TrySendError::Disconnected(job)) => {
                if let Ok(mut b) = self.budget.state.lock()
                    && !b.closed
                {
                    b.failures = b.failures.saturating_add(1);
                }
                if let Ok(mut failed) = self.emergency.lock() {
                    failed.push(job);
                }
            }
        }
    }
    pub fn shutdown(&self) {
        let Ok(_gate) = self.shutdown_gate.lock() else {
            return;
        };
        if let Ok(mut b) = self.budget.state.lock() {
            b.closed = true;
        }
        let worker = self.worker.lock().ok().and_then(|mut w| w.take());
        if let Some(worker) = worker {
            drop(worker.sender);
            if worker.join.join().is_err()
                && let Ok(mut b) = self.budget.state.lock()
            {
                b.failures = b.failures.saturating_add(1);
            }
        }
        loop {
            let job = self.emergency.lock().ok().and_then(|mut jobs| jobs.pop());
            if let Some(mut job) = job {
                if job.stream.close().is_err()
                    && let Ok(mut b) = self.budget.state.lock()
                {
                    b.failures = b.failures.saturating_add(1);
                }
                drop(job);
                continue;
            }
            if self.stats().0 == 0 {
                break;
            }
            thread::park_timeout(Duration::from_millis(1));
        }
    }
}
impl Drop for Cleanup {
    fn drop(&mut self) {
        self.shutdown();
    }
}

pub(super) struct StreamVoice {
    owner: Option<AudioStream>,
    reservation: Option<Reservation>,
    cleanup: Arc<Cleanup>,
    pub handle: AudioStreamHandle,
    pub info: crate::streaming::AudioStreamInfo,
    cache: [[f32; 2]; 256],
    index: usize,
    length: usize,
    current: Option<[f32; 2]>,
    next: Option<[f32; 2]>,
    epoch: u64,
    ready: bool,
    eof: bool,
    failed: bool,
    error: Option<Arc<str>>,
    phase: f64,
    pending: usize,
    dirty: bool,
    pub position: f64,
}
impl StreamVoice {
    pub fn start(
        asset: &StreamAsset,
        mut settings: AudioStreamSettings,
        looping: bool,
        cleanup: Arc<Cleanup>,
    ) -> Result<Self, VoiceError> {
        settings.validate()?;
        settings.looping = looping;
        let bytes = asset
            .retained_bytes()
            .checked_add(
                settings.ring_frames * 16
                    + 64 * 1024
                    + 1024 * 1024
                    + 65307
                    + 128 * 1024 * 1024
                    + 2 * 1024 * 1024
                    + 16384,
            )
            .ok_or(VoiceError::Memory)?;
        let reservation = cleanup.reserve(bytes)?;
        cleanup.ensure()?;
        let owner = AudioStream::start(asset.source(), settings)?;
        let handle = owner.handle();
        Ok(Self {
            owner: Some(owner),
            reservation: Some(reservation),
            cleanup,
            handle,
            info: asset.info(),
            cache: [[0.; 2]; 256],
            index: 0,
            length: 0,
            current: None,
            next: None,
            epoch: 0,
            ready: false,
            eof: false,
            failed: false,
            error: None,
            phase: 0.,
            pending: 0,
            dirty: false,
            position: 0.,
        })
    }
    pub fn audible(&self) -> bool {
        self.ready && !self.failed
    }
    pub fn failed(&self) -> bool {
        self.failed
    }
    pub fn error(&self) -> Option<Arc<str>> {
        self.error.clone()
    }
    pub fn fail(&mut self) {
        self.failed = true;
    }
    pub fn prepare(&mut self, render: bool) -> Result<(), VoiceError> {
        if render && self.dirty {
            self.handle.seek_frame(self.position as u64)?;
            self.dirty = false;
        }
        let stats = self.handle.stats()?;
        if stats.state == AudioStreamState::Failed {
            self.failed = true;
            self.error = self.handle.last_error();
            return Ok(());
        }
        if let Some(info) = stats.info
            && (info.channels != self.info.channels
                || info.sample_rate != self.info.sample_rate
                || info.total_frames.is_some() && info.total_frames != self.info.total_frames)
        {
            self.failed = true;
            return Ok(());
        }
        if self.epoch != stats.requested_epoch {
            self.index = 0;
            self.length = 0;
            self.current = None;
            self.next = None;
            self.phase = 0.;
            self.pending = 0;
            self.epoch = stats.requested_epoch;
            self.ready = false;
        }
        if stats.applied_epoch == self.epoch && stats.state == AudioStreamState::Ready {
            if !self.ready {
                self.position = stats.position_frame as f64;
            }
            self.ready = true;
        }
        self.eof = stats.state == AudioStreamState::Ended;
        Ok(())
    }
    fn pull(&mut self) -> Option<[f32; 2]> {
        if self.index == self.length {
            let owner = self.owner.as_ref()?;
            match owner.read_frames(&mut self.cache) {
                Ok(read) => {
                    self.index = 0;
                    self.length = read.frames;
                    self.eof = read.ended;
                    self.failed |= read.failed;
                    if read.failed {
                        self.error = self.handle.last_error();
                    }
                }
                Err(_) => {
                    self.failed = true;
                    return None;
                }
            }
        }
        if self.index == self.length {
            return None;
        }
        let value = self.cache[self.index];
        self.index += 1;
        Some(value)
    }
    pub fn sample(&mut self, pitch: f32, looping: bool) -> ([f64; 2], Option<VoiceEnd>) {
        if self.failed {
            return ([0.; 2], Some(VoiceEnd::SourceFailed));
        }
        if !self.ready {
            return (
                [0.; 2],
                if self.eof {
                    Some(VoiceEnd::Completed)
                } else {
                    None
                },
            );
        }
        if self.current.is_none() {
            self.current = self.pull();
        }
        if self.failed {
            return ([0.; 2], Some(VoiceEnd::SourceFailed));
        }
        while self.pending > 0 {
            if self.next.is_none() {
                self.next = self.pull();
            }
            if self.failed {
                return ([0.; 2], Some(VoiceEnd::SourceFailed));
            }
            let Some(next) = self.next.take() else {
                return (
                    [0.; 2],
                    if self.eof {
                        Some(VoiceEnd::Completed)
                    } else {
                        None
                    },
                );
            };
            self.current = Some(next);
            self.pending -= 1;
        }
        if self.next.is_none() {
            self.next = self.pull();
        }
        if self.failed {
            return ([0.; 2], Some(VoiceEnd::SourceFailed));
        }
        let Some(current) = self.current else {
            return (
                [0.; 2],
                if self.eof {
                    Some(VoiceEnd::Completed)
                } else {
                    None
                },
            );
        };
        if self.next.is_none() && !self.eof {
            return ([0.; 2], None);
        }
        let next = self.next.unwrap_or(current);
        let value = std::array::from_fn(|c| {
            f64::from(current[c]) + (f64::from(next[c]) - f64::from(current[c])) * self.phase
        });
        self.phase += f64::from(self.info.sample_rate) / f64::from(MIX_RATE) * f64::from(pitch);
        self.pending = self.phase.floor() as usize;
        self.phase = self.phase.fract();
        self.position += f64::from(self.info.sample_rate) / f64::from(MIX_RATE) * f64::from(pitch);
        let total = self.info.total_frames.unwrap_or(0) as f64;
        if looping && total > 0. {
            self.position = self.position.rem_euclid(total);
        }
        let end = if !looping && self.position + 1e-7 >= total {
            Some(VoiceEnd::Completed)
        } else {
            None
        };
        (value, end)
    }
    pub fn skip(&mut self, frames: u64, pitch: f32, looping: bool) {
        if self.failed {
            return;
        }
        self.position += frames as f64 * f64::from(self.info.sample_rate) / f64::from(MIX_RATE)
            * f64::from(pitch);
        let total = self.info.total_frames.unwrap_or(0) as f64;
        if looping && total > 0. {
            self.position = self.position.rem_euclid(total);
        }
        self.dirty = true;
    }
}
impl Drop for StreamVoice {
    fn drop(&mut self) {
        if let (Some(stream), Some(reservation)) = (self.owner.take(), self.reservation.take()) {
            self.cleanup.retire(stream, reservation);
        }
    }
}
