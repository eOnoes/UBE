//! Report fatal Windows exits even when the game's own threads cannot run.
use super::GameDiagnostics;
use crate::{save_format::GameIdentity, user_data::UserDataPaths};
use std::{
    io::{self, Write},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::{Command, Stdio},
};
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    System::Threading::{
        CREATE_NO_WINDOW, GetExitCodeProcess, GetProcessId, INFINITE, OpenProcess,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    },
};

const OBSERVER: &str = "--ube-native-exit-observer";

/// Dispatch this private launch mode before the game parses its own arguments.
pub fn is_native_exit_observer() -> bool {
    std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == OBSERVER)
}

impl GameDiagnostics {
    /// Start just before the native game loop. The game keeps its original PID,
    /// window, command line and standard streams. The observer touches no GPU.
    pub fn start_native_exit_observer(&self) -> io::Result<()> {
        // SAFETY: this opens a read/wait handle to this process only. The child
        // inherits that exact kernel object, so PID reuse cannot change its target.
        let raw = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
                0,
                std::process::id(),
            )
        };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: OpenProcess returned a new, owned handle.
        let handle = unsafe { OwnedHandle::from_raw_handle(raw) };
        Command::new(std::env::current_exe()?)
            .args([OBSERVER, &self.0.slot.to_string()])
            .stdin(Stdio::from(handle))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
        Ok(())
    }
}

fn fatal_exit(status: u32) -> bool {
    // Include the fatal Windows status range. Ctrl+C is an intentional console exit.
    status >> 28 == 0xc && status != 0xc000013a
}

/// Wait in the helper process and publish a bounded, per-session-slot incident
/// report. Normal closes and errors already handled by the game exit quietly.
pub fn observe_native_exit(game: &str, identity: &GameIdentity, version: &str) -> io::Result<()> {
    let mut args = std::env::args_os().skip(2);
    let slot = args
        .next()
        .and_then(|s| s.to_str()?.parse::<u8>().ok())
        .filter(|&n| n < 4 && args.next().is_none())
        .ok_or_else(|| io::Error::other("invalid native exit observer slot"))?;
    let stdin = io::stdin();
    let handle = stdin.as_raw_handle();
    // SAFETY: stdin owns the inherited process handle throughout these calls.
    let pid = unsafe { GetProcessId(handle) };
    if pid == 0 || unsafe { WaitForSingleObject(handle, INFINITE) } != WAIT_OBJECT_0 {
        return Err(io::Error::last_os_error());
    }
    let mut status = 0;
    if unsafe { GetExitCodeProcess(handle, &mut status) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if fatal_exit(status) {
        let mut message = format!(
            "{game} closed unexpectedly. Windows exit code 0x{status:08X}. Relaunch the game to resume from your last save."
        );
        if let Ok(paths) = UserDataPaths::from_roaming(identity) {
            let path = paths.logs().join(format!("native-exit-{slot}.txt"));
            if engine_scene::publish_workspace_file(&path, |file| {
                writeln!(file, "Game: {game}\nBuild: {version}\nProcess: {pid}\nWindows exit code: 0x{status:08X}")
            }).is_ok() {
                message.push_str(&format!("\n\nIncident report: {}", path.display()));
            }
        }
        engine_platform::show_error_dialog(&format!("{game} — Unexpected exit"), &message);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::fatal_exit;

    #[test]
    fn fatal_windows_codes_are_distinct_from_orderly_exit_and_keyboard_interrupt() {
        for status in [0xc0000005, 0xc0000409, 0xc000001d] {
            assert!(fatal_exit(status));
        }
        for status in [0, 1, 101, 0xc000013a] {
            assert!(!fatal_exit(status));
        }
    }
}
