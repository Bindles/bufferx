//! Recap and work journal: what happened today, last session and this week.
//!
//! Sources: the local metrics log (profile sessions and jobs), the journal
//! notes file and currently running profiles. It never reads file bodies,
//! prompts, passwords or tokens. Export is opt-in (CLI file or panel download).

use crate::{jobs, launch, metrics, store};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

const DAY_SECS: u64 = 86_400;
const MAX_NOTES_READ: usize = 4000;
pub const MAX_NOTE_CHARS: usize = 500;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Note {
    pub ts: u64,
    pub text: String,
    #[serde(default)]
    pub tag: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Entry {
    pub ts: u64,
    /// session | started | job_done | job_failed | launch_failed | profile_added | note | live
    pub kind: String,
    pub title: String,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_secs: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pc: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job: Option<String>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct ProfileTime {
    pub id: String,
    pub label: String,
    pub secs: u64,
    pub sessions: u64,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct DayRecap {
    pub day: u64,
    pub date: String,
    pub focus_secs: u64,
    pub live_secs: u64,
    pub sessions: u64,
    pub jobs_done: u64,
    pub jobs_failed: u64,
    pub notes: u64,
    pub active: bool,
    pub profiles: Vec<ProfileTime>,
    /// Newest first.
    pub entries: Vec<Entry>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct PeriodSummary {
    pub days: u64,
    pub active_days: u64,
    pub focus_secs: u64,
    pub sessions: u64,
    pub jobs_done: u64,
    pub jobs_failed: u64,
    pub notes: u64,
    pub top_profile: Option<String>,
    pub profiles: Vec<ProfileTime>,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct Totals {
    pub tracking_since: Option<u64>,
    pub active_days: u64,
    pub focus_secs: u64,
    pub jobs_done: u64,
    pub jobs_failed: u64,
    pub notes: u64,
}

#[derive(Serialize, Clone, Debug)]
pub struct Recap {
    pub generated: u64,
    pub date: String,
    pub today: DayRecap,
    pub last_session: Option<DayRecap>,
    pub week: PeriodSummary,
    /// Active days and today, newest first, at most 31 days.
    pub days: Vec<DayRecap>,
    pub totals: Totals,
}

pub fn journal_path() -> PathBuf {
    store::config_dir().join("journal.jsonl")
}

/// Local calendar day number since 1970-01-01.
pub fn day_of(ts: u64) -> u64 {
    let local = ts as i64 + local_offset(ts);
    local.div_euclid(DAY_SECS as i64).max(0) as u64
}

/// Start of a local calendar day in Unix seconds. The offset is checked at the
/// guessed start, so a DST change between UTC midnight and local midnight does
/// not move the boundary by an hour.
fn day_start(day: u64) -> u64 {
    let utc0 = day as i64 * DAY_SECS as i64;
    let mut guess = utc0 - local_offset(utc0.max(0) as u64);
    for _ in 0..3 {
        let next = utc0 - local_offset(guess.max(0) as u64);
        if next == guess {
            break;
        }
        guess = next;
    }
    guess.max(0) as u64
}

/// Start and end Unix seconds for a local calendar day.
fn day_bounds(day: u64) -> (u64, u64) {
    (day_start(day), day_start(day + 1))
}

/// Civil date `YYYY-MM-DD` for a local day number since 1970-01-01.
pub fn date_string(day: u64) -> String {
    let (y, m, d) = civil_from_days(day as i64);
    format!("{:04}-{:02}-{:02}", y, m, d)
}

fn civil_from_days(day: i64) -> (i64, i64, i64) {
    let z = day + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(windows)]
fn local_offset(ts: u64) -> i64 {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::Time::SystemTimeToTzSpecificLocalTime;

    let days = (ts / DAY_SECS) as i64;
    let secs = ts % DAY_SECS;
    let (y, m, d) = civil_from_days(days);
    let utc = SYSTEMTIME {
        wYear: y as u16,
        wMonth: m as u16,
        wDay: d as u16,
        wHour: (secs / 3600) as u16,
        wMinute: ((secs % 3600) / 60) as u16,
        wSecond: (secs % 60) as u16,
        wMilliseconds: 0,
        wDayOfWeek: 0,
    };
    let mut local: SYSTEMTIME = unsafe { std::mem::zeroed() };
    let ok = unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) };
    if ok == 0 {
        return 0;
    }
    let local_ts = days_from_civil(local.wYear as i64, local.wMonth as i64, local.wDay as i64) * DAY_SECS as i64
        + local.wHour as i64 * 3600
        + local.wMinute as i64 * 60
        + local.wSecond as i64;
    local_ts - ts as i64
}

#[cfg(unix)]
fn local_offset(ts: u64) -> i64 {
    let t = ts as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let ok = unsafe { libc::localtime_r(&t, &mut tm) };
    if ok.is_null() {
        return 0;
    }
    let local_ts = days_from_civil(tm.tm_year as i64 + 1900, tm.tm_mon as i64 + 1, tm.tm_mday as i64) * DAY_SECS as i64
        + tm.tm_hour as i64 * 3600
        + tm.tm_min as i64 * 60
        + tm.tm_sec as i64;
    local_ts - ts as i64
}

#[cfg(not(any(windows, unix)))]
fn local_offset(_ts: u64) -> i64 {
    0
}

pub fn fmt_duration(secs: u64) -> String {
    if secs < 60 {
        format!("{}s", secs)
    } else if secs < 3600 {
        let m = secs / 60;
        let s = secs % 60;
        if s == 0 {
            format!("{}m", m)
        } else {
            format!("{}m {}s", m, s)
        }
    } else {
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        if m == 0 {
            format!("{}h", h)
        } else {
            format!("{}h {}m", h, m)
        }
    }
}

fn clock(ts: u64) -> String {
    let local = ts as i64 + local_offset(ts);
    let secs = local.rem_euclid(DAY_SECS as i64) as u64;
    format!("{:02}:{:02}", secs / 3600, (secs % 3600) / 60)
}

pub fn load_notes() -> Vec<Note> {
    let text = match fs::read_to_string(journal_path()) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let lines: Vec<&str> = text.lines().collect();
    let skip = lines.len().saturating_sub(MAX_NOTES_READ);
    lines[skip..]
        .iter()
        .filter_map(|l| serde_json::from_str::<Note>(l).ok())
        .collect()
}

pub fn clean_tag(tag: &str) -> String {
    let t: String = tag
        .trim()
        .to_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(24)
        .collect();
    t
}

pub fn add_note(text: &str, tag: &str) -> Result<Note, String> {
    let clean = text.trim();
    if clean.is_empty() {
        return Err("note text is required".into());
    }
    if clean.chars().count() > MAX_NOTE_CHARS {
        return Err(format!("note is longer than {} characters", MAX_NOTE_CHARS));
    }
    let note = Note {
        ts: store::now(),
        text: clean.to_string(),
        tag: clean_tag(tag),
    };
    let path = journal_path();
    if let Some(p) = path.parent() {
        let _ = fs::create_dir_all(p);
    }
    let line = serde_json::to_string(&note).map_err(|e| format!("cannot encode note: {}", e))?;
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| format!("cannot open journal: {}", e))?;
    writeln!(f, "{}", line).map_err(|e| format!("cannot write journal: {}", e))?;
    Ok(note)
}

fn label_for(labels: &BTreeMap<String, String>, id: &str) -> String {
    labels.get(id).cloned().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| id.to_string())
}

fn pc_label(pc_names: &BTreeMap<String, String>, id: &str) -> String {
    pc_names.get(&id.to_lowercase()).cloned().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| id.to_string())
}

fn ensure_day(days: &mut BTreeMap<u64, DayRecap>, day: u64) -> &mut DayRecap {
    days.entry(day).or_insert_with(|| DayRecap {
        day,
        date: date_string(day),
        ..Default::default()
    })
}

/// Split a time range into local day buckets: `(day, seconds in that day)`.
fn day_overlaps(start: u64, end: u64) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    if end <= start {
        return out;
    }
    let mut day = day_of(start);
    let last_day = day_of(end);
    while day <= last_day && out.len() < 400 {
        let (day_start, day_end) = day_bounds(day);
        let a = start.max(day_start);
        let b = end.min(day_end);
        if b > a {
            out.push((day, b - a));
        }
        day += 1;
    }
    out
}

/// Pure recap builder over metrics events, running profiles, notes, profile
/// labels and PC names. `now` is Unix seconds.
pub fn build(
    now: u64,
    events: &[metrics::Event],
    running: &[(String, u64)],
    notes: &[Note],
    labels: &BTreeMap<String, String>,
    pc_names: &BTreeMap<String, String>,
) -> Recap {
    let today = day_of(now);
    let mut days: BTreeMap<u64, DayRecap> = BTreeMap::new();
    let mut day_profiles: BTreeMap<(u64, String), (u64, u64)> = BTreeMap::new();
    let mut tracking_since: Option<u64> = None;

    for ev in events {
        tracking_since = Some(tracking_since.map(|x| x.min(ev.ts)).unwrap_or(ev.ts));
        let day = day_of(ev.ts);
        let mut entry: Option<Entry> = None;
        match ev.kind.as_str() {
            "launch" => {
                // Launch is shown through ready/failed entries, not as its own line.
            }
            "ready" => {
                if let Some(pid) = &ev.profile {
                    let label = label_for(labels, pid);
                    let detail = match ev.duration_secs {
                        Some(d) if d >= 0.0 => format!("Ready in {:.1}s", d),
                        _ => "Started".to_string(),
                    };
                    entry = Some(Entry {
                        ts: ev.ts,
                        kind: "started".into(),
                        title: format!("Started {}", label),
                        detail,
                        duration_secs: ev.duration_secs,
                        profile: Some(pid.clone()),
                        pc: ev.pc.clone(),
                        job: None,
                    });
                }
            }
            "stop" => {
                let pid = ev.profile.clone().unwrap_or_else(|| "unknown".into());
                let label = label_for(labels, &pid);
                let dur = ev.duration_secs.unwrap_or(0.0).max(0.0) as u64;
                let start_ts = ev.ts.saturating_sub(dur);
                let start_day = day_of(start_ts);
                for (d, secs) in day_overlaps(start_ts, ev.ts) {
                    let part = ensure_day(&mut days, d);
                    part.focus_secs += secs;
                    let e = day_profiles.entry((d, pid.clone())).or_insert((0, 0));
                    e.0 += secs;
                    if d == start_day {
                        part.sessions += 1;
                        e.1 += 1;
                    }
                }
                if dur == 0 {
                    ensure_day(&mut days, day).sessions += 1;
                    let e = day_profiles.entry((day, pid.clone())).or_insert((0, 0));
                    e.1 += 1;
                }
                let detail = if start_day < day {
                    format!("{} of focus · started {}", fmt_duration(dur), date_string(start_day))
                } else {
                    format!("{} of focus", fmt_duration(dur))
                };
                entry = Some(Entry {
                    ts: ev.ts,
                    kind: "session".into(),
                    title: format!("Session in {}", label),
                    detail,
                    duration_secs: Some(ev.duration_secs.unwrap_or(dur as f64)),
                    profile: Some(pid),
                    pc: ev.pc.clone(),
                    job: None,
                });
            }
            "launch_failed" => {
                let pid = ev.profile.clone().unwrap_or_else(|| "unknown".into());
                let label = label_for(labels, &pid);
                entry = Some(Entry {
                    ts: ev.ts,
                    kind: "launch_failed".into(),
                    title: format!("Could not start {}", label),
                    detail: ev.detail.clone().unwrap_or_else(|| "Start failed".into()),
                    duration_secs: None,
                    profile: Some(pid),
                    pc: ev.pc.clone(),
                    job: None,
                });
            }
            "profile_added" => {
                let pid = ev.profile.clone().unwrap_or_else(|| "unknown".into());
                let label = label_for(labels, &pid);
                entry = Some(Entry {
                    ts: ev.ts,
                    kind: "profile_added".into(),
                    title: format!("Added profile {}", label),
                    detail: "Profile created".to_string(),
                    duration_secs: None,
                    profile: Some(pid),
                    pc: ev.pc.clone(),
                    job: None,
                });
            }
            "job_done" | "job_failed" => {
                let ok = ev.kind == "job_done";
                let title = ev.title.clone().filter(|s| !s.trim().is_empty()).unwrap_or_else(|| {
                    format!("Job {}", ev.job.clone().unwrap_or_default())
                });
                let pc = ev.pc.clone().unwrap_or_default();
                let pc_name = if pc.is_empty() { "a worker".to_string() } else { pc_label(pc_names, &pc) };
                let dur = ev.duration_secs.unwrap_or(0.0).max(0.0);
                let slot = ensure_day(&mut days, day);
                if ok {
                    slot.jobs_done += 1;
                } else {
                    slot.jobs_failed += 1;
                }
                let mut detail = if ok {
                    format!("Done in {} on {}", fmt_duration(dur as u64), pc_name)
                } else {
                    format!("Failed on {} after {}", pc_name, fmt_duration(dur as u64))
                };
                if !ok {
                    if let Some(err) = ev.detail.as_ref().filter(|s| !s.trim().is_empty()) {
                        detail = format!("{} · {}", detail, err.trim());
                    }
                }
                entry = Some(Entry {
                    ts: ev.ts,
                    kind: if ok { "job_done".into() } else { "job_failed".into() },
                    title: if ok { format!("Job done: {}", title) } else { format!("Job failed: {}", title) },
                    detail,
                    duration_secs: Some(ev.duration_secs.unwrap_or(dur)),
                    profile: ev.profile.clone(),
                    pc: if pc.is_empty() { None } else { Some(pc) },
                    job: ev.job.clone(),
                });
            }
            _ => {}
        }
        if let Some(e) = entry {
            ensure_day(&mut days, day).entries.push(e);
        }
    }

    // Journal notes become timeline entries too.
    for n in notes {
        tracking_since = Some(tracking_since.map(|x| x.min(n.ts)).unwrap_or(n.ts));
        let day = day_of(n.ts);
        let slot = ensure_day(&mut days, day);
        slot.notes += 1;
        slot.entries.push(Entry {
            ts: n.ts,
            kind: "note".into(),
            title: n.text.clone(),
            detail: if n.tag.is_empty() { String::new() } else { format!("#{}", n.tag) },
            duration_secs: None,
            profile: None,
            pc: None,
            job: None,
        });
    }

    // Currently running profiles add live focus time, split by local day.
    for (pid, started) in running {
        let elapsed = now.saturating_sub(*started);
        if elapsed == 0 {
            continue;
        }
        let start_day = day_of(*started);
        for (d, secs) in day_overlaps(*started, now) {
            let part = ensure_day(&mut days, d);
            part.live_secs += secs;
            part.focus_secs += secs;
            let e = day_profiles.entry((d, pid.clone())).or_insert((0, 0));
            e.0 += secs;
            if d == start_day {
                part.sessions += 1;
                e.1 += 1;
            }
        }
        let label = label_for(labels, pid);
        let detail = if start_day < today {
            format!("Live for {} · started {}", fmt_duration(elapsed), date_string(start_day))
        } else {
            format!("Live for {}", fmt_duration(elapsed))
        };
        let day = ensure_day(&mut days, today);
        day.entries.push(Entry {
            ts: now,
            kind: "live".into(),
            title: format!("Working now in {}", label),
            detail,
            duration_secs: Some(elapsed as f64),
            profile: Some(pid.clone()),
            pc: None,
            job: None,
        });
    }

    // Finish each day: profile totals, ordering, active flag.
    let mut built_days: Vec<DayRecap> = Vec::new();
    for (day_num, mut d) in days {
        let mut profs: Vec<ProfileTime> = day_profiles
            .iter()
            .filter(|((dd, _), _)| *dd == day_num)
            .map(|((_, pid), (secs, sess))| ProfileTime {
                id: pid.clone(),
                label: label_for(labels, pid),
                secs: *secs,
                sessions: *sess,
            })
            .collect();
        profs.sort_by(|a, b| b.secs.cmp(&a.secs).then(a.label.to_lowercase().cmp(&b.label.to_lowercase())));
        d.profiles = profs;
        d.entries.sort_by(|a, b| b.ts.cmp(&a.ts));
        d.active = !d.entries.is_empty() || d.focus_secs > 0 || d.sessions > 0 || d.jobs_done > 0 || d.jobs_failed > 0 || d.notes > 0;
        built_days.push(d);
    }
    built_days.sort_by(|a, b| b.day.cmp(&a.day));

    let today_recap = built_days
        .iter()
        .find(|d| d.day == today)
        .cloned()
        .unwrap_or_else(|| DayRecap {
            day: today,
            date: date_string(today),
            ..Default::default()
        });

    let last_session = built_days
        .iter()
        .find(|d| d.day < today && d.active)
        .cloned();

    let week_start = today.saturating_sub(6);
    let mut week = PeriodSummary {
        days: 7,
        ..Default::default()
    };
    let mut week_profiles: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for d in built_days.iter().filter(|d| d.day >= week_start && d.day <= today) {
        if d.active {
            week.active_days += 1;
        }
        week.focus_secs += d.focus_secs;
        week.sessions += d.sessions;
        week.jobs_done += d.jobs_done;
        week.jobs_failed += d.jobs_failed;
        week.notes += d.notes;
        for p in &d.profiles {
            let e = week_profiles.entry(p.id.clone()).or_insert((0, 0));
            e.0 += p.secs;
            e.1 += p.sessions;
        }
    }
    let mut wp: Vec<ProfileTime> = week_profiles
        .into_iter()
        .map(|(id, (secs, sessions))| ProfileTime {
            label: label_for(labels, &id),
            id,
            secs,
            sessions,
        })
        .collect();
    wp.sort_by(|a, b| b.secs.cmp(&a.secs).then(a.label.to_lowercase().cmp(&b.label.to_lowercase())));
    week.top_profile = wp.first().filter(|p| p.secs > 0).map(|p| p.label.clone());
    week.profiles = wp;

    let mut totals = Totals {
        tracking_since,
        ..Default::default()
    };
    for d in &built_days {
        if d.active {
            totals.active_days += 1;
        }
        totals.focus_secs += d.focus_secs;
        totals.jobs_done += d.jobs_done;
        totals.jobs_failed += d.jobs_failed;
        totals.notes += d.notes;
    }

    // Timeline: active days plus today, newest first, at most 31 days.
    let mut timeline: Vec<DayRecap> = built_days
        .into_iter()
        .filter(|d| d.active || d.day == today)
        .collect();
    timeline.sort_by(|a, b| b.day.cmp(&a.day));
    timeline.truncate(31);

    Recap {
        generated: now,
        date: date_string(today),
        today: today_recap,
        last_session,
        week,
        days: timeline,
        totals,
    }
}

/// Live recap for the local PC.
pub fn current() -> Recap {
    let now = store::now();
    let events = metrics::load_events();
    let notes = load_notes();
    let running_map = launch::running();
    let running: Vec<(String, u64)> = running_map
        .into_iter()
        .map(|(id, rs)| (id, rs.started))
        .collect();
    let mut labels: BTreeMap<String, String> = BTreeMap::new();
    for p in store::list().unwrap_or_default() {
        let best = if p.label.trim().is_empty() { p.id.clone() } else { p.label.clone() };
        labels.insert(p.id.clone(), best);
    }
    let mut pc_names: BTreeMap<String, String> = BTreeMap::new();
    let st = jobs::load_state(&crate::files::local_pc_id());
    for pc in st.pcs {
        pc_names.insert(pc.id.to_lowercase(), pc.name);
    }
    build(now, &events, &running, &notes, &labels, &pc_names)
}

fn summaries_for(r: &Recap, md: bool) -> String {
    let mut out = String::new();
    out.push_str(&format!("Bufferx recap · {} · {}\n", r.date, clock(r.generated)));
    out.push_str(&format!(
        "Today: {} focus · {} session(s) · {} job(s) done · {} failed · {} note(s)\n",
        fmt_duration(r.today.focus_secs),
        r.today.sessions,
        r.today.jobs_done,
        r.today.jobs_failed,
        r.today.notes
    ));
    match &r.last_session {
        Some(l) => out.push_str(&format!(
            "Last session ({}): {} focus · {} session(s) · {} job(s) done · {} failed · {} note(s)\n",
            l.date,
            fmt_duration(l.focus_secs),
            l.sessions,
            l.jobs_done,
            l.jobs_failed,
            l.notes
        )),
        None => out.push_str("Last session: no earlier activity yet\n"),
    }
    out.push_str(&format!(
        "This week: {} focus · {} session(s) · {} active day(s) · {} job(s) done · {} failed · {} note(s)",
        fmt_duration(r.week.focus_secs),
        r.week.sessions,
        r.week.active_days,
        r.week.jobs_done,
        r.week.jobs_failed,
        r.week.notes
    ));
    if let Some(tp) = &r.week.top_profile {
        let top = if md { md_escape(tp) } else { tp.clone() };
        out.push_str(&format!(" · top: {}", top));
    }
    out.push('\n');
    out
}

fn render_entries_text(d: &DayRecap, out: &mut String) {
    if d.entries.is_empty() {
        out.push_str("  (nothing recorded)\n");
        return;
    }
    for e in &d.entries {
        out.push_str(&format!("  {}  {}\n", clock(e.ts), e.title));
        if !e.detail.is_empty() {
            out.push_str(&format!("        {}\n", e.detail));
        }
    }
}

pub fn render_text(r: &Recap) -> String {
    let mut out = summaries_for(r, false);
    out.push_str("\nToday's timeline:\n");
    render_entries_text(&r.today, &mut out);
    out.push_str("\nLast session:\n");
    match &r.last_session {
        Some(l) => {
            out.push_str(&format!("  {} ({})\n", l.date, fmt_duration(l.focus_secs)));
            render_entries_text(l, &mut out);
        }
        None => out.push_str("  No earlier session recorded yet.\n"),
    }
    out.push_str("\nRecent days:\n");
    for d in r.days.iter().take(14) {
        out.push_str(&format!(
            "  {}  {} focus · {} session(s) · {} job(s) · {} note(s)\n",
            d.date,
            fmt_duration(d.focus_secs),
            d.sessions,
            d.jobs_done + d.jobs_failed,
            d.notes
        ));
    }
    out.pop();
    out
}

fn md_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '|' => out.push_str("\\|"),
            '*' => out.push_str("\\*"),
            '_' => out.push_str("\\_"),
            '`' => out.push_str("\\`"),
            '[' => out.push_str("\\["),
            ']' => out.push_str("\\]"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '#' => out.push_str("\\#"),
            '!' => out.push_str("\\!"),
            '\n' => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

fn entry_md(e: &Entry) -> String {
    let detail = if e.detail.is_empty() { String::new() } else { format!(" — {}", e.detail) };
    format!("- `{}` **{}**{}", clock(e.ts), md_escape(&e.title), md_escape(&detail))
}

fn day_md(d: &DayRecap, heading: &str, out: &mut String) {
    out.push_str(&format!(
        "### {} ({})\n\n{} focus · {} session(s) · {} job(s) done · {} failed · {} note(s)\n\n",
        heading,
        d.date,
        fmt_duration(d.focus_secs),
        d.sessions,
        d.jobs_done,
        d.jobs_failed,
        d.notes
    ));
    if d.entries.is_empty() {
        out.push_str("_Nothing recorded yet._\n\n");
    } else {
        for e in &d.entries {
            out.push_str(&entry_md(e));
            out.push('\n');
        }
        out.push('\n');
    }
}

pub fn to_markdown(r: &Recap) -> String {
    let mut out = format!("# Bufferx recap — {}\n\n", r.date);
    out.push_str(&summaries_for(r, true));
    out.push('\n');
    day_md(&r.today, "Today", &mut out);
    match &r.last_session {
        Some(l) => day_md(l, "Last session", &mut out),
        None => out.push_str("### Last session\n\n_No earlier session recorded yet._\n\n"),
    }
    out.push_str("### Recent days\n\n");
    for d in r.days.iter().take(14) {
        out.push_str(&format!(
            "- **{}** — {} focus · {} session(s) · {} job(s) · {} note(s)\n",
            d.date,
            fmt_duration(d.focus_secs),
            d.sessions,
            d.jobs_done + d.jobs_failed,
            d.notes
        ));
    }
    out.push_str("\n_Exported from Bufferx. Activity stays local until you share this file._\n");
    out
}

pub fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn entry_html(e: &Entry) -> String {
    let detail = if e.detail.is_empty() {
        String::new()
    } else {
        format!("<div class=\"detail\">{}</div>", html_escape(&e.detail))
    };
    format!(
        "<li class=\"entry k-{}\"><span class=\"time\">{}</span><div><div class=\"title\">{}</div>{}</div></li>",
        html_escape(&e.kind),
        clock(e.ts),
        html_escape(&e.title),
        detail
    )
}

fn day_html(d: &DayRecap, heading: &str) -> String {
    let entries = if d.entries.is_empty() {
        "<p class=\"muted\">Nothing recorded yet.</p>".to_string()
    } else {
        format!("<ul class=\"timeline\">{}</ul>", d.entries.iter().map(entry_html).collect::<String>())
    };
    format!(
        "<section class=\"day\"><div class=\"day-head\"><h3>{}</h3><span>{}</span></div><div class=\"stats\"><span><b>{}</b> focus</span><span><b>{}</b> sessions</span><span><b>{}</b> jobs done</span><span><b>{}</b> failed</span><span><b>{}</b> notes</span></div>{}</section>",
        html_escape(heading),
        d.date,
        fmt_duration(d.focus_secs),
        d.sessions,
        d.jobs_done,
        d.jobs_failed,
        d.notes,
        entries
    )
}

pub fn to_html(r: &Recap) -> String {
    let last = match &r.last_session {
        Some(l) => day_html(l, "Last session"),
        None => "<section class=\"day\"><div class=\"day-head\"><h3>Last session</h3></div><p class=\"muted\">No earlier session recorded yet.</p></section>".to_string(),
    };
    let recent: String = r
        .days
        .iter()
        .take(14)
        .map(|d| {
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td></tr>",
                d.date,
                fmt_duration(d.focus_secs),
                d.sessions,
                d.jobs_done + d.jobs_failed,
                d.notes
            )
        })
        .collect();
    format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Bufferx recap · {date}</title><style>{css}</style></head><body><main><header><div class=\"eyebrow\">Bufferx · work recap</div><h1>What got done · {date}</h1><p class=\"muted\">Exported {date}. Activity stays local until you share this page.</p></header><section class=\"cards\"><div class=\"card\"><span>Today</span><b>{today_focus}</b><small>{today_sessions} sessions · {today_jobs} jobs · {today_notes} notes</small></div><div class=\"card\"><span>Last session</span><b>{last_focus}</b><small>{last_date}</small></div><div class=\"card\"><span>This week</span><b>{week_focus}</b><small>{week_days} active days · {week_jobs} jobs · {week_notes} notes</small></div></section>{today}{last}<section class=\"day\"><div class=\"day-head\"><h3>Recent days</h3></div><table><thead><tr><th>Day</th><th>Focus</th><th>Sessions</th><th>Jobs</th><th>Notes</th></tr></thead><tbody>{recent}</tbody></table></section><footer>Made with Bufferx · local-first work journal</footer></main></body></html>",
        date = html_escape(&r.date),
        css = "body{margin:0;background:#070a14;color:#e9eeff;font:15px/1.55 ui-sans-serif,system-ui,sans-serif}main{max-width:860px;margin:0 auto;padding:36px 20px 56px}.eyebrow{text-transform:uppercase;letter-spacing:.12em;font-size:11px;color:#8d9ab8;font-weight:700}h1{font-size:28px;margin:6px 0 4px}h3{font-size:15px;margin:0}.muted{color:#8d9ab8}.cards{display:grid;grid-template-columns:repeat(3,1fr);gap:12px;margin:22px 0}.card,.day{background:#111a30;border:1px solid rgba(148,163,184,.18);border-radius:16px;padding:18px;margin-bottom:14px}.card span{display:block;color:#8d9ab8;font-size:12px;text-transform:uppercase;letter-spacing:.08em}.card b{display:block;font-size:25px;margin:4px 0}.card small{color:#8d9ab8}.day-head{display:flex;justify-content:space-between;gap:10px;align-items:baseline;margin-bottom:8px}.day-head span{color:#8d9ab8;font-size:12px}.stats{display:flex;flex-wrap:wrap;gap:8px;margin-bottom:12px}.stats span{background:rgba(148,163,184,.1);border-radius:999px;padding:3px 10px;font-size:12px;color:#cbd5e1}.stats b{color:#fff}.timeline{list-style:none;padding:0;margin:0}.entry{display:flex;gap:12px;padding:9px 0;border-top:1px solid rgba(148,163,184,.1)}.entry:first-child{border-top:0}.time{font:12px ui-monospace,Consolas,monospace;color:#8d9ab8;min-width:42px}.title{font-weight:650;white-space:pre-wrap}.detail{color:#9fb0cf;font-size:13px;margin-top:2px;word-break:break-word}.k-note .title{color:#a7f3d0}.k-job_failed .title,.k-launch_failed .title{color:#fda4af}.k-job_done .title{color:#93c5fd}.k-session .title{color:#c4b5fd}table{width:100%;border-collapse:collapse;font-size:13px}th,td{text-align:left;padding:7px 6px;border-top:1px solid rgba(148,163,184,.12)}th{color:#8d9ab8;font-weight:600}footer{margin-top:24px;color:#8d9ab8;font-size:12px}@media(max-width:620px){.cards{grid-template-columns:1fr}}",
        today_focus = fmt_duration(r.today.focus_secs),
        today_sessions = r.today.sessions,
        today_jobs = r.today.jobs_done + r.today.jobs_failed,
        today_notes = r.today.notes,
        last_focus = r.last_session.as_ref().map(|l| fmt_duration(l.focus_secs)).unwrap_or_else(|| "—".into()),
        last_date = r.last_session.as_ref().map(|l| l.date.clone()).unwrap_or_else(|| "No earlier activity yet".into()),
        week_focus = fmt_duration(r.week.focus_secs),
        week_days = r.week.active_days,
        week_jobs = r.week.jobs_done + r.week.jobs_failed,
        week_notes = r.week.notes,
        today = day_html(&r.today, "Today"),
        last = last,
        recent = recent
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(ts: u64, kind: &str, profile: &str, dur: Option<f64>, title: Option<&str>, pc: Option<&str>) -> metrics::Event {
        metrics::Event {
            ts,
            kind: kind.into(),
            profile: if profile.is_empty() { None } else { Some(profile.into()) },
            pc: pc.map(str::to_string),
            job: None,
            title: title.map(str::to_string),
            duration_secs: dur,
            detail: None,
        }
    }

    fn note(ts: u64, text: &str, tag: &str) -> Note {
        Note { ts, text: text.into(), tag: tag.into() }
    }

    #[test]
    fn date_math_matches_calendar() {
        assert_eq!(date_string(0), "1970-01-01");
        assert_eq!(date_string(20_802), "2026-12-15");
        assert_eq!(date_string(20_803), "2026-12-16");
        assert_eq!(fmt_duration(45), "45s");
        assert_eq!(fmt_duration(125), "2m 5s");
        assert_eq!(fmt_duration(3_900), "1h 5m");
    }

    #[test]
    fn builds_today_last_session_week_and_notes() {
        let today = day_of(20_803 * DAY_SECS + 3600);
        let now = day_bounds(today).0 + 12 * 3600;
        let yesterday = today - 1;
        let yesterday_ts = day_bounds(yesterday).0 + 10 * 3600;
        let events = vec![
            ev(yesterday_ts, "launch", "alpha", None, None, None),
            ev(yesterday_ts, "ready", "alpha", Some(2.0), None, None),
            ev(yesterday_ts, "stop", "alpha", Some(1500.0), None, None),
            ev(yesterday_ts, "job_done", "", Some(12.0), Some("cargo test"), Some("hub3060")),
            ev(now - 600, "profile_added", "acct1", None, None, None),
            ev(now - 300, "stop", "acct1", Some(240.0), None, None),
            ev(now - 120, "job_failed", "", Some(3.0), Some("build"), Some("hub3060")),
        ];
        let notes = vec![note(now - 60, "Set up hub tools", "hub")];
        let mut labels = BTreeMap::new();
        labels.insert("alpha".into(), "Alpha".into());
        labels.insert("acct1".into(), "Account 1".into());
        let mut pcs = BTreeMap::new();
        pcs.insert("hub3060".into(), "Hub 3060".into());
        let running = vec![("acct1".to_string(), now - 30)];
        let r = build(now, &events, &running, &notes, &labels, &pcs);

        assert_eq!(r.today.date, date_string(today));
        assert_eq!(r.today.sessions, 2); // stopped session + live session
        assert_eq!(r.today.focus_secs, 240 + 30);
        assert_eq!(r.today.live_secs, 30);
        assert_eq!(r.today.notes, 1);
        assert_eq!(r.today.jobs_failed, 1);
        assert_eq!(r.today.entries[0].kind, "live");
        assert!(r.today.entries.iter().any(|e| e.kind == "note"));
        let last = r.last_session.as_ref().unwrap();
        assert_eq!(last.date, date_string(yesterday));
        assert_eq!(last.focus_secs, 1500);
        assert_eq!(last.sessions, 1);
        assert_eq!(last.jobs_done, 1);
        assert!(last.entries.iter().any(|e| e.detail.contains("Hub 3060")));
        assert_eq!(r.week.focus_secs, 1500 + 240 + 30);
        assert_eq!(r.week.jobs_done, 1);
        assert_eq!(r.week.jobs_failed, 1);
        assert_eq!(r.week.notes, 1);
        assert_eq!(r.week.top_profile.as_deref(), Some("Alpha"));
        assert_eq!(r.today.profiles[0].label, "Account 1");

        let md = to_markdown(&r);
        assert!(md.contains("# Bufferx recap"));
        assert!(md.contains("Set up hub tools"));
        assert!(md.contains("Job done: cargo test"));
        let html = to_html(&r);
        assert!(html.starts_with("<!doctype html>"));
        assert!(html.contains("Set up hub tools"));
        assert!(html.contains("Hub 3060"));
        assert!(!html.contains("<script"));
        let text = render_text(&r);
        assert!(text.contains("Last session"));
        assert!(text.contains("Today: 4m 30s"));
    }

    #[test]
    fn clock_uses_local_time() {
        let today = day_of(20_803 * DAY_SECS + 3600);
        let (_, end) = day_bounds(today);
        assert_eq!(clock(end - 3600), "23:00");
        assert_eq!(clock(day_bounds(today).0 + 12 * 3600), "12:00");
    }

    #[test]
    fn local_day_boundaries_are_consistent() {
        let today = day_of(20_803 * DAY_SECS + 3600);
        let (start, end) = day_bounds(today);
        assert!(end > start);
        assert_eq!(day_of(start), today);
        assert_eq!(day_of(start.saturating_sub(1)), today - 1);
        assert_eq!(day_of(end.saturating_sub(1)), today);
        assert_eq!(day_of(end), today + 1);
    }

    #[test]
    fn splits_sessions_and_live_time_across_midnight() {
        let today = day_of(20_803 * DAY_SECS + 3600);
        let now = day_bounds(today).0 + 3600; // 01:00 local
        let start = now - 7200; // 23:00 local on the day before
        let events = vec![
            ev(start, "ready", "alpha", Some(1.0), None, None),
            ev(now, "stop", "alpha", Some(7200.0), None, None),
        ];
        let r = build(now, &events, &[], &[], &BTreeMap::new(), &BTreeMap::new());
        assert_eq!(r.today.focus_secs, 3600);
        assert_eq!(r.today.sessions, 0);
        assert_eq!(r.today.entries[0].kind, "session");
        assert!(r.today.entries[0].detail.contains(&format!("started {}", date_string(today - 1))));
        let last = r.last_session.as_ref().unwrap();
        assert_eq!(last.focus_secs, 3600);
        assert_eq!(last.sessions, 1);
        assert_eq!(r.week.focus_secs, 7200);

        let live = build(now, &[], &[("alpha".into(), start)], &[], &BTreeMap::new(), &BTreeMap::new());
        assert_eq!(live.today.focus_secs, 3600);
        assert_eq!(live.today.live_secs, 3600);
        assert_eq!(live.today.sessions, 0);
        assert_eq!(live.last_session.as_ref().unwrap().focus_secs, 3600);
        assert_eq!(live.last_session.as_ref().unwrap().sessions, 1);
    }

    #[test]
    fn markdown_escapes_html_and_formatting() {
        let now = 20_803 * DAY_SECS + 10;
        let r = build(
            now,
            &[],
            &[],
            &[note(now, "<script>alert(1)</script> **bold** [link](https://example.com)", "")],
            &BTreeMap::new(),
            &BTreeMap::new(),
        );
        let md = to_markdown(&r);
        assert!(!md.contains("<script>"));
        assert!(md.contains("&lt;script&gt;"));
        assert!(md.contains("\\*\\*bold\\*\\*"));
        assert!(!md.contains("[link](https://example.com)"));
    }

    #[test]
    fn html_escapes_note_markup() {
        let now = 20_803 * DAY_SECS + 10;
        let r = build(now, &[], &[], &[note(now, "<script>alert(1)</script>", "")], &BTreeMap::new(), &BTreeMap::new());
        let html = to_html(&r);
        assert!(!html.contains("<script>alert(1)</script>"));
        assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
        assert!(r.last_session.is_none());
    }
}
