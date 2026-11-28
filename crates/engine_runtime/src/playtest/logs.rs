//! Bounded ERROR-event assertions for explicitly configured diagnostic sessions.
//! Install the capture layer separately from presentation filters. Events hidden by
//! other subscribers, producer filters or processes are outside its observation scope.
use super::{PlaytestError, invalid};
use serde::Serialize;
use std::{
    fmt::{self, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};
use tracing::{
    Event, Subscriber,
    field::{Field, Visit},
    span,
};
use tracing_subscriber::{Layer, layer::Context, registry::LookupSpan};

pub const MAX_LOG_EVENTS: usize = 32;
pub const MAX_LOG_MESSAGE_BYTES: usize = 2048;
pub const MAX_LOG_TARGET_BYTES: usize = 256;
const PROBE_TARGET: &str = "ube_playtest_capture";
static NEXT_SCOPE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, Serialize)]
pub struct LogEvent {
    pub target: String,
    /// Structured event fields, including the message; bounded UTF-8 text.
    pub fields: String,
    pub truncated: bool,
    pub formatting_complete: bool,
}
#[derive(Clone, Debug, Serialize)]
pub struct LogReport {
    pub passed: bool,
    pub collector_healthy: bool,
    pub error_events: u64,
    pub dropped_events: u64,
    pub events: Vec<LogEvent>,
    pub scope: &'static str,
}
#[derive(Debug, Default)]
struct State {
    active: Option<u64>,
    acknowledged: bool,
    expected_probe: Option<u64>,
    unhealthy: bool,
    count: u64,
    events: Vec<LogEvent>,
}
#[derive(Debug, Default)]
struct Shared {
    state: Mutex<State>,
    layers: AtomicUsize,
}
#[derive(Clone, Debug, Default)]
pub struct LogCapture {
    shared: Arc<Shared>,
}
impl LogCapture {
    pub fn new() -> Self {
        Self::default()
    }
    /// Attach once to a registry, alongside a separately filtered formatting layer.
    /// A session probes the active ERROR span path and rejects missing/disabled capture.
    pub fn layer<S>(&self) -> impl Layer<S> + Send + Sync
    where
        S: Subscriber + for<'a> LookupSpan<'a>,
    {
        self.shared.layers.fetch_add(1, Ordering::Relaxed);
        CaptureLayer {
            shared: self.shared.clone(),
        }
        .with_filter(tracing_subscriber::filter::LevelFilter::ERROR)
    }
    pub(crate) fn begin(self) -> Result<ActiveCapture, PlaytestError> {
        if self.shared.layers.load(Ordering::Acquire) != 1 {
            return Err(invalid(
                "log assertion requires exactly one installed capture layer",
            ));
        }
        let id = NEXT_SCOPE
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| invalid("log capture scope IDs exhausted"))?;
        {
            let mut state = self
                .shared
                .state
                .lock()
                .map_err(|_| invalid("log collector poisoned"))?;
            if state.active.is_some() {
                return Err(invalid("log collector already has an active session"));
            }
            *state = State {
                active: Some(id),
                events: Vec::with_capacity(MAX_LOG_EVENTS),
                ..Default::default()
            };
        }
        let mut active = ActiveCapture {
            capture: self,
            id,
            finished: false,
        };
        let acknowledged = active.capture.probe_path(id);
        if !acknowledged {
            active.finish();
            return Err(invalid(
                "log capture layer is not active; install it outside global filters",
            ));
        }
        Ok(active)
    }
    fn probe_path(&self, id: u64) -> bool {
        let Ok(nonce) =
            NEXT_SCOPE.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
        else {
            return false;
        };
        {
            let Ok(mut state) = self.shared.state.lock() else {
                return false;
            };
            if state.active != Some(id) || state.unhealthy {
                return false;
            }
            state.expected_probe = Some(nonce);
            state.acknowledged = false;
        }
        // A span rather than a fake ERROR event. Its fresh nonce proves that
        // this active dispatch path, not a retained subscriber, acknowledged it.
        let probe = tracing::error_span!(target:PROBE_TARGET,"capture_probe",capture_id=id,capture_probe_id=nonce);
        drop(probe);
        let Ok(mut state) = self.shared.state.lock() else {
            return false;
        };
        let healthy = self.shared.layers.load(Ordering::Acquire) == 1
            && state.active == Some(id)
            && state.expected_probe == Some(nonce)
            && state.acknowledged
            && !state.unhealthy;
        state.unhealthy |= !healthy;
        healthy
    }
}
struct CaptureLayer {
    shared: Arc<Shared>,
}
impl Drop for CaptureLayer {
    fn drop(&mut self) {
        self.shared.layers.fetch_sub(1, Ordering::Release);
    }
}
#[derive(Default)]
struct Probe {
    id: Option<u64>,
    nonce: Option<u64>,
}
impl Visit for Probe {
    fn record_u64(&mut self, field: &Field, value: u64) {
        match field.name() {
            "capture_id" => self.id = Some(value),
            "capture_probe_id" => self.nonce = Some(value),
            _ => {}
        }
    }
    fn record_debug(&mut self, _: &Field, _: &dyn fmt::Debug) {}
}
impl<S: Subscriber> Layer<S> for CaptureLayer {
    fn on_new_span(&self, attrs: &span::Attributes<'_>, _: &span::Id, _: Context<'_, S>) {
        if attrs.metadata().target() != PROBE_TARGET || attrs.metadata().name() != "capture_probe" {
            return;
        }
        let mut probe = Probe::default();
        attrs.record(&mut probe);
        if let Ok(mut state) = self.shared.state.lock()
            && state.active.is_some()
            && state.active == probe.id
            && state.expected_probe == probe.nonce
        {
            state.acknowledged = true;
        }
    }
    fn on_event(&self, event: &Event<'_>, _: Context<'_, S>) {
        if *event.metadata().level() != tracing::Level::ERROR {
            return;
        }
        let (scope, index) = {
            let Ok(mut state) = self.shared.state.lock() else {
                return;
            };
            let Some(scope) = state.active else {
                return;
            };
            state.count = state.count.saturating_add(1);
            if state.events.len() == MAX_LOG_EVENTS {
                return;
            }
            let index = state.events.len();
            let mut target = BoundedText::new(MAX_LOG_TARGET_BYTES);
            let _ = target.write_str(event.metadata().target());
            state.events.push(LogEvent {
                target: target.text,
                fields: String::new(),
                truncated: target.truncated,
                formatting_complete: false,
            });
            (scope, index)
        };
        // User Debug/Display may itself log. Reserve a bounded slot, then format
        // outside the mutex so nested events cannot deadlock or steal that slot.
        let mut fields = BoundedText::new(MAX_LOG_MESSAGE_BYTES);
        event.record(&mut fields);
        if let Ok(mut state) = self.shared.state.lock()
            && state.active == Some(scope)
            && let Some(slot) = state.events.get_mut(index)
        {
            slot.fields = fields.text;
            slot.truncated |= fields.truncated;
            slot.formatting_complete = true;
        }
    }
}
struct BoundedText {
    text: String,
    limit: usize,
    truncated: bool,
}
impl BoundedText {
    fn new(limit: usize) -> Self {
        Self {
            text: String::new(),
            limit,
            truncated: false,
        }
    }
}
impl fmt::Write for BoundedText {
    fn write_str(&mut self, value: &str) -> fmt::Result {
        let available = self.limit.saturating_sub(self.text.len());
        let mut end = available.min(value.len());
        while !value.is_char_boundary(end) {
            end -= 1;
        }
        self.text.push_str(&value[..end]);
        if end != value.len() {
            self.truncated = true;
            return Err(fmt::Error);
        }
        Ok(())
    }
}
impl Visit for BoundedText {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        let _ = write!(self, "{}={value:?}; ", field.name());
    }
    fn record_str(&mut self, field: &Field, value: &str) {
        let _ = write!(self, "{}={value}; ", field.name());
    }
}
pub(crate) struct ActiveCapture {
    capture: LogCapture,
    id: u64,
    finished: bool,
}
impl ActiveCapture {
    pub(crate) fn failed(&self) -> bool {
        !self.capture.probe_path(self.id)
            || !self
                .capture
                .shared
                .state
                .lock()
                .is_ok_and(|s| s.active == Some(self.id) && s.count == 0)
    }
    pub(crate) fn finish(&mut self) -> LogReport {
        self.finished = true;
        let healthy = self.capture.probe_path(self.id);
        let (healthy, count, events) = match self.capture.shared.state.lock() {
            Ok(mut state) => {
                let healthy = healthy && state.active == Some(self.id) && state.acknowledged;
                state.active = None;
                (healthy, state.count, std::mem::take(&mut state.events))
            }
            Err(_) => (false, 0, Vec::new()),
        };
        LogReport {
            passed: healthy && count == 0,
            collector_healthy: healthy,
            dropped_events: count.saturating_sub(events.len() as u64),
            error_events: count,
            events,
            scope: "ERROR events delivered to the unfiltered capture layer during this session; same-process workers using that subscriber included",
        }
    }
}
impl Drop for ActiveCapture {
    fn drop(&mut self) {
        if !self.finished {
            self.finish();
        }
    }
}
#[cfg(test)]
mod tests;
