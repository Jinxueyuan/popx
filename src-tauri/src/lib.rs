mod actions;
mod ai;
mod ai_panel;
mod clipboard;
mod commands;
mod config;
mod extensions;
mod hooks;
mod hotkey;
mod input;
mod popup;
mod selection;
mod settings_window;
mod state;
mod tray;
mod util;

use state::AppState;
use std::sync::Arc;
use tauri::Manager;

fn init_logging() {
    let log_dir = util::log_dir();
    std::fs::create_dir_all(&log_dir).ok();
    let appender = tracing_appender::rolling::daily(&log_dir, "popx.log");
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .with_writer(appender)
        .with_ansi(false)
        .init();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init_logging();

    // 配置与 AppState 必须在 Builder::build（创建窗口）之前就绪：
    // 窗口里的页面一加载就可能 invoke get_config，那时 setup 还没跑。
    let (cfg, first_run) = config::load(&util::config_file());
    if first_run {
        // 首启：创建配置目录并落盘一份默认配置
        std::fs::create_dir_all(util::config_dir()).ok();
        config::save(&util::config_file(), &cfg).ok();
    }
    let registry = extensions::scan();
    tracing::info!(
        "extensions: {} loaded, {} errors",
        registry.extensions.len(),
        registry.errors.len()
    );

    tauri::Builder::default()
        .manage(AppState {
            config: parking_lot::RwLock::new(Arc::new(cfg)),
            config_path: util::config_file(),
            first_run,
            last_selection: parking_lot::Mutex::new(None),
            recent_apps: parking_lot::Mutex::new(Default::default()),
            recent_triggers: parking_lot::Mutex::new(Default::default()),
            popup_visible: std::sync::atomic::AtomicBool::new(false),
            popup_rect: parking_lot::Mutex::new((0, 0, 0, 0)),
            popup_actions: parking_lot::Mutex::new(Vec::new()),
            popup_highlight: std::sync::atomic::AtomicUsize::new(0),
            extensions: parking_lot::Mutex::new(registry),
            ai_task: parking_lot::Mutex::new(None),
            ai_last: parking_lot::Mutex::new(None),
            ai_result: parking_lot::Mutex::new(None),
            last_anchor: parking_lot::Mutex::new((0, 0)),
        })
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            settings_window::show(app);
        }))
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            tray::init(app.handle())?;
            popup::init(app.handle());
            ai_panel::init(app.handle());
            // 扩展目录热刷新：外部增删扩展后重扫并通知设置页
            extensions::watch(app.handle().clone());

            // 全局鼠标/键盘低级钩子 + 手势状态机
            let (tx, rx) = std::sync::mpsc::channel();
            let hook_handle = hooks::start(tx)?;
            // HookHandle 必须在整个进程生命周期内存活（drop 会停钩子），交给 tauri state 保活
            app.manage(hooks::HookState(hook_handle));
            selection::start_detector(app.handle().clone(), rx);

            // 唤起热键（Ctrl+Shift+P）：解析失败/被占用只告警，不影响启动
            hotkey::configure_and_start(app.handle());

            if app.state::<AppState>().first_run {
                settings_window::show(app.handle());
            }
            tracing::info!("popx started");
            Ok(())
        })
        .on_window_event(|window, event| {
            // settings 窗口关闭 → 隐藏（保 WebView 常驻）
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "settings" {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::set_config,
            commands::get_autostart,
            commands::set_autostart,
            commands::run_action,
            commands::get_extensions,
            commands::install_extension,
            commands::uninstall_extension,
            commands::set_extension_enabled,
            commands::save_ai_provider,
            commands::delete_ai_provider,
            commands::test_ai_provider,
            commands::get_ai_providers,
            commands::ai_copy_result,
            commands::ai_replace_selection,
            commands::ai_retry,
            commands::hide_ai_panel,
            commands::get_action_list,
            commands::get_recent_apps,
            commands::get_diagnostics,
            commands::open_log_dir,
            commands::has_ai_key,
            commands::get_app_info
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
