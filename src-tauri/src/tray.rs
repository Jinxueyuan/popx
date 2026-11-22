use crate::config;
use crate::state::AppState;
use tauri::menu::{CheckMenuItem, MenuBuilder, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::Manager;

pub fn init(app: &tauri::AppHandle) -> tauri::Result<()> {
    let cfg = app.state::<AppState>().config();
    let enabled = cfg.enabled;
    let show_tray_icon = cfg.appearance.show_tray_icon;

    let open_settings = MenuItem::with_id(app, "open_settings", "打开设置", true, None::<&str>)?;
    let pause = CheckMenuItem::with_id(
        app,
        "pause_selection",
        "暂停划词",
        true,
        enabled,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "退出", true, None::<&str>)?;

    let menu = MenuBuilder::new(app)
        .item(&open_settings)
        .item(&pause)
        .separator()
        .item(&quit)
        .build()?;

    let pause_item = pause.clone();
    let tray = TrayIconBuilder::with_id("main")
        .icon(app.default_window_icon().expect("no app icon").clone())
        .tooltip("popx")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app, event| match event.id().as_ref() {
            "open_settings" => crate::settings_window::show(app),
            "pause_selection" => {
                // 配置是唯一真实来源：取反当前 enabled，再同步菜单勾选状态
                let new_enabled = !app.state::<AppState>().config().enabled;
                set_enabled(app, new_enabled);
                let _ = pause_item.set_checked(new_enabled);
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                crate::settings_window::show(tray.app_handle());
            }
        })
        .build(app)?;

    // 配置里关掉托盘图标时首次启动即隐藏（可从设置页重新开启）
    if !show_tray_icon {
        if let Err(e) = tray.set_visible(false) {
            tracing::warn!("tray: set_visible(false) failed: {e}");
        }
    }

    Ok(())
}

/// 显示/隐藏托盘图标（设置页「显示托盘图标」调用）。
///
/// `app.tray_by_id` 每次现查，不需要额外 static 保活。
pub fn set_visible(app: &tauri::AppHandle, visible: bool) {
    match app.tray_by_id("main") {
        Some(tray) => {
            if let Err(e) = tray.set_visible(visible) {
                tracing::warn!("tray: set_visible({visible}) failed: {e}");
            }
        }
        None => tracing::warn!("tray: icon 'main' not found"),
    }
}

pub fn set_enabled(app: &tauri::AppHandle, enabled: bool) {
    let state = app.state::<AppState>();
    let mut cfg = (*state.config()).clone();
    cfg.enabled = enabled;
    *state.config.write() = std::sync::Arc::new(cfg.clone());
    if let Err(e) = config::save(&state.config_path, &cfg) {
        tracing::warn!("failed to save config: {e}");
    }
    tracing::info!("selection enabled = {enabled}");
}
