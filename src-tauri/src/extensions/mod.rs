//! 扩展系统：manifest 校验、安装/卸载、运行时注册表。
//!
//! 扩展目录结构：`%APPDATA%/popx/extensions/<id>/manifest.json` + 资源文件。

pub mod install;
pub mod manifest;

pub use manifest::Manifest;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// 变更事件防抖窗口：最后一次事件后再等这么久才重扫。
const DEBOUNCE: Duration = Duration::from_millis(500);
/// 连续变更时的最大延迟，避免一直有人写入就永远不重扫。
const DEBOUNCE_MAX: Duration = Duration::from_millis(2000);

/// 一个成功加载的扩展。
pub struct LoadedExtension {
    pub manifest: Manifest,
    pub root: PathBuf,
}

/// 启动扫描结果。
#[derive(Default)]
pub struct Registry {
    pub extensions: Vec<LoadedExtension>,
    /// 加载失败的目录：(目录名, 原因)
    pub errors: Vec<(String, String)>,
}

/// 启动扫描 extensions 目录：每个子目录读 manifest。
pub fn scan() -> Registry {
    scan_dir(&crate::util::extensions_dir())
}

/// 扫描指定目录（安装/卸载后重扫与测试复用）。
pub fn scan_dir(dir: &Path) -> Registry {
    let mut reg = Registry::default();
    let Ok(read) = std::fs::read_dir(dir) else {
        return reg;
    };

    let mut entries: Vec<_> = read.filter_map(|e| e.ok()).collect();
    entries.sort_by_key(|e| e.file_name());

    for entry in entries {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        // 安装临时目录（.staging-*）等隐藏目录不参与扫描
        if name.starts_with('.') {
            continue;
        }
        if !path.join("manifest.json").is_file() {
            reg.errors.push((name, "manifest.json missing".into()));
            continue;
        }
        match manifest::load_and_validate(&path) {
            Ok(m) => reg.extensions.push(LoadedExtension {
                manifest: m,
                root: path,
            }),
            Err(err) => reg.errors.push((name, err)),
        }
    }

    reg
}

/// 扩展是否启用（config.actions.disabled_extensions）。
pub fn ext_enabled(cfg: &crate::config::Config, ext_id: &str) -> bool {
    !cfg.actions
        .disabled_extensions
        .iter()
        .any(|d| d == ext_id)
}

/// 扩展动作的全限定 id：`{ext_id}::{action_id}`。
pub fn qualified_id(ext_id: &str, action_id: &str) -> String {
    format!("{ext_id}::{action_id}")
}

/// 监听扩展目录变化（防抖 500ms），重扫并通知设置页刷新。
///
/// 目录不存在时先创建；watcher 在线程内保活，进程退出即结束。
pub fn watch(app: tauri::AppHandle) {
    std::thread::spawn(move || {
        use notify::{RecursiveMode, Watcher};
        use tauri::{Emitter, Manager};

        let dir = crate::util::extensions_dir();
        if let Err(e) = std::fs::create_dir_all(&dir) {
            tracing::warn!("extensions watch: create_dir_all failed: {e}");
            return;
        }

        let (tx, rx) = std::sync::mpsc::channel();
        let mut watcher = match notify::recommended_watcher(move |res| {
            // 发送失败说明接收端已退出（进程收尾），忽略即可
            let _ = tx.send(res);
        }) {
            Ok(w) => w,
            Err(e) => {
                tracing::warn!("extensions watch: watcher init failed: {e}");
                return;
            }
        };
        if let Err(e) = watcher.watch(&dir, RecursiveMode::Recursive) {
            tracing::warn!("extensions watch: watch {} failed: {e}", dir.display());
            return;
        }
        tracing::info!("extensions watch: watching {}", dir.display());

        loop {
            // 第一条事件阻塞等待；通道断开（进程退出）即结束线程
            if rx.recv().is_err() {
                return;
            }
            let started = Instant::now();
            let mut deadline = started + DEBOUNCE;
            loop {
                let now = Instant::now();
                if now >= deadline {
                    break;
                }
                match rx.recv_timeout(deadline - now) {
                    Ok(_) => {
                        // 后续事件刷新防抖窗口，但总等待不超过 DEBOUNCE_MAX
                        let next = Instant::now() + DEBOUNCE;
                        deadline = next.min(started + DEBOUNCE_MAX);
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => break,
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }

            let registry = scan();
            tracing::info!(
                "extensions watch: rescan {} loaded, {} errors",
                registry.extensions.len(),
                registry.errors.len()
            );
            *app.state::<crate::state::AppState>().extensions.lock() = registry;
            let _ = app.emit_to("settings", "extensions://changed", ());
        }
    });
}
