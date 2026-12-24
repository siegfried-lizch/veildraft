import { test } from "node:test";
import assert from "node:assert/strict";
import { allowsContextMenu, isBrowserShortcut, isFindShortcut, keyHint } from "./shell.ts";

const k = (key: string, mods: Partial<{ ctrl: boolean; meta: boolean; shift: boolean; alt: boolean }> = {}) => ({
  key,
  ctrlKey: !!mods.ctrl,
  metaKey: !!mods.meta,
  shiftKey: !!mods.shift,
  altKey: !!mods.alt,
});

test("拦截刷新、查找、缩放与打印等浏览器快捷键", () => {
  for (const e of [k("F5"), k("r", { ctrl: true }), k("R", { meta: true, shift: true }), k("f", { ctrl: true }), k("=", { meta: true }), k("-", { ctrl: true }), k("0", { ctrl: true }), k("p", { meta: true }), k("ArrowLeft", { alt: true })]) {
    assert.equal(isBrowserShortcut(e), true, JSON.stringify(e));
  }
});

test("不拦截编辑与应用自身快捷键", () => {
  for (const e of [k("c", { ctrl: true }), k("v", { meta: true }), k("x", { ctrl: true }), k("a", { meta: true }), k("z", { ctrl: true }), k("1", { ctrl: true }), k("2", { meta: true }), k("o", { ctrl: true }), k("Enter", { ctrl: true }), k(",", { meta: true }), k("l", { ctrl: true }), k("F7"), k("Escape"), k("a")]) {
    assert.equal(isBrowserShortcut(e), false, JSON.stringify(e));
  }
  assert.equal(isFindShortcut(k("f", { meta: true })), true);
});

test("右键菜单只在输入框与可选中文本区保留", () => {
  const el = (match: boolean) => ({ closest: () => (match ? {} : null) });
  assert.equal(allowsContextMenu(el(true)), true);
  assert.equal(allowsContextMenu(el(false)), false);
  assert.equal(allowsContextMenu(null), false);
});

test("悬停快捷键按系统书写：Windows 保持 Ctrl 组合，macOS 换成符号且修饰键顺序固定", () => {
  assert.equal(keyHint("Ctrl+Shift+O", false), "Ctrl+Shift+O");
  assert.equal(keyHint("Ctrl+Shift+O", true), "⇧⌘O");
  assert.equal(keyHint("Ctrl+Enter", true), "⌘↩");
  assert.equal(keyHint("Alt+Enter", true), "⌥↩");
  assert.equal(keyHint("Ctrl+,", true), "⌘,");
});
