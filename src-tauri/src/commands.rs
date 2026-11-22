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

/* ------------------------------------------------------------------ M7b 设置页 */

/// 设置页动作列表的一行（展示全集，不做上下文过滤）。
#[derive(serde::Serialize)]
pub struct ActionInfo {
    pub id: String,
    pub title: String,
    pub icon: String,
    /// "builtin" | "ai" | "extension"
    pub group: String,
    pub hotkey: Option<char>,
    pub enabled: bool,
}

#[tauri::command]
pub fn get_action_list(app: AppHandle) -> Vec<ActionInfo> {
    let state = app.state::<AppState>();
    let cfg = state.config();
    let registry = state.extensions.lock();

    let disabled = |id: &str| cfg.actions.disabled.iter().any(|d| d == id);
    let mut items: Vec<ActionInfo> = Vec::new();

    for a in crate::actions::default_actions() {
        let more = a.id == "builtin::more";
        items.push(ActionInfo {
            enabled: more || !disabled(&a.id),
            id: a.id,
            title: a.title,
            icon: a.icon,
            group: "builtin".into(),
            hotkey: if more { None } else { a.hotkey },
        });
    }

    // AI 动作恒列出四个（未启用的也要能从这里开），enabled 取配置开关。
    let acts = &cfg.ai.actions;
    for (kind, action_cfg, icon, hotkey) in [
        (
            crate::ai::prompt::AiKind::Translate,
            &acts.translate,
            "ai-translate",
            'y',
        ),
        (
            crate::ai::prompt::AiKind::Polish,
            &acts.polish,
            "ai-polish",
            'p',
        ),
        (
            crate::ai::prompt::AiKind::Explain,
            &acts.explain,
            "ai-explain",
            'e',
        ),
        (
            crate::ai::prompt::AiKind::Summarize,
            &acts.summarize,
            "ai-summarize",
            'z',
        ),
    ] {
        let id = format!("ai::{}", kind.key());
        items.push(ActionInfo {
            enabled: action_cfg.enabled && !disabled(&id),
            id,
            title: kind.label().to_string(),
            icon: icon.to_string(),
            group: "ai".into(),
            hotkey: Some(hotkey),
        });
    }

    for a in crate::actions::extension_actions_all(&cfg, &registry) {
        items.push(ActionInfo {
            enabled: !disabled(&a.id),
            id: a.id,
            title: a.title,
            icon: a.icon,
            group: "extension".into(),
            hotkey: a.hotkey,
        });
    }
    drop(registry);

    // 与 effective_actions 相同的重排规则：order 中的 id 先按 order 排，其余保持默认序。
    if !cfg.actions.order.is_empty() {
        let mut ordered: Vec<ActionInfo> = Vec::with_capacity(items.len());
        for id in &cfg.actions.order {
            if let Some(pos) = items.iter().position(|a| a.id == *id) {
                ordered.push(items.remove(pos));
            }
        }
        ordered.extend(items);
        items = ordered;
    }
    // more 永远最后
    items.sort_by_key(|a| u8::from(a.id == "builtin::more"));
    items
}

#[tauri::command]
pub fn get_recent_apps(app: AppHandle) -> Vec<String> {
    let state = app.state::<AppState>();
    let apps = state.recent_apps.lock();
    apps.iter().rev().cloned().collect()
}

#[tauri::command]
pub fn get_diagnostics(app: AppHandle) -> serde_json::Value {
    use crate::selection::exclude::{self, ExcludeReason, Outcome};

    let (status, fg) = match exclude::check(&app) {
        Outcome::Allow(info) => ("allow".to_string(), Some(info)),
        Outcome::NoWindow => ("no-window".to_string(), None),
        Outcome::Exclude(reason) => {
            let status = match &reason {
                ExcludeReason::Disabled => "disabled".to_string(),
                other => format!("excluded({})", other.short()),
            };
            (status, exclude::foreground_info())
        }
    };

    let foreground = match fg {
        Some(i) => serde_json::json!({ "exe": i.exe, "class": i.class }),
        None => serde_json::Value::Null,
    };

    let triggers: Vec<serde_json::Value> = {
        let state = app.state::<AppState>();
        let records = state.recent_triggers.lock();
        records
            .iter()
            .rev()
            .take(20)
            .map(|r| {
                serde_json::json!({
                    "time": r.time,
                    "process": r.process,
                    "outcome": r.outcome,
                })
            })
            .collect()
    };

    serde_json::json!({
        "foreground": foreground,
        "status": status,
        "triggers": triggers,
    })
}

#[tauri::command]
pub fn open_log_dir(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let dir = crate::util::log_dir();
    std::fs::create_dir_all(&dir).ok();
    app.opener()
        .open_path(dir.to_string_lossy().to_string(), None::<&str>)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn has_ai_key(_app: AppHandle, provider_id: String) -> bool {
    crate::ai::read_api_key(&provider_id).is_some()
}

#[derive(serde::Serialize)]
pub struct AppInfo {
    pub name: String,
    pub version: String,
}

#[tauri::command]
pub fn get_app_info(app: AppHandle) -> AppInfo {
    let pkg = app.package_info();
    AppInfo {
        name: pkg.name.clone(),
        version: pkg.version.to_string(),
    }
}
