//! Transfer speed estimator: use the last real transfer speed, a 20 MB probe,
//! or a safe 20 MB/s start. After a transfer, record the actual bytes and
//! seconds and show both the estimate and the actual numbers. The learned
//! speed lives in `<config_dir>/transfer-speed.json` (override
//! `FBX_TRANSFER_SPEED`), never in a project folder.

use crate::store;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Conservative starting speed for a home LAN, in MB/s.
pub const DEFAULT_SPEED_MB_S: f64 = 20.0;
/// Size of the local write/read speed probe in bytes.
pub const PROBE_BYTES: u64 = 20 * 1024 * 1024;
const MIB: f64 = 1024.0 * 1024.0;

/// Estimate vs actual for one real transfer.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SpeedComparison {
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub estimate_mb_s: f64,
    #[serde(default)]
    pub estimate_seconds: u64,
    #[serde(default)]
    pub actual_mb_s: f64,
    #[serde(default)]
    pub actual_seconds: f64,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub recorded_at: u64,
}

/// Saved speed state. `source` is `learned` (real transfer), `probe` (20 MB
/// local probe) or empty/default when nothing has been measured yet.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct SpeedRecord {
    #[serde(default)]
    pub learned_mb_s: f64,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub samples: u32,
    #[serde(default)]
    pub probe_bytes: u64,
    #[serde(default)]
    pub last: Option<SpeedComparison>,
    #[serde(default)]
    pub updated_at: u64,
}

/// What the estimator uses now, plus the last estimate-vs-actual line.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct SpeedStatus {
    pub default_mb_s: f64,
    pub active_mb_s: f64,
    /// `learned`, `probe` or `default`.
    pub source: String,
    pub note: String,
    pub learned_mb_s: Option<f64>,
    pub samples: u32,
    pub last: Option<SpeedComparison>,
    pub updated_at: u64,
}

pub fn speed_path() -> PathBuf {
    if let Ok(p) = std::env::var("FBX_TRANSFER_SPEED") {
        if !p.trim().is_empty() {
            return PathBuf::from(p);
        }
    }
    store::config_dir().join("transfer-speed.json")
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub fn speed_label(v: f64) -> String {
    let r = round2(v);
    if (r - r.round()).abs() < 0.005 {
        format!("{:.0}", r)
    } else {
        format!("{:.2}", r)
    }
}

fn time_label(seconds: f64) -> String {
    if seconds >= 60.0 {
        format!("{:.1} min", seconds / 60.0)
    } else {
        format!("{:.1} s", seconds)
    }
}

/// Default note used when no speed has been learned or probed.
pub fn default_note() -> String {
    format!(
        "{} MB/s default; no real transfer speed learned yet (run `fbx speed --probe` for a 20 MB probe)",
        speed_label(DEFAULT_SPEED_MB_S)
    )
}

pub fn load_record_from(path: &Path) -> SpeedRecord {
    fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<SpeedRecord>(&t).ok())
        .unwrap_or_default()
}

pub fn save_record_to(path: &Path, rec: &SpeedRecord) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {}", parent.display(), e))?;
        }
    }
    let text = serde_json::to_string_pretty(rec).map_err(|e| e.to_string())?;
    let tmp = path.with_extension(format!("json.tmp{}", std::process::id()));
    fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {}", tmp.display(), e))?;
    if fs::rename(&tmp, path).is_err() {
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path).map_err(|e| format!("cannot write {}: {}", path.display(), e))?;
    }
    Ok(())
}

/// Turn a saved record into the active estimate. A bad record falls back to
/// the safe 20 MB/s default.
pub fn status_from(rec: &SpeedRecord) -> SpeedStatus {
    let learned = rec.learned_mb_s.is_finite() && rec.learned_mb_s > 0.0;
    if learned {
        let source = if rec.source == "probe" { "probe" } else { "learned" };
        let note = if source == "probe" {
            let mb = if rec.probe_bytes > 0 {
                rec.probe_bytes as f64 / MIB
            } else {
                PROBE_BYTES as f64 / MIB
            };
            format!(
                "{} MB/s measured by a {:.0} MB local probe",
                speed_label(rec.learned_mb_s),
                mb
            )
        } else {
            let extra = if rec.samples > 1 {
                format!(" ({} samples)", rec.samples)
            } else {
                String::new()
            };
            format!(
                "{} MB/s learned from the last real transfer{}",
                speed_label(rec.learned_mb_s),
                extra
            )
        };
        SpeedStatus {
            default_mb_s: DEFAULT_SPEED_MB_S,
            active_mb_s: round2(rec.learned_mb_s),
            source: source.to_string(),
            note,
            learned_mb_s: Some(round2(rec.learned_mb_s)),
            samples: rec.samples,
            last: rec.last.clone(),
            updated_at: rec.updated_at,
        }
    } else {
        SpeedStatus {
            default_mb_s: DEFAULT_SPEED_MB_S,
            active_mb_s: DEFAULT_SPEED_MB_S,
            source: "default".to_string(),
            note: default_note(),
            learned_mb_s: None,
            samples: rec.samples,
            last: rec.last.clone(),
            updated_at: rec.updated_at,
        }
    }
}

pub fn load_status_from(path: &Path) -> SpeedStatus {
    status_from(&load_record_from(path))
}

pub fn load_status() -> SpeedStatus {
    load_status_from(&speed_path())
}

/// Record one real transfer. Both numbers are saved and shown: the estimate
/// made before the transfer and the actual speed measured after it. Later
/// plans use the actual speed.
pub fn record_transfer_at(
    path: &Path,
    project: &str,
    bytes: u64,
    seconds: f64,
    estimate_mb_s: f64,
    now: u64,
) -> Result<SpeedStatus, String> {
    if bytes == 0 {
        return Err("bytes must be greater than zero".to_string());
    }
    if !seconds.is_finite() || seconds <= 0.0 {
        return Err("seconds must be greater than zero".to_string());
    }
    let estimate = if estimate_mb_s.is_finite() && estimate_mb_s > 0.0 {
        estimate_mb_s
    } else {
        DEFAULT_SPEED_MB_S
    };
    let actual = round2((bytes as f64 / MIB) / seconds);
    if !actual.is_finite() || actual <= 0.0 {
        return Err("could not compute actual speed".to_string());
    }
    let est_seconds = ((bytes as f64 / (estimate * MIB)).ceil() as u64).max(1);
    let actual_seconds = round2(seconds);
    let project_name = project.trim();
    let who = if project_name.is_empty() {
        String::new()
    } else {
        format!(" {}", project_name)
    };
    let text = format!(
        "Last transfer{}: estimate {} at {} MB/s · actual {} at {} MB/s",
        who,
        time_label(est_seconds as f64),
        speed_label(estimate),
        time_label(actual_seconds),
        speed_label(actual)
    );
    let mut rec = load_record_from(path);
    rec.learned_mb_s = actual;
    rec.source = "learned".to_string();
    rec.samples = rec.samples.saturating_add(1);
    rec.probe_bytes = 0;
    rec.updated_at = now;
    rec.last = Some(SpeedComparison {
        project: project_name.to_string(),
        bytes,
        estimate_mb_s: round2(estimate),
        estimate_seconds: est_seconds,
        actual_mb_s: actual,
        actual_seconds,
        text,
        recorded_at: now,
    });
    save_record_to(path, &rec)?;
    Ok(status_from(&rec))
}

pub fn record_transfer(
    project: &str,
    bytes: u64,
    seconds: f64,
    estimate_mb_s: f64,
    now: u64,
) -> Result<SpeedStatus, String> {
    record_transfer_at(
        &speed_path(),
        project,
        bytes,
        seconds,
        estimate_mb_s,
        now,
    )
}

/// Write and read a probe file in `dir`, time the write of `bytes`, and save
/// the measured local speed. This is a disk probe, not a network measurement.
pub fn probe_speed_at(
    path: &Path,
    dir: &Path,
    bytes: u64,
    now: u64,
) -> Result<SpeedStatus, String> {
    let bytes = if bytes == 0 { PROBE_BYTES } else { bytes };
    fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {}", dir.display(), e))?;
    let file = dir.join(format!(
        "fbx-speed-probe-{}-{}.bin",
        std::process::id(),
        now
    ));
    let result = (|| -> Result<SpeedStatus, String> {
        let chunk = vec![0x5Au8; 64 * 1024];
        let start = Instant::now();
        {
            let mut out =
                File::create(&file).map_err(|e| format!("cannot write {}: {}", file.display(), e))?;
            let mut left = bytes;
            while left > 0 {
                let n = left.min(chunk.len() as u64) as usize;
                out.write_all(&chunk[..n])
                    .map_err(|e| format!("probe write failed: {}", e))?;
                left -= n as u64;
            }
            out.flush().map_err(|e| format!("probe flush failed: {}", e))?;
        }
        let write_secs = start.elapsed().as_secs_f64().max(0.000_001);
        // Read it back so the probe also checks the file can be read.
        {
            let mut inp =
                File::open(&file).map_err(|e| format!("cannot read {}: {}", file.display(), e))?;
            let mut buf = vec![0u8; 64 * 1024];
            let mut read = 0u64;
            loop {
                let n = inp
                    .read(&mut buf)
                    .map_err(|e| format!("probe read failed: {}", e))?;
                if n == 0 {
                    break;
                }
                read += n as u64;
            }
            if read != bytes {
                return Err(format!("probe read {} bytes, expected {}", read, bytes));
            }
        }
        let actual = round2((bytes as f64 / MIB) / write_secs);
        if !actual.is_finite() || actual <= 0.0 {
            return Err("could not compute probe speed".to_string());
        }
        let mut rec = load_record_from(path);
        rec.learned_mb_s = actual;
        rec.source = "probe".to_string();
        rec.samples = rec.samples.saturating_add(1);
        rec.probe_bytes = bytes;
        rec.updated_at = now;
        save_record_to(path, &rec)?;
        Ok(status_from(&rec))
    })();
    let _ = fs::remove_file(&file);
    result
}

pub fn probe_speed(bytes: u64, now: u64) -> Result<SpeedStatus, String> {
    probe_speed_at(
        &speed_path(),
        &std::env::temp_dir(),
        bytes,
        now,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(tag: &str) -> (PathBuf, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "fbx-speed-{}-{}-{}",
            tag,
            std::process::id(),
            store::now()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("transfer-speed.json");
        (dir, path)
    }

    #[test]
    fn default_is_20_mb_s_until_learned() {
        let st = status_from(&SpeedRecord::default());
        assert_eq!(st.active_mb_s, 20.0);
        assert_eq!(st.source, "default");
        assert_eq!(st.learned_mb_s, None);
        assert!(st.note.contains("20 MB/s default"));
        assert!(st.note.contains("probe"));
        assert!(st.last.is_none());
    }

    #[test]
    fn learned_record_replaces_default_and_bad_record_falls_back() {
        let rec = SpeedRecord {
            learned_mb_s: 33.333,
            source: "learned".to_string(),
            samples: 2,
            ..Default::default()
        };
        let st = status_from(&rec);
        assert_eq!(st.source, "learned");
        assert_eq!(st.active_mb_s, 33.33);
        assert!(st.note.contains("learned from the last real transfer"));
        assert!(st.note.contains("2 samples"));

        let bad = SpeedRecord {
            learned_mb_s: -4.0,
            source: "learned".to_string(),
            ..Default::default()
        };
        let fallback = status_from(&bad);
        assert_eq!(fallback.active_mb_s, 20.0);
        assert_eq!(fallback.source, "default");
    }

    #[test]
    fn recording_real_transfer_learns_speed_and_shows_estimate_and_actual() {
        let (dir, path) = temp_path("record");
        // 60 MiB at 20 MB/s estimates 3 s; 5 s actual means 12 MB/s.
        let st = record_transfer_at(&path, "demo", 60 * 1024 * 1024, 5.0, 20.0, 100).unwrap();
        assert_eq!(st.learned_mb_s, Some(12.0));
        assert_eq!(st.active_mb_s, 12.0);
        assert_eq!(st.source, "learned");
        assert_eq!(st.samples, 1);
        let last = st.last.expect("last comparison");
        assert_eq!(last.estimate_seconds, 3);
        assert_eq!(last.actual_seconds, 5.0);
        assert_eq!(last.actual_mb_s, 12.0);
        assert!(last.text.contains("estimate 3.0 s at 20 MB/s"));
        assert!(last.text.contains("actual 5.0 s at 12 MB/s"));
        assert!(last.text.contains("demo"));

        let loaded = load_status_from(&path);
        assert_eq!(loaded.active_mb_s, 12.0);
        assert!(!loaded.note.contains("Last transfer"));
        assert_eq!(loaded.last.unwrap().text, last.text);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn second_transfer_uses_previous_learned_speed_in_estimate() {
        let (dir, path) = temp_path("twice");
        // First: 60 MiB in 3 s -> actual 20 MB/s.
        record_transfer_at(&path, "demo", 60 * 1024 * 1024, 3.0, 20.0, 1).unwrap();
        // Second: estimate uses 20 MB/s; 60 MiB in 1.5 s -> actual 40 MB/s.
        let st = record_transfer_at(&path, "demo", 60 * 1024 * 1024, 1.5, 20.0, 2).unwrap();
        assert_eq!(st.samples, 2);
        assert_eq!(st.active_mb_s, 40.0);
        let last = st.last.unwrap();
        assert!(last.text.contains("estimate 3.0 s at 20 MB/s"));
        assert!(last.text.contains("actual 1.5 s at 40 MB/s"));
        assert!(st.note.contains("2 samples"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_record_values_are_rejected() {
        let (dir, path) = temp_path("bad");
        assert!(record_transfer_at(&path, "demo", 0, 1.0, 20.0, 1).is_err());
        assert!(record_transfer_at(&path, "demo", 1000, 0.0, 20.0, 1).is_err());
        assert!(record_transfer_at(&path, "demo", 1000, f64::NAN, 20.0, 1).is_err());
        assert!(!path.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_speed_file_falls_back_to_default() {
        let (dir, path) = temp_path("corrupt");
        fs::write(&path, "not json").unwrap();
        let st = load_status_from(&path);
        assert_eq!(st.active_mb_s, 20.0);
        assert_eq!(st.source, "default");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn local_probe_measures_speed_and_is_used_by_plan() {
        let (dir, path) = temp_path("probe");
        let probe_dir = dir.join("tmp");
        let st = probe_speed_at(&path, &probe_dir, 2 * 1024 * 1024, 55).unwrap();
        assert_eq!(st.source, "probe");
        assert!(st.learned_mb_s.unwrap() > 0.0);
        assert!(st.note.contains("local probe"));
        assert_eq!(st.samples, 1);
        // The temporary probe file is removed.
        let left = fs::read_dir(&probe_dir).unwrap().count();
        assert_eq!(left, 0);
        let loaded = load_status_from(&path);
        assert_eq!(loaded.source, "probe");
        assert_eq!(loaded.active_mb_s, st.active_mb_s);
        let _ = fs::remove_dir_all(&dir);
    }
}
