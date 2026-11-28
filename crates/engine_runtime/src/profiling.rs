//! CPU frame phases for a locally attached Tracy profiler.
use tracing::Subscriber;
use tracing_subscriber::{Layer, filter::filter_fn, registry::LookupSpan};

/// Starts the loopback-only, on-demand Tracy client. Attach the returned layer
/// to the game's subscriber at startup alongside its normal logging layers.
/// The layer records engine phase spans. GPU timings use renderer timestamps.
pub fn tracy_layer<S>() -> impl Layer<S>
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    tracing_tracy::TracyLayer::default().with_filter(filter_fn(|meta| {
        meta.is_span() && meta.target() == "ube::frame"
    }))
}
