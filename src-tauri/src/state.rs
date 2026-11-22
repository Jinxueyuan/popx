use crate::config::Config;
use parking_lot::{Mutex, RwLock};
use std::collections::VecDeque;
use std::path::PathBuf;

/// 一次成功的选区采集结果（物理像素矩形）。
/// 目前只写不读，M3 弹条定位 / M7 诊断面板会消费。
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct SelectionCapture {
    pub text: String,
    /// (left, top, right, bottom)，物理像素；为空时由调用方回退到鼠标点。
    pub rects: Vec<(i32, i32, i32, i32)>,
    /// "uia" | "clipboard"
    pub source: &'static str,
}

/// 触发记录（诊断面板用，M7 展示）。
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub struct TriggerRecord {
    /// "YYYY-MM-DD HH:MM:SS" 本地时间
    pub time: String,
    /// 前台进程名
    pub process: String,
    /// "captured(uia)" / "excluded(process)" / "no-selection" ...
    pub outcome: String,
}

pub struct AppState {
    pub config: RwLock<std::sync::Arc<Config>>,
    pub config_path: PathBuf,
    /// 预留：后续里程碑（欢迎引导）使用
    #[allow(dead_code)]
    pub first_run: bool,
    /// 最近一次成功采集
    pub last_selection: Mutex<Option<SelectionCapture>>,
    /// 最近触发过的前台应用（去重，上限 20）
    pub recent_apps: Mutex<VecDeque<String>>,
    /// 最近触发记录（上限 50）
    pub recent_triggers: Mutex<VecDeque<TriggerRecord>>,
    /// 弹条当前是否可见（detector 线程读取，用于外部点击/按键判定）
    pub popup_visible: std::sync::atomic::AtomicBool,
    /// 弹条物理像素矩形 (l, t, r, b)；popup_visible=false 时无意义
    pub popup_rect: Mutex<(i32, i32, i32, i32)>,
    /// 当前弹条展示的动作（M4b 键盘控制用）
    pub popup_actions: Mutex<Vec<crate::actions::ActionDef>>,
    /// 弹条键盘模式下的高亮序号（M4b；显示时重置 0）
    pub popup_highlight: std::sync::atomic::AtomicUsize,
    /// 已加载的扩展注册表（M5；安装/卸载后重扫）
    pub extensions: Mutex<crate::extensions::Registry>,
    /// 在途 AI 请求（M6b）；新请求会 abort 旧的
    pub ai_task: Mutex<Option<tauri::async_runtime::JoinHandle<()>>>,
    /// 最近一次 AI 请求参数（供重试）
    pub ai_last: Mutex<Option<(crate::ai::prompt::AiKind, String)>>,
    /// 最近一次 AI 结果（复制/替换原文用）
    pub ai_result: Mutex<Option<String>>,
    /// 最近一次弹条/面板的锚点（供 AI 面板定位）
    pub last_anchor: Mutex<(i32, i32)>,
}

impl AppState {
    pub fn config(&self) -> std::sync::Arc<Config> {
        self.config.read().clone()
    }
}
