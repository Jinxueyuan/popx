/**
 * 主题：把配置里的 "auto" / "light" / "dark" 落到 <html data-theme="light|dark">。
 * auto 时跟随系统，并监听系统主题变化实时更新。
 */

const media = window.matchMedia("(prefers-color-scheme: dark)");

/** 最近一次请求的主题（auto 时系统变化后需要重算）。 */
let requested = "auto";

function resolve(theme: string): "light" | "dark" {
  if (theme === "light" || theme === "dark") {
    return theme;
  }
  return media.matches ? "dark" : "light";
}

export function applyTheme(theme: string): void {
  requested = theme;
  document.documentElement.dataset.theme = resolve(theme);
}

media.addEventListener("change", () => {
  if (requested === "auto") {
    document.documentElement.dataset.theme = resolve(requested);
  }
});
