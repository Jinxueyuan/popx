//! 模拟按键：用 SendInput 发送 Ctrl+C / Ctrl+V。

#![allow(dead_code)]

use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
    VIRTUAL_KEY, VK_CONTROL,
};

/// 'C' 无 VK_C 常量，按虚拟键码构造。
const VK_C: VIRTUAL_KEY = VIRTUAL_KEY(0x43);
/// 'V' 同理。
const VK_V: VIRTUAL_KEY = VIRTUAL_KEY(0x56);
/// 'X' 同理。
const VK_X: VIRTUAL_KEY = VIRTUAL_KEY(0x58);

/// 构造一个键盘 INPUT：`up` 决定按下还是抬起。
fn key_input(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// 一次调用发送 4 个事件：Ctrl↓ X↓ X↑ Ctrl↑。
fn send_ctrl(vk: VIRTUAL_KEY) -> bool {
    let inputs = [
        key_input(VK_CONTROL, false),
        key_input(vk, false),
        key_input(vk, true),
        key_input(VK_CONTROL, true),
    ];
    // SAFETY: inputs 是 4 个已初始化的 INPUT；cbSize 必须是 INPUT 的大小，
    // 两者一致时系统才接受该批次。
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        tracing::warn!("SendInput: sent {sent}/{} events", inputs.len());
        return false;
    }
    true
}

/// SendInput：Ctrl+C（同步序列：Ctrl↓ C↓ C↑ Ctrl↑ 一次调用发送 4 个 INPUT）。
pub fn send_ctrl_c() -> bool {
    send_ctrl(VK_C)
}

/// SendInput：Ctrl+V。
pub fn send_ctrl_v() -> bool {
    send_ctrl(VK_V)
}

/// SendInput：Ctrl+X。
pub fn send_ctrl_x() -> bool {
    send_ctrl(VK_X)
}
