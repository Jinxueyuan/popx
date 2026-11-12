//! 唤起热键（默认 Ctrl+Shift+P）：独立线程 RegisterHotKey + 消息泵。
//!
//! 触发后通过 hooks::try_send_event 投递 HookEvent::Summon，由 detector 线程统一处理。

use crate::hooks::{self, HookEvent};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{GetMessageW, MSG, WM_HOTKEY};

/// 本线程注册的热键 id（RegisterHotKey 的线程内标识）。
const HOTKEY_ID: i32 = 1;

/// 启动热键线程。解析失败（配置非法）只告警并跳过，寄存器冲突同样只告警。
pub fn start(spec: &str) {
    let Some((mods, vk)) = parse_hotkey(spec) else {
        tracing::warn!("hotkey: invalid summon spec {spec:?}, hotkey disabled");
        return;
    };
    if let Err(e) = std::thread::Builder::new()
        .name("popx-hotkey".into())
        .spawn(move || run(mods, vk))
    {
        tracing::warn!("hotkey: spawn thread failed: {e}");
    }
}

/// 解析 "Ctrl+Shift+P" → (MOD_* 位标志, vk)。修饰键大小写不敏感；键只支持 A-Z / 0-9。
pub(crate) fn parse_hotkey(spec: &str) -> Option<(u32, u32)> {
    let parts: Vec<&str> = spec.split('+').map(str::trim).collect();
    let (key_part, mod_parts) = parts.split_last()?;
    if key_part.is_empty() {
        return None;
    }

    let mut mods = 0u32;
    for m in mod_parts {
        if m.is_empty() {
            return None;
        }
        mods |= match m.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => MOD_CONTROL.0,
            "shift" => MOD_SHIFT.0,
            "alt" => MOD_ALT.0,
            "win" | "windows" | "meta" => MOD_WIN.0,
            _ => return None,
        };
    }

    // 键必须恰好一个 ASCII 字母或数字（暂不支持 F1、方向键等）。
    let mut chars = key_part.chars();
    let ch = chars.next()?;
    if chars.next().is_some() || !ch.is_ascii_alphanumeric() {
        return None;
    }
    // 字母/数字的 vk 与 ASCII 大写码一致。
    Some((mods, u32::from(ch.to_ascii_uppercase())))
}

/// 热键线程主体：注册 → 消息泵 → 反注册。
fn run(mods: u32, vk: u32) {
    // SAFETY: 注册/反注册都在本线程配对完成；WM_HOTKEY 投递到本线程消息队列。
    unsafe {
        if let Err(e) = RegisterHotKey(
            None,
            HOTKEY_ID,
            HOT_KEY_MODIFIERS(mods | MOD_NOREPEAT.0),
            vk,
        ) {
            tracing::warn!("hotkey: RegisterHotKey failed (already in use?): {e}");
            return;
        }
        tracing::info!("hotkey: summon registered (mods={mods:#x}, vk={vk:#x})");

        let mut msg = MSG::default();
        loop {
            let ret = GetMessageW(&mut msg, None, 0, 0);
            // 0 = WM_QUIT，-1 = 错误
            if ret.0 == 0 || ret.0 == -1 {
                break;
            }
            if msg.message == WM_HOTKEY && msg.wParam.0 == HOTKEY_ID as usize {
                hooks::try_send_event(HookEvent::Summon);
            }
        }

        let _ = UnregisterHotKey(None, HOTKEY_ID);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ctrl_shift_p() {
        let (mods, vk) = parse_hotkey("Ctrl+Shift+P").expect("should parse");
        assert_eq!(mods, MOD_CONTROL.0 | MOD_SHIFT.0);
        assert_eq!(vk, u32::from(b'P'));
    }

    #[test]
    fn parse_alt_q() {
        let (mods, vk) = parse_hotkey("Alt+Q").expect("should parse");
        assert_eq!(mods, MOD_ALT.0);
        assert_eq!(vk, u32::from(b'Q'));
    }

    #[test]
    fn parse_function_key_unsupported() {
        assert_eq!(parse_hotkey("F1"), None);
    }

    #[test]
    fn parse_case_insensitive() {
        assert_eq!(
            parse_hotkey("ctrl+shift+p"),
            Some((MOD_CONTROL.0 | MOD_SHIFT.0, u32::from(b'P')))
        );
    }
}
