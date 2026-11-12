//! 扩展系统：manifest 校验、安装/卸载、运行时注册表。
//!
//! 扩展目录结构：`%APPDATA%/popx/extensions/<id>/manifest.json` + 资源文件。

pub mod install;
pub mod manifest;

pub use manifest::Manifest;

use std::path::{Path, PathBuf};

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
