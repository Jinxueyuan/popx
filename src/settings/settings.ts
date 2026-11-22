import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open } from "@tauri-apps/plugin-dialog";
import { initLang, t } from "../shared/i18n";
import { applyTheme } from "../shared/theme";

/* ------------------------------------------------------------------ 配置类型 */

interface TriggerCfg {
  drag: boolean;
  double_click: boolean;
  triple_click: boolean;
  shift_click: boolean;
  long_press: boolean;
  popup_delay_ms: number;
  modifier_suppress: string;
  disappear_on_mouse_leave: boolean;
}

interface ClipboardCfg {
  fallback: string;
  restore_after_paste: boolean;
}

interface AppearanceCfg {
  theme: string;
  popup_layout: string;
  icon_size: string;
  popup_position: string;
  animation: boolean;
  sound: boolean;
  show_tray_icon: boolean;
}

interface HotkeyCfg {
  summon: string;
}

interface ActionsCfg {
  disabled: string[];
  order: string[];
  disabled_extensions: string[];
}

interface AiProvider {
  id: string;
  name: string;
  base_url: string;
  models: string[];
}

interface AiActionCfg {
  enabled: boolean;
  provider_id: string;
  model: string;
  prompt_override: string;
  target_lang: string;
}

type AiKindKey = "translate" | "polish" | "explain" | "summarize";

interface AiActionsCfg {
  translate: AiActionCfg;
  polish: AiActionCfg;
  explain: AiActionCfg;
  summarize: AiActionCfg;
}

interface AiCfg {
  providers: AiProvider[];
  actions: AiActionsCfg;
}

interface Config {
  enabled: boolean;
  language: string;
  trigger: TriggerCfg;
  clipboard: ClipboardCfg;
  appearance: AppearanceCfg;
  hotkey: HotkeyCfg;
  excluded_apps: string[];
  actions: ActionsCfg;
  ai: AiCfg;
}

/* ------------------------------------------------------------------ 命令返回类型 */

interface ActionInfo {
  id: string;
  title: string;
  icon: string;
  group: "builtin" | "ai" | "extension";
  hotkey: string | null;
  enabled: boolean;
}

interface ExtInfo {
  id: string;
  name: string;
  version: string;
  author: string;
  enabled: boolean;
  action_count: number;
}

interface ExtensionsPayload {
  extensions: ExtInfo[];
  errors: [string, string][];
}

interface Diagnostics {
  foreground: { exe: string; class: string } | null;
  status: string;
  triggers: { time: string; process: string; outcome: string }[];
}

/* ------------------------------------------------------------------ 路由表 */

type PageId =
  | "general"
  | "design"
  | "actions"
  | "extensions"
  | "exclusions"
  | "ai"
  | "about";

const PAGES: PageId[] = [
  "general",
  "design",
  "actions",
  "extensions",
  "exclusions",
  "ai",
  "about",
];

const NAV_KEYS: Record<PageId, string> = {
  general: "navGeneral",
  design: "navDesign",
  actions: "navActions",
  extensions: "navExtensions",
  exclusions: "navExclusions",
  ai: "navAi",
  about: "navAbout",
};

/* ------------------------------------------------------------------ 全局状态 */

const navEl = document.getElementById("nav") as HTMLElement;
const pageEl = document.getElementById("page") as HTMLElement;

let cfg: Config | null = null;
let currentPage: PageId = "general";
/** 扩展页当前的 zip 拖放安装入口；离开页面时清空。 */
let zipInstaller: ((path: string) => void) | null = null;

/* ------------------------------------------------------------------ 基础工具 */

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  cls?: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (cls) node.className = cls;
  return node;
}

function h1(text: string): HTMLElement {
  const node = el("div", "h1");
  node.textContent = text;
  return node;
}

function groupTitle(key: string): HTMLElement {
  const node = el("div", "group-title");
  node.textContent = t(key);
  return node;
}

function note(text: string, cls = "note"): HTMLElement {
  const node = el("div", cls);
  node.textContent = text;
  return node;
}

function button(label: string, cls = "btn"): HTMLButtonElement {
  const b = el("button", cls);
  b.type = "button";
  b.textContent = label;
  return b;
}

function badge(text: string, cls = ""): HTMLElement {
  const node = el("span", `badge${cls ? ` ${cls}` : ""}`);
  node.textContent = text;
  return node;
}

/** `{name}` 形式的占位替换。 */
function fill(key: string, values: Record<string, string>): string {
  let out = t(key);
  for (const [k, v] of Object.entries(values)) {
    out = out.split(`{${k}}`).join(v);
  }
  return out;
}

// 开关行。
function rowToggle(
  labelKey: string,
  descKey: string | null,
  checked: boolean,
  onChange: (v: boolean) => void,
): HTMLElement {
  const wrap = el("label", "toggle");
  const input = el("input");
  input.type = "checkbox";
  input.checked = checked;
  input.addEventListener("change", () => onChange(input.checked));
  wrap.append(input, el("span", "slider"));
  return rowBase(labelKey, descKey, wrap);
}

interface SelectOption {
  value: string;
  labelKey: string;
}

/** 下拉行。 */
function rowSelect(
  labelKey: string,
  options: SelectOption[],
  value: string,
  onChange: (v: string) => void,
  descKey?: string | null,
): HTMLElement {
  const select = el("select");
  for (const opt of options) {
    const node = el("option");
    node.value = opt.value;
    node.textContent = t(opt.labelKey);
    if (opt.value === value) node.selected = true;
    select.appendChild(node);
  }
  select.addEventListener("change", () => onChange(select.value));
  return rowBase(labelKey, descKey ?? null, select);
}

/** 数字输入行（0-1000，失焦/回车时提交）。 */
function rowNum(
  labelKey: string,
  value: number,
  onChange: (v: number) => void,
  descKey?: string | null,
): HTMLElement {
  const input = el("input");
  input.type = "number";
  input.min = "0";
  input.max = "1000";
  input.step = "50";
  input.value = String(value);
  input.addEventListener("change", () => {
    const n = Math.max(0, Math.min(1000, Math.round(Number(input.value) || 0)));
    input.value = String(n);
    onChange(n);
  });
  return rowBase(labelKey, descKey ?? null, input);
}

/** 文本输入行（失焦/回车时提交）。 */
function rowText(
  labelKey: string,
  value: string,
  onChange: (v: string) => void,
  placeholder?: string,
  descKey?: string | null,
): HTMLElement {
  const input = el("input");
  input.type = "text";
  input.value = value;
  if (placeholder) input.placeholder = placeholder;
  const commit = () => onChange(input.value);
  input.addEventListener("change", commit);
  return rowBase(labelKey, descKey ?? null, input);
}

function rowBase(
  labelKey: string,
  descKey: string | null,
  control: HTMLElement,
): HTMLElement {
  const rowEl = el("div", "row");
  const main = el("div", "row-main");
  const label = el("div", "label");
  label.textContent = t(labelKey);
  main.appendChild(label);
  if (descKey) {
    const desc = el("div", "desc");
    desc.textContent = t(descKey);
    main.appendChild(desc);
  }
  rowEl.append(main, control);
  return rowEl;
}

/** 保存 patch：深合并由 Rust 侧完成，失败只记 console。 */
async function patch(p: Record<string, unknown>): Promise<void> {
  try {
    const next = await invoke<Config>("set_config", { patch: p });
    cfg = next;
  } catch (e) {
    console.error("set_config failed", p, e);
  }
}

/** 从后端重新拉一份完整配置（AI provider 保存/删除后使用）。 */
async function reloadConfig(): Promise<void> {
  cfg = await invoke<Config>("get_config");
}

/* ------------------------------------------------------------------ 导航 / 路由 */

function parseHash(): PageId {
  const raw = location.hash.replace(/^#\/?/, "").toLowerCase();
  return (PAGES.find((p) => p === raw) as PageId | undefined) ?? "general";
}

function renderNav(): void {
  navEl.innerHTML = "";
  for (const page of PAGES) {
    const item = el("div", "nav-item");
    item.textContent = t(NAV_KEYS[page]);
    if (page === currentPage) item.classList.add("active");
    item.addEventListener("click", () => {
      location.hash = page;
    });
    navEl.appendChild(item);
  }
}

function renderPage(): void {
  pageEl.innerHTML = "";
  zipInstaller = null;
  if (!cfg) {
    pageEl.appendChild(note(t("pageLoadFailed"), "note warn"));
    return;
  }
  const c = cfg;
  switch (currentPage) {
    case "general":
      renderGeneral(c);
      break;
    case "design":
      renderDesign(c);
      break;
    case "actions":
      pageActions(c);
      break;
    case "extensions":
      pageExtensions(c);
      break;
    case "exclusions":
      pageExclusions(c);
      break;
    case "ai":
      pageAi(c);
      break;
    case "about":
      pageAbout(c);
      break;
  }
}

function renderAll(): void {
  renderNav();
  renderPage();
}

function route(): void {
  currentPage = parseHash();
  renderAll();
}

/* ------------------------------------------------------------------ 通用页 */

function renderGeneral(c: Config): void {
  pageEl.appendChild(h1(t("navGeneral")));
  pageEl.appendChild(
    rowToggle("enableLabel", "enableDesc", c.enabled, (v) => void patch({ enabled: v })),
  );

  pageEl.appendChild(groupTitle("triggerSection"));
  const triggerToggles: [string, boolean, (v: boolean) => void][] = [
    ["triggerDrag", c.trigger.drag, (v) => void patch({ trigger: { drag: v } })],
    [
      "triggerDouble",
      c.trigger.double_click,
      (v) => void patch({ trigger: { double_click: v } }),
    ],
    [
      "triggerTriple",
      c.trigger.triple_click,
      (v) => void patch({ trigger: { triple_click: v } }),
    ],
    [
      "triggerShift",
      c.trigger.shift_click,
      (v) => void patch({ trigger: { shift_click: v } }),
    ],
    [
      "triggerLongPress",
      c.trigger.long_press,
      (v) => void patch({ trigger: { long_press: v } }),
    ],
  ];
  for (const [labelKey, checked, onChange] of triggerToggles) {
    pageEl.appendChild(rowToggle(labelKey, null, checked, onChange));
  }
  pageEl.appendChild(
    rowNum(
      "popupDelay",
      c.trigger.popup_delay_ms,
      (v) => void patch({ trigger: { popup_delay_ms: v } }),
      "popupDelayDesc",
    ),
  );
  pageEl.appendChild(
    rowSelect(
      "modifierSuppress",
      [
        { value: "none", labelKey: "optNone" },
        { value: "ctrl", labelKey: "optCtrl" },
        { value: "alt", labelKey: "optAlt" },
      ],
      c.trigger.modifier_suppress,
      (v) => void patch({ trigger: { modifier_suppress: v } }),
      "modifierSuppressDesc",
    ),
  );
  pageEl.appendChild(
    rowToggle(
      "mouseLeave",
      null,
      c.trigger.disappear_on_mouse_leave,
      (v) => void patch({ trigger: { disappear_on_mouse_leave: v } }),
    ),
  );

  pageEl.appendChild(groupTitle("clipboardSection"));
  pageEl.appendChild(
    rowSelect(
      "clipboardFallback",
      [
        { value: "auto", labelKey: "optAuto" },
        { value: "always", labelKey: "optAlways" },
        { value: "never", labelKey: "optNever" },
      ],
      c.clipboard.fallback,
      (v) => void patch({ clipboard: { fallback: v } }),
      "clipboardFallbackDesc",
    ),
  );

  pageEl.appendChild(groupTitle("generalSection"));
  pageEl.appendChild(
    rowToggle("sound", null, c.appearance.sound, (v) => void patch({ appearance: { sound: v } })),
  );
  pageEl.appendChild(
    rowSelect(
      "language",
      [
        { value: "", labelKey: "optFollowSystem" },
        { value: "zh-CN", labelKey: "optChinese" },
        { value: "en-US", labelKey: "optEnglish" },
      ],
      c.language,
      (v) => {
        // 立即生效：先切语言重渲染，再落盘（config://changed 回来时语言已一致，不会重复渲染）
        initLang(v);
        if (cfg) cfg.language = v;
        renderAll();
        void patch({ language: v });
      },
    ),
  );

  let hotkeyRow: HTMLElement;
  hotkeyRow = rowText(
    "hotkey",
    c.hotkey.summon,
    (v) => void commitHotkey(v, hotkeyRow),
    "Ctrl+Shift+P",
    "hotkeyDesc",
  );
  pageEl.appendChild(hotkeyRow);
}

/** 热键改了才提交；非法格式由 Rust 返回 Err，回显错误并还原输入。 */
async function commitHotkey(value: string, rowEl: HTMLElement): Promise<void> {
  const spec = value.trim();
  if (cfg && spec === cfg.hotkey.summon) return;
  try {
    const next = await invoke<Config>("set_config", { patch: { hotkey: { summon: spec } } });
    cfg = next;
  } catch (e) {
    console.error("hotkey update failed", e);
    const input = rowEl.querySelector("input");
    if (input && cfg) input.value = cfg.hotkey.summon;
    alert(`${t("hotkeyInvalid")}${String(e)}`);
  }
}

/* ------------------------------------------------------------------ 设计与外观页 */

function renderDesign(c: Config): void {
  pageEl.appendChild(h1(t("navDesign")));

  pageEl.appendChild(groupTitle("appearanceSection"));
  pageEl.appendChild(
    rowSelect(
      "popupLayout",
      [
        { value: "horizontal", labelKey: "optHorizontal" },
        { value: "vertical", labelKey: "optVertical" },
        { value: "collapsing", labelKey: "optCollapsing" },
      ],
      c.appearance.popup_layout,
      (v) => void patch({ appearance: { popup_layout: v } }),
      "popupLayoutDesc",
    ),
  );
  pageEl.appendChild(
    rowSelect(
      "theme",
      [
        { value: "auto", labelKey: "optThemeAuto" },
        { value: "light", labelKey: "optThemeLight" },
        { value: "dark", labelKey: "optThemeDark" },
      ],
      c.appearance.theme,
      (v) => {
        // 立即生效，不等 config://changed 回来
        applyTheme(v);
        void patch({ appearance: { theme: v } });
      },
    ),
  );
  pageEl.appendChild(
    rowSelect(
      "iconSize",
      [
        { value: "s", labelKey: "optSmall" },
        { value: "m", labelKey: "optMedium" },
        { value: "l", labelKey: "optLarge" },
      ],
      c.appearance.icon_size,
      (v) => void patch({ appearance: { icon_size: v } }),
    ),
  );
  pageEl.appendChild(
    rowSelect(
      "popupPosition",
      [
        { value: "prefer_above", labelKey: "optPreferAbove" },
        { value: "prefer_below", labelKey: "optPreferBelow" },
      ],
      c.appearance.popup_position,
      (v) => void patch({ appearance: { popup_position: v } }),
    ),
  );
  pageEl.appendChild(
    rowToggle(
      "animation",
      null,
      c.appearance.animation,
      (v) => void patch({ appearance: { animation: v } }),
    ),
  );
  pageEl.appendChild(
    rowToggle(
      "trayIcon",
      "trayIconDesc",
      c.appearance.show_tray_icon,
      (v) => void patch({ appearance: { show_tray_icon: v } }),
    ),
  );

  pageEl.appendChild(groupTitle("clipboardEditorSection"));
  pageEl.appendChild(
    rowToggle(
      "restoreClipboard",
      null,
      c.clipboard.restore_after_paste,
      (v) => void patch({ clipboard: { restore_after_paste: v } }),
    ),
  );
}

/* ------------------------------------------------------------------ 动作页 */

/** 内置动作 id → 文案 key（扩展动作的标题是用户数据，不翻译）。 */
const ACTION_TITLE_KEYS: Record<string, string> = {
  "builtin::copy": "actCopy",
  "builtin::cut": "actCut",
  "builtin::paste": "actPaste",
  "builtin::open_link": "actOpenLink",
  "builtin::open_folder": "actOpenFolder",
  "builtin::mailto": "actMailto",
  "builtin::search": "actSearch",
  "builtin::upper": "actUpper",
  "builtin::lower": "actLower",
  "builtin::title": "actTitle",
  "builtin::more": "actMore",
  "ai::translate": "aiActTranslate",
  "ai::polish": "aiActPolish",
  "ai::explain": "aiActExplain",
  "ai::summarize": "aiActSummarize",
};

function actionTitle(item: ActionInfo): string {
  const key = ACTION_TITLE_KEYS[item.id];
  return key ? t(key) : item.title;
}

/** 动作行指针拖拽会话（不依赖 HTML5 DnD，WebView2 上可用）。 */
type ActionDragSession = {
  pointerId: number;
  row: HTMLElement;
  handle: HTMLElement;
  rects: { row: HTMLElement; top: number; height: number }[];
  onMove: (e: PointerEvent) => void;
  onUp: (e: PointerEvent) => void;
  onCancel: (e: PointerEvent) => void;
};

function pageActions(_c: Config): void {
  pageEl.appendChild(h1(t("navActions")));
  pageEl.appendChild(note(t("actionsHint"), "note"));

  const list = el("div", "action-list");
  const empty = note(t("actionsEmpty"), "note");
  empty.style.display = "none";
  pageEl.appendChild(list);
  pageEl.appendChild(empty);

  let items: ActionInfo[] = [];
  let drag: ActionDragSession | null = null;
  /** 行元素 → 动作项；拖拽结束后据此按 DOM 顺序重建 items。 */
  const rowItems = new Map<HTMLElement, ActionInfo>();

  const groupLabel = (group: ActionInfo["group"]): string => {
    if (group === "ai") return t("actionGroupAi");
    if (group === "extension") return t("actionGroupExtension");
    return t("actionGroupBuiltin");
  };

  const clearDropMarks = (): void => {
    for (const row of Array.from(list.children)) {
      if (row instanceof HTMLElement) row.classList.remove("drop-before", "drop-after");
    }
  };

  /** 结束拖拽：accept=true 时按 DOM 顺序保存，否则重新渲染还原顺序。 */
  const finishDrag = (accept: boolean): void => {
    const session = drag;
    if (!session) return;
    drag = null;
    list.removeEventListener("pointermove", session.onMove);
    list.removeEventListener("pointerup", session.onUp);
    list.removeEventListener("pointercancel", session.onCancel);
    if (session.handle.hasPointerCapture(session.pointerId)) {
      session.handle.releasePointerCapture(session.pointerId);
    }
    session.row.classList.remove("dragging");
    clearDropMarks();
    if (!accept) {
      render();
      return;
    }
    const next: ActionInfo[] = [];
    for (const node of Array.from(list.children)) {
      const item = node instanceof HTMLElement ? rowItems.get(node) : undefined;
      if (item) next.push(item);
    }
    if (next.length === items.length) items = next;
    void saveOrder();
  };

  /** 在 handle 上按下后进入拖拽：记录行位置，实时用 insertBefore 预览重排。 */
  const startDrag = (row: HTMLElement, handle: HTMLElement, pointerId: number): void => {
    if (drag) return;
    const rects = Array.from(list.children)
      .filter((node): node is HTMLElement => node instanceof HTMLElement)
      .map((node) => {
        const box = node.getBoundingClientRect();
        return { row: node, top: box.top, height: box.height };
      });
    row.classList.add("dragging");

    const onMove = (e: PointerEvent): void => {
      if (e.pointerId !== pointerId) return;
      e.preventDefault();
      const y = e.clientY;
      // 上半区插到该行前，下半区继续向后找
      let target: HTMLElement | null = null;
      for (const entry of rects) {
        if (entry.row === row) continue;
        if (y < entry.top + entry.height / 2) {
          target = entry.row;
          break;
        }
      }
      clearDropMarks();
      if (target) {
        target.classList.add("drop-before");
      } else {
        const tail = [...rects].reverse().find((entry) => entry.row !== row);
        if (tail) tail.row.classList.add("drop-after");
      }
      list.insertBefore(row, target);
    };

    const onUp = (e: PointerEvent): void => {
      if (e.pointerId !== pointerId) return;
      finishDrag(true);
    };

    const onCancel = (e: PointerEvent): void => {
      if (e.pointerId !== pointerId) return;
      finishDrag(false);
    };

    drag = { pointerId, row, handle, rects, onMove, onUp, onCancel };
    list.addEventListener("pointermove", onMove);
    list.addEventListener("pointerup", onUp);
    list.addEventListener("pointercancel", onCancel);
  };

  const saveOrder = async (): Promise<void> => {
    await patch({ actions: { order: items.map((i) => i.id) } });
  };

  const setEnabled = async (item: ActionInfo, value: boolean): Promise<void> => {
    item.enabled = value;
    if (item.group === "ai") {
      // AI 动作的启停由 ai.actions.*.enabled 驱动，不写 disabled 列表
      const kind = item.id.split("::")[1] ?? "";
      await patch({ ai: { actions: { [kind]: { enabled: value } } } });
      return;
    }
    const disabled = new Set(cfg?.actions.disabled ?? []);
    if (value) disabled.delete(item.id);
    else disabled.add(item.id);
    await patch({ actions: { disabled: [...disabled] } });
  };

  const render = (): void => {
    list.innerHTML = "";
    rowItems.clear();
    empty.style.display = items.length === 0 ? "" : "none";
    items.forEach((item) => {
      const row = el("div", "row action-row");
      rowItems.set(row, item);

      const handle = el("span", "drag-handle");
      handle.textContent = "⠿";

      const icon = el("span", "action-icon");

      const main = el("div", "row-main");
      const label = el("div", "label");
      label.textContent = actionTitle(item);
      main.appendChild(label);

      row.append(handle, icon, main, badge(groupLabel(item.group), `badge-${item.group}`));

      if (item.hotkey) {
        const kbd = el("span", "kbd");
        kbd.textContent = item.hotkey.toUpperCase();
        row.appendChild(kbd);
      }

      const toggle = el("label", "toggle");
      const input = el("input");
      input.type = "checkbox";
      input.checked = item.enabled;
      // more 恒启用，不允许关闭
      if (item.id === "builtin::more") input.disabled = true;
      input.addEventListener("change", () => void setEnabled(item, input.checked));
      toggle.append(input, el("span", "slider"));
      row.appendChild(toggle);

      handle.addEventListener("pointerdown", (e: PointerEvent) => {
        if (e.button !== 0) return;
        e.preventDefault();
        handle.setPointerCapture(e.pointerId);
        startDrag(row, handle, e.pointerId);
      });

      list.appendChild(row);
    });
  };

  const resetBtn = button(t("actionsReset"), "btn secondary");
  resetBtn.addEventListener("click", () => {
    void (async () => {
      await patch({ actions: { disabled: [], order: [] } });
      items = await invoke<ActionInfo[]>("get_action_list");
      render();
    })();
  });
  pageEl.appendChild(resetBtn);

  // 列表异步加载，避免阻塞页面渲染
  void (async () => {
    try {
      items = await invoke<ActionInfo[]>("get_action_list");
      render();
    } catch (e) {
      console.error("get_action_list failed", e);
      pageEl.appendChild(note(String(e), "note warn"));
    }
  })();
}

/* ------------------------------------------------------------------ 扩展页 */

function pageExtensions(_c: Config): void {
  pageEl.appendChild(h1(t("navExtensions")));

  const bar = el("div", "btn-row");
  const zipBtn = button(t("extensionsInstallZip"));
  const folderBtn = button(t("extensionsInstallFolder"), "btn secondary");
  bar.append(zipBtn, folderBtn);
  pageEl.appendChild(bar);
  pageEl.appendChild(note(t("extensionsSecurity"), "note warn"));

  const list = el("div", "ext-list");
  pageEl.appendChild(list);

  const install = async (path: string): Promise<void> => {
    try {
      await invoke("install_extension", { path });
      await load();
    } catch (e) {
      console.error("install_extension failed", e);
      alert(`${t("installFailed")}${String(e)}`);
    }
  };

  const load = async (): Promise<void> => {
    try {
      const payload = await invoke<ExtensionsPayload>("get_extensions");
      renderList(payload);
    } catch (e) {
      console.error("get_extensions failed", e);
      list.innerHTML = "";
      list.appendChild(note(String(e), "note warn"));
    }
  };

  const renderList = (payload: ExtensionsPayload): void => {
    list.innerHTML = "";
    if (payload.extensions.length === 0) {
      list.appendChild(note(t("extensionsEmpty"), "note"));
    }
    for (const ext of payload.extensions) {
      const row = el("div", "row ext-row");
      const main = el("div", "row-main");
      const title = el("div", "label");
      title.textContent = ext.name;
      const ver = badge(`v${ext.version}`, "badge-muted");
      ver.style.marginLeft = "8px";
      title.appendChild(ver);
      const desc = el("div", "desc");
      desc.textContent = `${ext.author || ext.id} · ${ext.action_count} ${t("extensionsActionCount")}`;
      main.append(title, desc);

      const toggle = el("label", "toggle");
      const input = el("input");
      input.type = "checkbox";
      input.checked = ext.enabled;
      input.addEventListener("change", () => {
        void (async () => {
          try {
            await invoke("set_extension_enabled", { id: ext.id, enabled: input.checked });
          } catch (e) {
            console.error("set_extension_enabled failed", e);
            input.checked = !input.checked;
          }
        })();
      });
      toggle.append(input, el("span", "slider"));

      const uninstallBtn = button(t("extensionsUninstall"), "btn danger");
      uninstallBtn.addEventListener("click", () => {
        if (!window.confirm(fill("extensionsConfirmUninstall", { name: ext.name }))) return;
        void (async () => {
          try {
            await invoke("uninstall_extension", { id: ext.id });
            await load();
          } catch (e) {
            console.error("uninstall_extension failed", e);
            alert(`${t("uninstallFailed")}${String(e)}`);
          }
        })();
      });

      row.append(main, toggle, uninstallBtn);
      list.appendChild(row);
    }

    if (payload.errors.length > 0) {
      const box = el("div", "ext-errors");
      box.appendChild(groupTitle("extensionsLoadErrors"));
      for (const [dir, reason] of payload.errors) {
        const line = el("div", "ext-error");
        line.textContent = `${dir}：${reason}`;
        box.appendChild(line);
      }
      list.appendChild(box);
    }
  };

  zipBtn.addEventListener("click", () => {
    void (async () => {
      const picked = await open({
        filters: [{ name: t("extensionsZipFilter"), extensions: ["zip"] }],
        multiple: false,
      });
      if (typeof picked === "string") await install(picked);
    })();
  });

  folderBtn.addEventListener("click", () => {
    void (async () => {
      const picked = await open({ directory: true, multiple: false });
      if (typeof picked === "string") await install(picked);
    })();
  });

  // 窗口级真实路径拖放（webview 的 dataTransfer 拿不到路径）
  zipInstaller = (path: string) => void install(path);

  void load();
}

/* ------------------------------------------------------------------ 排除规则页 */

function pageExclusions(_c: Config): void {
  pageEl.appendChild(h1(t("navExclusions")));
  pageEl.appendChild(note(t("exclusionsHint"), "note"));

  const inputRow = el("div", "btn-row");
  const input = el("input");
  input.type = "text";
  input.placeholder = t("exclusionsPlaceholder");
  input.className = "grow";
  const addBtn = button(t("exclusionsAdd"));
  inputRow.append(input, addBtn);
  pageEl.appendChild(inputRow);

  const list = el("div", "ext-list");
  pageEl.appendChild(list);

  pageEl.appendChild(groupTitle("exclusionsRecent"));
  const chips = el("div", "chips");
  pageEl.appendChild(chips);

  const excluded = (): string[] => cfg?.excluded_apps ?? [];

  const addApp = async (raw: string): Promise<void> => {
    const name = raw.trim().toLowerCase();
    if (!name) return;
    const cur = excluded();
    if (cur.includes(name)) return;
    await patch({ excluded_apps: [...cur, name] });
    input.value = "";
    renderAll();
  };

  const removeApp = async (name: string): Promise<void> => {
    await patch({ excluded_apps: excluded().filter((a) => a !== name) });
    renderAll();
  };

  const renderList = (): void => {
    list.innerHTML = "";
    const apps = excluded();
    if (apps.length === 0) {
      list.appendChild(note(t("exclusionsEmpty"), "note"));
      return;
    }
    for (const app of apps) {
      const row = el("div", "row");
      const main = el("div", "row-main");
      const label = el("div", "label");
      label.textContent = app;
      main.appendChild(label);
      const removeBtn = button(t("exclusionsRemove"), "btn danger");
      removeBtn.addEventListener("click", () => void removeApp(app));
      row.append(main, removeBtn);
      list.appendChild(row);
    }
  };

  addBtn.addEventListener("click", () => {
    if (!input.value.trim()) {
      alert(t("exclusionsInvalid"));
      return;
    }
    void addApp(input.value);
  });
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      if (!input.value.trim()) return;
      void addApp(input.value);
    }
  });

  const renderRecent = async (): Promise<void> => {
    chips.innerHTML = "";
    try {
      const recent = await invoke<string[]>("get_recent_apps");
      if (recent.length === 0) {
        chips.appendChild(note(t("exclusionsRecentEmpty"), "note"));
        return;
      }
      const current = excluded();
      for (const app of recent) {
        const chip = el("button", "chip");
        chip.type = "button";
        chip.textContent = app;
        if (current.includes(app.toLowerCase())) {
          chip.classList.add("chip-disabled");
          chip.disabled = true;
        } else {
          chip.addEventListener("click", () => void addApp(app));
        }
        chips.appendChild(chip);
      }
    } catch (e) {
      console.error("get_recent_apps failed", e);
    }
  };

  renderList();
  void renderRecent();
}

/* ------------------------------------------------------------------ AI 页 */

const AI_KINDS: { key: AiKindKey; labelKey: string }[] = [
  { key: "translate", labelKey: "aiActTranslate" },
  { key: "polish", labelKey: "aiActPolish" },
  { key: "explain", labelKey: "aiActExplain" },
  { key: "summarize", labelKey: "aiActSummarize" },
];

const TARGET_LANGS: { value: string; labelKey: string }[] = [
  { value: "auto", labelKey: "langAuto" },
  { value: "zh", labelKey: "langZh" },
  { value: "en", labelKey: "langEn" },
  { value: "ja", labelKey: "langJa" },
  { value: "ko", labelKey: "langKo" },
  { value: "fr", labelKey: "langFr" },
  { value: "de", labelKey: "langDe" },
];

function pageAi(c: Config): void {
  pageEl.appendChild(h1(t("navAi")));

  const providers: AiProvider[] = c.ai.providers;
  pageEl.appendChild(groupTitle("aiProvidersSection"));
  const providerBox = el("div", "provider-list");
  pageEl.appendChild(providerBox);

  if (providers.length === 0) {
    providerBox.appendChild(note(t("aiNoProviders"), "note"));
  }

  const addProviderBtn = button(t("aiAddProvider"), "btn secondary");
  addProviderBtn.addEventListener("click", () => {
    providerBox.appendChild(providerCard(blankProvider(), false));
  });
  pageEl.appendChild(addProviderBtn);

  const providerCard = (draft: AiProvider, saved: boolean): HTMLElement => {
    const card = el("div", "card");

    const head = el("div", "card-head");
    const title = el("div", "label");
    title.textContent = draft.name || draft.id || t("aiAddProvider");
    head.appendChild(title);

    const removeBtn = button(t("aiDelete"), "btn danger");
    removeBtn.style.display = saved ? "" : "none";
    head.appendChild(removeBtn);

    const nameRow = fieldRow(t("aiName"));
    const nameInput = el("input");
    nameInput.type = "text";
    nameInput.className = "grow";
    nameInput.value = draft.name;
    nameInput.addEventListener("input", () => {
      draft.name = nameInput.value;
      title.textContent = draft.name || draft.id || t("aiAddProvider");
    });
    nameRow.appendChild(nameInput);

    const urlRow = fieldRow(t("aiBaseUrl"));
    const urlInput = el("input");
    urlInput.type = "text";
    urlInput.className = "grow";
    urlInput.placeholder = "https://api.openai.com/v1";
    urlInput.value = draft.base_url;
    urlInput.addEventListener("input", () => {
      draft.base_url = urlInput.value;
    });
    urlRow.appendChild(urlInput);

    const modelsRow = fieldRow(t("aiModels"));
    const chips = el("div", "chips");
    const modelInput = el("input");
    modelInput.type = "text";
    modelInput.className = "model-input";
    modelInput.placeholder = "gpt-4o-mini";
    const addModelBtn = button(t("aiAddModel"), "btn secondary");

    const renderChips = (): void => {
      chips.innerHTML = "";
      for (const model of draft.models) {
        const chip = el("span", "chip chip-static");
        chip.textContent = model;
        const x = el("button", "chip-x");
        x.type = "button";
        x.textContent = "×";
        x.addEventListener("click", () => {
          draft.models = draft.models.filter((m) => m !== model);
          renderChips();
        });
        chip.appendChild(x);
        chips.appendChild(chip);
      }
    };
    const addModel = (): void => {
      const m = modelInput.value.trim();
      if (!m || draft.models.includes(m)) return;
      draft.models.push(m);
      modelInput.value = "";
      renderChips();
    };
    addModelBtn.addEventListener("click", addModel);
    modelInput.addEventListener("keydown", (e) => {
      if (e.key === "Enter") {
        e.preventDefault();
        addModel();
      }
    });
    renderChips();
    modelsRow.append(chips, modelInput, addModelBtn);

    const keyRow = fieldRow(t("aiApiKey"));
    const keyInput = el("input");
    keyInput.type = "password";
    keyInput.className = "grow";
    keyInput.autocomplete = "off";
    keyInput.placeholder = t("aiKeyMissing");
    keyRow.appendChild(keyInput);

    const actions = el("div", "card-actions");
    const testBtn = button(t("aiTest"), "btn secondary");
    const result = el("span", "test-result");
    const saveBtn = button(t("aiSave"));
    actions.append(testBtn, result, saveBtn);

    if (draft.id) {
      void invoke<boolean>("has_ai_key", { providerId: draft.id })
        .then((has) => {
          keyInput.placeholder = has ? t("aiKeySaved") : t("aiKeyMissing");
        })
        .catch((e) => console.error("has_ai_key failed", e));
    }

    testBtn.addEventListener("click", () => {
      void (async () => {
        if (!draft.id) {
          result.textContent = t("aiSaveFirst");
          result.className = "test-result err";
          return;
        }
        const model = draft.models[0] ?? "";
        result.textContent = t("aiTesting");
        result.className = "test-result";
        try {
          await invoke<string>("test_ai_provider", { providerId: draft.id, model });
          result.textContent = `✓ ${t("aiTestOk")}`;
          result.className = "test-result ok";
        } catch (e) {
          result.textContent = `✗ ${t("aiTestFail")}${String(e)}`;
          result.className = "test-result err";
        }
      })();
    });

    saveBtn.addEventListener("click", () => {
      void (async () => {
        const key = keyInput.value.trim();
        try {
          await invoke("save_ai_provider", {
            provider: {
              id: draft.id,
              name: draft.name,
              base_url: draft.base_url,
              api_key: key === "" ? null : key,
              models: draft.models,
            },
          });
          await reloadConfig();
          renderPage();
        } catch (e) {
          console.error("save_ai_provider failed", e);
          alert(String(e));
        }
      })();
    });

    removeBtn.addEventListener("click", () => {
      if (!window.confirm(fill("aiConfirmDelete", { name: draft.name || draft.id }))) return;
      void (async () => {
        try {
          await invoke("delete_ai_provider", { id: draft.id });
          await reloadConfig();
          renderPage();
        } catch (e) {
          console.error("delete_ai_provider failed", e);
          alert(String(e));
        }
      })();
    });

    card.append(head, nameRow, urlRow, modelsRow, keyRow, actions);
    return card;
  };

  for (const p of providers) {
    providerBox.appendChild(providerCard({ ...p, models: [...p.models] }, true));
  }

  /* ------------------------------- AI 动作配置 */
  pageEl.appendChild(groupTitle("aiActionsSection"));
  const actionBox = el("div", "ai-actions");
  pageEl.appendChild(actionBox);

  if (providers.length === 0) {
    actionBox.appendChild(note(t("aiNoProviders"), "note"));
  }

  for (const { key, labelKey } of AI_KINDS) {
    const ac = c.ai.actions[key];
    const card = el("div", "card ai-card");

    const head = el("div", "card-head");
    const label = el("div", "label");
    label.textContent = t(labelKey);
    head.appendChild(label);

    const toggle = el("label", "toggle");
    const toggleInput = el("input");
    toggleInput.type = "checkbox";
    toggleInput.checked = ac.enabled;
    toggleInput.addEventListener("change", () => {
      void patch({ ai: { actions: { [key]: { enabled: toggleInput.checked } } } });
    });
    toggle.append(toggleInput, el("span", "slider"));
    head.appendChild(toggle);

    const fields = el("div", "field-grid");

    const providerRow = fieldRow(t("aiProvider"));
    const providerSelect = el("select");
    providerSelect.className = "grow";
    const noneOpt = el("option");
    noneOpt.value = "";
    noneOpt.textContent = t("aiProviderNone");
    providerSelect.appendChild(noneOpt);
    for (const p of providers) {
      const opt = el("option");
      opt.value = p.id;
      opt.textContent = p.name || p.id;
      if (p.id === ac.provider_id) opt.selected = true;
      providerSelect.appendChild(opt);
    }

    const modelRow = fieldRow(t("aiModel"));
    const modelSelect = el("select");
    modelSelect.className = "grow";

    const fillModels = (providerId: string, selected: string): void => {
      modelSelect.innerHTML = "";
      const provider = providers.find((p) => p.id === providerId);
      const models = provider ? provider.models : [];
      if (models.length === 0 || !selected) {
        const none = el("option");
        none.value = "";
        none.textContent = t("aiModelNone");
        modelSelect.appendChild(none);
      }
      for (const m of models) {
        const opt = el("option");
        opt.value = m;
        opt.textContent = m;
        if (m === selected) opt.selected = true;
        modelSelect.appendChild(opt);
      }
      modelSelect.value = selected;
    };
    fillModels(ac.provider_id, ac.model);

    providerSelect.addEventListener("change", () => {
      void (async () => {
        const pid = providerSelect.value;
        await patch({ ai: { actions: { [key]: { provider_id: pid, model: "" } } } });
        fillModels(pid, "");
      })();
    });
    modelSelect.addEventListener("change", () => {
      void patch({ ai: { actions: { [key]: { model: modelSelect.value } } } });
    });

    providerRow.appendChild(providerSelect);
    modelRow.appendChild(modelSelect);
    fields.append(providerRow, modelRow);

    if (key === "translate") {
      const langRow = fieldRow(t("aiTargetLang"));
      const langSelect = el("select");
      langSelect.className = "grow";
      for (const lang of TARGET_LANGS) {
        const opt = el("option");
        opt.value = lang.value;
        opt.textContent = t(lang.labelKey);
        if (lang.value === ac.target_lang) opt.selected = true;
        langSelect.appendChild(opt);
      }
      langSelect.addEventListener("change", () => {
        void patch({ ai: { actions: { [key]: { target_lang: langSelect.value } } } });
      });
      langRow.appendChild(langSelect);
      fields.appendChild(langRow);
    }

    const adv = el("details", "advanced");
    const summary = el("summary");
    summary.textContent = t("aiAdvanced");
    const prompt = el("textarea");
    prompt.rows = 4;
    prompt.placeholder = t("aiPromptOverride");
    prompt.value = ac.prompt_override;
    prompt.addEventListener("change", () => {
      void patch({ ai: { actions: { [key]: { prompt_override: prompt.value } } } });
    });
    adv.append(summary, prompt);

    card.append(head, fields, adv);
    actionBox.appendChild(card);
  }
}

function blankProvider(): AiProvider {
  return { id: "", name: "", base_url: "", models: [] };
}

/** 表单行：左侧标签 + 右侧控件。 */
function fieldRow(labelText: string): HTMLElement {
  const row = el("div", "field-row");
  const label = el("span", "field-label");
  label.textContent = labelText;
  row.appendChild(label);
  return row;
}

/* ------------------------------------------------------------------ 关于页 */

function pageAbout(_c: Config): void {
  pageEl.appendChild(h1(t("navAbout")));

  const infoRow = el("div", "row");
  const infoMain = el("div", "row-main");
  const infoLabel = el("div", "label");
  infoLabel.textContent = "popx";
  const infoDesc = el("div", "desc");
  infoDesc.textContent = "—";
  infoMain.append(infoLabel, infoDesc);
  infoRow.appendChild(infoMain);
  pageEl.appendChild(infoRow);

  void invoke<{ name: string; version: string }>("get_app_info")
    .then((info) => {
      infoLabel.textContent = info.name;
      infoDesc.textContent = `${t("aboutVersion")} ${info.version}`;
    })
    .catch((e) => console.error("get_app_info failed", e));

  const autostartRow = el("div", "row");
  const autoMain = el("div", "row-main");
  const autoLabel = el("div", "label");
  autoLabel.textContent = t("aboutAutostart");
  autoMain.appendChild(autoLabel);
  const autoToggle = el("label", "toggle");
  const autoInput = el("input");
  autoInput.type = "checkbox";
  autoInput.disabled = true;
  autoInput.addEventListener("change", () => {
    void (async () => {
      try {
        await invoke("set_autostart", { enabled: autoInput.checked });
      } catch (e) {
        console.error("set_autostart failed", e);
        autoInput.checked = !autoInput.checked;
      }
    })();
  });
  autoToggle.append(autoInput, el("span", "slider"));
  autostartRow.append(autoMain, autoToggle);
  pageEl.appendChild(autostartRow);

  void invoke<boolean>("get_autostart")
    .then((enabled) => {
      autoInput.checked = enabled;
      autoInput.disabled = false;
    })
    .catch((e) => {
      console.error("get_autostart failed", e);
      autoInput.disabled = false;
    });

  const logRow = el("div", "row");
  const logMain = el("div", "row-main");
  const logLabel = el("div", "label");
  logLabel.textContent = t("aboutLogDir");
  logMain.appendChild(logLabel);
  const logBtn = button(t("aboutOpen"), "btn secondary");
  logBtn.addEventListener("click", () => {
    void invoke("open_log_dir").catch((e) => console.error("open_log_dir failed", e));
  });
  logRow.append(logMain, logBtn);
  pageEl.appendChild(logRow);

  /* ------------------------------- 诊断面板 */
  pageEl.appendChild(groupTitle("aboutDiagnostics"));
  const diagBox = el("div", "diag");
  pageEl.appendChild(diagBox);
  const refreshBtn = button(t("aboutRefresh"), "btn secondary");
  pageEl.appendChild(refreshBtn);

  const statusLabel = (status: string): string => {
    if (status === "allow") return t("diagStatusAllow");
    if (status === "disabled") return t("diagStatusDisabled");
    if (status === "no-window") return t("diagStatusNoWindow");
    return t("diagStatusExcluded");
  };
  const statusClass = (status: string): string => {
    if (status === "allow") return "ok";
    if (status === "no-window" || status === "disabled") return "warn";
    return "err";
  };

  const renderDiag = (d: Diagnostics): void => {
    diagBox.innerHTML = "";

    const fgRow = el("div", "diag-line");
    const fgLabel = el("span", "field-label");
    fgLabel.textContent = t("aboutForeground");
    const fgValue = el("span", "diag-value");
    if (d.foreground) {
      fgValue.textContent = `${d.foreground.exe} · ${t("aboutClass")} ${d.foreground.class || "-"}`;
    } else {
      fgValue.textContent = t("aboutForegroundNone");
    }
    fgRow.append(fgLabel, fgValue);

    const stRow = el("div", "diag-line");
    const stLabel = el("span", "field-label");
    stLabel.textContent = t("aboutStatus");
    const stValue = el("span", "diag-value");
    stValue.append(badge(statusLabel(d.status), `badge-${statusClass(d.status)}`));
    const raw = el("span", "diag-raw");
    raw.textContent = d.status;
    stValue.appendChild(raw);
    stRow.append(stLabel, stValue);

    diagBox.append(fgRow, stRow);

    const table = el("table", "diag-table");
    const thead = el("thead");
    const headRow = el("tr");
    for (const key of ["colTime", "colProcess", "colOutcome"]) {
      const th = el("th");
      th.textContent = t(key);
      headRow.appendChild(th);
    }
    thead.appendChild(headRow);
    const tbody = el("tbody");
    if (d.triggers.length === 0) {
      const tr = el("tr");
      const td = el("td");
      td.colSpan = 3;
      td.className = "diag-empty";
      td.textContent = t("aboutNoTriggers");
      tr.appendChild(td);
      tbody.appendChild(tr);
    }
    for (const rec of d.triggers) {
      const tr = el("tr");
      for (const value of [rec.time, rec.process, rec.outcome]) {
        const td = el("td");
        td.textContent = value;
        tr.appendChild(td);
      }
      tbody.appendChild(tr);
    }
    table.append(thead, tbody);
    diagBox.appendChild(table);
  };

  const refreshDiag = async (): Promise<void> => {
    try {
      const d = await invoke<Diagnostics>("get_diagnostics");
      renderDiag(d);
    } catch (e) {
      console.error("get_diagnostics failed", e);
      diagBox.innerHTML = "";
      diagBox.appendChild(note(String(e), "note warn"));
    }
  };
  refreshBtn.addEventListener("click", () => void refreshDiag());
  void refreshDiag();

  pageEl.appendChild(note(t("aboutRepo"), "note"));
}

/* ------------------------------------------------------------------ 启动 */

function onConfigChanged(next: Config): void {
  applyTheme(next.appearance.theme);
  const langChanged = next.language !== (cfg ? cfg.language : null);
  cfg = next;
  if (langChanged) {
    initLang(next.language);
    renderAll();
  }
}

async function main(): Promise<void> {
  try {
    const loaded = await invoke<Config>("get_config");
    cfg = loaded;
    initLang(loaded.language);
    applyTheme(loaded.appearance.theme);
  } catch (e) {
    console.error("get_config failed", e);
  }

  currentPage = parseHash();
  if (!location.hash) history.replaceState(null, "", `#${currentPage}`);
  renderAll();

  window.addEventListener("hashchange", route);
  await listen<Config>("config://changed", (ev) => onConfigChanged(ev.payload));
  await listen("extensions://changed", () => {
    if (currentPage === "extensions") renderPage();
  });

  // 窗口级文件拖放：webview 的 drop 事件拿不到真实路径，必须走 Tauri 的拖放事件
  try {
    const win = getCurrentWindow();
    await win.onDragDropEvent((event) => {
      const payload = event.payload;
      if (payload.type !== "drop") return;
      if (currentPage !== "extensions" || !zipInstaller) return;
      const zip = payload.paths.find((p) => p.toLowerCase().endsWith(".zip"));
      if (zip) zipInstaller(zip);
    });
  } catch (e) {
    console.error("onDragDropEvent failed", e);
  }
}

void main();
