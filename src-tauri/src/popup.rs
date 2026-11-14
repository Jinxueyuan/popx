//! 弹条窗口：非激活样式、定位显示、隐藏。
//!
//! 由 detector 线程调用，窗口操作（show/hide/set_position）由 Tauri 转发到主线程，可跨线程调用。

use crate::actions::{self, ActionDef, SelectionCtx};
use crate::hooks::POPUP;
use crate::selection::geometry::{self, Monitor};
use crate::state::{AppState, SelectionCapture};
use std::sync::atomic::Ordering;
use tauri::{Emitter, Manager};

/// 动作条尺寸（横排）：每个动作 36（32 图标 + 4 间隔）+ 左右各 4 内边距。
const ACTION_SLOT: i32 = 36;
const BAR_PADDING: i32 = 8;
const BAR_HEIGHT: i32 = 44;
/// 弹条与选区的垂直间距。
const ANCHOR_GAP: i32 = 6;

/// setup 时调用：给 popup 窗口补不抢焦点样式。
pub fn init(app: &tauri::AppHandle) {
    apply_noactivate_style(app, "popup");
}

/// 给指定窗口补不抢焦点样式（不激活 + 工具窗口 + 置顶）。
pub(crate) fn apply_noactivate_style(app: &tauri::AppHandle, label: &str) {
    let Some(win) = app.get_webview_window(label) else {
        tracing::warn!("{label}: window not found");
        return;
    };
    let hwnd = match win.hwnd() {
        Ok(h) => windows::Win32::Foundation::HWND(h.0),
        Err(e) => {
            tracing::warn!("{label}: hwnd unavailable: {e}");
            return;
        }
    };

    // SAFETY: hwnd 来自该窗口自身；只读/写入扩展样式与置顶属性，不释放任何资源。
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, HWND_TOPMOST,
            SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        };

        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        if ex == 0 {
            tracing::warn!("{label}: GetWindowLongPtrW returned 0 (ex style may be unreadable)");
        }
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            ex | WS_EX_NOACTIVATE.0 as isize | WS_EX_TOOLWINDOW.0 as isize,
        );

        if let Err(e) = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        ) {
            tracing::warn!("{label}: SetWindowPos failed: {e}");
        }
    }
}

/// 显示选区动作弹条（detector 线程调用，窗口操作线程安全）。
pub fn show(
    app: &tauri::AppHandle,
    selection: &SelectionCapture,
    anchor: (i32, i32),
    keyboard_mode: bool,
) {
    let cfg = app.state::<AppState>().config();
    let ctx = SelectionCtx {
        is_url: actions::is_url(&selection.text),
        is_email: actions::is_email(&selection.text),
        is_file_path: actions::is_file_path(&selection.text),
        clipboard_has_text: crate::clipboard::has_text(),
        has_selection: true,
    };
    let actions = {
        let state = app.state::<AppState>();
        let registry = state.extensions.lock();
        actions::effective_actions(&cfg, &registry, &ctx)
    };
    show_actions(app, actions, Some(selection), anchor, keyboard_mode);
}

/// 长按粘贴弹条：只显示「粘贴 / 更多」；剪贴板无文本时不弹。
pub fn show_paste_bar(app: &tauri::AppHandle, anchor: (i32, i32)) {
    if !crate::clipboard::has_text() {
        tracing::debug!("paste bar: clipboard has no text");
        return;
    }
    let actions: Vec<ActionDef> = actions::default_actions()
        .into_iter()
        .filter(|a| a.id == "builtin::paste" || a.id == "builtin::more")
        .collect();
    show_actions(app, actions, None, anchor, false);
}

/// 显示给定动作列表；空列表直接返回。
fn show_actions(
    app: &tauri::AppHandle,
    actions: Vec<ActionDef>,
    selection: Option<&SelectionCapture>,
    anchor: (i32, i32),
    keyboard_mode: bool,
) {
    if actions.is_empty() {
        return;
    }
    let cfg = app.state::<AppState>().config();
    let Some(win) = app.get_webview_window("popup") else {
        tracing::warn!("popup: window not found");
        return;
    };

    // 三种布局的窗口尺寸：竖排按列高，折叠只占前 5 个槽位（+1 个展开按钮）
    let n = actions.len() as i32;
    let (w, h) = match cfg.appearance.popup_layout.as_str() {
        "vertical" => (BAR_HEIGHT, n * ACTION_SLOT + BAR_PADDING),
        "collapsing" => {
            let slots = if n > 5 { 5 + 1 } else { n };
            (slots * ACTION_SLOT + BAR_PADDING, BAR_HEIGHT)
        }
        _ => (n * ACTION_SLOT + BAR_PADDING, BAR_HEIGHT),
    };
    let monitor = match monitor_at(anchor) {
        Some(m) => m,
        None => {
            tracing::warn!("popup: monitor lookup failed at {anchor:?}");
            return;
        }
    };

    let prefer_above = cfg.appearance.popup_position != "prefer_below";
    let empty_rects: &[(i32, i32, i32, i32)] = &[];
    let rects = selection.map(|s| s.rects.as_slice()).unwrap_or(empty_rects);
    let pos = geometry::compute_popup_pos(
        (w, h),
        rects,
        anchor,
        &monitor,
        prefer_above,
        ANCHOR_GAP,
    );

    if let Err(e) = win.set_size(tauri::PhysicalSize::new(w as u32, h as u32)) {
        tracing::warn!("popup: set_size failed: {e}");
    }
    if let Err(e) = win.set_position(tauri::PhysicalPosition::new(pos.0, pos.1)) {
        tracing::warn!("popup: set_position failed: {e}");
    }

    let payload_actions: Vec<serde_json::Value> = actions
        .iter()
        .map(|a| {
            serde_json::json!({
                "id": a.id,
                "icon": a.icon,
                "title": a.title,
                "hotkey": a.hotkey.map(|c| c.to_string()),
            })
        })
        .collect();

    // 键盘回调消费的 hotkey 表（大写字母 vk → 动作序号）
    let hotkeys: Vec<(u8, usize)> = actions
        .iter()
        .enumerate()
        .filter_map(|(i, a)| a.hotkey.map(|c| (c.to_ascii_uppercase() as u8, i)))
        .collect();

    {
        let state = app.state::<AppState>();
        state.popup_visible.store(true, Ordering::Relaxed);
        state.popup_highlight.store(0, Ordering::Relaxed);
        *state.popup_rect.lock() = (pos.0, pos.1, pos.0 + w, pos.1 + h);
        *state.popup_actions.lock() = actions;
        *state.last_anchor.lock() = anchor;
    }

    // 键盘回调只读快照：先写表再置 visible，避免回调看到弹条可见但表为空。
    *POPUP.hotkeys.lock() = hotkeys;
    POPUP.keyboard_mode.store(keyboard_mode, Ordering::Relaxed);
    POPUP.visible.store(true, Ordering::Relaxed);

    let (is_url, is_email, is_file_path) = match selection {
        Some(s) => (
            actions::is_url(&s.text),
            actions::is_email(&s.text),
            actions::is_file_path(&s.text),
        ),
        None => (false, false, false),
    };

    let payload = serde_json::json!({
        "actions": payload_actions,
        "theme": cfg.appearance.theme,
        "layout": cfg.appearance.popup_layout,
        "iconSize": cfg.appearance.icon_size,
        "animation": cfg.appearance.animation,
        "keyboardMode": keyboard_mode,
        "highlight": 0,
        "selection": {
            "isUrl": is_url,
            "isEmail": is_email,
            "isFilePath": is_file_path,
            "clipboardHasText": crate::clipboard::has_text(),
        },
    });

    if let Err(e) = app.emit_to("popup", "popup://show", payload) {
        tracing::warn!("popup: emit show failed: {e}");
    }
    if let Err(e) = win.show() {
        tracing::warn!("popup: show failed: {e}");
    }
}

/// 隐藏弹条。
pub fn hide(app: &tauri::AppHandle) {
    // 先清快照，避免隐藏过程中键盘回调仍按陈旧表吞键。
    POPUP.visible.store(false, Ordering::Relaxed);
    POPUP.keyboard_mode.store(false, Ordering::Relaxed);
    POPUP.hotkeys.lock().clear();

    match app.get_webview_window("popup") {
        Some(win) => {
            if let Err(e) = win.hide() {
                tracing::warn!("popup: hide failed: {e}");
            }
        }
        None => tracing::warn!("popup: window not found"),
    }
    app.state::<AppState>()
        .popup_visible
        .store(false, Ordering::Relaxed);
}

/// 点所在显示器的物理矩形与工作区。
pub(crate) fn monitor_at(point: (i32, i32)) -> Option<Monitor> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };

    // SAFETY: 只读查询：按点取最近显示器并填充 MONITORINFO（cbSize 已设置）。
    unsafe {
        let hmon = MonitorFromPoint(
            POINT {
                x: point.0,
                y: point.1,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        if hmon.is_invalid() {
            return None;
        }
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(hmon, &mut info).as_bool() {
            return None;
        }
        Some(Monitor {
            left: info.rcMonitor.left,
            top: info.rcMonitor.top,
            right: info.rcMonitor.right,
            bottom: info.rcMonitor.bottom,
            work_left: info.rcWork.left,
            work_top: info.rcWork.top,
            work_right: info.rcWork.right,
            work_bottom: info.rcWork.bottom,
        })
    }
}
