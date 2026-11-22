/**
 * 界面文案（本任务只覆盖设置页；popup / ai-panel 保持中文，M7b 接入）。
 *
 * - key 一律 camelCase
 * - 英文里不翻译的专有词（popx、Google、Ctrl 等）保持原样
 * - 语言切换时在 EventTarget 上派发 "lang-changed"，订阅方自行重渲染
 */

export type Lang = "zh-CN" | "en-US";

type Dict = Record<string, string>;

const ZH: Dict = {
  // 导航 / 页面标题
  navGeneral: "通用",
  navDesign: "设计与外观",
  navActions: "动作",
  navExtensions: "扩展",
  navExclusions: "排除规则",
  navAi: "AI 服务",
  navAbout: "关于",
  stubNote: "该页面将在 M7b 中实现。",
  pageLoadFailed: "配置加载失败，请重启 popx。",

  // 通用页：总开关
  enableLabel: "启用划词",
  enableDesc: "关闭后不再响应任何划词手势，托盘菜单可临时暂停",

  // 通用页：触发方式
  triggerSection: "触发方式",
  triggerDrag: "拖拽选择",
  triggerDouble: "双击",
  triggerTriple: "三击",
  triggerShift: "Shift + 点击",
  triggerLongPress: "长按",
  popupDelay: "弹出延迟",
  popupDelayDesc: "毫秒，0 为选区稳定后立即弹出",
  modifierSuppress: "修饰键抑制",
  modifierSuppressDesc: "按住该修饰键进行拖拽时不弹条",
  mouseLeave: "鼠标移出后自动关闭",

  // 通用页：剪贴板
  clipboardSection: "剪贴板",
  clipboardFallback: "剪贴板回退",
  clipboardFallbackDesc: "无法通过 UI Automation 读取选区时的备用方案",

  // 通用页：外观与语言
  generalSection: "其他",
  sound: "启用音效",
  language: "界面语言",
  hotkey: "唤起热键",
  hotkeyDesc: "点击后按组合键输入，例如 Ctrl+Shift+P；留空表示禁用",
  hotkeyInvalid: "热键格式无效：",

  // 选项
  optAuto: "自动",
  optAlways: "总是",
  optNever: "从不",
  optNone: "不抑制",
  optCtrl: "Ctrl",
  optAlt: "Alt",
  optFollowSystem: "跟随系统",
  optChinese: "简体中文",
  optEnglish: "English",

  // 设计与外观页
  appearanceSection: "弹条",
  popupLayout: "弹条布局",
  popupLayoutDesc: "折叠模式先显示前 5 个动作，可展开为整条",
  optHorizontal: "横向",
  optVertical: "纵向",
  optCollapsing: "折叠",
  theme: "主题",
  optThemeAuto: "跟随系统",
  optThemeLight: "亮色",
  optThemeDark: "暗色",
  iconSize: "图标大小",
  optSmall: "小",
  optMedium: "中",
  optLarge: "大",
  popupPosition: "弹条位置",
  optPreferAbove: "优先上方",
  optPreferBelow: "优先下方",
  animation: "弹出动画",
  trayIcon: "显示托盘图标",
  trayIconDesc: "隐藏后托盘入口消失，重新启动 popx 即可恢复",
  clipboardEditorSection: "粘贴",
  restoreClipboard: "粘贴后恢复剪贴板",

  // 动作页
  actionsHint: "拖拽调整顺序；开关控制该动作是否出现在弹条中",
  actionsReset: "恢复默认",
  actionGroupBuiltin: "内置",
  actionGroupAi: "AI",
  actionGroupExtension: "扩展",
  actionsEmpty: "没有可显示的动作",
  actCopy: "复制",
  actCut: "剪切",
  actPaste: "粘贴",
  actOpenLink: "打开链接",
  actOpenFolder: "打开文件夹",
  actMailto: "发送邮件",
  actSearch: "Google 搜索",
  actUpper: "大写",
  actLower: "小写",
  actTitle: "首字母大写",
  actMore: "更多",

  // 扩展页
  extensionsInstallZip: "安装 zip",
  extensionsInstallFolder: "从文件夹安装",
  extensionsZipFilter: "popx 扩展包",
  extensionsSecurity: "扩展可执行任意命令，仅安装可信来源。",
  extensionsEmpty: "尚未安装扩展",
  extensionsActionCount: "个动作",
  extensionsUninstall: "卸载",
  extensionsConfirmUninstall: "确定卸载扩展「{name}」？",
  extensionsLoadErrors: "加载失败",
  installFailed: "安装失败：",
  uninstallFailed: "卸载失败：",

  // 排除页
  exclusionsHint: "按进程名（.exe）排除，不区分大小写",
  exclusionsPlaceholder: "进程名，例如 notepad.exe",
  exclusionsAdd: "添加",
  exclusionsRemove: "移除",
  exclusionsEmpty: "暂无排除应用",
  exclusionsRecent: "最近使用过的应用",
  exclusionsRecentEmpty: "暂无记录",
  exclusionsInvalid: "请输入进程名",

  // AI 页
  aiProvidersSection: "API Provider",
  aiAddProvider: "添加 Provider",
  aiName: "名称",
  aiBaseUrl: "Base URL",
  aiModels: "模型",
  aiAddModel: "添加",
  aiApiKey: "API Key",
  aiKeySaved: "已保存，输入以覆盖",
  aiKeyMissing: "未设置",
  aiTest: "测试连接",
  aiTesting: "测试中…",
  aiTestOk: "连接成功",
  aiTestFail: "连接失败：",
  aiSave: "保存",
  aiDelete: "删除",
  aiConfirmDelete: "确定删除 Provider「{name}」？",
  aiNoProviders: "先添加 API Provider",
  aiActionsSection: "AI 动作",
  aiProviderNone: "未配置",
  aiProvider: "Provider",
  aiModel: "模型",
  aiSaveFirst: "请先保存 Provider",
  aiModelNone: "未选择模型",
  aiTargetLang: "目标语言",
  aiAdvanced: "高级",
  aiPromptOverride: "自定义 Prompt（留空使用内置）",
  aiActTranslate: "翻译",
  aiActPolish: "润色",
  aiActExplain: "解释",
  aiActSummarize: "总结",
  langAuto: "自动检测",
  langZh: "中文",
  langEn: "英文",
  langJa: "日语",
  langKo: "韩语",
  langFr: "法语",
  langDe: "德语",

  // 关于页
  aboutVersion: "版本",
  aboutAutostart: "开机自启",
  aboutLogDir: "打开日志目录",
  aboutOpen: "打开",
  aboutDiagnostics: "诊断",
  aboutRefresh: "刷新",
  aboutForeground: "前台窗口",
  aboutClass: "窗口类",
  aboutStatus: "排除状态",
  aboutTriggers: "最近触发",
  aboutNoTriggers: "暂无记录",
  aboutForegroundNone: "无可用的前台窗口",
  aboutRepo: "仓库：popx 开发仓库（https://github.com/）",
  colTime: "时间",
  colProcess: "进程",
  colOutcome: "结果",
  diagStatusAllow: "允许",
  diagStatusExcluded: "已排除",
  diagStatusNoWindow: "无窗口",
  diagStatusDisabled: "已停用",
};

const EN: Dict = {
  navGeneral: "General",
  navDesign: "Design & Appearance",
  navActions: "Actions",
  navExtensions: "Extensions",
  navExclusions: "Exclusions",
  navAi: "AI Providers",
  navAbout: "About",
  stubNote: "This page will be implemented in M7b.",
  pageLoadFailed: "Failed to load config. Restart popx.",

  enableLabel: "Enable selection actions",
  enableDesc: "When off, selection gestures are ignored. Pause temporarily from the tray menu",

  triggerSection: "Triggers",
  triggerDrag: "Drag select",
  triggerDouble: "Double click",
  triggerTriple: "Triple click",
  triggerShift: "Shift + click",
  triggerLongPress: "Long press",
  popupDelay: "Popup delay",
  popupDelayDesc: "Milliseconds; 0 pops up as soon as the selection settles",
  modifierSuppress: "Modifier suppression",
  modifierSuppressDesc: "Ignore drags while this modifier is held",
  mouseLeave: "Dismiss on mouse leave",

  clipboardSection: "Clipboard",
  clipboardFallback: "Clipboard fallback",
  clipboardFallbackDesc: "Used when UI Automation cannot read the selection",

  generalSection: "Other",
  sound: "Sound effects",
  language: "Language",
  hotkey: "Summon hotkey",
  hotkeyDesc: "Click and press a combination, e.g. Ctrl+Shift+P; leave empty to disable",
  hotkeyInvalid: "Invalid hotkey: ",

  optAuto: "Auto",
  optAlways: "Always",
  optNever: "Never",
  optNone: "None",
  optCtrl: "Ctrl",
  optAlt: "Alt",
  optFollowSystem: "Follow system",
  optChinese: "简体中文",
  optEnglish: "English",

  appearanceSection: "Bar",
  popupLayout: "Popup layout",
  popupLayoutDesc: "Collapsing shows the first 5 actions and can expand into a full bar",
  optHorizontal: "Horizontal",
  optVertical: "Vertical",
  optCollapsing: "Collapsing",
  theme: "Theme",
  optThemeAuto: "Follow system",
  optThemeLight: "Light",
  optThemeDark: "Dark",
  iconSize: "Icon size",
  optSmall: "Small",
  optMedium: "Medium",
  optLarge: "Large",
  popupPosition: "Popup position",
  optPreferAbove: "Prefer above",
  optPreferBelow: "Prefer below",
  animation: "Popup animation",
  trayIcon: "Show tray icon",
  trayIconDesc: "Hiding it removes the tray entry; restart popx to bring it back",
  clipboardEditorSection: "Paste",
  restoreClipboard: "Restore clipboard after paste",

  // Actions page
  actionsHint: "Drag to reorder. The switch controls whether the action shows in the bar",
  actionsReset: "Reset to defaults",
  actionGroupBuiltin: "Built-in",
  actionGroupAi: "AI",
  actionGroupExtension: "Extension",
  actionsEmpty: "No actions to show",
  actCopy: "Copy",
  actCut: "Cut",
  actPaste: "Paste",
  actOpenLink: "Open link",
  actOpenFolder: "Open folder",
  actMailto: "Send email",
  actSearch: "Google search",
  actUpper: "Uppercase",
  actLower: "Lowercase",
  actTitle: "Title Case",
  actMore: "More",

  // Extensions page
  extensionsInstallZip: "Install zip",
  extensionsInstallFolder: "Install from folder",
  extensionsZipFilter: "popx extension package",
  extensionsSecurity: "Extensions can run arbitrary commands. Only install packages you trust.",
  extensionsEmpty: "No extensions installed",
  extensionsActionCount: "actions",
  extensionsUninstall: "Uninstall",
  extensionsConfirmUninstall: "Uninstall extension \"{name}\"?",
  extensionsLoadErrors: "Failed to load",
  installFailed: "Install failed: ",
  uninstallFailed: "Uninstall failed: ",

  // Exclusions page
  exclusionsHint: "Exclude by process name (.exe), case-insensitive",
  exclusionsPlaceholder: "Process name, e.g. notepad.exe",
  exclusionsAdd: "Add",
  exclusionsRemove: "Remove",
  exclusionsEmpty: "No excluded apps",
  exclusionsRecent: "Recently used apps",
  exclusionsRecentEmpty: "No records yet",
  exclusionsInvalid: "Enter a process name",

  // AI page
  aiProvidersSection: "API Providers",
  aiAddProvider: "Add provider",
  aiName: "Name",
  aiBaseUrl: "Base URL",
  aiModels: "Models",
  aiAddModel: "Add",
  aiApiKey: "API key",
  aiKeySaved: "Saved — type to replace",
  aiKeyMissing: "Not set",
  aiTest: "Test connection",
  aiTesting: "Testing…",
  aiTestOk: "Connected",
  aiTestFail: "Connection failed: ",
  aiSave: "Save",
  aiDelete: "Delete",
  aiConfirmDelete: "Delete provider \"{name}\"?",
  aiNoProviders: "Add an API provider first",
  aiActionsSection: "AI actions",
  aiProviderNone: "Not configured",
  aiProvider: "Provider",
  aiModel: "Model",
  aiSaveFirst: "Save the provider first",
  aiModelNone: "No model selected",
  aiTargetLang: "Target language",
  aiAdvanced: "Advanced",
  aiPromptOverride: "Custom prompt (empty = built-in)",
  aiActTranslate: "Translate",
  aiActPolish: "Polish",
  aiActExplain: "Explain",
  aiActSummarize: "Summarize",
  langAuto: "Auto detect",
  langZh: "Chinese",
  langEn: "English",
  langJa: "Japanese",
  langKo: "Korean",
  langFr: "French",
  langDe: "German",

  // About page
  aboutVersion: "Version",
  aboutAutostart: "Launch at login",
  aboutLogDir: "Open log folder",
  aboutOpen: "Open",
  aboutDiagnostics: "Diagnostics",
  aboutRefresh: "Refresh",
  aboutForeground: "Foreground window",
  aboutClass: "Window class",
  aboutStatus: "Exclusion status",
  aboutTriggers: "Recent triggers",
  aboutNoTriggers: "No records yet",
  aboutForegroundNone: "No foreground window",
  aboutRepo: "Repository: popx dev repo (https://github.com/)",
  colTime: "Time",
  colProcess: "Process",
  colOutcome: "Result",
  diagStatusAllow: "Allowed",
  diagStatusExcluded: "Excluded",
  diagStatusNoWindow: "No window",
  diagStatusDisabled: "Disabled",
};

const DICTS: Record<Lang, Dict> = { "zh-CN": ZH, "en-US": EN };

const bus = new EventTarget();

let current: Lang = "zh-CN";
let initialized = false;

function detectLang(): Lang {
  return navigator.language.toLowerCase().startsWith("zh") ? "zh-CN" : "en-US";
}

/** 初始化语言。lang 为空或无法识别时跟随系统；变化时派发 "lang-changed"。 */
export function initLang(lang: string): void {
  const next: Lang = lang === "zh-CN" || lang === "en-US" ? lang : detectLang();
  const changed = !initialized || next !== current;
  initialized = true;
  current = next;
  document.documentElement.lang = next;
  if (changed) {
    bus.dispatchEvent(new CustomEvent<Lang>("lang-changed", { detail: next }));
  }
}

/** 取文案；缺 key 时依次回退中文再回退 key 本身（便于发现漏翻）。 */
export function t(key: string): string {
  return DICTS[current][key] ?? ZH[key] ?? key;
}

export function lang(): Lang {
  return current;
}

/** 订阅语言切换。 */
export function onLangChange(cb: (next: Lang) => void): void {
  bus.addEventListener("lang-changed", (e) => {
    cb((e as CustomEvent<Lang>).detail);
  });
}
