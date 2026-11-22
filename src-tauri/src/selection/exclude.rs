//! 前台窗口排除检查：全局开关 / 自身窗口 / IME / 进程名 / 全屏 / 提权。
//!
//! 进程名查询带 2 秒 TTL 缓存，手势连续触发时不必每次都 OpenProcess。

use crate::state::AppState;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use tauri::Manager;
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::Security::{
    GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetClassNameW, GetForegroundWindow, GetWindowLongW, GetWindowRect,
    GetWindowThreadProcessId, WS_CAPTION,
};
use windows::core::PWSTR;

/// 前台窗口所属进程与窗口类。
#[derive(Debug, Clone, PartialEq)]
pub struct ForegroundInfo {
    pub pid: u32,
    /// 小写 basename，如 "notepad.exe"；取不到时为 "?"
    pub exe: String,
    /// 窗口类名；取不到为 ""
    pub class: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ExcludeReason {
    Disabled,
    ProcessName(String),
    Elevated,
    Fullscreen,
    Ime,
    /// popx 自己的窗口
    SelfWindow,
}

impl ExcludeReason {
    /// 写入触发记录的简写。
    pub fn short(&self) -> &'static str {
        match self {
            ExcludeReason::Disabled => "disabled",
            ExcludeReason::ProcessName(_) => "process",
            ExcludeReason::Elevated => "elevated",
            ExcludeReason::Fullscreen => "fullscreen",
            ExcludeReason::Ime => "ime",
            ExcludeReason::SelfWindow => "self",
        }
    }
}

pub enum Outcome {
    Allow(ForegroundInfo),
    Exclude(ExcludeReason),
    /// 取不到前台窗口（少见）
    NoWindow,
}

/// 进程名缓存：pid → (exe basename 小写, 写入时间)。
static EXE_CACHE: LazyLock<Mutex<HashMap<u32, (String, Instant)>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
const EXE_TTL: Duration = Duration::from_secs(2);
/// 缓存条目超过该数量时清掉过期项，避免长时间运行后无限增长。
const EXE_CACHE_MAX: usize = 128;

/// 排除总检查。检查顺序：Disabled → 无窗口 → SelfWindow → Ime → ProcessName → Fullscreen → Elevated。
pub fn check(app: &tauri::AppHandle) -> Outcome {
    let cfg = app.state::<AppState>().config();
    if !cfg.enabled {
        return Outcome::Exclude(ExcludeReason::Disabled);
    }

    let Some((hwnd, info)) = foreground_raw() else {
        return Outcome::NoWindow;
    };

    if info.exe == "popx.exe" {
        return Outcome::Exclude(ExcludeReason::SelfWindow);
    }
    if is_ime_class(&info.class) {
        return Outcome::Exclude(ExcludeReason::Ime);
    }
    if cfg
        .excluded_apps
        .iter()
        .any(|item| item.to_lowercase() == info.exe)
    {
        return Outcome::Exclude(ExcludeReason::ProcessName(info.exe.clone()));
    }
    if is_fullscreen(hwnd) {
        return Outcome::Exclude(ExcludeReason::Fullscreen);
    }
    if is_target_elevated(info.pid) {
        return Outcome::Exclude(ExcludeReason::Elevated);
    }

    Outcome::Allow(info)
}

/// 前台窗口信息（不含 hwnd）。取不到窗口/进程 → None。
pub fn foreground_info() -> Option<ForegroundInfo> {
    foreground_raw().map(|(_, info)| info)
}

/// 控制台类窗口：这些窗口 Ctrl+C 会直接终止进程，禁止走剪贴板回退。
pub fn is_console_class(class: &str) -> bool {
    class == "ConsoleWindowClass" || class == "CASCADIA_HOSTING_WINDOW_CLASS"
}

fn is_ime_class(class: &str) -> bool {
    class == "Default IME" || class == "MSCTFIME UI"
}

/// 一次取全 hwnd + 进程 + 类名，避免后续判定重复查询。
fn foreground_raw() -> Option<(HWND, ForegroundInfo)> {
    // SAFETY: GetForegroundWindow 无参数，返回当前前台窗口句柄（可能为空集）。
    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_invalid() {
        return None;
    }
    let mut pid = 0u32;
    // SAFETY: hwnd 由系统返回且非空；pid 由 API 写入本栈变量。
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return None;
    }
    Some((
        hwnd,
        ForegroundInfo {
            pid,
            exe: cached_exe(pid),
            class: window_class(hwnd),
        },
    ))
}

fn window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    // SAFETY: hwnd 有效；缓冲区长度与传入容量一致，API 不会写出边界。
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..len as usize])
}

/// 带 TTL 缓存的进程名；查询失败返回 "?"。
fn cached_exe(pid: u32) -> String {
    {
        let cache = EXE_CACHE.lock();
        if let Some((name, at)) = cache.get(&pid) {
            if at.elapsed() < EXE_TTL {
                return name.clone();
            }
        }
    }

    match process_exe(pid) {
        Some(name) => {
            let mut cache = EXE_CACHE.lock();
            if cache.len() >= EXE_CACHE_MAX {
                cache.retain(|_, (_, at)| at.elapsed() < EXE_TTL);
            }
            cache.insert(pid, (name.clone(), Instant::now()));
            name
        }
        // 查询失败（如提权进程拒绝访问）不缓存，下次再试。
        None => "?".to_string(),
    }
}

fn process_exe(pid: u32) -> Option<String> {
    // SAFETY: 只申请查询权限，句柄在函数内关闭。
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;

    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    // SAFETY: handle 有效；buf 有 len 个 u16 容量，API 至多写 len 个并回写实际长度。
    let queried = unsafe {
        QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
    };
    // SAFETY: handle 由上面的 OpenProcess 打开，用完必须关闭。
    let _ = unsafe { CloseHandle(handle) };
    queried.ok()?;

    let path = String::from_utf16_lossy(&buf[..len as usize]);
    Some(basename_lower(&path))
}

fn basename_lower(path: &str) -> String {
    path.rsplit(|c| c == '\\' || c == '/')
        .next()
        .unwrap_or(path)
        .to_lowercase()
}

/// 无边框（无标题栏）且窗口矩形完全覆盖所在显示器 → 视为全屏（视频/游戏/演示）。
fn is_fullscreen(hwnd: HWND) -> bool {
    let mut wr = RECT::default();
    // SAFETY: hwnd 有效；wr 由 API 填充。
    if unsafe { GetWindowRect(hwnd, &mut wr) }.is_err() {
        return false;
    }

    // SAFETY: hwnd 有效；flags 为常量。
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    if monitor.is_invalid() {
        return false;
    }
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: monitor 有效，mi.cbSize 已按要求填写，API 只写 mi。
    if !unsafe { GetMonitorInfoW(monitor, &mut mi) }.as_bool() {
        return false;
    }

    let m = mi.rcMonitor;
    let covers =
        wr.left <= m.left && wr.top <= m.top && wr.right >= m.right && wr.bottom >= m.bottom;

    // SAFETY: hwnd 有效，GWL_STYLE 只读查询。
    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) } as u32;
    let borderless = style & WS_CAPTION.0 == 0;

    covers && borderless
}

/// 目标进程提权而本进程未提权。
fn is_target_elevated(pid: u32) -> bool {
    // SAFETY: 只申请查询权限，句柄在函数内关闭。
    let Some(handle) =
        (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }).ok()
    else {
        return false;
    };
    let target = elevation_state(handle);
    // SAFETY: handle 由上面的 OpenProcess 打开，用完必须关闭。
    let _ = unsafe { CloseHandle(handle) };

    // SAFETY: GetCurrentProcess 返回伪句柄，只读使用，不能关闭。
    let current = unsafe { GetCurrentProcess() };
    let me = elevation_state(current);

    matches!((target, me), (Some(true), Some(false)))
}

/// 读进程令牌的提权状态；API 失败返回 None（调用方按「判不出」处理）。
fn elevation_state(handle: HANDLE) -> Option<bool> {
    let mut token = HANDLE::default();
    // SAFETY: handle 是有效进程句柄；token 由系统写入，成功后必须关闭。
    unsafe { OpenProcessToken(handle, TOKEN_QUERY, &mut token) }.ok()?;

    let mut elevation = TOKEN_ELEVATION::default();
    let mut returned = 0u32;
    // SAFETY: 输出缓冲区大小与 TOKEN_ELEVATION 一致，信息类与之匹配。
    let read = unsafe {
        GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut TOKEN_ELEVATION as *mut c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
    };
    // SAFETY: token 由 OpenProcessToken 打开，用完必须关闭。
    let _ = unsafe { CloseHandle(token) };

    read.ok().map(|()| elevation.TokenIsElevated != 0)
}
