use super::{HookEvent, KeyboardEvent, POPUP, TX};
use std::sync::atomic::Ordering;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, SetWindowsHookExW, WH_KEYBOARD_LL,
    WM_KEYDOWN,
};

/// 弹条键盘控制相关的 vk。
const VK_ESCAPE: u32 = 0x1B;
const VK_RETURN: u32 = 0x0D;
const VK_A: u32 = 0x41;
const VK_Z: u32 = 0x5A;
const VK_LEFT: u32 = 0x25;
const VK_DOWN: u32 = 0x28;

/// WH_KEYBOARD_LL 回调。
///
/// 弹条不可见 / 注入事件：一切透传，零影响。
/// 弹条可见：只吞「该由弹条消费」的键（字母命中动作 hotkey / Esc / 键盘模式下的方向键与回车），
/// 其余透传（detector 收到事件后会关闭弹条）。吞键前必须把事件发出去。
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

    // 弹条不可见或注入事件：保持原行为（发事件 + 透传）。
    if injected || !POPUP.visible.load(Ordering::Relaxed) {
        if let Some(tx) = TX.get() {
            // 无界队列，send 不会阻塞；接收端已 drop 时失败即丢。
            let _ = tx.send(HookEvent::Keyboard(KeyboardEvent {
                vk: info.vkCode,
                injected,
            }));
        }
        // SAFETY: 透传给后续钩子链。
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }

    let vk = info.vkCode;
    // 拦截决策必须在这里即时做（不能等 detector 线程往返）。
    let handled = if (VK_A..=VK_Z).contains(&vk) {
        // 只有命中当前动作 hotkey 的字母才吞；其余字母透传并让弹条关闭。
        POPUP
            .hotkeys
            .lock()
            .iter()
            .any(|(letter, _)| u32::from(*letter) == vk)
    } else if vk == VK_ESCAPE {
        true
    } else if (VK_LEFT..=VK_DOWN).contains(&vk) || vk == VK_RETURN {
        POPUP.keyboard_mode.load(Ordering::Relaxed)
    } else {
        false
    };

    // 无论吞不吞，都把事件发出去（统一由 detector 线程执行副作用）。
    if let Some(tx) = TX.get() {
        let _ = tx.send(HookEvent::Keyboard(KeyboardEvent { vk, injected }));
    }

    if handled {
        LRESULT(1)
    } else {
        // SAFETY: 透传给后续钩子链。
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }
}

/// 安装全局低级键盘钩子。
///
/// SAFETY: 必须在将要运行消息泵的线程上调用，卸载也在同一线程。
pub unsafe fn install() -> windows::core::Result<HHOOK> {
    unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(proc), None, 0) }
}
