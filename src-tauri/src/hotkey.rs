//! 唤起热键（默认 Ctrl+Shift+P）：独立线程 RegisterHotKey + 消息泵。
//!
//! 触发后通过 hooks::try_send_event 投递 HookEvent::Summon，由 detector 线程统一处理。
//! 热键可在运行时重配：静态句柄记录当前注册值，改配置时先停旧线程再起新线程。

use crate::hooks::{self, HookEvent};
use parking_lot::Mutex;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, PeekMessageW, PostThreadMessageW, MSG, PM_NOREMOVE, WM_HOTKEY, WM_QUIT,
};

/// 本线程注册的热键 id（RegisterHotKey 的线程内标识）。
const HOTKEY_ID: i32 = 1;

/// 停止旧线程时等待其退出的上限（线程在消息泵里，正常几百微秒内退出）。
const STOP_TIMEOUT: Duration = Duration::from_millis(500);

/// 热键线程句柄：PostThreadMessageW(WM_QUIT) 让消息泵退出，并等线程真正结束，
/// 避免新线程在旧线程 UnregisterHotKey 之前注册失败。
struct HotkeyHandle {
    thread_id: u32,
    done: Receiver<()>,
}

impl HotkeyHandle {
    fn stop(&self) {
        // SAFETY: thread_id 来自热键线程的 GetCurrentThreadId；线程已退出时投递失败，忽略。
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        match self.done.recv_timeout(STOP_TIMEOUT) {
            Ok(()) | Err(RecvTimeoutError::Disconnected) => {}
            Err(RecvTimeoutError::Timeout) => {
                tracing::warn!("hotkey: previous thread did not exit within {STOP_TIMEOUT:?}")
            }
        }
    }
}

/// 当前生效的注册值（spec 为配置里的原始字符串，handle 为空表示未注册）。
struct Registered {
    spec: String,
    handle: Option<HotkeyHandle>,
}

static CURRENT: Mutex<Option<Registered>> = Mutex::new(None);

/// setup 时调用：按配置首次注册热键。
pub fn configure_and_start(app: &tauri::AppHandle) {
    use tauri::Manager;
    let spec = app
        .state::<crate::state::AppState>()
        .config()
        .hotkey
        .summon
        .clone();
    register(spec);
}

/// 配置变更后调用：spec 与当前注册值相同则跳过，不同则停旧起新。
pub fn reconfigure(app: &tauri::AppHandle) {
    configure_and_start(app);
}

/// 校验热键字符串：空串表示禁用（合法）；其余必须是 parse_hotkey 能解析的格式。
pub fn is_valid(spec: &str) -> bool {
    spec.trim().is_empty() || parse_hotkey(spec).is_some()
}

/// 注册（或切换）热键。注册失败只告警，不影响调用方。
fn register(spec: String) {
    let mut guard = CURRENT.lock();
    if guard.as_ref().map(|r| r.spec == spec).unwrap_or(false) {
        return;
    }
    if let Some(old) = guard.take() {
        if let Some(handle) = old.handle {
            handle.stop();
        }
    }

    let handle = if spec.trim().is_empty() {
        tracing::info!("hotkey: summon disabled (empty spec)");
        None
    } else {
        match parse_hotkey(&spec) {
            Some((mods, vk)) => spawn(mods, vk),
            None => {
                tracing::warn!("hotkey: invalid summon spec {spec:?}, hotkey disabled");
                None
            }
        }
    };

    *guard = Some(Registered { spec, handle });
}

/// 起热键线程并等它报告线程 id（超时/失败返回 None，热键保持未注册）。
fn spawn(mods: u32, vk: u32) -> Option<HotkeyHandle> {
    let (ready_tx, ready_rx) = mpsc::channel::<u32>();
    let (done_tx, done_rx) = mpsc::channel::<()>();

    if let Err(e) = std::thread::Builder::new()
        .name("popx-hotkey".into())
        .spawn(move || {
            // done_tx 随线程结束而 drop，stop() 据此判断线程已退出。
            let _done = done_tx;
            run(mods, vk, ready_tx);
        })
    {
        tracing::warn!("hotkey: spawn thread failed: {e}");
        return None;
    }

    match ready_rx.recv_timeout(STOP_TIMEOUT) {
        Ok(thread_id) => Some(HotkeyHandle {
            thread_id,
            done: done_rx,
        }),
        Err(_) => {
            tracing::warn!("hotkey: thread did not report ready in time");
            None
        }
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

/// 热键线程主体：报告线程 id → 注册 → 消息泵 → 反注册。
fn run(mods: u32, vk: u32, ready: Sender<u32>) {
    // SAFETY: 注册/反注册都在本线程配对完成；WM_HOTKEY 投递到本线程消息队列。
    unsafe {
        // 先建出本线程消息队列，后续 PostThreadMessageW(WM_QUIT) 才能投递到。
        let mut msg = MSG::default();
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
        let _ = ready.send(GetCurrentThreadId());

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

    #[test]
    fn empty_spec_is_valid_but_unparsable() {
        assert!(is_valid(""));
        assert!(is_valid("  "));
        assert!(!is_valid("F1"));
        assert!(is_valid("Ctrl+Shift+P"));
    }
}
