//! 剪贴板读写与快照/恢复，纯 windows crate 实现。
//!
//! 说明：`CF_UNICODETEXT` / `CF_DIB` / `CF_HDROP` 在 windows 0.62 里定义于
//! `Win32_System_Ole`（`CLIPBOARD_FORMAT(u16)`），本模块不引入 Ole 特性，
//! 改用等值的 `u32` 常量，行为与系统常量一致。

#![allow(dead_code)]

use std::time::Duration;
use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::Foundation::GlobalFree;
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::core::w;

/// CF_UNICODETEXT
const CF_UNICODETEXT: u32 = 13;
/// CF_DIB
const CF_DIB: u32 = 8;
/// CF_HDROP
const CF_HDROP: u32 = 15;

/// 打开剪贴板失败时的重试次数（其他进程可能短暂占用）。
const OPEN_RETRIES: u32 = 5;
/// 每次重试前的等待时间。
const RETRY_SLEEP: Duration = Duration::from_millis(10);

/// 打开剪贴板执行 f，无论 f 走哪条返回路径都关闭。
///
/// f 返回 `None` 表示「拿到剪贴板但没取到值」，整体也返回 `None`；
/// 打开剪贴板失败同样返回 `None`。
fn with_clipboard<T>(f: impl FnOnce() -> Option<T>) -> Option<T> {
    let mut opened = false;
    for _ in 0..OPEN_RETRIES {
        // SAFETY: OpenClipboard 无指针参数，None 表示把剪贴板关联到当前线程。
        // 返回值表示是否成功，成功时后续必须 CloseClipboard。
        if unsafe { OpenClipboard(None) }.is_ok() {
            opened = true;
            break;
        }
        std::thread::sleep(RETRY_SLEEP);
    }
    if !opened {
        tracing::debug!("clipboard open failed after {OPEN_RETRIES} retries");
        return None;
    }

    let out = f();

    // SAFETY: 剪贴板已由本次调用打开，关闭以释放独占，避免其他进程被阻塞。
    let _ = unsafe { CloseClipboard() };
    out
}

/// 剪贴板是否有 CF_UNICODETEXT。
pub fn has_text() -> bool {
    // SAFETY: 只读查询格式是否可用，不涉及指针。
    unsafe { IsClipboardFormatAvailable(CF_UNICODETEXT) }.is_ok()
}

/// 读文本（CF_UNICODETEXT → UTF-16 → String，lossy）。
pub fn get_text() -> Option<String> {
    with_clipboard(|| {
        // SAFETY: 在已打开剪贴板的作用域内读取指定格式句柄。
        let handle = unsafe { GetClipboardData(CF_UNICODETEXT) }.ok()?;
        if handle.is_invalid() {
            return None;
        }
        // HGLOBAL 与 HANDLE 底层都是裸指针，同一个剪贴板块。
        let hmem = HGLOBAL(handle.0);

        // SAFETY: handle 是剪贴板拥有的全局内存块，锁定后返回可读指针。
        let ptr = unsafe { GlobalLock(hmem) };
        if ptr.is_null() {
            return None;
        }
        // SAFETY: 已锁定，GlobalSize 返回该块字节数。
        let size = unsafe { GlobalSize(hmem) };

        let mut units: Vec<u16> = Vec::with_capacity(size / 2);
        if size >= 2 {
            let count = size / 2;
            // SAFETY: 块至少 size 字节（count*2 字节），按 u16 读不越界；
            // units 已按 count 预留容量。
            unsafe {
                std::ptr::copy_nonoverlapping(ptr as *const u16, units.as_mut_ptr(), count);
                units.set_len(count);
            }
        }
        // SAFETY: 与上面的 GlobalLock 配对解锁。
        let _ = unsafe { GlobalUnlock(hmem) };

        // CF_UNICODETEXT 以 NUL 结尾，但 GlobalSize 可能包含尾部填充。
        while units.last() == Some(&0) {
            units.pop();
        }
        Some(String::from_utf16_lossy(&units))
    })
}

/// 写文本（清空后设置）。成功返回 true。
pub fn set_text(text: &str) -> bool {
    with_clipboard(|| write_text(text).then_some(()))
        .map(|()| true)
        .unwrap_or(false)
}

fn write_text(text: &str) -> bool {
    // 含结尾 NUL 的 UTF-16 序列。
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = wide.len() * 2;

    // SAFETY: 剪贴板已打开；清空后其原有内存由系统释放。
    if unsafe { EmptyClipboard() }.is_err() {
        return false;
    }

    // SAFETY: 分配可移动全局内存块，大小按字节计。
    let hmem = match unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes) } {
        Ok(h) => h,
        Err(_) => return false,
    };

    // SAFETY: 刚分配的块，锁定后得到可写指针。
    let ptr = unsafe { GlobalLock(hmem) };
    if ptr.is_null() {
        // SAFETY: 块归我们所有，写入失败时释放。
        let _ = unsafe { GlobalFree(Some(hmem)) };
        return false;
    }
    // SAFETY: 目标块有 bytes 字节，源为 bytes 字节的 UTF-16 缓冲。
    unsafe {
        std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, ptr as *mut u8, bytes);
    }
    // SAFETY: 与上面的 GlobalLock 配对解锁。
    let _ = unsafe { GlobalUnlock(hmem) };

    // SAFETY: 交给剪贴板；成功后所有权转移给系统，不能再 GlobalFree。
    match unsafe { SetClipboardData(CF_UNICODETEXT, Some(HANDLE(hmem.0))) } {
        Ok(_) => true,
        Err(_) => {
            // SAFETY: 设置失败，所有权仍在我们这里，释放避免泄漏。
            let _ = unsafe { GlobalFree(Some(hmem)) };
            false
        }
    }
}

/// GetClipboardSequenceNumber()：剪贴板内容每变一次递增。
pub fn sequence_number() -> u32 {
    // SAFETY: 无参数只读查询。
    unsafe { GetClipboardSequenceNumber() }
}

/// 剪贴板快照：尽力保存常用格式原始字节。
#[derive(Default)]
pub struct Snapshot {
    /// (format, bytes)
    entries: Vec<(u32, Vec<u8>)>,
}

/// 剪贴板快照：尽力保存常用格式原始字节。
///
/// 保留 CF_UNICODETEXT / CF_DIB / CF_HDROP 以及 HTML、RTF 注册格式；
/// 延迟渲染或取不到数据的格式直接跳过。
pub fn snapshot() -> Snapshot {
    // 注册格式必须先拿到 id，之后枚举里才能比对。注册不访问剪贴板内容。
    // SAFETY: 传入的是常量宽字符串字面量，以 NUL 结尾。
    let html = unsafe { RegisterClipboardFormatW(w!("HTML Format")) };
    // SAFETY: 同上。
    let rtf = unsafe { RegisterClipboardFormatW(w!("Rich Text Format")) };
    let wanted = [CF_UNICODETEXT, CF_DIB, CF_HDROP, html, rtf];

    // 收集放在闭包内完成，离开 OpenClipboard 作用域后再返回结果。
    let entries = with_clipboard(|| {
        let mut out: Vec<(u32, Vec<u8>)> = Vec::new();
        let mut fmt = 0u32;
        loop {
            // SAFETY: 从 0 开始按序枚举，返回 0 表示结束。
            fmt = unsafe { EnumClipboardFormats(fmt) };
            if fmt == 0 {
                break;
            }
            if !wanted.contains(&fmt) {
                continue;
            }
            if let Some(bytes) = read_global(fmt) {
                out.push((fmt, bytes));
            }
        }
        Some(out)
    })
    .unwrap_or_default();

    Snapshot { entries }
}

/// 读取某格式的完整字节（调用方需已打开剪贴板）。
fn read_global(format: u32) -> Option<Vec<u8>> {
    // SAFETY: 剪贴板已打开；取格式句柄，取不到（含延迟渲染失败）返回错误。
    let handle = unsafe { GetClipboardData(format) }.ok()?;
    if handle.is_invalid() {
        return None;
    }
    let hmem = HGLOBAL(handle.0);

    // SAFETY: 剪贴板拥有的内存块，锁定后只读访问。
    let ptr = unsafe { GlobalLock(hmem) };
    if ptr.is_null() {
        return None;
    }
    // SAFETY: 已锁定，取其字节长度。
    let size = unsafe { GlobalSize(hmem) };

    let mut bytes = vec![0u8; size];
    if size > 0 {
        // SAFETY: 源块有 size 字节，目标 Vec 同样有 size 字节。
        unsafe {
            std::ptr::copy_nonoverlapping(ptr as *const u8, bytes.as_mut_ptr(), size);
        }
    }
    // SAFETY: 与上面的 GlobalLock 配对解锁。
    let _ = unsafe { GlobalUnlock(hmem) };

    Some(bytes)
}

/// 恢复快照：EmptyClipboard 后逐项 SetClipboardData；单项失败跳过。
pub fn restore(snap: &Snapshot) {
    with_clipboard(|| {
        // SAFETY: 剪贴板已打开；清空后其原有内存由系统释放。
        if unsafe { EmptyClipboard() }.is_err() {
            return None;
        }

        for (format, bytes) in &snap.entries {
            if bytes.is_empty() {
                continue;
            }
            // SAFETY: 重新分配属于本进程的块，大小按字节计。
            let hmem = match unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) } {
                Ok(h) => h,
                Err(_) => continue,
            };
            // SAFETY: 刚分配的块，锁定后可写。
            let ptr = unsafe { GlobalLock(hmem) };
            if ptr.is_null() {
                // SAFETY: 块归我们所有，锁定失败时释放。
                let _ = unsafe { GlobalFree(Some(hmem)) };
                continue;
            }
            // SAFETY: 目标块 bytes.len() 字节，源切片同长度。
            unsafe {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr as *mut u8, bytes.len());
            }
            // SAFETY: 与上面的 GlobalLock 配对解锁。
            let _ = unsafe { GlobalUnlock(hmem) };

            // SAFETY: 成功后所有权转移给剪贴板；失败则我们仍持有并释放。
            if unsafe { SetClipboardData(*format, Some(HANDLE(hmem.0))) }.is_err() {
                // SAFETY: 设置失败，释放避免泄漏。
                let _ = unsafe { GlobalFree(Some(hmem)) };
            }
        }
        Some(())
    });
}

#[cfg(test)]
/// 系统剪贴板是共享资源，所有测试串行执行（其他模块的剪贴板测试也用它）。
pub(crate) static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_roundtrip() {
        let _g = TEST_LOCK.lock().unwrap();
        assert!(set_text("hello popx"));
        assert_eq!(get_text(), Some("hello popx".to_string()));
    }

    #[test]
    fn cjk_roundtrip() {
        let _g = TEST_LOCK.lock().unwrap();
        assert!(set_text("你好，世界🌍"));
        assert_eq!(get_text(), Some("你好，世界🌍".to_string()));
    }

    #[test]
    fn snapshot_restore() {
        let _g = TEST_LOCK.lock().unwrap();
        assert!(set_text("first"));
        let snap = snapshot();
        assert!(set_text("second"));
        assert_eq!(get_text(), Some("second".to_string()));
        restore(&snap);
        assert_eq!(get_text(), Some("first".to_string()));
    }

    #[test]
    fn has_text_true_after_set() {
        let _g = TEST_LOCK.lock().unwrap();
        assert!(set_text("x"));
        assert!(has_text());
    }
}
