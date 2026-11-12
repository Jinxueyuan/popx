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

/// 执行弹条动作（id 来自当前弹条的动作列表）。
#[tauri::command]
pub fn run_action(app: AppHandle, id: String) -> Result<(), String> {
    crate::popup::hide(&app);
    let action = app
        .state::<AppState>()
        .popup_actions
        .lock()
        .iter()
        .find(|a| a.id == id.as_str())
        .cloned()
        .ok_or_else(|| format!("unknown action: {id}"))?;

    run_action_by_def(&app, &action);
    Ok(())
}

/// 按动作定义执行（键盘热键/高亮回车与前端点击共用）。弹条由调用方负责隐藏。
pub fn run_action_by_def(app: &AppHandle, action: &crate::actions::ActionDef) {
    let sel = app.state::<AppState>().last_selection.lock().clone();
    let app = app.clone();
    let action = action.clone();

    // insertion 的 sleep 序列不能阻塞主线程
    std::thread::spawn(move || {
        if let Err(e) = crate::actions::execute(&app, &action, sel.as_ref()) {
            tracing::warn!("action {} failed: {e}", action.id);
        }
    });
}
