use super::{HookEvent, KeyboardEvent, TX};
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, SetWindowsHookExW, WH_KEYBOARD_LL,
    WM_KEYDOWN,
};

/// WH_KEYBOARD_LL 回调。只关心真实 WM_KEYDOWN，其余原样透传。
unsafe extern "system" fn proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code < 0 {
        // SAFETY: 规范要求 code < 0 时原样透传。
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }
    if wparam.0 as u32 != WM_KEYDOWN {
        // SAFETY: 未知消息原样透传。
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }

    // SAFETY: code >= 0 且是键盘消息时 lparam 指向有效的 KBDLLHOOKSTRUCT。
    let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
    let injected = info.flags.contains(LLKHF_INJECTED);

    if let Some(tx) = TX.get() {
        // 无界队列，send 不会阻塞；接收端已 drop 时失败即丢。
        let _ = tx.send(HookEvent::Keyboard(KeyboardEvent {
            vk: info.vkCode,
            injected,
        }));
    }

    // SAFETY: 透传给后续钩子链。
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// 安装全局低级键盘钩子。
///
/// SAFETY: 必须在将要运行消息泵的线程上调用，卸载也在同一线程。
pub unsafe fn install() -> windows::core::Result<HHOOK> {
    unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), None, 0) }
}
