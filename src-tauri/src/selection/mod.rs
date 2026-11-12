pub mod detector;

use crate::hooks::HookEvent;
use crate::state::AppState;
use detector::{Detector, DetectorParams, Output};
use std::sync::mpsc;
use std::time::Duration;
use tauri::Manager;

/// 兜底超时：既决定长按检查的粒度，也避免线程永久阻塞在 recv 上。
const POLL_INTERVAL: Duration = Duration::from_millis(500);

/// 启动 detector 线程：消费钩子事件，跑状态机，Gesture 打日志（M2b 再接采集）。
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

    // 弹条状态 M3 接入，先固定 false
    let popup_visible = false;

    loop {
        match rx.recv_timeout(POLL_INTERVAL) {
            Ok(HookEvent::Mouse(ev)) => {
                let suppressed = match modifier_suppress.as_str() {
                    "ctrl" => ev.ctrl,
                    "alt" => ev.alt,
                    _ => false,
                };
                handle_output(detector.on_mouse(&ev, popup_visible, None, suppressed));
            }
            Ok(HookEvent::Keyboard(ev)) => {
                handle_output(detector.on_key(&ev, popup_visible));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                handle_output(detector.on_timeout(get_tick()));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn handle_output(out: Output) {
    match out {
        Output::None => {}
        Output::Gesture(g) => {
            // M2a：仅日志验收；M2b 在此触发选区采集管道
            tracing::info!("gesture: {g:?}");
        }
        Output::DismissPopup => {
            tracing::debug!("dismiss popup");
        }
    }
}

/// 与钩子事件 `dwTime` 同一时基（GetTickCount 的 32 位毫秒计数）。
fn get_tick() -> u32 {
    // SAFETY: GetTickCount 无参数约束，只读系统计时。
    unsafe { windows::Win32::System::SystemInformation::GetTickCount() }
}
