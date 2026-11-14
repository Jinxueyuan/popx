import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";

interface PanelPayload {
  state: "loading" | "result" | "error";
  title: string;
  text?: string;
  error?: string;
}

const panel = document.getElementById("panel") as HTMLDivElement;
const titleEl = document.getElementById("panel-title") as HTMLDivElement;
const bodyEl = document.getElementById("panel-body") as HTMLDivElement;
const actionsEl = document.getElementById("panel-actions") as HTMLDivElement;

async function main() {
  await listen<PanelPayload>("ai-panel://show", (ev) => render(ev.payload));
}

function render(p: PanelPayload) {
  panel.dataset.state = p.state;
  titleEl.textContent = p.title;
  actionsEl.innerHTML = "";
  bodyEl.classList.toggle("error", p.state === "error");

  if (p.state === "loading") {
    bodyEl.innerHTML = `<div class="spinner"></div>`;
  } else if (p.state === "result") {
    bodyEl.textContent = p.text ?? "";
    mkBtn("复制", () => invoke("ai_copy_result").catch(console.error));
    mkBtn("替换原文", () => invoke("ai_replace_selection").catch(console.error));
    mkBtn("重试", () => invoke("ai_retry").catch(console.error));
  } else {
    bodyEl.textContent = p.error ?? "未知错误";
    mkBtn("重试", () => invoke("ai_retry").catch(console.error));
  }

  mkBtn("关闭", () => invoke("hide_ai_panel").catch(console.error));
}

function mkBtn(label: string, fn: () => void) {
  const b = document.createElement("button");
  b.textContent = label;
  b.onclick = fn;
  actionsEl.appendChild(b);
}

main();
