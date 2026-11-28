//! Shared immutable PCM and a cheap independent cursor; no per-voice PCM copy.
use rodio::{ChannelCount, SampleRate, Source};
use std::{sync::Arc, time::Duration};
#[derive(Clone, Debug)]
pub(crate) struct ClipSource {
    pub(crate) data: Arc<[f32]>,
    cursor: usize,
    channels: ChannelCount,
    rate: SampleRate,
    duration: Duration,
}
impl ClipSource {
    pub(crate) fn new(channels: ChannelCount, rate: SampleRate, samples: Vec<f32>) -> Self {
        let frames = samples.len() / usize::from(channels.get());
        Self {
            data: samples.into(),
            cursor: 0,
            channels,
            rate,
            duration: Duration::from_secs_f64(frames as f64 / f64::from(rate.get())),
        }
    }
    pub(crate) fn len(&self) -> usize {
        self.data.len().saturating_sub(self.cursor)
    }
}
impl Iterator for ClipSource {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let value = self.data.get(self.cursor).copied()?;
        self.cursor += 1;
        Some(value)
    }
    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.len(), Some(self.len()))
    }
}
impl Source for ClipSource {
    fn current_span_len(&self) -> Option<usize> {
        Some(self.len())
    }
    fn channels(&self) -> ChannelCount {
        self.channels
    }
    fn sample_rate(&self) -> SampleRate {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        Some(self.duration)
    }
}
