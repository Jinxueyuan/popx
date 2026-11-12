//! 扩展 manifest 结构定义与校验。
//!
//! 校验覆盖：版本、id 命名、动作唯一性、动作类型约束、输出类型、
//! icon/command 的相对路径安全（不得逃出扩展根目录）。

use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};

/// 支持的 manifest 版本。
const POPX_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub popx_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub actions: Vec<ManifestAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestAction {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub icon: Option<String>,
    /// "url" | "command" | "insertion"
    pub r#type: String,
    #[serde(default)]
    pub template: Option<String>,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub stdin: bool,
    /// "none" | "clipboard" | "paste" | "notification"（缺省按类型补）
    #[serde(default)]
    pub output: String,
    #[serde(default)]
    pub hotkey: Option<char>,
}

/// 从扩展根目录读 manifest.json 并校验（含 icon/command 路径安全性）。
pub fn load_and_validate(ext_root: &Path) -> Result<Manifest, String> {
    let path = ext_root.join("manifest.json");
    let text = std::fs::read_to_string(&path)
        .map_err(|e| format!("read manifest.json failed: {e}"))?;
    let mut manifest: Manifest =
        serde_json::from_str(&text).map_err(|e| format!("invalid manifest.json: {e}"))?;
    validate(&mut manifest, ext_root)?;
    Ok(manifest)
}

/// 校验并就地规范化（insertion 强制 output=paste、缺省 output 补 none）。
pub(crate) fn validate(m: &mut Manifest, root: &Path) -> Result<(), String> {
    if m.popx_version != POPX_VERSION {
        return Err(format!(
            "unsupported popx_version {} (expected {POPX_VERSION})",
            m.popx_version
        ));
    }
    if !valid_extension_id(&m.id) {
        return Err(format!("invalid extension id: {}", m.id));
    }
    if m.name.trim().is_empty() {
        return Err("name must not be empty".into());
    }

    let mut seen: Vec<&str> = Vec::with_capacity(m.actions.len());
    for action in &mut m.actions {
        if !valid_action_id(&action.id) {
            return Err(format!("invalid action id: {}", action.id));
        }
        if seen.contains(&action.id.as_str()) {
            return Err(format!("duplicate action id: {}", action.id));
        }
        seen.push(&action.id);

        // 类型分支：insertion 等价 command + output=paste。
        match action.r#type.as_str() {
            "url" => {
                let template = action
                    .template
                    .as_deref()
                    .ok_or_else(|| format!("action {}: template required for url", action.id))?;
                if !template.contains("{selection}") {
                    return Err(format!(
                        "action {}: template must contain {{selection}}",
                        action.id
                    ));
                }
            }
            "command" | "insertion" => {
                let command = action.command.as_deref().ok_or_else(|| {
                    format!("action {}: command required for {}", action.id, action.r#type)
                })?;
                if command.trim().is_empty() {
                    return Err(format!("action {}: command must not be empty", action.id));
                }
            }
            other => return Err(format!("action {}: unknown type {other}", action.id)),
        }

        if action.r#type == "insertion" {
            action.output = "paste".into();
        } else if action.output.is_empty() {
            action.output = "none".into();
        }
        if !matches!(
            action.output.as_str(),
            "none" | "clipboard" | "paste" | "notification"
        ) {
            return Err(format!(
                "action {}: unknown output {}",
                action.id, action.output
            ));
        }

        if let Some(icon) = action.icon.as_deref() {
            if join_within_root(root, icon).is_none() {
                return Err(format!(
                    "action {}: icon path escapes extension root: {icon}",
                    action.id
                ));
            }
        }

        if let Some(command) = action.command.as_deref() {
            if has_path_separator(command) {
                let Some(p) = join_within_root(root, command) else {
                    return Err(format!(
                        "action {}: command path escapes extension root: {command}",
                        action.id
                    ));
                };
                if !std::fs::exists(&p).unwrap_or(false) {
                    return Err(format!(
                        "action {}: command file not found: {command}",
                        action.id
                    ));
                }
            }
        }

        if let Some(c) = action.hotkey {
            if !c.is_ascii_lowercase() {
                return Err(format!(
                    "action {}: hotkey must be a lowercase letter a-z",
                    action.id
                ));
            }
        }
    }

    Ok(())
}

/// 扩展 id：首字符小写字母/数字，总长 3-64，字符集 [a-z0-9.-]。
fn valid_extension_id(s: &str) -> bool {
    let len = s.chars().count();
    if !(3..=64).contains(&len) {
        return false;
    }
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit() => {}
        _ => return false,
    }
    s.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '-')
}

/// 动作 id：首字符小写字母/数字，总长 1-32，字符集 [a-z0-9_-]。
fn valid_action_id(s: &str) -> bool {
    let len = s.chars().count();
    if !(1..=32).contains(&len) {
        return false;
    }
    let mut chars = s.chars();
    match chars.next() {
        Some(c) if c.is_ascii_lowercase() || c.is_ascii_digit() => {}
        _ => return false,
    }
    s.chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

fn has_path_separator(s: &str) -> bool {
    s.contains('/') || s.contains('\\')
}

/// 相对路径安全校验：非绝对、无盘符、无 `..`/根/前缀段。
fn is_safe_rel_path(p: &str) -> bool {
    if p.trim().is_empty() {
        return false;
    }
    let path = Path::new(p);
    if path.is_absolute() || p.starts_with('/') || p.starts_with('\\') {
        return false;
    }
    let bytes = p.as_bytes();
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return false;
    }
    !path.components().any(|c| {
        matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    })
}

/// 把扩展内相对路径拼到 root 下；逃出 root 时返回 None。
fn join_within_root(root: &Path, rel: &str) -> Option<PathBuf> {
    if !is_safe_rel_path(rel) {
        return None;
    }
    Some(root.join(rel))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "popx-ext-{tag}-{}-{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// 造一个最小合法扩展目录（manifest + assets/icon.svg），返回根目录。
    fn sample_dir(tag: &str, manifest: &str) -> PathBuf {
        let dir = temp_dir(tag);
        std::fs::write(dir.join("manifest.json"), manifest).unwrap();
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("assets/icon.svg"), "<svg/>").unwrap();
        dir
    }

    const VALID: &str = r#"{
        "popx_version": 1,
        "id": "com.popx.sample",
        "name": "Sample",
        "version": "1.0.0",
        "author": "popx",
        "description": "demo",
        "actions": [
            { "id": "ddg", "title": "Search", "icon": "assets/icon.svg", "type": "url",
              "template": "https://duckduckgo.com/?q={selection}", "hotkey": "d" },
            { "id": "reverse", "title": "Reverse", "type": "insertion",
              "command": "powershell.exe", "args": ["-NoProfile"], "stdin": true,
              "output": "paste" }
        ]
    }"#;

    #[test]
    fn valid_manifest_passes() {
        let dir = sample_dir("valid", VALID);
        let m = load_and_validate(&dir).expect("valid manifest should pass");
        assert_eq!(m.id, "com.popx.sample");
        assert_eq!(m.actions.len(), 2);
        assert_eq!(m.actions[0].icon.as_deref(), Some("assets/icon.svg"));
        assert_eq!(m.actions[1].output, "paste");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_id_rejected() {
        for bad in ["Ab", "a", "a b", "-abc", ".abc"] {
            let manifest = format!(
                r#"{{"popx_version":1,"id":"{bad}","name":"n","version":"1","author":"a","actions":[]}}"#
            );
            let dir = temp_dir("bad-id");
            std::fs::write(dir.join("manifest.json"), manifest).unwrap();
            assert!(
                load_and_validate(&dir).is_err(),
                "id {bad:?} should be rejected"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn duplicate_action_id_rejected() {
        let manifest = r#"{
            "popx_version": 1, "id": "com.popx.dup", "name": "n", "version": "1", "author": "a",
            "actions": [
                { "id": "same", "title": "A", "type": "url", "template": "https://x/?q={selection}" },
                { "id": "same", "title": "B", "type": "url", "template": "https://y/?q={selection}" }
            ]
        }"#;
        let dir = temp_dir("dup");
        std::fs::write(dir.join("manifest.json"), manifest).unwrap();
        let err = load_and_validate(&dir).unwrap_err();
        assert!(err.contains("duplicate"), "unexpected error: {err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn url_without_template_rejected() {
        let missing = r#"{
            "popx_version": 1, "id": "com.popx.url", "name": "n", "version": "1", "author": "a",
            "actions": [ { "id": "no_tpl", "title": "A", "type": "url" } ]
        }"#;
        let dir = temp_dir("url-missing");
        std::fs::write(dir.join("manifest.json"), missing).unwrap();
        assert!(load_and_validate(&dir).is_err());
        let _ = std::fs::remove_dir_all(&dir);

        let no_placeholder = r#"{
            "popx_version": 1, "id": "com.popx.url", "name": "n", "version": "1", "author": "a",
            "actions": [ { "id": "no_ph", "title": "A", "type": "url", "template": "https://x/" } ]
        }"#;
        let dir = temp_dir("url-noph");
        std::fs::write(dir.join("manifest.json"), no_placeholder).unwrap();
        let err = load_and_validate(&dir).unwrap_err();
        assert!(err.contains("{selection}"), "unexpected error: {err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn icon_path_escape_rejected() {
        for icon in ["../../evil.svg", "C:/x.svg", "/etc/passwd"] {
            let manifest = format!(
                r#"{{"popx_version":1,"id":"com.popx.icon","name":"n","version":"1","author":"a",
                "actions":[{{"id":"a","title":"A","type":"url","icon":"{icon}","template":"https://x/?q={{selection}}"}}]}}"#
            );
            let dir = temp_dir("icon-escape");
            std::fs::write(dir.join("manifest.json"), manifest).unwrap();
            assert!(
                load_and_validate(&dir).is_err(),
                "icon {icon:?} should be rejected"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn command_path_escape_rejected() {
        let manifest = r#"{
            "popx_version": 1, "id": "com.popx.cmd", "name": "n", "version": "1", "author": "a",
            "actions": [ { "id": "bad", "title": "A", "type": "command", "command": "../evil.cmd" } ]
        }"#;
        let dir = temp_dir("cmd-escape");
        std::fs::write(dir.join("manifest.json"), manifest).unwrap();
        let err = load_and_validate(&dir).unwrap_err();
        assert!(err.contains("escapes"), "unexpected error: {err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn insertion_forces_paste_output() {
        let manifest = r#"{
            "popx_version": 1, "id": "com.popx.ins", "name": "n", "version": "1", "author": "a",
            "actions": [ { "id": "rev", "title": "A", "type": "insertion",
                           "command": "powershell.exe", "output": "clipboard" } ]
        }"#;
        let dir = temp_dir("insertion");
        std::fs::write(dir.join("manifest.json"), manifest).unwrap();
        let m = load_and_validate(&dir).unwrap();
        assert_eq!(m.actions[0].output, "paste");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bundled_sample_extension_valid() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../examples/sample-extension");
        let m = load_and_validate(&root).expect("sample extension should validate");
        assert_eq!(m.id, "com.popx.sample");
        assert_eq!(m.actions.len(), 2);
    }
}
