import { listen } from "@tauri-apps/api/event";
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { PhysicalSize } from "@tauri-apps/api/dpi";

interface ActionDef {
  id: string;
  icon: string;
  title: string;
  hotkey?: string | null;
}

interface ShowPayload {
  actions: ActionDef[];
  theme: string;
  layout: string;
  iconSize: string;
  animation: boolean;
  keyboardMode: boolean;
  highlight: number;
  selection: {
    isUrl: boolean;
    isEmail: boolean;
    isFilePath: boolean;
    clipboardHasText: boolean;
  };
}

interface HighlightPayload {
  index: number;
}

// 单色线性图标（currentColor）
const ICONS: Record<string, string> = {
  copy: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15V5a2 2 0 0 1 2-2h8"/></svg>`,
  cut: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="6" cy="18" r="2.5"/><circle cx="6" cy="6" r="2.5"/><line x1="8.2" y1="16.6" x2="20" y2="6"/><line x1="8.2" y1="7.4" x2="20" y2="18"/></svg>`,
  paste: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="5" y="4" width="14" height="17" rx="2"/><rect x="9" y="2.5" width="6" height="3.5" rx="1"/></svg>`,
  search: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="7"/><line x1="16.5" y1="16.5" x2="21" y2="21"/></svg>`,
  link: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M10 13a5 5 0 0 0 7 0l2.5-2.5a5 5 0 0 0-7-7L11 5"/><path d="M14 11a5 5 0 0 0-7 0L4.5 13.5a5 5 0 0 0 7 7L13 19"/></svg>`,
  folder: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/></svg>`,
  mail: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="3" y="5" width="18" height="14" rx="2"/><path d="M3 7l9 6 9-6"/></svg>`,
  upper: `<svg viewBox="0 0 24 24"><text x="12" y="17" text-anchor="middle" font-size="14" font-weight="600" fill="currentColor" stroke="none">A</text></svg>`,
  lower: `<svg viewBox="0 0 24 24"><text x="12" y="17" text-anchor="middle" font-size="14" font-weight="600" fill="currentColor" stroke="none">a</text></svg>`,
  title: `<svg viewBox="0 0 24 24"><text x="12" y="17" text-anchor="middle" font-size="11" font-weight="600" fill="currentColor" stroke="none">Aa</text></svg>`,
  more: `<svg viewBox="0 0 24 24" fill="currentColor" stroke="none"><circle cx="5" cy="12" r="1.5"/><circle cx="12" cy="12" r="1.5"/><circle cx="19" cy="12" r="1.5"/></svg>`,
  // AI 动作
  "ai-translate": `<svg viewBox="0 0 24 24"><text x="6" y="17" text-anchor="middle" font-size="11" font-weight="600" fill="currentColor" stroke="none">文</text><text x="17" y="17" text-anchor="middle" font-size="11" font-weight="600" fill="currentColor" stroke="none">A</text></svg>`,
  "ai-polish": `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 3l2.2 5.3L19.5 10l-5.3 2.2L12 17.5l-2.2-5.3L4.5 10l5.3-1.7z"/><path d="M18.5 16.5l.9 2.1 2.1.9-2.1.9-.9 2.1-.9-2.1-2.1-.9 2.1-.9z"/></svg>`,
  "ai-explain": `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M4 6a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-6l-5 4v-4H6a2 2 0 0 1-2-2z"/></svg>`,
  "ai-summarize": `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><line x1="4" y1="6" x2="20" y2="6"/><line x1="4" y1="12" x2="20" y2="12"/><line x1="4" y1="18" x2="13" y2="18"/></svg>`,
  // 扩展未提供图标时的通用图标（四方块）
  ext: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="4" y="4" width="7" height="7" rx="1.5"/><rect x="13" y="4" width="7" height="7" rx="1.5"/><rect x="4" y="13" width="7" height="7" rx="1.5"/><rect x="13" y="13" width="7" height="7" rx="1.5"/></svg>`,
};

const bar = document.getElementById("bar") as HTMLDivElement;

/** 动作槽位与窗口内边距（与 Rust 侧 ACTION_SLOT / BAR_PADDING 保持一致）。 */
const ACTION_SLOT = 36;
const BAR_PADDING = 8;
const BAR_HEIGHT = 44;
/** 折叠模式默认显示的动作数。 */
const COLLAPSED_COUNT = 5;

/** 最近一次 show 的负载（展开时用它重渲染 / 重算窗口宽度）。 */
let current: ShowPayload | null = null;
/** 折叠状态：每次 popup://show 重置为 true。 */
let collapsed = true;

async function main() {
  await listen<ShowPayload>("popup://show", (ev) => show(ev.payload));
  await listen<HighlightPayload>("popup://highlight", (ev) => setHighlight(ev.payload.index));
}

function show(p: ShowPayload) {
  current = p;
  collapsed = true;
  render();
}

/** 键盘模式高亮：只保留一个 .active。 */
function setHighlight(index: number) {
  const items = bar.querySelectorAll<HTMLButtonElement>(".action");
  items.forEach((el, i) => el.classList.toggle("active", i === index));
}

/** 折叠模式下是否有被隐藏的动作。 */
function isCollapsedOverflow(p: ShowPayload): boolean {
  return p.layout === "collapsing" && collapsed && p.actions.length > COLLAPSED_COUNT;
}

function makeButton(a: ActionDef): HTMLButtonElement {
  const btn = document.createElement("button");
  btn.className = "action";
  btn.title = a.title;
  if (a.icon.includes("/") || a.icon.includes("\\")) {
    // 扩展图标：绝对路径 → asset 协议 URL
    const img = document.createElement("img");
    img.className = "icon-img";
    img.src = convertFileSrc(a.icon);
    btn.appendChild(img);
  } else {
    btn.innerHTML = ICONS[a.icon] ?? "";
  }
  if (a.hotkey) {
    const kbd = document.createElement("span");
    kbd.className = "kbd";
    kbd.textContent = a.hotkey.toUpperCase();
    btn.appendChild(kbd);
  }
  btn.onclick = (e) => {
    e.stopPropagation();
    invoke("run_action", { id: a.id }).catch(console.error);
  };
  return btn;
}

function render() {
  const p = current;
  if (!p) return;

  bar.className = "bar";
  if (p.layout === "vertical") bar.classList.add("vertical");
  if (p.layout === "collapsing") bar.classList.add("collapsing");
  bar.dataset.size = p.iconSize;

  const overflow = isCollapsedOverflow(p);
  const visible = overflow ? p.actions.slice(0, COLLAPSED_COUNT) : p.actions;

  bar.innerHTML = "";
  for (const a of visible) {
    bar.appendChild(makeButton(a));
  }
  if (overflow) {
    // 展开按钮复用 "more" 图标；展开后窗口变宽，无需收起按钮（点外部自然消失）
    const btn = document.createElement("button");
    btn.className = "action expand";
    btn.title = "...";
    btn.innerHTML = ICONS.more ?? "";
    btn.onclick = (e) => {
      e.stopPropagation();
      expand();
    };
    bar.appendChild(btn);
  }

  // 动画类：移除后强制重排再添加，保证每次都播
  bar.classList.remove("animate");
  if (p.animation) {
    void bar.offsetWidth;
    bar.classList.add("animate");
  }
}

/** 折叠 → 展开：渲染全部动作，并把窗口宽度拉到整条。 */
function expand(): void {
  if (!current) return;
  collapsed = false;
  render();
  const w = BAR_PADDING + current.actions.length * ACTION_SLOT;
  getCurrentWindow()
    .setSize(new PhysicalSize(w, BAR_HEIGHT))
    .catch(console.error);
}

main();
