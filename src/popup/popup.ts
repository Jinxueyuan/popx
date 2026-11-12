import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";

interface ActionDef {
  id: string;
  icon: string;
  title: string;
}

interface ShowPayload {
  actions: ActionDef[];
  theme: string;
  layout: string;
  iconSize: string;
  animation: boolean;
  selection: {
    isUrl: boolean;
    isEmail: boolean;
    isFilePath: boolean;
    clipboardHasText: boolean;
  };
}

// 单色线性图标（currentColor），M3 硬编码三个动作
const ICONS: Record<string, string> = {
  copy: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="11" height="11" rx="2"/><path d="M5 15V5a2 2 0 0 1 2-2h8"/></svg>`,
  search: `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="11" cy="11" r="7"/><line x1="16.5" y1="16.5" x2="21" y2="21"/></svg>`,
  more: `<svg viewBox="0 0 24 24" fill="currentColor" stroke="none"><circle cx="5" cy="12" r="1.5"/><circle cx="12" cy="12" r="1.5"/><circle cx="19" cy="12" r="1.5"/></svg>`,
};

const bar = document.getElementById("bar") as HTMLDivElement;

async function main() {
  await listen<ShowPayload>("popup://show", (ev) => render(ev.payload));
}

function render(p: ShowPayload) {
  bar.innerHTML = "";
  for (const a of p.actions) {
    const btn = document.createElement("button");
    btn.className = "action";
    btn.title = a.title;
    btn.innerHTML = ICONS[a.icon] ?? "";
    btn.onclick = (e) => {
      e.stopPropagation();
      invoke("run_action", { id: a.id }).catch(console.error);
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

main();
