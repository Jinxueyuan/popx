import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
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

interface Config {
  enabled: boolean;
  language: string;
  trigger: TriggerCfg;
  clipboard: ClipboardCfg;
  appearance: AppearanceCfg;
  hotkey: HotkeyCfg;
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

interface PageDef {
  id: PageId;
  stub?: boolean;
}

const PAGES: PageDef[] = [
  { id: "general" },
  { id: "design" },
  { id: "actions", stub: true },
  { id: "extensions", stub: true },
  { id: "exclusions", stub: true },
  { id: "ai", stub: true },
  { id: "about", stub: true },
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

/** 开关行。 */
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

/* ------------------------------------------------------------------ 导航 / 路由 */

function parseHash(): PageId {
  const raw = location.hash.replace(/^#\/?/, "").toLowerCase();
  const found = PAGES.find((p) => p.id === raw);
  return found ? found.id : "general";
}

function renderNav(): void {
  navEl.innerHTML = "";
  for (const page of PAGES) {
    const item = el("div", "nav-item");
    item.textContent = t(NAV_KEYS[page.id]);
    if (page.id === currentPage) item.classList.add("active");
    item.addEventListener("click", () => {
      location.hash = page.id;
    });
    navEl.appendChild(item);
  }
}

function renderStub(id: PageId): void {
  pageEl.appendChild(h1(t(NAV_KEYS[id])));
  const note = el("div", "stub");
  note.textContent = t("stubNote");
  pageEl.appendChild(note);
}

function renderPage(): void {
  pageEl.innerHTML = "";
  const def = PAGES.find((p) => p.id === currentPage);
  if (!def) return;
  if (def.stub || !cfg) {
    renderStub(def.id);
    return;
  }
  if (def.id === "general") renderGeneral(cfg);
  else if (def.id === "design") renderDesign(cfg);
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
}

void main();
