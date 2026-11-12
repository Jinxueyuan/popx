use super::{HookEvent, MouseEvent, MouseKind, TX};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_MENU, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, HHOOK, LLMHF_INJECTED, MSLLHOOKSTRUCT, SetWindowsHookExW, WH_MOUSE_LL,
    WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
};

/// WH_MOUSE_LL 回调。必须极快返回：只构造一个小事件塞进无界队列。
unsafe extern "system" fn proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        // SAFETY: 规范要求 code < 0 时原样透传。
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }

    // SAFETY: code >= 0 时 Windows 保证 lparam 指向有效的 MSLLHOOKSTRUCT（物理像素坐标）。
    let info = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };

    let kind = match wparam.0 as u32 {
        WM_LBUTTONDOWN => MouseKind::LButtonDown,
        WM_LBUTTONUP => MouseKind::LButtonUp,
        WM_MOUSEMOVE => MouseKind::Move,
        WM_MOUSEWHEEL => MouseKind::Wheel,
        // SAFETY: 同上，未知消息原样透传。
        _ => return unsafe { CallNextHookEx(None, code, wparam, lparam) },
    };

    let injected = info.flags & LLMHF_INJECTED != 0;
    // SAFETY: GetAsyncKeyState 无前置条件；0x8000 位表示当前按下。
    let (shift, ctrl, alt) = unsafe {
        (
            (GetAsyncKeyState(VK_SHIFT.0 as i32) as u16) & 0x8000 != 0,
            (GetAsyncKeyState(VK_CONTROL.0 as i32) as u16) & 0x8000 != 0,
            (GetAsyncKeyState(VK_MENU.0 as i32) as u16) & 0x8000 != 0,
        )
    };

    if let Some(tx) = TX.get() {
        // 无界队列，send 不会阻塞；接收端已 drop 时失败即丢。
        let _ = tx.send(HookEvent::Mouse(MouseEvent {
            kind,
            x: info.pt.x,
            y: info.pt.y,
            time_ms: info.time,
            injected,
            shift,
            ctrl,
            alt,
        }));
    }

    // SAFETY: 透传给后续钩子链。
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// 安装全局低级鼠标钩子。
///
/// SAFETY: 必须在将要运行消息泵的线程上调用，卸载也在同一线程。
pub unsafe fn install() -> windows::core::Result<HHOOK> {
    unsafe { SetWindowsHookExW(WH_MOUSE_LL, Some(proc), None, 0) }
}
