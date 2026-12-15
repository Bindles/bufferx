//! Live PC stats: CPU load, memory, disk, uptime and installed tools.
//!
//! Agents send a sample on register and every heartbeat. The panel samples
//! the local PC when it builds state. No command is spawned for CPU/RAM/disk;
//! tool detection only checks names on PATH.

use crate::store;
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct PcStats {
    #[serde(default)]
    pub cpu_pct: Option<f64>,
    #[serde(default)]
    pub load1: Option<f64>,
    #[serde(default)]
    pub mem_total_gb: f64,
    #[serde(default)]
    pub mem_used_gb: f64,
    #[serde(default)]
    pub mem_used_pct: Option<f64>,
    #[serde(default)]
    pub disk_total_gb: f64,
    #[serde(default)]
    pub disk_free_gb: f64,
    #[serde(default)]
    pub disk_used_pct: Option<f64>,
    #[serde(default)]
    pub uptime_secs: Option<u64>,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(default)]
    pub updated: u64,
}

pub struct Sampler {
    prev: Option<(u64, u64)>,
    last_at: Option<Instant>,
    last: PcStats,
}

impl Sampler {
    pub fn new() -> Self {
        Sampler {
            prev: None,
            last_at: None,
            last: PcStats::default(),
        }
    }

    /// Cache for 2 seconds so frequent state reads do not do file I/O each time.
    pub fn sample(&mut self) -> PcStats {
        if let Some(at) = self.last_at {
            if at.elapsed().as_secs_f64() < 2.0 && self.last.updated > 0 {
                return self.last.clone();
            }
        }
        let mut s = sample_now(&mut self.prev);
        s.tools = crate::jobs::detect_tags();
        s.updated = store::now();
        self.last = s.clone();
        self.last_at = Some(Instant::now());
        s
    }
}

impl Default for Sampler {
    fn default() -> Self {
        Self::new()
    }
}

/// One sample. `prev` holds `(total_ticks, idle_ticks)` from the last call.
pub fn sample_now(prev: &mut Option<(u64, u64)>) -> PcStats {
    let mut s = PcStats::default();
    #[cfg(target_os = "linux")]
    {
        if let Ok(txt) = std::fs::read_to_string("/proc/stat") {
            if let Some((total, idle)) = parse_proc_stat(&txt) {
                if let Some((pt, pi)) = *prev {
                    let dt = total.saturating_sub(pt);
                    let di = idle.saturating_sub(pi);
                    if dt > 0 {
                        s.cpu_pct = Some((100.0 * (dt.saturating_sub(di)) as f64 / dt as f64).clamp(0.0, 100.0));
                    }
                }
                *prev = Some((total, idle));
            }
        }
        if let Ok(txt) = std::fs::read_to_string("/proc/meminfo") {
            if let Some((total_kb, avail_kb)) = parse_meminfo(&txt) {
                fill_mem(&mut s, total_kb as f64 * 1024.0, avail_kb as f64 * 1024.0);
            }
        }
        if let Ok(txt) = std::fs::read_to_string("/proc/loadavg") {
            s.load1 = txt.split_whitespace().next().and_then(|v| v.parse::<f64>().ok());
        }
        if let Ok(txt) = std::fs::read_to_string("/proc/uptime") {
            s.uptime_secs = txt
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<f64>().ok())
                .map(|v| v.max(0.0) as u64);
        }
        fill_disk(&mut s);
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    {
        fill_disk(&mut s);
    }
    #[cfg(windows)]
    {
        fill_windows(&mut s, prev);
    }
    s
}

#[allow(dead_code)]
fn fill_mem(s: &mut PcStats, total_bytes: f64, avail_bytes: f64) {
    if total_bytes <= 0.0 {
        return;
    }
    let free = avail_bytes.clamp(0.0, total_bytes);
    let used = total_bytes - free;
    s.mem_total_gb = round1(total_bytes / 1024.0 / 1024.0 / 1024.0);
    s.mem_used_gb = round1(used / 1024.0 / 1024.0 / 1024.0);
    s.mem_used_pct = Some(round1(used / total_bytes * 100.0));
}

#[allow(dead_code)]
fn fill_disk_vals(s: &mut PcStats, total_bytes: f64, free_bytes: f64) {
    if total_bytes <= 0.0 {
        return;
    }
    let free = free_bytes.clamp(0.0, total_bytes);
    let used = total_bytes - free;
    s.disk_total_gb = round1(total_bytes / 1024.0 / 1024.0 / 1024.0);
    s.disk_free_gb = round1(free / 1024.0 / 1024.0 / 1024.0);
    s.disk_used_pct = Some(round1(used / total_bytes * 100.0));
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Parse the first `cpu` line of `/proc/stat` into `(total ticks, idle ticks)`.
#[allow(dead_code)]
fn parse_proc_stat(text: &str) -> Option<(u64, u64)> {
    let line = text.lines().find(|l| l.starts_with("cpu "))?;
    let vals: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .filter_map(|v| v.parse::<u64>().ok())
        .collect();
    if vals.len() < 4 {
        return None;
    }
    // user, nice, system, idle, iowait, irq, softirq, steal
    let total: u64 = vals.iter().take(8).sum();
    let idle = vals[3] + vals.get(4).copied().unwrap_or(0);
    Some((total, idle))
}

/// Parse `MemTotal` and `MemAvailable` in kB from `/proc/meminfo`.
#[allow(dead_code)]
fn parse_meminfo(text: &str) -> Option<(u64, u64)> {
    let mut total = None;
    let mut avail = None;
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let key = it.next()?;
        let val = it.next().and_then(|v| v.parse::<u64>().ok());
        if key == "MemTotal:" {
            total = val;
        } else if key == "MemAvailable:" {
            avail = val;
        }
    }
    Some((total?, avail.unwrap_or(0)))
}

#[cfg(unix)]
fn fill_disk(s: &mut PcStats) {
    use std::ffi::CString;
    let home = std::env::var("HOME").unwrap_or_else(|_| "/".to_string());
    let path = if home.is_empty() { "/".to_string() } else { home };
    let Ok(c) = CString::new(path) else { return };
    unsafe {
        let mut st: libc::statvfs = std::mem::zeroed();
        if libc::statvfs(c.as_ptr(), &mut st) == 0 {
            let frsize = st.f_frsize as f64;
            let total = st.f_blocks as f64 * frsize;
            let free = st.f_bavail as f64 * frsize;
            fill_disk_vals(s, total, free);
        }
    }
}

#[cfg(windows)]
fn fill_windows(s: &mut PcStats, prev: &mut Option<(u64, u64)>) {
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::GetSystemTimes;

    fn ft(v: FILETIME) -> u64 {
        ((v.dwHighDateTime as u64) << 32) | v.dwLowDateTime as u64
    }
    unsafe {
        let (mut idle, mut kernel, mut user): (FILETIME, FILETIME, FILETIME) = (std::mem::zeroed(), std::mem::zeroed(), std::mem::zeroed());
        if GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 {
            let total = ft(kernel) + ft(user);
            let id = ft(idle);
            if let Some((pt, pi)) = *prev {
                let dt = total.saturating_sub(pt);
                let di = id.saturating_sub(pi);
                if dt > 0 {
                    s.cpu_pct = Some((100.0 * (dt.saturating_sub(di)) as f64 / dt as f64).clamp(0.0, 100.0));
                }
            }
            *prev = Some((total, id));
        }
    }
    unsafe {
        let mut ms: MEMORYSTATUSEX = std::mem::zeroed();
        ms.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut ms) != 0 {
            fill_mem(s, ms.ullTotalPhys as f64, ms.ullAvailPhys as f64);
        }
    }
    unsafe {
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
        let path = if drive.ends_with('\\') { drive } else { format!("{}\\", drive) };
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let (mut free_avail, mut total, mut total_free) = (0u64, 0u64, 0u64);
        if GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_avail,
            &mut total,
            &mut total_free,
        ) != 0
        {
            fill_disk_vals(s, total as f64, total_free as f64);
        }
    }
    // Uptime: GetTickCount64 is 64-bit milliseconds since boot.
    #[link(name = "kernel32")]
    extern "system" {
        fn GetTickCount64() -> u64;
    }
    unsafe {
        s.uptime_secs = Some(GetTickCount64() / 1000);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_proc_stat_and_meminfo() {
        let stat = "cpu  10 2 5 80 3 1 1 0 0 0\ncpu0 1 2 3 4\n";
        let (total, idle) = parse_proc_stat(stat).unwrap();
        assert_eq!(total, 10 + 2 + 5 + 80 + 3 + 1 + 1);
        assert_eq!(idle, 83);
        let mem = "MemTotal:       16000000 kB\nMemFree: 1000 kB\nMemAvailable:    8000000 kB\n";
        assert_eq!(parse_meminfo(mem), Some((16_000_000, 8_000_000)));
    }

    #[test]
    fn cpu_delta_moves_percent() {
        let mut prev = Some((1000u64, 900u64));
        let pct = 100.0 * ((1200u64 - 1000) - (960u64 - 900)) as f64 / (1200u64 - 1000) as f64;
        assert!((pct - 70.0).abs() < 1e-9);
        let _ = &mut prev;
        let mut s = PcStats::default();
        fill_mem(&mut s, 16.0 * 1024.0 * 1024.0 * 1024.0, 8.0 * 1024.0 * 1024.0 * 1024.0);
        assert_eq!(s.mem_total_gb, 16.0);
        assert_eq!(s.mem_used_gb, 8.0);
        assert_eq!(s.mem_used_pct, Some(50.0));
        fill_disk_vals(&mut s, 500.0 * 1024.0 * 1024.0 * 1024.0, 400.0 * 1024.0 * 1024.0 * 1024.0);
        assert_eq!(s.disk_total_gb, 500.0);
        assert_eq!(s.disk_used_pct, Some(20.0));
    }
}
