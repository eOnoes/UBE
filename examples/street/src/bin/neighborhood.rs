use std::path::Path;

fn run() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let streamed = args.last().is_some_and(|arg| arg == "--streamed");
    let soak = args.last().is_some_and(|arg| arg == "--soak");
    let native = args.last().is_some_and(|arg| arg == "--native");
    let [assets, output, agents, props, frames, width, height] =
        &args[..args.len() - usize::from(streamed || soak || native)]
    else {
        return Err("usage: engine-neighborhood-check ASSETS NEW_OUTPUT_DIRECTORY AGENTS PROPS FRAMES_OR_SOAK_SECONDS WIDTH HEIGHT [--streamed | --soak | --native]".into());
    };
    let number = |s: &str| s.parse::<usize>().map_err(|_| format!("invalid count {s}"));
    let dimension = |s: &str| {
        s.parse::<u32>()
            .map_err(|_| format!("invalid dimension {s}"))
    };
    let benchmark = if native {
        use tracing_subscriber::{EnvFilter, Layer, prelude::*};
        let logs = tracing_subscriber::fmt::layer()
            .with_ansi(false)
            .with_filter(EnvFilter::new("engine_render=info"));
        let subscriber = tracing_subscriber::registry().with(logs);
        let requested = std::env::var_os("UBE_TRACY").as_deref() == Some(std::ffi::OsStr::new("1"));
        #[cfg(feature = "profiling")]
        let subscriber = subscriber.with(requested.then(engine::profiling::tracy_layer));
        #[cfg(not(feature = "profiling"))]
        if requested {
            return Err(
                "UBE_TRACY=1 requires building engine-street with the profiling feature".into(),
            );
        }
        subscriber.try_init().map_err(|error| error.to_string())?;
        engine_street::neighborhood::benchmark_native
    } else if soak {
        engine_street::neighborhood::benchmark_soak
    } else if streamed {
        engine_street::neighborhood::benchmark_streamed
    } else {
        engine_street::neighborhood::benchmark
    };
    benchmark(
        Path::new(assets),
        Path::new(output),
        number(agents)?,
        number(props)?,
        number(frames)?,
        [dimension(width)?, dimension(height)?],
    )
}
fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}
