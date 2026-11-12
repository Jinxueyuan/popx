use crate::config::{self, Config};
use crate::state::AppState;
use tauri::{AppHandle, Emitter, Manager};

#[tauri::command]
pub fn get_config(app: AppHandle) -> Config {
    (*app.state::<AppState>().config()).clone()
}

/// patch 为部分配置的 JSON 对象，深合并到当前配置；合并结果反序列化失败返回 Err（不落盘）
#[tauri::command]
pub fn set_config(app: AppHandle, patch: serde_json::Value) -> Result<Config, String> {
    let state = app.state::<AppState>();
    let current = state.config();
    let mut merged = serde_json::to_value(&*current).map_err(|e| e.to_string())?;
    config::deep_merge(&mut merged, &patch);
    let new_cfg: Config = serde_json::from_value(merged).map_err(|e| e.to_string())?;
    config::save(&state.config_path, &new_cfg).map_err(|e| e.to_string())?;
    *state.config.write() = std::sync::Arc::new(new_cfg.clone());
    let _ = app.emit("config://changed", &new_cfg);
    Ok(new_cfg)
}

#[tauri::command]
pub fn get_autostart(app: AppHandle) -> Result<bool, String> {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_autostart(app: AppHandle, enabled: bool) -> Result<(), String> {
    use tauri_plugin_autostart::ManagerExt;
    let m = app.autolaunch();
    let r = if enabled { m.enable() } else { m.disable() };
    r.map_err(|e| e.to_string())
}

/// 执行弹条动作（M3 硬编码三个）。
#[tauri::command]
pub fn run_action(app: AppHandle, id: String) -> Result<(), String> {
    crate::popup::hide(&app);
    let sel = app.state::<AppState>().last_selection.lock().clone();

    match id.as_str() {
        "builtin::copy" => {
            if let Some(s) = sel {
                if crate::clipboard::set_text(&s.text) {
                    tracing::info!("action copy: {} chars", s.text.chars().count());
                } else {
                    tracing::warn!("action copy: clipboard set failed");
                }
            }
            Ok(())
        }
        "builtin::search" => {
            if let Some(s) = sel {
                let url = format!(
                    "https://www.google.com/search?q={}",
                    url_encode(&s.text)
                );
                use tauri_plugin_opener::OpenerExt;
                app.opener()
                    .open_url(url, None::<&str>)
                    .map_err(|e| e.to_string())?;
            }
            Ok(())
        }
        "builtin::more" => {
            crate::settings_window::show(&app);
            Ok(())
        }
        _ => Err(format!("unknown action: {id}")),
    }
}

/// URL 查询参数编码：字母数字与 `-_.~` 直出，其余按 UTF-8 字节转 %XX。
fn url_encode(s: &str) -> String {
    let t = s.trim();
    let mut out = String::with_capacity(t.len() * 3);
    for b in t.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_encode_plain() {
        assert_eq!(url_encode("hello"), "hello");
    }

    #[test]
    fn url_encode_space() {
        assert_eq!(url_encode("a b"), "a%20b");
    }

    #[test]
    fn url_encode_cjk() {
        assert_eq!(url_encode("你好"), "%E4%BD%A0%E5%A5%BD");
    }
}
