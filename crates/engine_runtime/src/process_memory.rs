//! Process-private committed bytes and resident working-set bytes on Windows.
#[derive(Clone, Copy, Debug)]
pub struct ProcessMemory {
    pub private: usize,
    pub working: usize,
}
#[cfg(target_os = "windows")]
pub fn process_memory() -> Result<ProcessMemory, String> {
    use windows_sys::Win32::System::{
        ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
        },
        Threading::GetCurrentProcess,
    };
    let mut m = PROCESS_MEMORY_COUNTERS_EX {
        cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
        ..Default::default()
    };
    // Own-process pseudo handle, correctly-sized repr(C) buffer; no rights changes.
    let ok = unsafe {
        GetProcessMemoryInfo(
            GetCurrentProcess(),
            &mut m as *mut _ as *mut PROCESS_MEMORY_COUNTERS,
            m.cb,
        )
    };
    if ok == 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(ProcessMemory {
        private: m.PrivateUsage,
        working: m.WorkingSetSize,
    })
}
#[cfg(not(target_os = "windows"))]
pub fn process_memory() -> Result<ProcessMemory, String> {
    Err("resource memory diagnostic requires Windows".into())
}
