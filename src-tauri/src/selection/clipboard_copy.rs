//! 剪贴板回退采集：UIA 取不到选区时，用 Ctrl+C 借剪贴板读一次。

#![allow(dead_code)]

/// 快照剪贴板 → 模拟 Ctrl+C → 轮询序列号变化（10ms 间隔，上限 300ms）→ 读文本 → 恢复快照 → 返回文本。
/// 读不到文本（如目标复制出的是文件 CF_HDROP）→ 恢复快照后返回 None。
pub fn try_capture() -> Option<String> {
    let snap = crate::clipboard::snapshot();
    let seq0 = crate::clipboard::sequence_number();
    if !crate::input::send_ctrl_c() {
        // 发送失败不会改动剪贴板，无需恢复。
        return None;
    }
    let mut changed = false;
    for _ in 0..30 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        if crate::clipboard::sequence_number() != seq0 {
            changed = true;
            break;
        }
    }
    let result = if changed {
        crate::clipboard::get_text().filter(|t| !t.is_empty())
    } else {
        None
    };
    crate::clipboard::restore(&snap);
    if result.is_none() {
        tracing::debug!("clipboard fallback: no text captured");
    }
    result
}
