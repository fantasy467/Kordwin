//! Self process memory snapshot (Windows GetProcessMemoryInfo / Linux /proc).

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemSnapshot {
    pub working_set_bytes: u64,
    pub private_bytes: u64,
}

#[cfg(windows)]
pub fn snapshot() -> Option<MemSnapshot> {
    use windows_sys::Win32::System::ProcessStatus::{
        GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb) == 0 {
            return None;
        }
        Some(MemSnapshot {
            working_set_bytes: pmc.WorkingSetSize as u64,
            private_bytes: pmc.PagefileUsage as u64,
        })
    }
}

#[cfg(target_os = "linux")]
pub fn snapshot() -> Option<MemSnapshot> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let mut rss_kb = 0u64;
    let mut hwm_kb = 0u64;
    for line in status.lines() {
        if let Some(v) = line.strip_prefix("VmRSS:") {
            rss_kb = parse_kb(v).unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("VmHWM:") {
            hwm_kb = parse_kb(v).unwrap_or(0);
        }
    }
    let mut private_kb = 0u64;
    if let Ok(rollup) = std::fs::read_to_string("/proc/self/smaps_rollup") {
        for line in rollup.lines() {
            if let Some(v) = line.strip_prefix("Private_Clean:") {
                private_kb += parse_kb(v).unwrap_or(0);
            } else if let Some(v) = line.strip_prefix("Private_Dirty:") {
                private_kb += parse_kb(v).unwrap_or(0);
            }
        }
    }
    if private_kb == 0 {
        private_kb = hwm_kb;
    }
    Some(MemSnapshot {
        working_set_bytes: rss_kb.saturating_mul(1024),
        private_bytes: private_kb.saturating_mul(1024),
    })
}

#[cfg(target_os = "linux")]
fn parse_kb(rest: &str) -> Option<u64> {
    rest.split_whitespace().next()?.parse().ok()
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn snapshot() -> Option<MemSnapshot> {
    None
}

pub fn log_phase(phase: &str) {
    if let Some(m) = snapshot() {
        eprintln!(
            "MEMORY phase={phase} workingset_bytes={} private_bytes={} workingset_mib={:.2} private_mib={:.2}",
            m.working_set_bytes,
            m.private_bytes,
            m.working_set_bytes as f64 / 1048576.0,
            m.private_bytes as f64 / 1048576.0
        );
    } else {
        eprintln!("MEMORY phase={phase} unavailable=true");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshot_has_nonzero_working_set() {
        let m = snapshot().expect("snapshot");
        assert!(m.working_set_bytes > 0);
    }
}
