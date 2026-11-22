use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub schema_version: u32,
    pub enabled: bool,
    pub language: String, // "" = 跟随系统
    pub trigger: TriggerConfig,
    pub clipboard: ClipboardConfig,
    pub appearance: AppearanceConfig,
    pub hotkey: HotkeyConfig,
    pub excluded_apps: Vec<String>,
    pub actions: ActionsConfig,
    pub ai: AiConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TriggerConfig {
    pub drag: bool,
    pub double_click: bool,
    pub triple_click: bool,
    pub shift_click: bool,
    pub long_press: bool,
    pub popup_delay_ms: u32,
    pub modifier_suppress: String, // "none" | "ctrl" | "alt"
    pub disappear_on_mouse_leave: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ClipboardConfig {
    pub fallback: String, // "auto" | "always" | "never"
    pub restore_after_paste: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppearanceConfig {
    pub theme: String,          // "auto" | "light" | "dark"
    pub popup_layout: String,   // "horizontal" | "vertical" | "collapsing"
    pub icon_size: String,      // "s" | "m" | "l"
    pub popup_position: String, // "prefer_above" | "prefer_below"
    pub animation: bool,
    pub sound: bool,
    pub show_tray_icon: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct HotkeyConfig {
    pub summon: String, // 默认 "Ctrl+Shift+P"
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ActionsConfig {
    pub disabled: Vec<String>,
    pub order: Vec<String>, // 空 = 默认顺序
    /// 被停用的扩展 id（默认空）
    #[serde(default)]
    pub disabled_extensions: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AiConfig {
    pub providers: Vec<AiProvider>,
    pub actions: AiActions,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AiProvider {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub models: Vec<String>, // 注意：API key 不存这里（存 Windows 凭据管理器，M6 实现）
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AiActions {
    pub translate: AiActionConfig,
    pub polish: AiActionConfig,
    pub explain: AiActionConfig,
    pub summarize: AiActionConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AiActionConfig {
    pub enabled: bool,
    pub provider_id: String, // 空 = 未配置
    pub model: String,
    pub prompt_override: String, // 空 = 用内置默认 prompt
    pub target_lang: String,     // 仅 translate 用，"auto"
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: 2,
            enabled: true,
            language: String::new(),
            trigger: TriggerConfig::default(),
            clipboard: ClipboardConfig::default(),
            appearance: AppearanceConfig::default(),
            hotkey: HotkeyConfig::default(),
            excluded_apps: vec![
                "keepass.exe".into(),
                "keepassxc.exe".into(),
                "1password.exe".into(),
                "bitwarden.exe".into(),
            ],
            actions: ActionsConfig::default(),
            ai: AiConfig::default(),
        }
    }
}

impl Default for TriggerConfig {
    fn default() -> Self {
        Self {
            drag: true,
            double_click: true,
            triple_click: true,
            shift_click: false,
            long_press: true,
            popup_delay_ms: 0,
            modifier_suppress: "ctrl".into(),
            disappear_on_mouse_leave: true,
        }
    }
}

impl Default for ClipboardConfig {
    fn default() -> Self {
        Self {
            fallback: "auto".into(),
            restore_after_paste: true,
        }
    }
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            theme: "auto".into(),
            popup_layout: "horizontal".into(),
            icon_size: "m".into(),
            popup_position: "prefer_above".into(),
            animation: true,
            sound: false,
            show_tray_icon: true,
        }
    }
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            summon: "Ctrl+Shift+P".into(),
        }
    }
}

impl Default for ActionsConfig {
    fn default() -> Self {
        Self {
            // 大小写转换默认关闭，用户可在设置里启用
            disabled: vec![
                "builtin::upper".into(),
                "builtin::lower".into(),
                "builtin::title".into(),
            ],
            order: Vec::new(),
            disabled_extensions: Vec::new(),
        }
    }
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            providers: Vec::new(),
            actions: AiActions::default(),
        }
    }
}

impl Default for AiProvider {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            base_url: String::new(),
            models: Vec::new(),
        }
    }
}

impl Default for AiActions {
    fn default() -> Self {
        Self {
            translate: AiActionConfig::default(),
            polish: AiActionConfig::default(),
            explain: AiActionConfig::default(),
            summarize: AiActionConfig::default(),
        }
    }
}

impl Default for AiActionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            provider_id: String::new(),
            model: String::new(),
            prompt_override: String::new(),
            target_lang: "auto".into(),
        }
    }
}

/// 读取配置。文件不存在 → 返回 (default, true /*first_run*/)。
/// 文件损坏（JSON 解析失败或反序列化失败）→ 把坏文件改名为 config.bad.json，返回 (default, false)。
pub fn load(path: &Path) -> (Config, bool) {
    match std::fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<Config>(&text) {
            Ok(mut cfg) => {
                if migrate(&mut cfg) {
                    // 迁移结果落盘，避免每次启动重复迁移
                    let _ = save(path, &cfg);
                }
                (cfg, false)
            }
            Err(_) => {
                let mut bad = path.to_path_buf();
                bad.set_file_name("config.bad.json");
                let _ = std::fs::rename(path, &bad);
                (Config::default(), false)
            }
        },
        Err(_) => (Config::default(), true),
    }
}

/// schema 1 → 2：大小写转换动作默认禁用。返回是否发生了迁移。
fn migrate(cfg: &mut Config) -> bool {
    if cfg.schema_version >= 2 {
        return false;
    }
    for id in ["builtin::upper", "builtin::lower", "builtin::title"] {
        if !cfg.actions.disabled.iter().any(|d| d == id) {
            cfg.actions.disabled.push(id.to_string());
        }
    }
    cfg.schema_version = 2;
    true
}

/// 保存：先写 `<path>.tmp`，再 fs::rename 原子替换。
pub fn save(path: &Path, cfg: &Config) -> std::io::Result<()> {
    let json = serde_json::to_string_pretty(cfg).map_err(std::io::Error::other)?;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = std::path::PathBuf::from(tmp);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)
}

/// serde_json::Value 深合并（对象递归合并，数组和标量整体替换），原地修改 base。
pub fn deep_merge(base: &mut serde_json::Value, patch: &serde_json::Value) {
    match (base, patch) {
        (serde_json::Value::Object(base_map), serde_json::Value::Object(patch_map)) => {
            for (k, v) in patch_map {
                match base_map.get_mut(k) {
                    Some(slot) => deep_merge(slot, v),
                    None => {
                        base_map.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (base_slot, patch_val) => {
            *base_slot = patch_val.clone();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("popx-test-{tag}-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn default_roundtrip() {
        let cfg = Config::default();
        let json = serde_json::to_string(&cfg).unwrap();
        let back: Config = serde_json::from_str(&json).unwrap();
        assert_eq!(cfg, back);
    }

    #[test]
    fn deep_merge_nested() {
        let mut base = serde_json::json!({"a": {"x": 1, "y": 2}, "b": [1, 2], "c": "old"});
        let patch = serde_json::json!({"a": {"y": 9, "z": 3}, "b": [3], "d": "new"});
        deep_merge(&mut base, &patch);
        assert_eq!(
            base,
            serde_json::json!({"a": {"x": 1, "y": 9, "z": 3}, "b": [3], "c": "old", "d": "new"})
        );
    }

    #[test]
    fn load_missing_returns_default() {
        let dir = temp_dir("missing");
        let path = dir.join("config.json");
        let (cfg, first_run) = load(&path);
        assert_eq!(cfg, Config::default());
        assert!(first_run);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_migrates_schema1() {
        let dir = temp_dir("migrate");
        let path = dir.join("config.json");
        let mut v = serde_json::to_value(Config::default()).unwrap();
        v["schema_version"] = serde_json::json!(1);
        v["actions"]["disabled"] = serde_json::json!([]);
        std::fs::write(&path, v.to_string()).unwrap();

        let (cfg, first_run) = load(&path);
        assert!(!first_run);
        assert_eq!(cfg.schema_version, 2);
        assert!(cfg.actions.disabled.iter().any(|d| d == "builtin::upper"));

        // 迁移结果已落盘
        let back: Config =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(back.schema_version, 2);
        assert!(back.actions.disabled.iter().any(|d| d == "builtin::lower"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_corrupt_backs_up() {
        let dir = temp_dir("corrupt");
        let path = dir.join("config.json");
        std::fs::write(&path, "{ not valid json at all ").unwrap();
        let (cfg, first_run) = load(&path);
        assert_eq!(cfg, Config::default());
        assert!(!first_run);
        assert!(dir.join("config.bad.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
