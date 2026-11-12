//! 弹条窗口：非激活样式、定位显示、隐藏。
//!
//! 由 detector 线程调用，窗口操作（show/hide/set_position）由 Tauri 转发到主线程，可跨线程调用。

use crate::selection::geometry::{self, Monitor};
use crate::state::{AppState, SelectionCapture};
use tauri::{Emitter, Manager};

/// 硬编码动作（M4 换成完整动作引擎）
pub const ACTIONS: &[(&str, &str, &str)] = &[
    // (id, 图标 key, tooltip)
    ("builtin::copy", "copy", "复制"),
    ("builtin::search", "search", "Google 搜索"),
    ("builtin::more", "more", "更多"),
];

/// 动作条尺寸（横排）：每个动作 36（32 图标 + 4 间隔）+ 左右各 4 内边距。
const ACTION_SLOT: i32 = 36;
const BAR_PADDING: i32 = 8;
const BAR_HEIGHT: i32 = 44;
/// 弹条与选区的垂直间距。
const ANCHOR_GAP: i32 = 6;

/// setup 时调用：给 popup 窗口补不抢焦点样式。
pub fn init(app: &tauri::AppHandle) {
    let Some(win) = app.get_webview_window("popup") else {
        tracing::warn!("popup: window not found");
        return;
    };
    let hwnd = match win.hwnd() {
        Ok(h) => windows::Win32::Foundation::HWND(h.0),
        Err(e) => {
            tracing::warn!("popup: hwnd unavailable: {e}");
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
            tracing::warn!("popup: GetWindowLongPtrW returned 0 (ex style may be unreadable)");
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
            tracing::warn!("popup: SetWindowPos failed: {e}");
        }
    }
}

/// 显示弹条（detector 线程调用，窗口操作线程安全）。
pub fn show(app: &tauri::AppHandle, selection: &SelectionCapture, anchor: (i32, i32)) {
    let cfg = app.state::<AppState>().config();
    let Some(win) = app.get_webview_window("popup") else {
        tracing::warn!("popup: window not found");
        return;
    };

    let w = (ACTIONS.len() as i32) * ACTION_SLOT + BAR_PADDING;
    let h = BAR_HEIGHT;

    let monitor = match monitor_at(anchor) {
        Some(m) => m,
        None => {
            tracing::warn!("popup: monitor lookup failed at {anchor:?}");
            return;
        }
    };

    let prefer_above = cfg.appearance.popup_position != "prefer_below";
    let pos = geometry::compute_popup_pos(
        (w, h),
        &selection.rects,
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

    {
        let state = app.state::<AppState>();
        state
            .popup_visible
            .store(true, std::sync::atomic::Ordering::Relaxed);
        *state.popup_rect.lock() = (pos.0, pos.1, pos.0 + w, pos.1 + h);
    }

    let payload = serde_json::json!({
        "actions": ACTIONS
            .iter()
            .map(|(id, icon, title)| serde_json::json!({
                "id": id,
                "icon": icon,
                "title": title,
            }))
            .collect::<Vec<_>>(),
        "theme": cfg.appearance.theme,
        "layout": cfg.appearance.popup_layout,
        "iconSize": cfg.appearance.icon_size,
        "animation": cfg.appearance.animation,
        "selection": {
            "isUrl": is_url(&selection.text),
            "isEmail": is_email(&selection.text),
            "isFilePath": is_file_path(&selection.text),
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
        .store(false, std::sync::atomic::Ordering::Relaxed);
}

/// 点所在显示器的物理矩形与工作区。
fn monitor_at(point: (i32, i32)) -> Option<Monitor> {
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

/// 以 http:// / https:// 开头（忽略大小写），或以 www. 开头且无空白。
fn is_url(text: &str) -> bool {
    let t = text.trim();
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return true;
    }
    lower.starts_with("www.") && !t.chars().any(char::is_whitespace)
}

/// 无空白，且只含一个 @，@ 前后非空，@ 之后含点。
fn is_email(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() || t.chars().any(char::is_whitespace) {
        return false;
    }
    let mut parts = t.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !local.is_empty() && !domain.is_empty() && domain.contains('.')
}

/// 长度 < 260、像路径（含反斜杠或以 / \ 开头）且文件系统里存在。
fn is_file_path(text: &str) -> bool {
    let t = text.trim();
    if t.chars().count() >= 260 {
        return false;
    }
    let looks_like_path = t.contains('\\') || t.starts_with('/') || t.starts_with('\\');
    looks_like_path && std::path::Path::new(t).exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_detection() {
        assert!(is_url("https://example.com"));
        assert!(is_url("  HTTP://EXAMPLE.COM "));
        assert!(is_url("www.example.com"));
        assert!(!is_url("www. example.com"));
        assert!(!is_url("example.com"));
        assert!(!is_url("see https://example.com"));
    }

    #[test]
    fn email_detection() {
        assert!(is_email("a@b.co"));
        assert!(is_email("  user.name@mail.example.cn "));
        assert!(!is_email("a@b"));
        assert!(!is_email("a@@b.co"));
        assert!(!is_email("@b.co"));
        assert!(!is_email("a@b .co"));
        assert!(!is_email("a b@c.co"));
    }

    #[test]
    fn file_path_detection() {
        // 不存在的路径 → false
        assert!(!is_file_path(r"C:\definitely-not-exists\popx-file.txt"));
        assert!(!is_file_path("just some text"));
        // 存在但不含分隔符（相对文件名）→ false（按当前目录解析，不满足「含反斜杠」）
        assert!(!is_file_path("Cargo.toml"));
        // 存在的绝对路径 → true
        let cwd = std::env::current_dir().expect("cwd");
        let manifest = cwd.join("Cargo.toml");
        if manifest.exists() {
            assert!(is_file_path(&manifest.to_string_lossy()));
        }
    }
}
