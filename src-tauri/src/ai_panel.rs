//! AI 结果浮窗：loading / 结果 / 错误三态，单在途请求（新请求取消旧请求）。
//!
//! 与 popup 弹条共用 `popup_visible` / `popup_rect`：同一时刻只有一个浮窗可见，
//! detector 的「点击弹窗外 → dismiss」判定天然对面板生效。

use crate::ai::prompt::AiKind;
use crate::selection::geometry;
use crate::state::AppState;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, Manager};

const PANEL_W: i32 = 400;
const PANEL_H: i32 = 240;
/// 面板与锚点的间距（与弹条一致）。
const ANCHOR_GAP: i32 = 6;
const LABEL: &str = "ai-panel";

/// setup 时调用：补不抢焦点样式。
pub fn init(app: &AppHandle) {
    crate::popup::apply_noactivate_style(app, LABEL);
}

/// 发起 AI 动作：先弹 loading 面板，再异步请求，最后切到结果/错误面板。
///
/// 在 execute 的 std 线程里被调用；spawn 后立即返回，不阻塞调用线程。
pub fn launch(app: &AppHandle, kind: AiKind, text: String) -> Result<(), String> {
    let cfg = (*app.state::<AppState>().config()).clone();

    {
        let state = app.state::<AppState>();
        *state.ai_last.lock() = Some((kind, text.clone()));
        *state.ai_result.lock() = None;
    }

    // 先给反馈（即便 provider 未配置，错误面板随后替换 loading）
    show_loading(app, kind);

    // 取消旧请求
    if let Some(old) = app.state::<AppState>().ai_task.lock().take() {
        old.abort();
    }

    let app2 = app.clone();
    let handle = tauri::async_runtime::spawn(async move {
        match crate::ai::run(kind, cfg, &text).await {
            Ok(out) => {
                *app2.state::<AppState>().ai_result.lock() = Some(out.clone());
                show_result(&app2, kind, &out);
            }
            Err(e) => show_error(&app2, kind, &e),
        }
    });
    *app.state::<AppState>().ai_task.lock() = Some(handle);
    Ok(())
}

/// 隐藏面板（并取消在途请求）。
pub fn hide(app: &AppHandle) {
    if let Some(task) = app.state::<AppState>().ai_task.lock().take() {
        task.abort();
    }
    app.state::<AppState>()
        .popup_visible
        .store(false, Ordering::Relaxed);
    match app.get_webview_window(LABEL) {
        Some(win) => {
            if let Err(e) = win.hide() {
                tracing::warn!("ai-panel: hide failed: {e}");
            }
        }
        None => tracing::warn!("ai-panel: window not found"),
    }
}

fn show_loading(app: &AppHandle, kind: AiKind) {
    // 每次发起都重新定位一次（跟着最近一次锚点）
    ensure_panel(app, kind, "loading", serde_json::json!({}), true);
}

fn show_result(app: &AppHandle, kind: AiKind, text: &str) {
    ensure_panel(
        app,
        kind,
        "result",
        serde_json::json!({ "text": text }),
        false,
    );
}

fn show_error(app: &AppHandle, kind: AiKind, error: &str) {
    ensure_panel(
        app,
        kind,
        "error",
        serde_json::json!({ "error": error }),
        false,
    );
}

/// 显示/更新面板：定位（仅 reposition=true）、更新共享状态、emit、show。
fn ensure_panel(
    app: &AppHandle,
    kind: AiKind,
    state_str: &str,
    extra: serde_json::Value,
    reposition: bool,
) {
    let Some(win) = app.get_webview_window(LABEL) else {
        tracing::warn!("ai-panel: window not found");
        return;
    };

    if reposition {
        let anchor = *app.state::<AppState>().last_anchor.lock();
        // 选区矩形优先；无矩形（如剪贴板回退）时用「弹条矩形 + 鼠标锚点」推断选区范围：
        // 弹条底边 + 间隙 = 选区顶边，鼠标锚点视为选区另一端。
        let sel_rects: Vec<(i32, i32, i32, i32)> = app
            .state::<AppState>()
            .last_selection
            .lock()
            .as_ref()
            .map(|s| s.rects.clone())
            .unwrap_or_default();
        let rects: Vec<(i32, i32, i32, i32)> = if !sel_rects.is_empty() {
            sel_rects
        } else {
            let bar = *app.state::<AppState>().popup_rect.lock();
            let bar_valid = bar.2 > bar.0 && bar.3 > bar.1;
            if bar_valid {
                let sel_top = bar.3 + ANCHOR_GAP;
                let sel_bottom = anchor.1.max(sel_top + 1);
                vec![(bar.0.min(anchor.0), sel_top, bar.2.max(anchor.0), sel_bottom)]
            } else {
                Vec::new()
            }
        };
        match crate::popup::monitor_at(anchor) {
            Some(monitor) => {
                let pos = geometry::compute_popup_pos(
                    (PANEL_W, PANEL_H),
                    &rects,
                    anchor,
                    &monitor,
                    false,
                    ANCHOR_GAP,
                );
                tracing::debug!("ai-panel pos: anchor={:?} rects={:?} monitor_work=({},{},{},{}) pos={:?}", anchor, rects, monitor.work_left, monitor.work_top, monitor.work_right, monitor.work_bottom, pos);
                if let Err(e) = win.set_size(tauri::PhysicalSize::new(
                    PANEL_W as u32,
                    PANEL_H as u32,
                )) {
                    tracing::warn!("ai-panel: set_size failed: {e}");
                }
                if let Err(e) = win.set_position(tauri::PhysicalPosition::new(pos.0, pos.1)) {
                    tracing::warn!("ai-panel: set_position failed: {e}");
                }
                *app.state::<AppState>().popup_rect.lock() =
                    (pos.0, pos.1, pos.0 + PANEL_W, pos.1 + PANEL_H);
            }
            None => tracing::warn!("ai-panel: monitor lookup failed at {anchor:?}"),
        }
    }

    app.state::<AppState>()
        .popup_visible
        .store(true, Ordering::Relaxed);

    let mut payload = serde_json::json!({
        "state": state_str,
        "title": kind.label(),
    });
    if let (Some(obj), Some(extra_obj)) = (payload.as_object_mut(), extra.as_object()) {
        for (k, v) in extra_obj {
            obj.insert(k.clone(), v.clone());
        }
    }

    if let Err(e) = app.emit_to(LABEL, "ai-panel://show", payload) {
        tracing::warn!("ai-panel: emit show failed: {e}");
    }
    if let Err(e) = win.show() {
        tracing::warn!("ai-panel: show failed: {e}");
    }
}
