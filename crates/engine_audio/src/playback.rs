//! Batched observation of source consumption. No locks, allocation or logging in next().
use crate::clip_source::ClipSource;
use rodio::{ChannelCount, Sample, SampleRate, Source};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::{self, ThreadId},
    time::Duration,
};
thread_local! {static CURRENT:ThreadId=thread::current().id();}
#[derive(Clone, Copy, Debug, Default)]
pub struct AudioPlaybackStats {
    pub queued_voices: usize,
    pub active_voices: usize,
    pub completed_voices: usize,
    pub cancelled_voices: usize,
    pub consumed_samples: usize,
    pub nonzero_samples: usize,
    pub background_consumed_samples: usize,
    pub background_nonzero_samples: usize,
}
#[derive(Default)]
pub(crate) struct OutputProgress {
    queued: AtomicUsize,
    active: AtomicUsize,
    completed: AtomicUsize,
    cancelled: AtomicUsize,
    consumed: AtomicUsize,
    nonzero: AtomicUsize,
    background: AtomicUsize,
    background_nonzero: AtomicUsize,
}
impl OutputProgress {
    pub fn snapshot(&self) -> AudioPlaybackStats {
        AudioPlaybackStats {
            queued_voices: self.queued.load(Ordering::Relaxed),
            active_voices: self.active.load(Ordering::Relaxed),
            completed_voices: self.completed.load(Ordering::Relaxed),
            cancelled_voices: self.cancelled.load(Ordering::Relaxed),
            consumed_samples: self.consumed.load(Ordering::Relaxed),
            nonzero_samples: self.nonzero.load(Ordering::Relaxed),
            background_consumed_samples: self.background.load(Ordering::Relaxed),
            background_nonzero_samples: self.background_nonzero.load(Ordering::Relaxed),
        }
    }
}
#[derive(Default)]
struct VoiceProgress {
    finished: AtomicBool,
}
#[derive(Clone)]
pub struct PlaybackTicket(Arc<VoiceProgress>);
impl PlaybackTicket {
    pub fn is_finished(&self) -> bool {
        self.0.finished.load(Ordering::Acquire)
    }
}
pub(crate) struct Tracked {
    buffer: ClipSource,
    progress: Arc<OutputProgress>,
    voice: Arc<VoiceProgress>,
    owner: ThreadId,
    total: usize,
    expected: usize,
    samples: usize,
    nonzero: usize,
    background: usize,
    background_nonzero: usize,
    finished: bool,
}
pub(crate) fn tracked(
    buffer: ClipSource,
    progress: Arc<OutputProgress>,
) -> (Tracked, PlaybackTicket) {
    let voice = Arc::new(VoiceProgress::default());
    progress.queued.fetch_add(1, Ordering::Relaxed);
    progress.active.fetch_add(1, Ordering::Relaxed);
    let expected = buffer.len();
    (
        Tracked {
            buffer,
            progress,
            voice: voice.clone(),
            owner: CURRENT.with(|id| *id),
            total: 0,
            expected,
            samples: 0,
            nonzero: 0,
            background: 0,
            background_nonzero: 0,
            finished: false,
        },
        PlaybackTicket(voice),
    )
}
impl Tracked {
    fn flush(&mut self) {
        self.progress
            .consumed
            .fetch_add(self.samples, Ordering::Relaxed);
        self.progress
            .nonzero
            .fetch_add(self.nonzero, Ordering::Relaxed);
        self.progress
            .background
            .fetch_add(self.background, Ordering::Relaxed);
        self.progress
            .background_nonzero
            .fetch_add(self.background_nonzero, Ordering::Relaxed);
        self.background_nonzero = 0;
        self.samples = 0;
        self.nonzero = 0;
        self.background = 0;
    }
    fn finish(&mut self) {
        if !self.finished {
            self.flush();
            if self.total == self.expected {
                self.progress.completed.fetch_add(1, Ordering::Relaxed);
            } else {
                self.progress.cancelled.fetch_add(1, Ordering::Relaxed);
            }
            self.progress.active.fetch_sub(1, Ordering::Relaxed);
            self.finished = true;
            self.voice.finished.store(true, Ordering::Release);
        }
    }
}
impl Iterator for Tracked {
    type Item = Sample;
    fn next(&mut self) -> Option<Sample> {
        match self.buffer.next() {
            Some(sample) => {
                self.total += 1;
                self.samples += 1;
                self.nonzero += usize::from(sample != 0.);
                let background = CURRENT.with(|id| *id != self.owner);
                self.background += usize::from(background);
                self.background_nonzero += usize::from(background && sample != 0.);
                if self.samples >= 256 {
                    self.flush();
                }
                Some(sample)
            }
            None => {
                self.flush();
                None
            }
        }
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        self.buffer.size_hint()
    }
}
impl Source for Tracked {
    fn current_span_len(&self) -> Option<usize> {
        self.buffer.current_span_len()
    }
    fn channels(&self) -> ChannelCount {
        self.buffer.channels()
    }
    fn sample_rate(&self) -> SampleRate {
        self.buffer.sample_rate()
    }
    fn total_duration(&self) -> Option<Duration> {
        self.buffer.total_duration()
    }
}
impl Drop for Tracked {
    fn drop(&mut self) {
        self.finish();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn buffer() -> ClipSource {
        ClipSource::new(
            ChannelCount::new(1).unwrap(),
            SampleRate::new(48000).unwrap(),
            vec![0., 0.5, -0.5, 0.],
        )
    }
    #[test]
    fn completed_and_cancelled_sources_flush_once_and_release_tickets() {
        let progress = Arc::new(OutputProgress::default());
        let (mut source, ticket) = tracked(buffer(), progress.clone());
        assert!(!ticket.is_finished());
        assert_eq!(source.by_ref().count(), 4);
        assert!(!ticket.is_finished());
        drop(source);
        assert!(ticket.is_finished());
        let stats = progress.snapshot();
        assert_eq!(stats.completed_voices, 1);
        assert_eq!(stats.nonzero_samples, 2);
        assert_eq!(stats.active_voices, 0);
        let (mut source, ticket) = tracked(buffer(), progress.clone());
        source.next();
        drop(source);
        assert!(ticket.is_finished());
        let stats = progress.snapshot();
        assert_eq!(stats.cancelled_voices, 1);
        assert_eq!(stats.consumed_samples, 5);
        assert_eq!(stats.background_consumed_samples, 0);
    }
    #[test]
    fn background_consumption_is_distinguished_from_submit_thread_prefetch() {
        let progress = Arc::new(OutputProgress::default());
        let (mut source, ticket) = tracked(buffer(), progress.clone());
        source.next();
        thread::spawn(move || source.count()).join().unwrap();
        assert!(ticket.is_finished());
        assert_eq!(progress.snapshot().background_consumed_samples, 3);
        assert_eq!(progress.snapshot().background_nonzero_samples, 2);
    }
}
