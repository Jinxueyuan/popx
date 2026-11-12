//! 手势 → 选区采集管道：detector 线程消费钩子事件，产出 Gesture 后跑排除检查与采集。

pub mod clipboard_copy;
pub mod detector;
pub mod exclude;
pub mod geometry;
pub mod uia;

use crate::hooks::HookEvent;
use crate::state::{AppState, SelectionCapture, TriggerRecord};
use detector::{Detector, DetectorParams, Gesture, Output};
use std::sync::atomic::Ordering;
use std::sync::mpsc;
use std::time::Duration;
use tauri::Manager;

/// 兜底超时：既决定长按检查的粒度，也避免线程永久阻塞在 recv 上。
const POLL_INTERVAL: Duration = Duration::from_millis(500);
/// UIA 采集 deadline（超时后走剪贴板回退）。
const UIA_DEADLINE: Duration = Duration::from_millis(250);
/// 采集文本上限（字符数，约 1M chars）。
const MAX_TEXT_CHARS: usize = 1_000_000;
/// 最近触发应用记录上限。
const RECENT_APPS_MAX: usize = 20;
/// 最近触发记录上限。
const RECENT_TRIGGERS_MAX: usize = 50;

/// 启动 detector 线程：消费钩子事件，跑状态机，产出 Gesture 后触发采集管道。
pub fn start_detector(app: tauri::AppHandle, rx: mpsc::Receiver<HookEvent>) {
    std::thread::Builder::new()
        .name("popx-detector".into())
        .spawn(move || run(app, rx))
        .ok();
}

fn run(app: tauri::AppHandle, rx: mpsc::Receiver<HookEvent>) {
    let (mut detector, modifier_suppress) = {
        let cfg = app.state::<AppState>().config();
        let mut params = DetectorParams::from_system(1.0); // DPI scale 1.0，M3 接显示器 DPI
        params.long_press_ms = if cfg.trigger.long_press { 500 } else { u32::MAX };
        (Detector::new(params), cfg.trigger.modifier_suppress.clone())
    };

    loop {
        match rx.recv_timeout(POLL_INTERVAL) {
            Ok(HookEvent::Mouse(ev)) => {
                let suppressed = match modifier_suppress.as_str() {
                    "ctrl" => ev.ctrl,
                    "alt" => ev.alt,
                    _ => false,
                };
                let (visible, rect) = {
                    let state = app.state::<AppState>();
                    let visible = state.popup_visible.load(Ordering::Relaxed);
                    let rect = if visible {
                        Some(*state.popup_rect.lock())
                    } else {
                        None
                    };
                    (visible, rect)
                };
                handle_output(&app, detector.on_mouse(&ev, visible, rect, suppressed));
            }
            Ok(HookEvent::Keyboard(ev)) => {
                let visible = app.state::<AppState>().popup_visible.load(Ordering::Relaxed);
                handle_output(&app, detector.on_key(&ev, visible));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                handle_output(&app, detector.on_timeout(get_tick()));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn handle_output(app: &tauri::AppHandle, out: Output) {
    match out {
        Output::None => {}
        Output::Gesture(g) => handle_gesture(app, g),
        Output::DismissPopup => {
            crate::popup::hide(app);
            tracing::debug!("dismiss popup");
        }
    }
}

fn handle_gesture(app: &tauri::AppHandle, gesture: Gesture) {
    let cfg = app.state::<AppState>().config();

    // 长按 = 无选区的粘贴场景；剪贴板有文本才弹。
    if let Gesture::LongPress { point } = gesture {
        record(app, "?", "long-press(paste)");
        tracing::info!("long press: paste bar at ({}, {})", point.x, point.y);
        crate::popup::show_paste_bar(app, (point.x, point.y));
        return;
    }

    let enabled = match gesture {
        Gesture::Drag { .. } => cfg.trigger.drag,
        Gesture::DoubleClick { .. } => cfg.trigger.double_click,
        Gesture::TripleClick { .. } => cfg.trigger.triple_click,
        Gesture::LongPress { .. } => unreachable!("long press 已在上面返回"),
    };
    if !enabled {
        record(app, "?", "gesture-off");
        return;
    }

    // 弹条锚点：手势抬起点（长按用按下点，已提前返回）
    let anchor = match gesture {
        Gesture::Drag { up } | Gesture::DoubleClick { up } | Gesture::TripleClick { up } => {
            (up.x, up.y)
        }
        Gesture::LongPress { point } => (point.x, point.y),
    };

    let info = match exclude::check(app) {
        exclude::Outcome::NoWindow => {
            record(app, "?", "no-window");
            return;
        }
        exclude::Outcome::Exclude(reason) => {
            tracing::debug!("selection excluded: {reason:?}");
            let exe = exclude::foreground_info()
                .map(|i| i.exe)
                .unwrap_or_else(|| "?".to_string());
            record(app, &exe, &format!("excluded({})", reason.short()));
            return;
        }
        exclude::Outcome::Allow(info) => info,
    };

    push_recent_app(app, &info.exe);

    match uia::capture(UIA_DEADLINE) {
        uia::UiaOutcome::Captured(c) => on_captured(app, c.text, c.rects, "uia", &info.exe, anchor),
        uia::UiaOutcome::NoSelection => {
            tracing::debug!("no selection (uia)");
            record(app, &info.exe, "no-selection");
        }
        uia::UiaOutcome::Failed(err) => {
            tracing::debug!("uia failed: {err}");
            if cfg.clipboard.fallback == "never" {
                record(app, &info.exe, "fallback-disabled");
                return;
            }
            // 控制台里 Ctrl+C 会直接终止目标进程。
            if exclude::is_console_class(&info.class) {
                record(app, &info.exe, "console-skip");
                return;
            }
            match clipboard_copy::try_capture() {
                Some(text) => on_captured(app, text, Vec::new(), "clipboard", &info.exe, anchor),
                None => record(app, &info.exe, "fallback-failed"),
            }
        }
    }
}

fn on_captured(
    app: &tauri::AppHandle,
    text: String,
    rects: Vec<(i32, i32, i32, i32)>,
    source: &'static str,
    process: &str,
    anchor: (i32, i32),
) {
    let text = text.trim();
    if text.is_empty() {
        record(app, process, "no-selection");
        return;
    }
    let text: String = text.chars().take(MAX_TEXT_CHARS).collect();
    let char_count = text.chars().count();
    let rect_count = rects.len();
    let head: String = text.chars().take(50).collect();

    let capture = SelectionCapture {
        text,
        rects,
        source,
    };
    app.state::<AppState>()
        .last_selection
        .lock()
        .replace(capture.clone());

    tracing::info!("selection captured: source={source} len={char_count} rects={rect_count}");
    tracing::debug!("selection text head: {head:?}");

    record(app, process, &format!("captured({source})"));

    // 弹出延迟（默认 0，不阻塞）
    let delay = app.state::<AppState>().config().trigger.popup_delay_ms;
    if delay > 0 {
        std::thread::sleep(Duration::from_millis(u64::from(delay)));
    }
    crate::popup::show(app, &capture, anchor);
}

/// 记录一次触发结果。
fn record(app: &tauri::AppHandle, process: &str, outcome: &str) {
    let state = app.state::<AppState>();
    let mut queue = state.recent_triggers.lock();
    queue.push_back(TriggerRecord {
        time: now_local(),
        process: process.to_string(),
        outcome: outcome.to_string(),
    });
    while queue.len() > RECENT_TRIGGERS_MAX {
        queue.pop_front();
    }
}

/// 记录最近触发过的前台应用（去重，最近的在队尾）。
fn push_recent_app(app: &tauri::AppHandle, exe: &str) {
    if exe.is_empty() || exe == "?" {
        return;
    }
    let state = app.state::<AppState>();
    let mut queue = state.recent_apps.lock();
    if let Some(pos) = queue.iter().position(|item| item == exe) {
        queue.remove(pos);
    }
    queue.push_back(exe.to_string());
    while queue.len() > RECENT_APPS_MAX {
        queue.pop_front();
    }
}

/// 本地时间 "YYYY-MM-DD HH:MM:SS"。
fn now_local() -> String {
    // SAFETY: GetLocalTime 只读系统时间并填充返回值，无其他约束。
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

/// 与钩子事件 `dwTime` 同一时基（GetTickCount 的 32 位毫秒计数）。
fn get_tick() -> u32 {
    // SAFETY: GetTickCount 无参数约束，只读系统计时。
    unsafe { windows::Win32::System::SystemInformation::GetTickCount() }
}
