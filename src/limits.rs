//! Start limits: copy cap, free disk floor and memory warning.
//!
//! The copy cap itself is enforced by the CLI and panel. This module checks
//! the disk floor before a start and builds the memory warning. A full disk
//! is a soft block: it refuses by default with the real numbers, and
//! `--force` overrides it.

use crate::pcstats::PcStats;

pub const DEFAULT_MAX_COPIES: usize = 4;
pub const DEFAULT_DISK_FLOOR_GB: f64 = 5.0;
pub const DEFAULT_MEM_WARN_GB: f64 = 2.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Limits {
    pub max_copies: usize,
    pub disk_floor_gb: f64,
    pub mem_warn_gb: f64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_copies: DEFAULT_MAX_COPIES,
            disk_floor_gb: DEFAULT_DISK_FLOOR_GB,
            mem_warn_gb: DEFAULT_MEM_WARN_GB,
        }
    }
}

fn env_f64(name: &str, default: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v >= 0.0)
        .unwrap_or(default)
}

impl Limits {
    pub fn from_env() -> Self {
        Limits {
            max_copies: std::env::var("FBX_MAX")
                .ok()
                .and_then(|v| v.trim().parse::<usize>().ok())
                .filter(|v| *v > 0)
                .unwrap_or(DEFAULT_MAX_COPIES),
            disk_floor_gb: env_f64("FBX_DISK_FLOOR_GB", DEFAULT_DISK_FLOOR_GB),
            mem_warn_gb: env_f64("FBX_MEM_WARN_GB", DEFAULT_MEM_WARN_GB),
        }
    }
}

/// Free RAM in GB from a live sample. Returns 0 when the sample has no memory
/// data (for example on a platform without a memory reader).
pub fn free_ram_gb(stats: &PcStats) -> f64 {
    if stats.mem_total_gb <= 0.0 {
        return 0.0;
    }
    (stats.mem_total_gb - stats.mem_used_gb).max(0.0)
}

/// Check limits before a start. `running` is the number of copies running now.
/// Returns warnings to show; returns an error with numbers when the disk floor
/// is not met and `force` is false.
pub fn check(
    limits: &Limits,
    stats: &PcStats,
    running: usize,
    force: bool,
) -> Result<Vec<String>, String> {
    let mut warnings = Vec::new();

    // Memory warning: show free RAM when it is low, and before the next start
    // would reach the copy cap.
    if stats.mem_total_gb > 0.0 {
        let free_ram = free_ram_gb(stats);
        let low = limits.mem_warn_gb > 0.0 && free_ram < limits.mem_warn_gb;
        let near_cap = limits.max_copies > 0 && running + 1 >= limits.max_copies;
        if low || near_cap {
            if low {
                warnings.push(format!(
                    "warning: low memory: {:.1} GB free RAM of {:.1} GB (warning below {:.1} GB).",
                    free_ram, stats.mem_total_gb, limits.mem_warn_gb
                ));
            } else {
                warnings.push(format!(
                    "warning: memory before the cap: {:.1} GB free RAM of {:.1} GB; this start reaches {} of {} copies.",
                    free_ram,
                    stats.mem_total_gb,
                    running + 1,
                    limits.max_copies
                ));
            }
        }
    }

    // Disk floor: soft block with the real free and floor numbers.
    if limits.disk_floor_gb > 0.0
        && stats.disk_total_gb > 0.0
        && stats.disk_free_gb < limits.disk_floor_gb
    {
        let msg = format!(
            "blocked: only {:.1} GB free disk ({}), below the floor of {:.1} GB. Free some disk space or use --force.",
            stats.disk_free_gb,
            if stats.disk_total_gb > 0.0 {
                format!("{:.1} GB total", stats.disk_total_gb)
            } else {
                "size unknown".to_string()
            },
            limits.disk_floor_gb
        );
        if !force {
            return Err(msg);
        }
        warnings.push(format!("warning: --force overrides: {}", msg));
    }

    Ok(warnings)
}

/// Live check for start paths: sample this PC and count running copies.
pub fn preflight(force: bool) -> Result<Vec<String>, String> {
    let limits = Limits::from_env();
    let mut prev = None;
    let stats = crate::pcstats::sample_now(&mut prev);
    let running = crate::launch::running().len();
    check(&limits, &stats, running, force)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats(disk_total: f64, disk_free: f64, mem_total: f64, mem_used: f64) -> PcStats {
        PcStats {
            disk_total_gb: disk_total,
            disk_free_gb: disk_free,
            mem_total_gb: mem_total,
            mem_used_gb: mem_used,
            ..PcStats::default()
        }
    }

    #[test]
    fn disk_floor_blocks_with_numbers() {
        let limits = Limits::default();
        let s = stats(200.0, 1.2, 16.0, 4.0);
        let err = check(&limits, &s, 0, false).unwrap_err();
        assert!(err.contains("blocked: only 1.2 GB free disk"), "{}", err);
        assert!(err.contains("floor of 5.0 GB"), "{}", err);
        assert!(err.contains("--force"), "{}", err);
    }

    #[test]
    fn force_overrides_disk_floor_and_still_shows_numbers() {
        let limits = Limits::default();
        let s = stats(200.0, 0.4, 16.0, 4.0);
        let warnings = check(&limits, &s, 0, true).unwrap();
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("0.4 GB free disk"), "{}", warnings[0]);
        assert!(warnings[0].contains("5.0 GB"), "{}", warnings[0]);
    }

    #[test]
    fn memory_warning_shows_free_ram_and_cap_warning() {
        let limits = Limits::default();
        let low = stats(200.0, 100.0, 16.0, 15.2);
        let warnings = check(&limits, &low, 0, false).unwrap();
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("0.8 GB free RAM"), "{}", warnings[0]);
        assert!(warnings[0].contains("low memory"), "{}", warnings[0]);

        let fine = stats(200.0, 100.0, 16.0, 4.0);
        assert!(check(&limits, &fine, 0, false).unwrap().is_empty());

        let near = check(&limits, &fine, 3, false).unwrap();
        assert_eq!(near.len(), 1);
        assert!(near[0].contains("4 of 4 copies"), "{}", near[0]);
        assert!(near[0].contains("12.0 GB free RAM"), "{}", near[0]);
    }

    #[test]
    fn missing_stats_do_not_soft_block() {
        let limits = Limits::default();
        let s = PcStats::default();
        assert!(check(&limits, &s, 0, false).unwrap().is_empty());
        let zero_free = stats(200.0, 0.0, 16.0, 4.0);
        assert!(check(&limits, &zero_free, 0, false).is_err());
    }
}
