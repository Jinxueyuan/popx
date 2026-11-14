use crate::config::{self, Config};
use crate::state::AppState;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager};

/// 保存配置并同步 state + 通知前端。
fn save_config_state(app: &AppHandle, new_cfg: Config) -> Result<(), String> {
    let state = app.state::<AppState>();
    config::save(&state.config_path, &new_cfg).map_err(|e| e.to_string())?;
    *state.config.write() = Arc::new(new_cfg.clone());
    let _ = app.emit("config://changed", &new_cfg);
    Ok(())
}

/// 重新扫描扩展目录并写回 state。
fn rescan_store(app: &AppHandle) {
    let registry = crate::extensions::scan();
    *app.state::<AppState>().extensions.lock() = registry;
}

#[tauri::command]
pub fn get_config(app: AppHandle) -> Config {
    (*app.state::<AppState>().config()).clone()
}

/// patch 为部分配置的 JSON 对象，深合并到当前配置；合并结果反序列化失败返回 Err（不落盘）
#[tauri::command]
pub fn set_config(app: AppHandle, patch: serde_json::Value) -> Result<Config, String> {
    // 只有 patch 触及的字段才触发副作用，避免每次保存都重配热键/托盘
    let touches_hotkey = patch.pointer("/hotkey/summon").is_some();
    let touches_tray = patch.pointer("/appearance/show_tray_icon").is_some();

    let state = app.state::<AppState>();
    let current = state.config();
    let mut merged = serde_json::to_value(&*current).map_err(|e| e.to_string())?;
    config::deep_merge(&mut merged, &patch);
    let new_cfg: Config = serde_json::from_value(merged).map_err(|e| e.to_string())?;
    drop(state);

    // 热键格式非法时不落盘，把错误文本交回前端显示
    if touches_hotkey && !crate::hotkey::is_valid(&new_cfg.hotkey.summon) {
        return Err(format!(
            "热键格式无效：{}（示例：Ctrl+Shift+P，留空表示禁用）",
            new_cfg.hotkey.summon
        ));
    }

    save_config_state(&app, new_cfg.clone())?;

    if touches_hotkey {
        crate::hotkey::reconfigure(&app);
    }
    if touches_tray {
        crate::tray::set_visible(&app, new_cfg.appearance.show_tray_icon);
    }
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

#[derive(serde::Serialize)]
pub struct ExtInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub enabled: bool,
    pub action_count: usize,
}

#[derive(serde::Serialize)]
pub struct ExtensionsPayload {
    pub extensions: Vec<ExtInfo>,
    pub errors: Vec<(String, String)>,
}

#[tauri::command]
pub fn get_extensions(app: AppHandle) -> ExtensionsPayload {
    let state = app.state::<AppState>();
    let cfg = state.config();
    let registry = state.extensions.lock();
    ExtensionsPayload {
        extensions: registry
            .extensions
            .iter()
            .map(|e| ExtInfo {
                id: e.manifest.id.clone(),
                name: e.manifest.name.clone(),
                version: e.manifest.version.clone(),
                author: e.manifest.author.clone(),
                enabled: crate::extensions::ext_enabled(&cfg, &e.manifest.id),
                action_count: e.manifest.actions.len(),
            })
            .collect(),
        errors: registry.errors.clone(),
    }
}

#[tauri::command]
pub fn install_extension(app: AppHandle, path: String) -> Result<ExtInfo, String> {
    let cfg = app.state::<AppState>().config();
    let manifest = crate::extensions::install::install(
        std::path::Path::new(&path),
        &cfg,
    )?;
    rescan_store(&app);
    let _ = app.emit("extensions://changed", ());

    let state = app.state::<AppState>();
    let registry = state.extensions.lock();
    registry
        .extensions
        .iter()
        .find(|e| e.manifest.id == manifest.id)
        .map(|e| ExtInfo {
            id: e.manifest.id.clone(),
            name: e.manifest.name.clone(),
            version: e.manifest.version.clone(),
            author: e.manifest.author.clone(),
            enabled: crate::extensions::ext_enabled(&cfg, &e.manifest.id),
            action_count: e.manifest.actions.len(),
        })
        .ok_or_else(|| "extension installed but not found after rescan".to_string())
}

#[tauri::command]
pub fn uninstall_extension(app: AppHandle, id: String) -> Result<(), String> {
    crate::extensions::install::uninstall(&id)?;
    rescan_store(&app);

    let mut cfg = (*app.state::<AppState>().config()).clone();
    crate::extensions::install::clean_config_references(&id, &mut cfg);
    save_config_state(&app, cfg)?;
    let _ = app.emit("extensions://changed", ());
    Ok(())
}

#[tauri::command]
pub fn set_extension_enabled(app: AppHandle, id: String, enabled: bool) -> Result<(), String> {
    let mut cfg = (*app.state::<AppState>().config()).clone();
    if enabled {
        cfg.actions.disabled_extensions.retain(|d| d != &id);
    } else if !cfg.actions.disabled_extensions.iter().any(|d| d == &id) {
        cfg.actions.disabled_extensions.push(id.clone());
    }
    save_config_state(&app, cfg)
}

/// provider 可写负载（key 只写不读；id 空则新建）
#[derive(serde::Deserialize)]
pub struct ProviderInput {
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub api_key: Option<String>,
    #[serde(default)]
    pub models: Vec<String>,
}

/// name → id slug：小写，非字母数字转 '-'，连续分隔符合并、去首尾。
fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in name.chars().flat_map(|c| c.to_lowercase()) {
        if ch.is_alphanumeric() {
            out.push(ch);
            last_dash = false;
        } else if !out.is_empty() && !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    let id = out.trim_matches('-');
    if id.is_empty() {
        "provider".to_string()
    } else {
        id.to_string()
    }
}

#[tauri::command]
pub fn save_ai_provider(
    app: AppHandle,
    provider: ProviderInput,
) -> Result<serde_json::Value, String> {
    let mut cfg = (*app.state::<AppState>().config()).clone();

    let name = provider.name.trim().to_string();
    let base_url = provider.base_url.trim().to_string();
    let mut models: Vec<String> = Vec::new();
    for m in provider.models {
        let m = m.trim().to_string();
        if !m.is_empty() && !models.contains(&m) {
            models.push(m);
        }
    }

    let id = if provider.id.trim().is_empty() {
        let base = slugify(&name);
        let mut candidate = base.clone();
        let mut n = 2;
        while cfg.ai.providers.iter().any(|p| p.id == candidate) {
            candidate = format!("{base}-{n}");
            n += 1;
        }
        candidate
    } else {
        provider.id.trim().to_string()
    };

    // key: Some 非空 → 写入；Some 空 → 删除；None → 不动
    match provider.api_key {
        Some(k) if !k.trim().is_empty() => {
            crate::ai::save_api_key(&id, k.trim())?;
        }
        Some(_) => {
            crate::ai::delete_api_key(&id);
        }
        None => {}
    }

    let out = config::AiProvider {
        id: id.clone(),
        name,
        base_url,
        models,
    };
    match cfg.ai.providers.iter_mut().find(|p| p.id == id) {
        Some(p) => *p = out.clone(),
        None => cfg.ai.providers.push(out.clone()),
    }
    save_config_state(&app, cfg)?;

    serde_json::to_value(&out).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_ai_provider(app: AppHandle, id: String) -> Result<(), String> {
    let mut cfg = (*app.state::<AppState>().config()).clone();
    cfg.ai.providers.retain(|p| p.id != id);
    crate::ai::delete_api_key(&id);

    // 引用该 provider 的动作清空绑定（enabled 保持）
    for action in [
        &mut cfg.ai.actions.translate,
        &mut cfg.ai.actions.polish,
        &mut cfg.ai.actions.explain,
        &mut cfg.ai.actions.summarize,
    ] {
        if action.provider_id == id {
            action.provider_id.clear();
            action.model.clear();
        }
    }
    save_config_state(&app, cfg)
}

#[tauri::command]
pub async fn test_ai_provider(
    app: AppHandle,
    provider_id: String,
    model: String,
) -> Result<String, String> {
    let cfg = (*app.state::<AppState>().config()).clone();
    let provider = cfg
        .ai
        .providers
        .iter()
        .find(|p| p.id == provider_id)
        .ok_or_else(|| format!("provider 不存在：{provider_id}"))?;
    let key = crate::ai::read_api_key(&provider.id).unwrap_or_default();
    crate::ai::api::chat(
        &provider.base_url,
        &key,
        model.trim(),
        "You are a test.",
        "Reply with the single word: ok",
        0.1,
    )
    .await
}

#[tauri::command]
pub fn get_ai_providers(app: AppHandle) -> Vec<serde_json::Value> {
    let cfg = (*app.state::<AppState>().config()).clone();
    cfg.ai
        .providers
        .iter()
        .filter_map(|p| serde_json::to_value(p).ok())
        .collect()
}

/// 取最近一次 AI 结果文本。
fn ai_result_text(app: &AppHandle) -> Result<String, String> {
    app.state::<AppState>()
        .ai_result
        .lock()
        .clone()
        .ok_or_else(|| "no result".to_string())
}

#[tauri::command]
pub fn ai_copy_result(app: AppHandle) -> Result<(), String> {
    let text = ai_result_text(&app)?;
    if crate::clipboard::set_text(&text) {
        Ok(())
    } else {
        Err("clipboard set failed".into())
    }
}

/// 把结果粘贴回去替换原选区（含 sleep，放到独立线程，避免阻塞主线程）。
#[tauri::command]
pub fn ai_replace_selection(app: AppHandle) -> Result<(), String> {
    let text = ai_result_text(&app)?;
    std::thread::spawn(move || {
        if let Err(e) = crate::actions::replace_selection(&app, &text) {
            tracing::warn!("ai replace selection failed: {e}");
        }
    });
    Ok(())
}

#[tauri::command]
pub fn ai_retry(app: AppHandle) -> Result<(), String> {
    let (kind, text) = app
        .state::<AppState>()
        .ai_last
        .lock()
        .clone()
        .ok_or_else(|| "nothing to retry".to_string())?;
    crate::ai_panel::launch(&app, kind, text)
}

#[tauri::command]
pub fn hide_ai_panel(app: AppHandle) -> Result<(), String> {
    crate::ai_panel::hide(&app);
    Ok(())
}
