//! UIA 选区文本采集：worker 线程内跑 COM/UIA，主线程只等 deadline。
//!
//! UIA 调用可能因为目标应用卡死而长时间不返回，超时后直接放弃 worker（线程泄漏可接受）。

use std::ffi::c_void;
use std::sync::mpsc;
use std::time::Duration;
use uiautomation::UIAutomation;
use uiautomation::patterns::{UITextPattern, UITextRange};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::Ole::{
    SafeArrayAccessData, SafeArrayDestroy, SafeArrayUnaccessData,
};
use windows::Win32::UI::Accessibility::IUIAutomationTextRange;

/// 从焦点元素向上找 TextPattern 的最大层数。
const MAX_ANCESTOR_DEPTH: usize = 12;
/// 单个 range 最多读取的字符数。
const MAX_RANGE_CHARS: i32 = 2000;

pub struct UiaCapture {
    pub text: String,
    /// 物理像素 (l, t, r, b)
    pub rects: Vec<(i32, i32, i32, i32)>,
}

pub enum UiaOutcome {
    Captured(UiaCapture),
    /// 控件正常但无选区（插入点/退化 range）——不要回退剪贴板
    NoSelection,
    /// UIA 不支持/失败/超时——允许回退
    Failed(String),
}

/// worker 线程采集 + deadline。超时则放弃 worker（线程泄漏可接受，记 warn）。
pub fn capture(deadline: Duration) -> UiaOutcome {
    let (tx, rx) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("popx-uia".into())
        .spawn(move || {
            // 接收端可能已因超时放弃，send 失败无需处理。
            let _ = tx.send(capture_inner());
        });

    if spawned.is_err() {
        return UiaOutcome::Failed("spawn failed".into());
    }

    match rx.recv_timeout(deadline) {
        Ok(outcome) => outcome,
        Err(_) => {
            tracing::warn!("uia worker timeout, abandoning thread");
            UiaOutcome::Failed("timeout".into())
        }
    }
}

fn capture_inner() -> UiaOutcome {
    // SAFETY: 每个 worker 线程独立初始化 COM；重复初始化返回 S_FALSE 属正常，
    // 结果（含 RPC_E_CHANGED_MODE）忽略，UIAutomation::new 内部还会再走一遍。
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }

    let automation = match UIAutomation::new() {
        Ok(a) => a,
        Err(e) => return UiaOutcome::Failed(format!("init: {e}")),
    };

    let mut element = match automation.get_focused_element() {
        Ok(e) => e,
        Err(e) => return UiaOutcome::Failed(format!("focused element: {e}")),
    };

    // 自下而上找支持 TextPattern 的元素（焦点常落在子控件上）。
    // 父节点通过 control view walker 取；取不到 walker 就只看焦点元素本身。
    let walker = automation.get_control_view_walker().ok();
    let mut pattern: Option<UITextPattern> = None;
    for _ in 0..MAX_ANCESTOR_DEPTH {
        if let Ok(p) = element.get_pattern::<UITextPattern>() {
            pattern = Some(p);
            break;
        }
        let parent = walker.as_ref().and_then(|w| w.get_parent(&element).ok());
        match parent {
            Some(parent) => element = parent,
            None => break,
        }
    }

    let Some(pattern) = pattern else {
        return UiaOutcome::Failed("no TextPattern".into());
    };

    let ranges = match pattern.get_selection() {
        Ok(r) => r,
        Err(e) => return UiaOutcome::Failed(format!("selection: {e}")),
    };
    if ranges.is_empty() {
        return UiaOutcome::NoSelection;
    }

    // 取第一个文本非空的 range（多选时通常只有一个有效）。
    let mut picked: Option<(String, UITextRange)> = None;
    for range in ranges {
        match range.get_text(MAX_RANGE_CHARS) {
            Ok(text) if !text.trim().is_empty() => {
                picked = Some((text, range));
                break;
            }
            Ok(_) => {}
            Err(e) => tracing::debug!("uia range get_text failed: {e}"),
        }
    }

    let Some((text, range)) = picked else {
        return UiaOutcome::NoSelection;
    };

    let rects = bounding_rects(&range);
    UiaOutcome::Captured(UiaCapture { text, rects })
}

/// 文本 range 的包围矩形（物理像素）。失败/为空 → 空 Vec（定位回退鼠标点）。
fn bounding_rects(range: &UITextRange) -> Vec<(i32, i32, i32, i32)> {
    let raw: IUIAutomationTextRange = range.clone().into();

    // SAFETY: raw 是有效文本 range；返回的 SAFEARRAY 所有权归调用方，
    // 读完必须 SafeArrayDestroy。
    let array = match unsafe { raw.GetBoundingRectangles() } {
        Ok(p) => p,
        Err(_) => return Vec::new(),
    };
    if array.is_null() {
        return Vec::new();
    }

    let mut out = Vec::new();
    // SAFETY: array 非空且归本函数所有。SAFEARRAY 为 1 维 f64 数组（每 4 个为
    // 一个 l/t/r/b），访问前按规范加锁、读完解锁并销毁。
    unsafe {
        if (*array).cDims == 1 {
            let count = (*array).rgsabound[0].cElements as usize;
            let mut data: *mut c_void = std::ptr::null_mut();
            if SafeArrayAccessData(array, &mut data).is_ok() && !data.is_null() {
                let values = std::slice::from_raw_parts(data as *const f64, count);
                for chunk in values.chunks_exact(4) {
                    // UIA 文档：每个矩形为 (left, top, width, height)
                    let (l, t, w, h) = (chunk[0], chunk[1], chunk[2], chunk[3]);
                    // 过滤宽度/高度为 0 的退化矩形。
                    if w > 0.0 && h > 0.0 {
                        out.push((
                            l.round() as i32,
                            t.round() as i32,
                            (l + w).round() as i32,
                            (t + h).round() as i32,
                        ));
                    }
                }
                let _ = SafeArrayUnaccessData(array);
            }
        }
        let _ = SafeArrayDestroy(array);
    }
    out
}
