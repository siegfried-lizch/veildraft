// 清除浏览器痕迹：拦截刷新、查找、缩放、打印、非文本区右键与默认拖放跳转。
// 只在应用窗口内生效，绝不注册系统级热键，也不监听剪贴板。

export interface KeyLike {
  key: string;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  altKey: boolean;
}

/** 浏览器自带的刷新、查找、缩放、打印、查看源码与开发者工具快捷键。 */
export function isBrowserShortcut(e: KeyLike): boolean {
  const key = e.key.toLowerCase();
  if (key === "f5" || key === "f3" || key === "f12" || key === "browserback" || key === "browserforward") return true;
  const mod = e.ctrlKey || e.metaKey;
  if (!mod) return e.altKey && (key === "arrowleft" || key === "arrowright");
  return ["r", "f", "g", "p", "u", "s", "+", "=", "-", "_", "0", "j"].includes(key) || (e.shiftKey && ["i", "c"].includes(key));
}

/** 查找快捷键改路由到当前页面的组件内过滤框。 */
export function isFindShortcut(e: KeyLike): boolean {
  return (e.ctrlKey || e.metaKey) && !e.altKey && e.key.toLowerCase() === "f";
}

const onMac = () => typeof navigator !== "undefined" && /Mac/i.test(navigator.platform ?? "");

/** 悬停提示里的快捷键写法：Windows 写 Ctrl+Shift+O，macOS 写 ⇧⌘O。 */
export function keyHint(combo: string, mac = onMac()): string {
  if (!mac) return combo;
  const keys = combo.split("+");
  const last = keys.pop()!;
  const mark = { Alt: "⌥", Shift: "⇧", Ctrl: "⌘" } as const;
  const mods = (Object.keys(mark) as Array<keyof typeof mark>).filter((k) => keys.includes(k)).map((k) => mark[k]);
  return mods.join("") + (last === "Enter" ? "↩" : last);
}

interface ClosestLike {
  closest(selector: string): unknown;
}

export const TEXT_ZONE = 'input, textarea, [contenteditable="true"], [data-selectable="true"]';

/** 只有输入框与可选中文本区保留基础右键菜单。 */
export function allowsContextMenu(target: ClosestLike | null): boolean {
  return !!target && !!target.closest(TEXT_ZONE);
}

export const FIND_EVENT = "veildraft:find";
/** Ctrl/Cmd+Shift+F：摘要与「查看全文补漏」之间切换。 */
export const FULLTEXT_EVENT = "veildraft:fulltext";
/** 在「处理」页拖入 .veildraft-pack 时转交项目栏打开「导入交接包」。 */
export const IMPORT_PACK_EVENT = "veildraft:import-pack";

export function installShellGuards(win: Window): () => void {
  const doc = win.document;
  const onKey = (e: KeyboardEvent) => {
    if (!isBrowserShortcut(e)) return;
    // 输入框里的 Ctrl+Z/C/V/X/A 不在拦截范围；这里只拦浏览器级动作。
    e.preventDefault();
    if (isFindShortcut(e)) win.dispatchEvent(new CustomEvent(e.shiftKey ? FULLTEXT_EVENT : FIND_EVENT));
  };
  const onWheel = (e: WheelEvent) => {
    if (e.ctrlKey || e.metaKey) e.preventDefault();
  };
  const onMenu = (e: MouseEvent) => {
    const t = e.target as Element | null;
    if (!allowsContextMenu(t && typeof t.closest === "function" ? t : null)) e.preventDefault();
  };
  const onDrag = (e: DragEvent) => e.preventDefault();
  win.addEventListener("keydown", onKey, true);
  win.addEventListener("wheel", onWheel, { passive: false, capture: true });
  doc.addEventListener("contextmenu", onMenu);
  win.addEventListener("dragover", onDrag);
  win.addEventListener("drop", onDrag);
  return () => {
    win.removeEventListener("keydown", onKey, true);
    win.removeEventListener("wheel", onWheel, true);
    doc.removeEventListener("contextmenu", onMenu);
    win.removeEventListener("dragover", onDrag);
    win.removeEventListener("drop", onDrag);
  };
}
