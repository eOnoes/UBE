#[cfg(feature = "stress")]
use engine_core::FrameTimeHistogram;
#[cfg(feature = "stress")]
use serde_json::{Value, json};
#[cfg(feature = "stress")]
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

// Query pairs are assigned consecutively only to passes that actually ran.
const PASSES: [&str; 7] = [
    "sun_near",
    "sun_middle",
    "sun_far",
    "flashlight",
    "color",
    "tone_map",
    "overlay",
];
const STRIDE: u64 = 16 * PASSES.len() as u64;
pub(crate) const COLOR: usize = 4;
pub(crate) const TONE_MAP: usize = 5;
pub(crate) const OVERLAY: usize = 6;

pub(crate) struct PassTimestamps {
    queries: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    readback: wgpu::Buffer,
    slots: [u8; PASSES.len()],
    used: usize,
    layouts: Vec<[u8; PASSES.len()]>,
}

impl PassTimestamps {
    fn new(device: &wgpu::Device, frames: usize) -> Self {
        let queries = device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("Render pass timestamps"),
            ty: wgpu::QueryType::Timestamp,
            count: 2 * PASSES.len() as u32,
        });
        let resolve = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Timestamp resolve"),
            size: STRIDE,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Measured frame timestamps"),
            size: STRIDE * frames as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            queries,
            resolve,
            readback,
            slots: [u8::MAX; PASSES.len()],
            used: 0,
            layouts: Vec::with_capacity(frames),
        }
    }

    pub(crate) fn writes(&mut self, slot: usize) -> wgpu::RenderPassTimestampWrites<'_> {
        let first = 2 * self.used as u32;
        self.slots[self.used] = slot as u8;
        self.used += 1;
        wgpu::RenderPassTimestampWrites {
            query_set: &self.queries,
            beginning_of_pass_write_index: Some(first),
            end_of_pass_write_index: Some(first + 1),
        }
    }

    pub(crate) fn resolve_frame(&mut self, encoder: &mut wgpu::CommandEncoder) {
        // One aligned resolve at offset zero. Preserve its data for a single map after timing.
        encoder.resolve_query_set(&self.queries, 0..2 * self.used as u32, &self.resolve, 0);
        encoder.copy_buffer_to_buffer(
            &self.resolve,
            0,
            &self.readback,
            STRIDE * self.layouts.len() as u64,
            Some(16 * self.used as u64),
        );
        self.layouts.push(self.slots);
        self.slots.fill(u8::MAX);
        self.used = 0;
    }

    #[cfg(feature = "stress")]
    fn report(self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Value, String> {
        let (send, recv) = std::sync::mpsc::channel();
        self.readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = send.send(result);
            });
        device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(Duration::from_secs(20)),
            })
            .map_err(|e| e.to_string())?;
        recv.recv_timeout(Duration::from_secs(2))
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
        let mapped = self
            .readback
            .slice(..)
            .get_mapped_range()
            .map_err(|e| e.to_string())?;
        let period = f64::from(queue.get_timestamp_period());
        let mut hist = BTreeMap::new();
        for (slots, row) in self
            .layouts
            .iter()
            .zip(mapped.as_chunks::<{ STRIDE as usize }>().0)
        {
            for (name, elapsed) in GpuPassSample::decode(slots, row, period)?.passes() {
                hist.entry(name)
                    .or_insert_with(FrameTimeHistogram::default)
                    .record(elapsed);
            }
        }
        drop(mapped);
        self.readback.unmap();
        Ok(summarize(hist))
    }
}

#[cfg(feature = "stress")]
fn summarize(hist: BTreeMap<&'static str, FrameTimeHistogram>) -> Value {
    hist.into_iter()
        .map(|(name, timing)| {
            let dist = timing.distribution().expect("recorded timing");
            let ms = |d: Duration| d.as_secs_f64() * 1000.;
            (
                name.to_owned(),
                json!({"samples": dist.samples, "mean_ms": timing.mean_ms(), "p50_ms": ms(dist.p50),
             "p95_ms": ms(dist.p95), "p99_ms": ms(dist.p99), "max_ms": ms(dist.maximum)}),
            )
        })
        .collect()
}

#[cfg(feature = "stress")]
pub(crate) struct RenderProfile {
    pub(crate) gpu: Option<PassTimestamps>,
    cpu: BTreeMap<&'static str, FrameTimeHistogram>,
    start: Instant,
}

#[cfg(feature = "stress")]
impl RenderProfile {
    pub(crate) fn new(device: &wgpu::Device, frames: usize) -> Self {
        Self {
            gpu: device
                .features()
                .contains(wgpu::Features::TIMESTAMP_QUERY)
                .then(|| PassTimestamps::new(device, frames)),
            cpu: BTreeMap::new(),
            start: Instant::now(),
        }
    }
    pub(crate) fn begin(&mut self, start: Instant) {
        self.start = start;
    }
    pub(crate) fn mark(&mut self, phase: &'static str) {
        let end = Instant::now();
        self.cpu.entry(phase).or_default().record(end - self.start);
        self.start = end;
    }
    pub(crate) fn resolve(&mut self, encoder: &mut wgpu::CommandEncoder) {
        if let Some(gpu) = &mut self.gpu {
            gpu.resolve_frame(encoder);
        }
    }
    pub(crate) fn report(
        self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Value, String> {
        let supported = self.gpu.is_some();
        let passes = self.gpu.map(|g| g.report(device, queue)).transpose()?;
        Ok(
            json!({"cpu_wall_phases": summarize(self.cpu), "gpu_timestamps_supported": supported, "gpu_passes": passes}),
        )
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GpuPassSample([Option<Duration>; PASSES.len()]);

impl GpuPassSample {
    pub fn passes(&self) -> impl Iterator<Item = (&'static str, Duration)> + '_ {
        PASSES
            .into_iter()
            .zip(self.0)
            .filter_map(|(name, time)| time.map(|t| (name, t)))
    }

    fn decode(slots: &[u8; PASSES.len()], row: &[u8], period: f64) -> Result<Self, String> {
        let mut sample = Self::default();
        for (&slot, pair) in slots
            .iter()
            .zip(row.as_chunks::<16>().0)
            .take_while(|(slot, _)| **slot != u8::MAX)
        {
            let start = u64::from_le_bytes(pair[..8].try_into().unwrap());
            let end = u64::from_le_bytes(pair[8..].try_into().unwrap());
            let ticks = end
                .checked_sub(start)
                .ok_or("nonmonotonic GPU timestamps")?;
            let elapsed = Duration::try_from_secs_f64(ticks as f64 * period * 1e-9)
                .map_err(|e| e.to_string())?;
            sample.0[usize::from(slot)] = Some(elapsed);
        }
        Ok(sample)
    }
}

/// One asynchronous readback per second while the inspector is visible.
pub(crate) struct NativeGpuProfiler {
    timers: PassTimestamps,
    pending: Option<std::sync::mpsc::Receiver<Result<(), wgpu::BufferAsyncError>>>,
    next: Instant,
    failed: bool,
    pub(crate) latest: Option<GpuPassSample>,
}

impl NativeGpuProfiler {
    pub(crate) fn new(device: &wgpu::Device) -> Option<Self> {
        device
            .features()
            .contains(wgpu::Features::TIMESTAMP_QUERY)
            .then(|| Self {
                timers: PassTimestamps::new(device, 1),
                pending: None,
                next: Instant::now(),
                failed: false,
                latest: None,
            })
    }
    fn poll(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<(), String> {
        let Some(pending) = &self.pending else {
            return Ok(());
        };
        device
            .poll(wgpu::PollType::Poll)
            .map_err(|e| e.to_string())?;
        match pending.try_recv() {
            Err(std::sync::mpsc::TryRecvError::Empty) => return Ok(()),
            Err(e) => return Err(e.to_string()),
            Ok(result) => result.map_err(|e| e.to_string())?,
        }
        self.pending = None;
        let row = self
            .timers
            .readback
            .slice(..)
            .get_mapped_range()
            .map_err(|e| e.to_string())?;
        let sample = GpuPassSample::decode(
            &self.timers.layouts[0],
            &row,
            f64::from(queue.get_timestamp_period()),
        );
        drop(row);
        self.timers.readback.unmap();
        self.timers.layouts.clear();
        self.latest = Some(sample?);
        Ok(())
    }
    pub(crate) fn begin(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Option<&mut PassTimestamps> {
        if self.failed {
            return None;
        }
        if let Err(error) = self.poll(device, queue) {
            tracing::warn!(%error, "GPU frame profiling unavailable");
            self.failed = true;
            self.latest = None;
            return None;
        }
        if self.pending.is_some() || Instant::now() < self.next {
            return None;
        }
        self.next = Instant::now() + Duration::from_secs(1);
        Some(&mut self.timers)
    }

    pub(crate) fn submitted(&mut self) {
        if self.failed || self.pending.is_some() || self.timers.layouts.is_empty() {
            return;
        }
        let (send, recv) = std::sync::mpsc::channel();
        self.timers
            .readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = send.send(result);
            });
        self.pending = Some(recv);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a DX12 adapter"]
    fn async_inspector_reads_only_submitted_passes_and_reuses_readback() {
        let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
        desc.backends = wgpu::Backends::DX12;
        let instance = wgpu::Instance::new(desc);
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (plain, plain_queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        assert!(NativeGpuProfiler::new(&plain).is_none());
        #[cfg(feature = "stress")]
        {
            let mut cpu = RenderProfile::new(&plain, 1);
            cpu.mark("prepare");
            let report = cpu.report(&plain, &plain_queue).unwrap();
            assert_eq!(report["gpu_timestamps_supported"], false);
            assert_eq!(report["cpu_wall_phases"]["prepare"]["samples"], 1);
            assert!(report["gpu_passes"].is_null());
        }
        drop((plain, plain_queue));
        if !adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            return;
        }
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            required_features: wgpu::Features::TIMESTAMP_QUERY,
            ..Default::default()
        }))
        .unwrap();
        let color = device
            .create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: 64,
                    height: 64,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let mut profiler = NativeGpuProfiler::new(&device).unwrap();
        for slots in [
            &[0, 2, COLOR, TONE_MAP, OVERLAY][..],
            &[3, COLOR, TONE_MAP][..],
        ] {
            profiler.next = Instant::now();
            let timers = profiler.begin(&device, &queue).unwrap();
            let mut encoder = device.create_command_encoder(&Default::default());
            for &slot in slots {
                let _pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    timestamp_writes: Some(timers.writes(slot)),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &color,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
            }
            timers.resolve_frame(&mut encoder);
            queue.submit([encoder.finish()]);
            profiler.submitted();
            profiler.submitted();
            let deadline = Instant::now() + Duration::from_secs(10);
            while profiler.pending.is_some() {
                profiler.poll(&device, &queue).unwrap();
                assert!(
                    Instant::now() < deadline,
                    "timestamp callback didn't arrive"
                );
                std::thread::yield_now();
            }
            let names: Vec<_> = profiler.latest.unwrap().passes().map(|(k, _)| k).collect();
            assert_eq!(names, slots.iter().map(|&s| PASSES[s]).collect::<Vec<_>>());
            assert!(profiler.timers.layouts.is_empty());
            profiler.next = Instant::now() + Duration::from_secs(1);
            assert!(profiler.begin(&device, &queue).is_none());
        }
    }
}
