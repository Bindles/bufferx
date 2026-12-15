//! Bufferx panel: a small GPUI window over the fbx core.
//!
//! Run with:
//!   cargo run --release --features panel --bin fbx-panel

use fbx::{launch, proc, store};
use gpui::{
    App, AppContext, Bounds, Context, InteractiveElement, IntoElement, ParentElement, QuitMode,
    Render, SharedString, StatefulInteractiveElement, Styled, TaskExt, TitlebarOptions, Window,
    WindowBounds, WindowOptions, div, px, rgb, size,
};
use gpui_platform::application;
use std::time::Duration;

const LOG_LINES: usize = 16;
const LOG_COLS: usize = 72;

#[derive(Clone)]
struct Row {
    id: String,
    label: String,
    running: bool,
    pid: Option<u32>,
    port: Option<u16>,
    mem: u64,
    path: String,
}

struct Snapshot {
    rows: Vec<Row>,
    selected: Option<String>,
    log: String,
}

struct Panel {
    rows: Vec<Row>,
    selected: Option<String>,
    log: String,
    status: String,
    busy: bool,
    version: u64,
}

impl Panel {
    fn new(cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            rows: Vec::new(),
            selected: None,
            log: String::new(),
            status: "ready".to_string(),
            busy: false,
            version: 0,
        };
        let snap = take_snapshot(None);
        this.apply(snap);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(800))
                    .await;
                if this
                    .update(cx, |this, cx| this.refresh_async(cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        this
    }

    fn apply(&mut self, snap: Snapshot) {
        self.rows = snap.rows;
        self.selected = snap.selected;
        self.log = snap.log;
    }

    /// Read state, processes and log on a background thread, then apply the
    /// newest result. Older results are dropped by the version check.
    fn refresh_async(&mut self, cx: &mut Context<Self>) {
        self.version = self.version.wrapping_add(1);
        let version = self.version;
        let selected = self.selected.clone();
        let task = cx
            .background_executor()
            .spawn(async move { take_snapshot(selected.as_deref()) });
        cx.spawn(async move |this, cx| {
            let snap = task.await;
            this.update(cx, |this, cx| {
                if this.version == version {
                    this.apply(snap);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn select(&mut self, id: String, cx: &mut Context<Self>) {
        self.log = log_tail(&id);
        self.selected = Some(id);
        cx.notify();
        self.refresh_async(cx);
    }

    fn start(&mut self, id: String, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.rows.iter().any(|r| r.id == id && r.running) {
            self.status = format!("{} is already running", id);
            cx.notify();
            return;
        }
        self.busy = true;
        self.status = format!("starting {} ...", id);
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let p = store::load(&id)?;
            launch::start(&p, 180)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                this.status = match &result {
                    Ok(rs) => ready_status(rs.pid, rs.port),
                    Err(e) => format!("start failed: {}", e),
                };
                this.refresh_async(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn stop(&mut self, id: String, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if !self.rows.iter().any(|r| r.id == id && r.running) {
            self.status = format!("{} is not running", id);
            cx.notify();
            return;
        }
        self.busy = true;
        self.status = format!("stopping {} ...", id);
        cx.notify();
        let task = cx
            .background_executor()
            .spawn(async move { launch::stop(&id) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                this.status = match result {
                    Ok(msg) => msg,
                    Err(e) => e,
                };
                this.refresh_async(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn restart(&mut self, id: String, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.status = format!("restarting {} ...", id);
        cx.notify();
        let task = cx.background_executor().spawn(async move {
            let _ = launch::stop(&id);
            let p = store::load(&id)?;
            launch::start(&p, 180)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |this, cx| {
                this.busy = false;
                this.status = match &result {
                    Ok(rs) => ready_status(rs.pid, rs.port),
                    Err(e) => format!("restart failed: {}", e),
                };
                this.refresh_async(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn open_folder(&mut self, id: &str, cx: &mut Context<Self>) {
        let path = store::dir(id);
        if !path.is_dir() {
            self.status = format!("folder missing: {}", path.display());
            cx.notify();
            return;
        }
        #[cfg(windows)]
        let result = std::process::Command::new("explorer").arg(&path).spawn();
        #[cfg(unix)]
        let result = std::process::Command::new("xdg-open").arg(&path).spawn();
        #[cfg(not(any(windows, unix)))]
        let result: std::io::Result<std::process::Child> =
            Err(std::io::Error::other("open folder is not supported here"));
        self.status = match result {
            Ok(_) => format!("opened {}", path.display()),
            Err(e) => format!("open failed: {}", e),
        };
        cx.notify();
    }
}

/// Read the profile list, process state and log tail. Safe to run off the UI thread.
fn take_snapshot(selected: Option<&str>) -> Snapshot {
    let list = store::list().unwrap_or_default();
    let mut rows = Vec::new();
    for p in list {
        let rs = store::read_run(&p.id);
        let running = rs.as_ref().map(|r| proc::alive(r.pid)).unwrap_or(false);
        let mem = if running {
            rs.as_ref()
                .map(|r| proc::tree_memory(r.pid))
                .unwrap_or(0)
        } else {
            0
        };
        rows.push(Row {
            id: p.id.clone(),
            label: if p.label.is_empty() {
                p.id.clone()
            } else {
                p.label.clone()
            },
            running,
            pid: if running {
                rs.as_ref().map(|r| r.pid)
            } else {
                None
            },
            port: rs.as_ref().and_then(|r| r.port),
            mem,
            path: store::dir(&p.id).display().to_string(),
        });
    }
    let selected = selected
        .filter(|id| rows.iter().any(|r| r.id == *id))
        .map(str::to_string)
        .or_else(|| rows.first().map(|r| r.id.clone()));
    let log = selected.as_deref().map(log_tail).unwrap_or_default();
    Snapshot {
        rows,
        selected,
        log,
    }
}

/// Last lines of the log, each cut to fit the window width.
fn log_tail(id: &str) -> String {
    launch::tail(id, LOG_LINES)
        .lines()
        .map(|line| {
            let line = line.trim_end();
            if line.chars().count() > LOG_COLS {
                let mut s: String = line.chars().take(LOG_COLS - 1).collect();
                s.push('…');
                s
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn ready_status(pid: u32, port: Option<u16>) -> String {
    format!(
        "ready: pid {} port {}",
        pid,
        port.map(|p| p.to_string())
            .unwrap_or_else(|| "?".to_string())
    )
}

impl Render for Panel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self
            .selected
            .as_ref()
            .and_then(|id| self.rows.iter().find(|r| &r.id == id).cloned());
        let enabled = !self.busy;

        let rows: Vec<_> = self
            .rows
            .iter()
            .map(|r| {
                let id = r.id.clone();
                let is_selected = self.selected.as_deref() == Some(r.id.as_str());
                div()
                    .id(SharedString::from(r.id.clone()))
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .cursor_pointer()
                    .bg(if is_selected {
                        rgb(0x313244)
                    } else {
                        rgb(0x181825)
                    })
                    .hover(|s| s.bg(rgb(0x313244)))
                    .on_click(cx.listener(move |this, _, _, cx| this.select(id.clone(), cx)))
                    .child(
                        div()
                            .w(px(8.0))
                            .h(px(8.0))
                            .rounded_full()
                            .bg(if r.running {
                                rgb(0x40c057)
                            } else {
                                rgb(0x6c7086)
                            }),
                    )
                    .child(div().flex_1().child(r.label.clone()))
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x9399b2))
                            .child(if r.running {
                                running_text(r)
                            } else {
                                "stopped".to_string()
                            }),
                    )
            })
            .collect();

        let detail = match selected {
            Some(row) => {
                let start = action_button("Start", "start", 0x2e7d32, enabled, cx, move |this, cx| {
                    if let Some(id) = this.selected.clone() {
                        this.start(id, cx);
                    }
                });
                let stop = action_button("Stop", "stop", 0x8b2e2e, enabled, cx, move |this, cx| {
                    if let Some(id) = this.selected.clone() {
                        this.stop(id, cx);
                    }
                });
                let restart = action_button(
                    "Restart",
                    "restart",
                    0x3b5b8c,
                    enabled,
                    cx,
                    move |this, cx| {
                        if let Some(id) = this.selected.clone() {
                            this.restart(id, cx);
                        }
                    },
                );
                let open = action_button(
                    "Open folder",
                    "open",
                    0x4a4a5a,
                    enabled,
                    cx,
                    move |this, cx| {
                        if let Some(id) = this.selected.clone() {
                            this.open_folder(&id, cx);
                        }
                    },
                );
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_2xl().child(row.label.clone()))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(0x9399b2))
                                    .child(if row.running { "running" } else { "stopped" }),
                            ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x9399b2))
                            .child(row.path.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(start)
                            .child(stop)
                            .child(restart)
                            .child(open),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(0x9399b2))
                            .child(format!("Log (last {} lines)", LOG_LINES)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .p_3()
                            .rounded_md()
                            .bg(rgb(0x181825))
                            .border_1()
                            .border_color(rgb(0x313244))
                            .overflow_hidden()
                            .child(
                                div()
                                    .font_family("Consolas")
                                    .text_sm()
                                    .text_color(rgb(0xa6adc8))
                                    .whitespace_nowrap()
                                    .child(self.log.clone()),
                            ),
                    )
                    .into_any_element()
            }
            None => div()
                .flex()
                .flex_col()
                .gap_2()
                .child(div().text_xl().child("No profiles yet"))
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(0x9399b2))
                        .child("Create one in a terminal: fbx add work"),
                )
                .into_any_element(),
        };

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x11111b))
            .text_color(rgb(0xcdd6f4))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_4()
                    .py_3()
                    .border_b_1()
                    .border_color(rgb(0x313244))
                    .child(div().text_xl().child("Bufferx"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(rgb(0x9399b2))
                                    .child(self.status.clone()),
                            )
                            .child(
                                div()
                                    .id("refresh")
                                    .px_3()
                                    .py_1()
                                    .rounded_md()
                                    .bg(rgb(0x313244))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(rgb(0x45475a)))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.refresh_async(cx);
                                    }))
                                    .child("Refresh"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .child(
                        div()
                            .w(px(340.0))
                            .h_full()
                            .border_r_1()
                            .border_color(rgb(0x313244))
                            .p_3()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .children(rows),
                    )
                    .child(
                        div()
                            .flex_1()
                            .h_full()
                            .p_4()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(detail),
                    ),
            )
    }
}

fn running_text(row: &Row) -> String {
    let port = row
        .port
        .map(|p| p.to_string())
        .unwrap_or_else(|| "?".to_string());
    match row.pid {
        Some(pid) => format!("pid {} · :{} · {}", pid, port, mb(row.mem)),
        None => format!(":{} · {}", port, mb(row.mem)),
    }
}

fn action_button(
    label: &'static str,
    id: &'static str,
    bg: u32,
    enabled: bool,
    cx: &mut Context<Panel>,
    f: impl Fn(&mut Panel, &mut Context<Panel>) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px_3()
        .py_1()
        .rounded_md()
        .bg(rgb(bg))
        .opacity(if enabled { 1.0 } else { 0.45 })
        .hover(|s| s.bg(rgb(0x45475a)))
        .cursor_pointer()
        .text_color(rgb(0xcdd6f4))
        .on_click(cx.listener(move |this, _, _, cx| f(this, cx)))
        .child(label)
}

fn mb(bytes: u64) -> String {
    if bytes == 0 {
        "-".to_string()
    } else if bytes < 1024 * 1024 {
        format!("{} KB", bytes / 1024)
    } else {
        format!("{} MB", bytes / (1024 * 1024))
    }
}

fn main() {
    application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .run(|cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(1040.0), px(720.0)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("Bufferx".into()),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |_, cx| cx.new(|cx| Panel::new(cx)),
            )
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
