//! 动作引擎：内置动作定义、配置驱动的启停/排序、上下文过滤与执行。

use crate::config::Config;
use crate::extensions::{ext_enabled, qualified_id, Registry};
use crate::state::{AppState, SelectionCapture};
use tauri::Manager;
use tauri_plugin_opener::OpenerExt;

/// "更多"动作 id（永远保留，且排在末尾）。
const MORE_ID: &str = "builtin::more";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ContextReq {
    Always,
    IfUrl,
    IfEmail,
    IfFilePath,
    IfClipboardText,
    IfNotEmpty,
}

#[derive(Debug, Clone)]
pub enum ActionKind {
    Copy,
    Cut,
    Paste,
    OpenLink,
    OpenFolder,
    MailTo,
    /// Google {selection}
    Search,
    /// insertion：变换后替换原选区
    CaseUpper,
    CaseLower,
    CaseTitle,
    /// 扩展：URL 模板（{selection} 会被 URL 编码后替换）
    Url {
        template: String,
    },
    /// 扩展：外部命令
    Command {
        program: String,
        args: Vec<String>,
        work_dir: Option<std::path::PathBuf>,
        stdin: bool,
        output: String,
    },
    /// AI 动作（M6b）：异步请求，结果在 ai-panel 显示
    Ai {
        kind: crate::ai::prompt::AiKind,
    },
    More,
}

#[derive(Debug, Clone)]
pub struct ActionDef {
    pub id: String,
    pub icon: String,
    pub title: String,
    /// 弹条可见时直按执行（小写字母）
    pub hotkey: Option<char>,
    pub kind: ActionKind,
    pub context: ContextReq,
}

/// 默认动作集（顺序即默认顺序）。
pub fn default_actions() -> Vec<ActionDef> {
    vec![
        ActionDef { id: "builtin::copy".into(), icon: "copy".into(), title: "复制".into(), hotkey: Some('c'), kind: ActionKind::Copy, context: ContextReq::IfNotEmpty },
        ActionDef { id: "builtin::cut".into(), icon: "cut".into(), title: "剪切".into(), hotkey: Some('x'), kind: ActionKind::Cut, context: ContextReq::IfNotEmpty },
        ActionDef { id: "builtin::paste".into(), icon: "paste".into(), title: "粘贴".into(), hotkey: Some('v'), kind: ActionKind::Paste, context: ContextReq::IfClipboardText },
        ActionDef { id: "builtin::open_link".into(), icon: "link".into(), title: "打开链接".into(), hotkey: Some('l'), kind: ActionKind::OpenLink, context: ContextReq::IfUrl },
        ActionDef { id: "builtin::open_folder".into(), icon: "folder".into(), title: "打开文件夹".into(), hotkey: Some('f'), kind: ActionKind::OpenFolder, context: ContextReq::IfFilePath },
        ActionDef { id: "builtin::mailto".into(), icon: "mail".into(), title: "发送邮件".into(), hotkey: Some('m'), kind: ActionKind::MailTo, context: ContextReq::IfEmail },
        ActionDef { id: "builtin::search".into(), icon: "search".into(), title: "Google 搜索".into(), hotkey: Some('s'), kind: ActionKind::Search, context: ContextReq::IfNotEmpty },
        // 大小写转换默认禁用（config 默认 disabled 列表），用户可启用
        ActionDef { id: "builtin::upper".into(), icon: "upper".into(), title: "大写".into(), hotkey: Some('u'), kind: ActionKind::CaseUpper, context: ContextReq::IfNotEmpty },
        ActionDef { id: "builtin::lower".into(), icon: "lower".into(), title: "小写".into(), hotkey: Some('o'), kind: ActionKind::CaseLower, context: ContextReq::IfNotEmpty },
        ActionDef { id: "builtin::title".into(), icon: "title".into(), title: "首字母大写".into(), hotkey: Some('t'), kind: ActionKind::CaseTitle, context: ContextReq::IfNotEmpty },
        ActionDef { id: MORE_ID.into(), icon: "more".into(), title: "更多".into(), hotkey: None, kind: ActionKind::More, context: ContextReq::Always },
    ]
}

/// 已启用的 AI 动作（不并入 default_actions：AI 由配置开关驱动，不是固定内置集）。
///
/// 只要 `enabled == true` 就出现，与 provider 是否配置好无关——未配置时点击给出引导。
pub fn ai_actions(cfg: &Config) -> Vec<ActionDef> {
    use crate::ai::prompt::AiKind;

    let actions = &cfg.ai.actions;
    [
        (AiKind::Translate, &actions.translate, "ai-translate", 'y'),
        (AiKind::Polish, &actions.polish, "ai-polish", 'p'),
        (AiKind::Explain, &actions.explain, "ai-explain", 'e'),
        (AiKind::Summarize, &actions.summarize, "ai-summarize", 'z'),
    ]
    .into_iter()
    .filter(|(_, action_cfg, _, _)| action_cfg.enabled)
    .map(|(kind, _, icon, hotkey)| ActionDef {
        id: format!("ai::{}", kind.key()),
        icon: icon.to_string(),
        title: kind.label().to_string(),
        hotkey: Some(hotkey),
        kind: ActionKind::Ai { kind },
        context: ContextReq::IfNotEmpty,
    })
    .collect()
}

/// 上下文标志（popup 采集时算好传入）。
#[derive(Debug, Clone, Copy, Default)]
pub struct SelectionCtx {
    pub is_url: bool,
    pub is_email: bool,
    pub is_file_path: bool,
    pub clipboard_has_text: bool,
    pub has_selection: bool,
}

/// 有效动作列表 = 默认集 + AI 动作 + 扩展动作 - disabled + order 重排 + 上下文过滤
/// （"builtin::more" 永远保留在末尾）。
pub fn effective_actions(cfg: &Config, registry: &Registry, ctx: &SelectionCtx) -> Vec<ActionDef> {
    let mut v: Vec<ActionDef> = default_actions()
        .into_iter()
        .filter(|a| !cfg.actions.disabled.iter().any(|d| d == &a.id))
        .collect();

    // AI 动作插在 builtin 之后（id 自然参与 order 重排）
    v.extend(ai_actions(cfg));

    // 扩展动作追加在 builtin 之后（扩展自身顺序 = 扫描顺序）
    v.extend(extension_actions(cfg, registry));

    // order 非空：按 order 中出现的 id 排前面，其余保持默认顺序在后。
    if !cfg.actions.order.is_empty() {
        let mut ordered: Vec<ActionDef> = Vec::with_capacity(v.len());
        for id in &cfg.actions.order {
            if let Some(pos) = v.iter().position(|a| a.id == *id) {
                ordered.push(v.remove(pos));
            }
        }
        ordered.extend(v);
        v = ordered;
    }

    // 上下文过滤；more 无条件保留。
    v.retain(|a| a.id == MORE_ID || ctx_allows(a.context, ctx));

    // 稳定排序：more 永远最后。
    v.sort_by_key(|a| u8::from(a.id == MORE_ID));
    v
}

/// 已启用扩展的动作转成运行时 ActionDef；禁用 id 的单个动作也跳过。
fn extension_actions(cfg: &Config, registry: &Registry) -> Vec<ActionDef> {
    extension_actions_all(cfg, registry)
        .into_iter()
        .filter(|a| !cfg.actions.disabled.iter().any(|d| d == &a.id))
        .collect()
}

/// 已启用扩展的全部动作（不过滤 disabled 列表，供设置页展示全集）。
pub(crate) fn extension_actions_all(cfg: &Config, registry: &Registry) -> Vec<ActionDef> {
    let mut out = Vec::new();
    for ext in &registry.extensions {
        if !ext_enabled(cfg, &ext.manifest.id) {
            continue;
        }
        for a in &ext.manifest.actions {
            let id = qualified_id(&ext.manifest.id, &a.id);
            let icon = match a.icon.as_deref() {
                Some(p) => ext.root.join(p).to_string_lossy().to_string(),
                None => "ext".to_string(),
            };
            let kind = match a.r#type.as_str() {
                "url" => ActionKind::Url {
                    template: a.template.clone().unwrap_or_default(),
                },
                _ => {
                    let raw = a.command.clone().unwrap_or_default();
                    let program = if raw.contains('/') || raw.contains('\\') {
                        ext.root.join(&raw).to_string_lossy().to_string()
                    } else {
                        raw
                    };
                    let output = if a.r#type == "insertion" {
                        "paste".to_string()
                    } else {
                        a.output.clone()
                    };
                    ActionKind::Command {
                        program,
                        args: a.args.clone(),
                        work_dir: Some(ext.root.clone()),
                        stdin: a.stdin,
                        output,
                    }
                }
            };
            out.push(ActionDef {
                id,
                icon,
                title: a.title.clone(),
                hotkey: a.hotkey,
                kind,
                context: ContextReq::IfNotEmpty,
            });
        }
    }
    out
}

fn ctx_allows(req: ContextReq, ctx: &SelectionCtx) -> bool {
    match req {
        ContextReq::Always => true,
        ContextReq::IfUrl => ctx.is_url,
        ContextReq::IfEmail => ctx.is_email,
        ContextReq::IfFilePath => ctx.is_file_path,
        ContextReq::IfClipboardText => ctx.clipboard_has_text,
        ContextReq::IfNotEmpty => ctx.has_selection,
    }
}

/// 执行动作（弹条已由调用方隐藏）。selection 为 None 时 Copy/Case* 等返回 Err。
///
/// 注意：包含 sleep 的 insertion 流程会阻塞调用线程，调用方必须放在独立线程里跑。
pub fn execute(
    app: &tauri::AppHandle,
    action: &ActionDef,
    selection: Option<&SelectionCapture>,
) -> Result<(), String> {
    let need_sel = || {
        selection.ok_or_else(|| format!("action {} requires a selection", action.id))
    };

    match &action.kind {
        ActionKind::Copy => {
            let sel = need_sel()?;
            if !crate::clipboard::set_text(&sel.text) {
                return Err("clipboard set failed".into());
            }
            Ok(())
        }
        ActionKind::Cut => {
            if !crate::input::send_ctrl_x() {
                return Err("send Ctrl+X failed".into());
            }
            Ok(())
        }
        ActionKind::Paste => {
            if !crate::input::send_ctrl_v() {
                return Err("send Ctrl+V failed".into());
            }
            Ok(())
        }
        ActionKind::OpenLink => {
            let sel = need_sel()?;
            app.opener()
                .open_url(sel.text.trim().to_string(), None::<&str>)
                .map_err(|e| e.to_string())
        }
        ActionKind::OpenFolder => {
            let sel = need_sel()?;
            app.opener()
                .open_path(sel.text.trim().to_string(), None::<&str>)
                .map_err(|e| e.to_string())
        }
        ActionKind::MailTo => {
            let sel = need_sel()?;
            app.opener()
                .open_url(format!("mailto:{}", sel.text.trim()), None::<&str>)
                .map_err(|e| e.to_string())
        }
        ActionKind::Search => {
            let sel = need_sel()?;
            let url = format!("https://www.google.com/search?q={}", url_encode(&sel.text));
            app.opener()
                .open_url(url, None::<&str>)
                .map_err(|e| e.to_string())
        }
        ActionKind::CaseUpper => {
            let sel = need_sel()?;
            replace_selection(app, &sel.text.to_uppercase())
        }
        ActionKind::CaseLower => {
            let sel = need_sel()?;
            replace_selection(app, &sel.text.to_lowercase())
        }
        ActionKind::CaseTitle => {
            let sel = need_sel()?;
            replace_selection(app, &title_case(&sel.text))
        }
        ActionKind::Url { template } => {
            let sel = need_sel()?;
            let url = template.replace("{selection}", &url_encode(&sel.text));
            app.opener()
                .open_url(url, None::<&str>)
                .map_err(|e| e.to_string())
        }
        ActionKind::Command {
            program,
            args,
            work_dir,
            stdin,
            output,
        } => {
            let sel = need_sel()?;
            run_command(
                Some(app),
                program,
                args,
                work_dir.as_deref(),
                *stdin,
                output,
                &sel.text,
                std::time::Duration::from_secs(10),
            )
        }
        ActionKind::Ai { kind } => {
            let sel = need_sel()?;
            // 只负责发起（异步），不阻塞调用线程
            crate::ai_panel::launch(app, *kind, sel.text.clone())
        }
        ActionKind::More => {
            crate::settings_window::show(app);
            Ok(())
        }
    }
}

/// 运行扩展命令：写入 stdin（可选）、轮询等待（超时 kill）、按 output 处理 stdout。
///
/// `app` 仅在 output=paste 时需要（恢复剪贴板配置）；单测传 None。
#[allow(clippy::too_many_arguments)]
fn run_command(
    app: Option<&tauri::AppHandle>,
    program: &str,
    args: &[String],
    work_dir: Option<&std::path::Path>,
    stdin: bool,
    output: &str,
    text: &str,
    timeout: std::time::Duration,
) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let mut cmd = Command::new(program);
    cmd.args(args);
    if let Some(dir) = work_dir {
        cmd.current_dir(dir);
    }
    // Windows：不弹控制台窗口
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    if stdin {
        cmd.stdin(Stdio::piped());
    } else {
        cmd.stdin(Stdio::null());
    }
    if output == "none" {
        cmd.stdout(Stdio::null());
    } else {
        cmd.stdout(Stdio::piped());
    }
    cmd.stderr(Stdio::null());

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("failed to start command: {e}"))?;

    if stdin {
        if let Some(mut pipe) = child.stdin.take() {
            pipe.write_all(text.as_bytes())
                .map_err(|e| format!("write stdin failed: {e}"))?;
            drop(pipe);
        }
    }

    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err("command timeout".into());
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => return Err(format!("wait command failed: {e}")),
        }
    }

    let out = child
        .wait_with_output()
        .map_err(|e| format!("read command output failed: {e}"))?;
    let stdout = trim_command_output(&out.stdout);

    match output {
        "clipboard" => {
            if stdout.is_empty() {
                return Err("empty output".into());
            }
            if !crate::clipboard::set_text(&stdout) {
                return Err("clipboard set failed".into());
            }
            Ok(())
        }
        "paste" => {
            let app = app.ok_or_else(|| "paste requires app handle".to_string())?;
            replace_selection(app, &stdout)
        }
        "notification" => {
            let head: String = stdout.chars().take(200).collect();
            tracing::info!("command output: {head}");
            Ok(())
        }
        _ => Ok(()),
    }
}

/// stdout 转文本：去 UTF-8 BOM 与首尾空白。
fn trim_command_output(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .trim_start_matches('\u{feff}')
        .trim()
        .to_string()
}

/// insertion：把变换后的文本粘贴回去替换原选区；按配置恢复剪贴板。
pub(crate) fn replace_selection(app: &tauri::AppHandle, transformed: &str) -> Result<(), String> {
    let restore_after = app.state::<AppState>().config().clipboard.restore_after_paste;
    let snapshot = if restore_after {
        Some(crate::clipboard::snapshot())
    } else {
        None
    };

    if !crate::clipboard::set_text(transformed) {
        return Err("clipboard set failed".into());
    }
    std::thread::sleep(std::time::Duration::from_millis(50));
    if !crate::input::send_ctrl_v() {
        return Err("send Ctrl+V failed".into());
    }
    if let Some(snap) = snapshot {
        std::thread::sleep(std::time::Duration::from_millis(150));
        crate::clipboard::restore(&snap);
    }
    Ok(())
}

/// 按空白分词，每词首字符大写，其余小写；用单个空格连接。
fn title_case(s: &str) -> String {
    s.split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => {
                    let mut out: String = first.to_uppercase().collect();
                    out.extend(chars.flat_map(|c| c.to_lowercase()));
                    out
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// URL 查询参数编码：字母数字与 `-_.~` 直出，其余按 UTF-8 字节转 %XX。
pub fn url_encode(s: &str) -> String {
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

/// 以 http:// / https:// 开头（忽略大小写），或以 www. 开头且无空白。
pub fn is_url(text: &str) -> bool {
    let t = text.trim();
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        return true;
    }
    lower.starts_with("www.") && !t.chars().any(char::is_whitespace)
}

/// 无空白，且只含一个 @，@ 前后非空，@ 之后含点。
pub fn is_email(text: &str) -> bool {
    let t = text.trim();
    if t.is_empty() || t.chars().any(char::is_whitespace) {
        return false;
    }
    let mut parts = t.split('@');
    let (Some(local), Some(domain), None) = (parts.next(), parts.next(), parts.next()) else {
        return false;
    };
    !local.is_empty() && !domain.is_empty() && domain.contains('.')
}

/// 长度 < 260、像路径（含反斜杠或以 / \ 开头）且文件系统里存在。
pub fn is_file_path(text: &str) -> bool {
    let t = text.trim();
    if t.chars().count() >= 260 {
        return false;
    }
    let looks_like_path = t.contains('\\') || t.starts_with('/') || t.starts_with('\\');
    looks_like_path && std::path::Path::new(t).exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg_with(disabled: &[&str], order: &[&str]) -> Config {
        let mut cfg = Config::default();
        // 保留默认 disabled（大小写转换），再叠加用例指定的项
        cfg.actions
            .disabled
            .extend(disabled.iter().map(|s| s.to_string()));
        cfg.actions.order = order.iter().map(|s| s.to_string()).collect();
        cfg
    }

    fn ids(actions: &[ActionDef]) -> Vec<&str> {
        actions.iter().map(|a| a.id.as_str()).collect()
    }

    #[test]
    fn ctx_filters() {
        let cfg = cfg_with(&[], &[]);
        let ctx = SelectionCtx::default();
        let actions = effective_actions(&cfg, &Registry::default(), &ctx);
        assert_eq!(ids(&actions), vec![MORE_ID]);
    }

    #[test]
    fn ai_actions_follow_enabled() {
        let mut cfg = cfg_with(&[], &[]);
        cfg.ai.actions.translate.enabled = true;
        cfg.ai.actions.summarize.enabled = true;

        let got = ai_actions(&cfg);
        assert_eq!(ids(&got), vec!["ai::translate", "ai::summarize"]);
        assert_eq!(got[0].icon, "ai-translate");
        assert_eq!(got[1].icon, "ai-summarize");
        assert_eq!(got[0].hotkey, Some('y'));
        assert_eq!(got[1].hotkey, Some('z'));
        assert_eq!(got[0].context, ContextReq::IfNotEmpty);
        assert!(matches!(
            got[0].kind,
            ActionKind::Ai {
                kind: crate::ai::prompt::AiKind::Translate
            }
        ));

        // 无选区（粘贴弹条）不出现；有选区时出现且 more 仍恒尾
        let none = effective_actions(&cfg, &Registry::default(), &SelectionCtx::default());
        assert_eq!(ids(&none), vec![MORE_ID]);

        let ctx = SelectionCtx {
            has_selection: true,
            ..Default::default()
        };
        let actions = effective_actions(&cfg, &Registry::default(), &ctx);
        let got = ids(&actions);
        assert!(got.contains(&"ai::translate"));
        assert!(got.contains(&"ai::summarize"));
        assert_eq!(got.last(), Some(&MORE_ID));
    }

    #[test]
    fn clipboard_shows_paste() {
        let cfg = cfg_with(&[], &[]);
        let ctx = SelectionCtx {
            clipboard_has_text: true,
            has_selection: false,
            ..Default::default()
        };
        let actions = effective_actions(&cfg, &Registry::default(), &ctx);
        let got = ids(&actions);
        assert!(got.contains(&"builtin::paste"));
        assert!(!got.contains(&"builtin::copy"));
        assert!(!got.contains(&"builtin::cut"));
        assert_eq!(got.last(), Some(&MORE_ID));
    }

    #[test]
    fn disabled_removes() {
        let cfg = cfg_with(&["builtin::cut"], &[]);
        let ctx = SelectionCtx {
            has_selection: true,
            ..Default::default()
        };
        let actions = effective_actions(&cfg, &Registry::default(), &ctx);
        assert!(!ids(&actions).contains(&"builtin::cut"));
    }

    #[test]
    fn order_respects() {
        let cfg = cfg_with(&[], &["builtin::search", "builtin::copy"]);
        let ctx = SelectionCtx {
            has_selection: true,
            clipboard_has_text: true,
            ..Default::default()
        };
        let actions = effective_actions(&cfg, &Registry::default(), &ctx);
        let got = ids(&actions);
        let search = got.iter().position(|id| *id == "builtin::search").unwrap();
        let copy = got.iter().position(|id| *id == "builtin::copy").unwrap();
        assert!(search < copy, "search should precede copy: {got:?}");
        // 其余默认动作按默认序跟在后（cut 在 copy 之后、paste 之前）
        let cut = got.iter().position(|id| *id == "builtin::cut").unwrap();
        let paste = got.iter().position(|id| *id == "builtin::paste").unwrap();
        assert!(copy < cut && cut < paste, "rest keeps default order: {got:?}");
        assert_eq!(got.last(), Some(&MORE_ID));
    }

    #[test]
    fn order_ignores_unknown() {
        let cfg = cfg_with(&[], &["builtin::nope", "builtin::more"]);
        let ctx = SelectionCtx {
            has_selection: true,
            clipboard_has_text: true,
            ..Default::default()
        };
        let actions = effective_actions(&cfg, &Registry::default(), &ctx);
        let got = ids(&actions);
        assert_eq!(got.last(), Some(&MORE_ID));
        // 通过上下文过滤的：copy/cut/paste/search + more
        assert_eq!(got.len(), 5);
    }

    #[test]
    fn title_case_works() {
        assert_eq!(title_case("hello WORLD foo"), "Hello World Foo");
        assert_eq!(title_case("  a  b  "), "A B");
        assert_eq!(title_case(""), "");
    }

    #[test]
    fn url_detection() {
        assert!(is_url("https://example.com"));
        assert!(is_url("  HTTP://EXAMPLE.COM "));
        assert!(is_url("www.example.com"));
        assert!(!is_url("www. example.com"));
        assert!(!is_url("example.com"));
        assert!(!is_url("see https://example.com"));
    }

    #[test]
    fn email_detection() {
        assert!(is_email("a@b.co"));
        assert!(is_email("  user.name@mail.example.cn "));
        assert!(!is_email("a@b"));
        assert!(!is_email("a@@b.co"));
        assert!(!is_email("@b.co"));
        assert!(!is_email("a@b .co"));
        assert!(!is_email("a b@c.co"));
    }

    #[test]
    fn file_path_detection() {
        assert!(!is_file_path(r"C:\definitely-not-exists\popx-file.txt"));
        assert!(!is_file_path("just some text"));
        assert!(!is_file_path("Cargo.toml"));
        let cwd = std::env::current_dir().expect("cwd");
        let manifest = cwd.join("Cargo.toml");
        if manifest.exists() {
            assert!(is_file_path(&manifest.to_string_lossy()));
        }
    }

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

    #[test]
    fn command_stdin_clipboard() {
        let _g = crate::clipboard::TEST_LOCK.lock().unwrap();
        assert!(crate::clipboard::set_text("before"));
        let args = vec!["/C".to_string(), "findstr".into(), ".*".into()];
        run_command(
            None,
            "cmd.exe",
            &args,
            None,
            true,
            "clipboard",
            "hello",
            std::time::Duration::from_secs(10),
        )
        .expect("command should succeed");
        assert_eq!(crate::clipboard::get_text(), Some("hello".into()));
    }

    #[test]
    fn command_timeout_kills() {
        let args = vec![
            "/C".to_string(),
            "ping".into(),
            "-n".into(),
            "30".into(),
            "127.0.0.1".into(),
        ];
        let err = run_command(
            None,
            "cmd.exe",
            &args,
            None,
            false,
            "none",
            "",
            std::time::Duration::from_millis(300),
        )
        .unwrap_err();
        assert!(err.contains("timeout"), "unexpected error: {err}");
    }
}
