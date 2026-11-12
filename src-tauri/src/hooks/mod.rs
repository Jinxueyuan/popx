pub mod keyboard;
pub mod mouse;

use std::io;
use std::sync::mpsc::{self, Sender};
use std::sync::OnceLock;

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, HHOOK, PostThreadMessageW, SetTimer, UnhookWindowsHookEx, MSG, WM_QUIT, WM_TIMER,
};

/// 钩子回调发事件的全局 Sender（回调内不做任何阻塞操作，直接 send 到无界队列）。
pub(crate) static TX: OnceLock<Sender<HookEvent>> = OnceLock::new();

/// 定时重装钩子的定时器 id 与周期（10 分钟，对抗系统静默摘钩）
const TIMER_ID: usize = 1;
const REHOOK_INTERVAL_MS: u32 = 600_000;

/// 钩子送给 detector 的事件（全部物理像素坐标）
#[derive(Debug, Clone, Copy)]
pub enum HookEvent {
    Mouse(MouseEvent),
    Keyboard(KeyboardEvent),
}

#[derive(Debug, Clone, Copy)]
pub struct MouseEvent {
    pub kind: MouseKind,
    pub x: i32,
    pub y: i32,
    /// GetTickCount() 时基（与 `GetTickCount`/`MSLLHOOKSTRUCT::time` 一致）
    pub time_ms: u32,
    pub injected: bool,
    /// M4（shift 点击触发）使用；当前配置项只支持 ctrl/alt 抑制
    #[allow(dead_code)]
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MouseKind {
    LButtonDown,
    LButtonUp,
    Move,
    Wheel,
}

#[derive(Debug, Clone, Copy)]
pub struct KeyboardEvent {
    pub vk: u32,
    pub injected: bool,
}

/// 启动钩子线程（内部 spawn），返回停止句柄。Drop 时自动停止。
pub struct HookHandle {
    thread_id: u32,
}

impl HookHandle {
    pub fn stop(&self) {
        // SAFETY: thread_id 来自钩子线程的 GetCurrentThreadId；投递失败（线程已退出）忽略。
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

impl Drop for HookHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// 供 tauri 的 manage 保活（drop 即停钩子），避免 AppState 结构变更。
pub struct HookState(#[allow(dead_code)] pub HookHandle);

/// 启动钩子线程。等钩子真正装好（或失败）后才返回，避免竞态。
pub fn start(tx: Sender<HookEvent>) -> io::Result<HookHandle> {
    let (ready_tx, ready_rx) = mpsc::channel::<Result<u32, String>>();
    // 只允许设置一次；重复启动时保留既有 Sender，钩子事件仍然可达第一路的接收端。
    let _ = TX.set(tx);

    std::thread::Builder::new()
        .name("popx-hooks".into())
        .spawn(move || run(ready_tx))?;

    match ready_rx.recv() {
        Ok(Ok(thread_id)) => Ok(HookHandle { thread_id }),
        Ok(Err(msg)) => Err(io::Error::other(msg)),
        Err(_) => Err(io::Error::other("hook thread exited before ready")),
    }
}

/// 钩子线程主体：装钩子 → 报告 thread_id → 消息泵 → 卸载。
fn run(ready: Sender<Result<u32, String>>) {
    // SAFETY: 装钩子、消息泵、卸载全部在本线程内配对完成；低级钩子的回调由系统在本线程上下文调用。
    unsafe {
        let mut mouse_hook = match mouse::install() {
            Ok(h) => Some(h),
            Err(e) => {
                let _ = ready.send(Err(format!("SetWindowsHookExW(WH_MOUSE_LL): {e}")));
                return;
            }
        };
        let mut kb_hook: Option<HHOOK> = match keyboard::install() {
            Ok(h) => Some(h),
            Err(e) => {
                if let Some(h) = mouse_hook.take() {
                    let _ = UnhookWindowsHookEx(h);
                }
                let _ = ready.send(Err(format!("SetWindowsHookExW(WH_KEYBOARD_LL): {e}")));
                return;
            }
        };

        // hwnd = None：定时器绑到当前线程，WM_TIMER 投递到本线程消息队列。
        let _ = SetTimer(None, TIMER_ID, REHOOK_INTERVAL_MS, None);

        let _ = ready.send(Ok(GetCurrentThreadId()));

        let mut msg = MSG::default();
        loop {
            let ret = GetMessageW(&mut msg, None, 0, 0);
            // 0 = WM_QUIT，-1 = 错误
            if ret.0 == 0 || ret.0 == -1 {
                break;
            }
            if msg.message == WM_TIMER {
                rehook(&mut mouse_hook, &mut kb_hook);
            }
        }

        if let Some(h) = mouse_hook.take() {
            let _ = UnhookWindowsHookEx(h);
        }
        if let Some(h) = kb_hook.take() {
            let _ = UnhookWindowsHookEx(h);
        }
    }
}

/// 先卸后装：对抗系统静默摘钩。
///
/// SAFETY: 仅在钩子线程的消息泵内调用。
unsafe fn rehook(mouse_hook: &mut Option<HHOOK>, kb_hook: &mut Option<HHOOK>) {
    unsafe {
        if let Some(h) = mouse_hook.take() {
            let _ = UnhookWindowsHookEx(h);
        }
        if let Some(h) = kb_hook.take() {
            let _ = UnhookWindowsHookEx(h);
        }
    }
    // SAFETY: 仅在钩子线程的消息泵内调用，先卸后装。
    match unsafe { mouse::install() } {
        Ok(h) => *mouse_hook = Some(h),
        Err(e) => tracing::warn!("rehook mouse failed: {e}"),
    }
    // SAFETY: 同上。
    match unsafe { keyboard::install() } {
        Ok(h) => *kb_hook = Some(h),
        Err(e) => tracing::warn!("rehook keyboard failed: {e}"),
    }
}
