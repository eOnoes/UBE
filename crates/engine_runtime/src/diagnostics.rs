//! Opt-in per-game rolling logs and Rust panic reports for packaged applications.
use crate::user_data::UserDataPaths;
use std::{
    backtrace::Backtrace,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
};

#[cfg(windows)]
mod native_exit;
#[cfg(windows)]
pub use native_exit::{is_native_exit_observer, observe_native_exit};

const LOG_BYTES: u64 = 2 * 1024 * 1024;
const LINE_BYTES: usize = 4096;
const CRASH_LINES: usize = 200;

/// Install the executable's default tracing subscriber once, before loading its game.
/// The game keeps stdout when its log file is unavailable. A file-backed session
/// also captures Rust panics. Applications with their own subscriber can keep
/// using `GameDiagnostics::open` and attach its writer themselves.
pub fn init_game_logging(
    paths: &UserDataPaths,
    version: &str,
) -> io::Result<Option<GameDiagnostics>> {
    use tracing_subscriber::fmt::writer::MakeWriterExt;

    let subscriber = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .with_target(false)
        .with_ansi(false);
    match GameDiagnostics::open(paths, version) {
        Ok(logs) => {
            subscriber
                .with_writer(io::stdout.and(logs.clone()))
                .try_init()
                .map_err(io::Error::other)?;
            logs.install_panic_hook();
            Ok(Some(logs))
        }
        Err(error) => {
            eprintln!("Game log unavailable: {error}");
            subscriber.try_init().map_err(io::Error::other)?;
            Ok(None)
        }
    }
}

/// A packaged game can call this after its native run returns an error.
pub fn report_graphics_startup_failure(
    game: &str,
    error: &crate::RuntimeError,
    logs: Option<&GameDiagnostics>,
) {
    let Some(cause) = error.graphics_startup_cause() else {
        return;
    };
    let title = format!("{game} — Graphics unavailable");
    let guidance = match cause {
        engine_render::RenderError::Adapter(_) => {
            "could not find a usable DirectX 12 graphics adapter. Check your graphics driver in Windows, then launch the game again."
        }
        engine_render::RenderError::Device(_) => {
            "could not start the DirectX 12 graphics device. Check your graphics driver in Windows, then launch the game again."
        }
        _ => {
            "could not open a DirectX 12 game window. Check that Windows has an active display, then launch the game again."
        }
    };
    let mut message = format!("{game} {guidance}");
    let detail = format!("Graphics startup failed: {cause}");
    if let Some(logs) = logs {
        // Fatal diagnostics are available even if the player disabled tracing.
        use tracing_subscriber::fmt::MakeWriter;
        let mut writer = logs.make_writer();
        if writeln!(writer, "{detail}")
            .and_then(|_| writer.flush())
            .is_ok()
        {
            message.push_str(&format!("\n\nGame log: {}", logs.0.current.display()));
        }
    }
    eprintln!("{title}\n{message}\n{detail}");
    #[cfg(target_os = "windows")]
    engine_platform::show_error_dialog(&title, &message);
}

/// A tracing writer that keeps two bounded log files per active process slot.
/// Four simultaneous processes can use the same game identity.
#[derive(Clone)]
pub struct GameDiagnostics(Arc<Output>);

struct Output {
    current: PathBuf,
    previous: PathBuf,
    crash: PathBuf,
    #[cfg(windows)]
    slot: u8,
    version: String,
    stream: Mutex<Stream>,
    lines: AtomicUsize,
    _lock: File,
}
struct Stream {
    file: Option<File>,
    bytes: u64,
}

impl GameDiagnostics {
    pub fn open(paths: &UserDataPaths, version: &str) -> io::Result<Self> {
        if version.is_empty() || version.len() > 128 || version.chars().any(char::is_control) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "invalid game build version",
            ));
        }
        for slot in 0..4 {
            let dir = paths.logs();
            let lock = OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .truncate(false)
                .open(dir.join(format!("session-{slot}.lock")))?;
            match lock.try_lock() {
                Ok(()) => {}
                Err(std::fs::TryLockError::WouldBlock) => continue,
                Err(std::fs::TryLockError::Error(error)) => return Err(error),
            }
            let current = dir.join(format!("game-{slot}.log"));
            let previous = dir.join(format!("game-{slot}.previous.log"));
            let file = rotate(&current, &previous)?;
            return Ok(Self(Arc::new(Output {
                current,
                previous,
                crash: dir.join(format!("panic-{slot}.txt")),
                #[cfg(windows)]
                slot,
                version: version.to_owned(),
                stream: Mutex::new(Stream {
                    file: Some(file),
                    bytes: 0,
                }),
                lines: AtomicUsize::new(0),
                _lock: lock,
            })));
        }
        Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            "all four game log slots are in use",
        ))
    }

    /// Install once in the game's main function after setting up tracing.
    /// Preserve the application's previous panic hook (including stderr output).
    pub fn install_panic_hook(&self) {
        let output = self.clone();
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |panic| {
            let result = output.write_crash(panic);
            if let Err(error) = result {
                eprintln!("could not write game panic report: {error}");
            }
            previous(panic);
        }));
    }

    fn line(&self, bytes: &[u8]) -> io::Result<()> {
        let output = &self.0;
        let mut stream = output
            .stream
            .lock()
            .map_err(|_| io::Error::other("game log unavailable"))?;
        let mut line = bytes.to_vec();
        line.push(b'\n');
        let len = line.len() as u64;
        if stream.file.is_none() || stream.bytes + len > LOG_BYTES {
            stream.file.take();
            stream.file = Some(rotate(&output.current, &output.previous)?);
            stream.bytes = 0;
        }
        stream.file.as_mut().expect("open log").write_all(&line)?;
        stream.bytes += len;
        output.lines.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn write_crash(&self, panic: &std::panic::PanicHookInfo<'_>) -> io::Result<()> {
        let out = &self.0;
        // Read the two bounded files without acquiring the writer's mutex. A
        // panic during formatting or file IO must never wait on its own lock.
        let count = out.lines.load(Ordering::Relaxed).min(CRASH_LINES);
        let mut recent = std::collections::VecDeque::with_capacity(count);
        for path in [&out.previous, &out.current] {
            if count == 0 {
                break;
            }
            let Ok(file) = File::open(path) else { continue };
            use std::io::Read;
            let mut bytes = Vec::new();
            file.take(LOG_BYTES).read_to_end(&mut bytes)?;
            for line in String::from_utf8_lossy(&bytes).lines() {
                if recent.len() == count {
                    recent.pop_front();
                }
                recent.push_back(line.to_string());
            }
        }
        let trace = Backtrace::force_capture();
        engine_scene::publish_workspace_file(&out.crash, |file| {
            writeln!(
                file,
                "Game build {}\nProcess {}\nThread {:?}\n{panic}",
                out.version,
                std::process::id(),
                std::thread::current().name()
            )?;
            writeln!(
                file,
                "\nBacktrace\n{trace}\n\nRecent log lines ({})",
                recent.len()
            )?;
            for line in &recent {
                writeln!(file, "{line}")?;
            }
            Ok(())
        })
        .map_err(io::Error::other)
    }
}

fn rotate(current: &Path, previous: &Path) -> io::Result<File> {
    match fs::rename(current, previous) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    File::create_new(current)
}

pub struct GameLogWriter<'a> {
    output: &'a GameDiagnostics,
    pending: Vec<u8>,
}
impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for GameDiagnostics {
    type Writer = GameLogWriter<'a>;
    fn make_writer(&'a self) -> Self::Writer {
        GameLogWriter {
            output: self,
            pending: Vec::new(),
        }
    }
}
impl Write for GameLogWriter<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        for part in bytes.split_inclusive(|b| *b == b'\n') {
            let end = part.last() == Some(&b'\n');
            let text = if end { &part[..part.len() - 1] } else { part };
            let take = text.len().min(LINE_BYTES - self.pending.len());
            self.pending.extend_from_slice(&text[..take]);
            if end {
                self.output.line(&self.pending)?;
                self.pending.clear();
            }
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        if !self.pending.is_empty() {
            self.output.line(&self.pending)?;
            self.pending.clear();
        }
        Ok(())
    }
}
impl Drop for GameLogWriter<'_> {
    fn drop(&mut self) {
        let _ = self.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save_format::GameIdentity;
    use tracing_subscriber::fmt::MakeWriter;

    fn paths(base: &Path) -> UserDataPaths {
        UserDataPaths::from_base(
            base,
            &GameIdentity::new("ube-tests", "diagnostics").unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn rolling_files_are_bounded_and_simultaneous_games_get_separate_slots() {
        let base = std::env::temp_dir().join(format!(
            "ube-logs-{}",
            engine_core::AssetId::random().unwrap()
        ));
        fs::create_dir(&base).unwrap();
        let paths = paths(&base);
        let logs = GameDiagnostics::open(&paths, "1.2.3").unwrap();
        let others: Vec<_> = (0..3)
            .map(|_| GameDiagnostics::open(&paths, "1.2.3").unwrap())
            .collect();
        assert!(GameDiagnostics::open(&paths, "1.2.3").is_err());
        {
            let mut writer = logs.make_writer();
            let long = vec![b'x'; LINE_BYTES + 12];
            for _ in 0..1100 {
                writer.write_all(&long).unwrap();
                writer.write_all(b"\n").unwrap();
            }
            writer.write_all(b"final ").unwrap();
            writer.write_all(b"line\n").unwrap();
        }
        for name in ["game-0.log", "game-0.previous.log"] {
            let file = paths.logs().join(name);
            assert!(fs::metadata(&file).unwrap().len() <= LOG_BYTES);
            assert!(
                fs::read_to_string(file)
                    .unwrap()
                    .lines()
                    .all(|s| s.len() <= LINE_BYTES)
            );
        }
        assert!(
            fs::read_to_string(paths.logs().join("game-0.log"))
                .unwrap()
                .ends_with("final line\n")
        );
        drop(others);
        drop(logs);
        drop(GameDiagnostics::open(&paths, "1.2.4").unwrap());
        assert!(
            fs::read_to_string(paths.logs().join("game-0.previous.log"))
                .unwrap()
                .ends_with("final line\n")
        );
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn child_panic_records_build_backtrace_and_exact_last_two_hundred_lines() {
        const CHILD: &str = "UBE_LOG_PANIC_CHILD";
        if let Some(base) = std::env::var_os(CHILD) {
            let logs = GameDiagnostics::open(&paths(Path::new(&base)), "1.2.3-receipt").unwrap();
            tracing_subscriber::fmt()
                .without_time()
                .with_target(false)
                .with_ansi(false)
                .with_writer(logs.clone())
                .init();
            logs.install_panic_hook();
            for number in 1..=217 {
                tracing::info!("game-line-{number:03}");
            }
            panic!("disposable game panic");
        }
        let base = std::env::temp_dir().join(format!(
            "ube-panic-{}",
            engine_core::AssetId::random().unwrap()
        ));
        fs::create_dir(&base).unwrap();
        let name = concat!(
            module_path!(),
            "::child_panic_records_build_backtrace_and_exact_last_two_hundred_lines"
        )
        .split_once("::")
        .unwrap()
        .1;
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"])
            .env(CHILD, &base)
            .output()
            .unwrap();
        assert!(!child.status.success());
        let report = fs::read_to_string(paths(&base).logs().join("panic-0.txt")).unwrap();
        assert!(
            report.contains("Game build 1.2.3-receipt") && report.contains("disposable game panic")
        );
        let (trace, tail) = report.split_once("Recent log lines (200)\n").unwrap();
        assert!(
            trace
                .split_once("Backtrace\n")
                .unwrap()
                .1
                .lines()
                .any(|line| line.trim_start().starts_with("0:"))
        );
        let tail: Vec<_> = tail.lines().collect();
        assert_eq!(tail.len(), 200);
        for (index, line) in tail.into_iter().enumerate() {
            assert!(line.ends_with(&format!("game-line-{:03}", index + 18)));
        }
        fs::remove_dir_all(base).unwrap();
    }
}
