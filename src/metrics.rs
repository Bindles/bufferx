//! Local usage metrics: append-only event log and honest summaries.
//!
//! No secrets, no prompt text, no file contents. Only counts, times and names.
//! Events go to `%APPDATA%\fbx\metrics.jsonl` (Linux: `~/.config/fbx/`).

use crate::store;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::UNIX_EPOCH;

pub const WINDOW_DAYS: usize = 14;
const DAY_SECS: u64 = 86_400;
const MAX_EVENTS_READ: usize = 12_000;
const ROTATE_BYTES: u64 = 3_000_000;
const KEEP_LINES: usize = 3_000;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Event {
    pub ts: u64,
    pub kind: String,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub pc: Option<String>,
    #[serde(default)]
    pub job: Option<String>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub duration_secs: Option<f64>,
    #[serde(default)]
    pub detail: Option<String>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct ProfileStats {
    pub sessions: u64,
    pub session_secs_total: u64,
    pub session_secs_today: u64,
    pub session_secs_7d: u64,
    pub last_used: Option<u64>,
    /// Last WINDOW_DAYS days, oldest first.
    pub daily_secs: Vec<u64>,
    pub fail_count: u64,
    pub ready_count: u64,
    pub avg_start_secs: Option<f64>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct DailyPoint {
    pub day: u64,
    pub ts: u64,
    pub session_secs: u64,
    pub sessions: u64,
    pub launches: u64,
    pub jobs_done: u64,
    pub jobs_failed: u64,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Insights {
    pub generated: u64,
    pub tracking_since: Option<u64>,
    pub daily: Vec<DailyPoint>,
    pub profiles: BTreeMap<String, ProfileStats>,
    pub total_sessions: u64,
    pub total_session_secs: u64,
    pub today_session_secs: u64,
    pub week_session_secs: u64,
    pub launches: u64,
    pub ready: u64,
    pub stops: u64,
    pub failures: u64,
    pub avg_start_secs: Option<f64>,
    /// ready / (ready + launch failures), in 0..1.
    pub success_rate: Option<f64>,
    pub jobs_done: u64,
    pub jobs_failed: u64,
    pub jobs_avg_secs: Option<f64>,
    pub streak_days: u64,
    pub active_days: u64,
}

pub fn events_path() -> PathBuf {
    store::config_dir().join("metrics.jsonl")
}

fn clip(s: &str, n: usize) -> String {
    let mut out: String = s.chars().take(n).collect();
    if s.chars().count() > n {
        out.push('…');
    }
    out
}

pub fn record(kind: &str, profile: Option<&str>, duration_secs: Option<f64>, detail: Option<&str>) {
    record_event(Event {
        ts: store::now(),
        kind: kind.to_string(),
        profile: profile.map(str::to_string),
        pc: None,
        job: None,
        title: None,
        duration_secs,
        detail: detail.map(|s| clip(s, 240)),
    });
}

pub fn record_event(ev: Event) {
    let path = events_path();
    if let Some(p) = path.parent() {
        let _ = fs::create_dir_all(p);
    }
    if let Ok(m) = fs::metadata(&path) {
        if m.len() > ROTATE_BYTES {
            if let Ok(old) = fs::read_to_string(&path) {
                let lines: Vec<&str> = old.lines().collect();
                let skip = lines.len().saturating_sub(KEEP_LINES);
                let mut keep = lines[skip..].join("\n");
                if !keep.is_empty() {
                    keep.push('\n');
                }
                let _ = fs::write(&path, keep);
            }
        }
    }
    let line = match serde_json::to_string(&ev) {
        Ok(s) => s,
        Err(_) => return,
    };
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{}", line);
    }
}

struct EventsCache {
    key: (PathBuf, u64, u64),
    events: Vec<Event>,
}

static EVENTS_CACHE: Mutex<Option<EventsCache>> = Mutex::new(None);

/// Read the metrics log. Parse only when its path, size or modified time changes.
pub fn load_events() -> Vec<Event> {
    let path = events_path();
    let meta = match fs::metadata(&path) {
        Ok(m) => m,
        Err(_) => return Vec::new(),
    };
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let key = (path.clone(), meta.len(), modified);
    if let Ok(guard) = EVENTS_CACHE.lock() {
        if let Some(cache) = guard.as_ref() {
            if cache.key == key {
                return cache.events.clone();
            }
        }
    }
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let lines: Vec<&str> = text.lines().collect();
    let skip = lines.len().saturating_sub(MAX_EVENTS_READ);
    let events: Vec<Event> = lines[skip..]
        .iter()
        .filter_map(|l| serde_json::from_str::<Event>(l).ok())
        .collect();
    if let Ok(mut guard) = EVENTS_CACHE.lock() {
        *guard = Some(EventsCache {
            key,
            events: events.clone(),
        });
    }
    events
}

pub fn insights(now: u64, running: &[(String, u64)]) -> Insights {
    let events = load_events();
    summarize(&events, now, running)
}

/// Pure summary over events plus currently running profiles `(profile id, started ts)`.
pub fn summarize(events: &[Event], now: u64, running: &[(String, u64)]) -> Insights {
    let today = now / DAY_SECS;
    let first_day = today + 1 - WINDOW_DAYS as u64;
    let mut daily: Vec<DailyPoint> = (0..WINDOW_DAYS)
        .map(|i| {
            let day = first_day + i as u64;
            DailyPoint {
                day,
                ts: day * DAY_SECS,
                ..Default::default()
            }
        })
        .collect();
    let mut out = Insights {
        generated: now,
        daily: Vec::new(),
        ..Default::default()
    };
    let mut prof: BTreeMap<String, ProfileStats> = BTreeMap::new();

    let mut ready_secs: Vec<f64> = Vec::new();
    let mut job_secs: Vec<f64> = Vec::new();

    for ev in events {
        if out.tracking_since.is_none() {
            out.tracking_since = Some(ev.ts);
        }
        let day = ev.ts / DAY_SECS;
        let slot = if day >= first_day && day <= today {
            Some((day - first_day) as usize)
        } else {
            None
        };
        match ev.kind.as_str() {
            "launch" => {
                out.launches += 1;
                if let Some(i) = slot {
                    daily[i].launches += 1;
                }
            }
            "ready" => {
                out.ready += 1;
                if let Some(d) = ev.duration_secs {
                    if d >= 0.0 {
                        ready_secs.push(d);
                        if let Some(p) = &ev.profile {
                            let e = prof.entry(p.clone()).or_default();
                            if e.daily_secs.is_empty() {
                                e.daily_secs = vec![0; WINDOW_DAYS];
                            }
                            e.ready_count += 1;
                        }
                    }
                }
            }
            "launch_failed" => {
                out.failures += 1;
                if let Some(p) = &ev.profile {
                    let e = ensure_prof(&mut prof, p);
                    e.fail_count += 1;
                }
            }
            "stop" => {
                out.stops += 1;
                let dur = ev.duration_secs.unwrap_or(0.0).max(0.0) as u64;
                let p = ev.profile.clone().unwrap_or_else(|| "unknown".into());
                let e = ensure_prof(&mut prof, &p);
                e.sessions += 1;
                e.session_secs_total += dur;
                let end_day = ev.ts / DAY_SECS;
                if end_day >= first_day && end_day <= today {
                    e.daily_secs[(end_day - first_day) as usize] += dur;
                }
                if end_day == today {
                    e.session_secs_today += dur;
                }
                if end_day >= today.saturating_sub(6) {
                    e.session_secs_7d += dur;
                }
                e.last_used = Some(e.last_used.map(|x| x.max(ev.ts)).unwrap_or(ev.ts));
                out.total_sessions += 1;
                out.total_session_secs += dur;
                if end_day == today {
                    out.today_session_secs += dur;
                }
                if end_day >= today.saturating_sub(6) {
                    out.week_session_secs += dur;
                }
                if let Some(i) = slot {
                    daily[i].sessions += 1;
                    daily[i].session_secs += dur;
                }
            }
            "job_done" => {
                out.jobs_done += 1;
                if let Some(d) = ev.duration_secs {
                    if d >= 0.0 {
                        job_secs.push(d);
                    }
                }
                if let Some(i) = slot {
                    daily[i].jobs_done += 1;
                }
            }
            "job_failed" => {
                out.jobs_failed += 1;
                if let Some(i) = slot {
                    daily[i].jobs_failed += 1;
                }
            }
            _ => {}
        }
    }

    // Live sessions: add only the elapsed time since their start, once.
    for (id, started) in running {
        let elapsed = now.saturating_sub(*started);
        if elapsed == 0 {
            continue;
        }
        let e = ensure_prof(&mut prof, id);
        e.sessions += 1;
        e.session_secs_total += elapsed;
        e.session_secs_today += elapsed;
        e.session_secs_7d += elapsed;
        e.last_used = Some(now);
        e.daily_secs[WINDOW_DAYS - 1] += elapsed;
        out.total_sessions += 1;
        out.total_session_secs += elapsed;
        out.today_session_secs += elapsed;
        out.week_session_secs += elapsed;
        daily[WINDOW_DAYS - 1].sessions += 1;
        daily[WINDOW_DAYS - 1].session_secs += elapsed;
        let _ = started;
    }

    for e in prof.values_mut() {
        if e.daily_secs.len() != WINDOW_DAYS {
            e.daily_secs.resize(WINDOW_DAYS, 0);
        }
    }

    out.avg_start_secs = mean(&ready_secs);
    let attempts = out.ready + out.failures;
    out.success_rate = if attempts > 0 {
        Some(out.ready as f64 / attempts as f64)
    } else {
        None
    };
    out.jobs_avg_secs = mean(&job_secs);

    // Current streak: consecutive active days ending today.
    let mut streak = 0;
    for d in daily.iter().rev() {
        let active = d.session_secs > 0 || d.sessions > 0 || d.jobs_done > 0 || d.jobs_failed > 0 || d.launches > 0;
        if active {
            streak += 1;
        } else {
            break;
        }
    }
    out.streak_days = streak;
    out.active_days = daily
        .iter()
        .filter(|d| d.session_secs > 0 || d.sessions > 0 || d.jobs_done > 0 || d.jobs_failed > 0 || d.launches > 0)
        .count() as u64;
    out.daily = daily;
    out.profiles = prof;
    out
}

fn ensure_prof<'a>(map: &'a mut BTreeMap<String, ProfileStats>, id: &str) -> &'a mut ProfileStats {
    let e = map.entry(id.to_string()).or_default();
    if e.daily_secs.len() != WINDOW_DAYS {
        e.daily_secs = vec![0; WINDOW_DAYS];
    }
    e
}

fn mean(v: &[f64]) -> Option<f64> {
    if v.is_empty() {
        None
    } else {
        Some(v.iter().sum::<f64>() / v.len() as f64)
    }
}

/// Estimate launch ETA text helper: "avg 2.4s from 5 starts", or None when no history.
pub fn avg_start_label(i: &Insights) -> Option<String> {
    match (i.avg_start_secs, i.ready) {
        (Some(s), n) if n > 0 => Some(format!("{:.1}s avg start, {} starts", s, n)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(ts: u64, kind: &str, profile: Option<&str>, dur: Option<f64>) -> Event {
        Event {
            ts,
            kind: kind.into(),
            profile: profile.map(str::to_string),
            pc: None,
            job: None,
            title: None,
            duration_secs: dur,
            detail: None,
        }
    }

    #[test]
    fn sums_sessions_jobs_and_live() {
        let day = DAY_SECS;
        let now = 100 * day + 3600;
        let events = vec![
            ev(now - 3 * day, "launch", Some("a"), None),
            ev(now - 3 * day + 2, "ready", Some("a"), Some(2.0)),
            ev(now - 3 * day + 100, "stop", Some("a"), Some(98.0)),
            ev(now - 50, "stop", Some("b"), Some(50.0)),
            ev(now - 10, "job_done", Some("a"), Some(4.0)),
            ev(now - 5, "job_failed", Some("a"), Some(1.0)),
            ev(now, "launch_failed", Some("b"), None),
        ];
        let ins = summarize(&events, now, &[("a".to_string(), now - 20)]);
        assert_eq!(ins.stops, 2);
        assert_eq!(ins.total_sessions, 3);
        assert_eq!(ins.total_session_secs, 98 + 50 + 20);
        assert_eq!(ins.today_session_secs, 50 + 20);
        assert_eq!(ins.jobs_done, 1);
        assert_eq!(ins.jobs_failed, 1);
        assert!((ins.avg_start_secs.unwrap() - 2.0).abs() < 1e-9);
        let attempts = 1 + 1;
        assert!((ins.success_rate.unwrap() - 0.5).abs() < 1e-9);
        assert_eq!(attempts, 2);
        let a = ins.profiles.get("a").unwrap();
        assert_eq!(a.session_secs_total, 98 + 20);
        assert_eq!(a.daily_secs.len(), WINDOW_DAYS);
        assert_eq!(a.daily_secs[WINDOW_DAYS - 4], 98);
        assert_eq!(a.daily_secs[WINDOW_DAYS - 1], 20);
        assert_eq!(ins.streak_days, 1);
    }
}
