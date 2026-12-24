// 统一入口：拖放、点击选择、Ctrl+O / Ctrl+V，以及整窗拖放遮罩。
// 原生拖放只有一个命令通道：DropProvider 统一注册，当前可见的工作台通过 useDropTarget 接收。
import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from "react";
import { api } from "../api/client.ts";
import { Button, Icon, dialogOpen } from "../ui/kit.tsx";
import { keyHint } from "../lib/shell.ts";
import type React from "react";

type Handler = (paths: string[]) => void;
const DropCtx = createContext<{ push: (h: Handler) => () => void }>({ push: () => () => undefined });

export function DropProvider({ children }: { children: ReactNode }) {
  const stack = useRef<Handler[]>([]);
  const [over, setOver] = useState(false);
  useEffect(() => {
    let live = true;
    void api
      .watchDrops((e) => {
        if (!live) return;
        const top = stack.current.at(-1);
        if (e.kind === "Over") setOver(!!top && !dialogOpen());
        else if (e.kind === "Leave") setOver(false);
        else {
          setOver(false);
          if (top && !dialogOpen() && e.paths.length) top(e.paths);
        }
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, []);
  const push = useCallback((h: Handler) => {
    stack.current.push(h);
    return () => {
      stack.current = stack.current.filter((x) => x !== h);
    };
  }, []);
  return (
    <DropCtx.Provider value={{ push }}>
      {children}
      {over && (
        <div className="pointer-events-none fixed inset-0 z-[80] flex items-center justify-center bg-ink-700/25 p-3" data-gate-overlay>
          <div className="flex h-full w-full items-center justify-center rounded-xl border-2 border-dashed border-seal-600 bg-seal-50/70">
            <p className="flex items-center gap-2 rounded-lg bg-white px-4 py-2.5 text-[15px] font-semibold text-seal-900 shadow">
              <Icon name="upload" className="h-5 w-5" />
              松手即自动识别
            </p>
          </div>
        </div>
      )}
    </DropCtx.Provider>
  );
}

/** 只在 handler 不为空时接收拖入文件；后注册的工作台优先。 */
export function useDropTarget(handler: Handler | null) {
  const { push } = useContext(DropCtx);
  const ref = useRef(handler);
  ref.current = handler;
  const enabled = !!handler;
  useEffect(() => {
    if (!enabled) return;
    return push((paths) => ref.current?.(paths));
  }, [enabled, push]);
}

/** Ctrl/Cmd + O 选择文件、Ctrl/Cmd + Shift + O 选择文件夹、Ctrl/Cmd + V 粘贴文字（焦点不在输入框时），仅窗口内生效。 */
export function useEntryShortcuts(active: boolean, onPick: () => void, onPaste: () => void, onPickFolder?: () => void) {
  const pick = useRef(onPick);
  const paste = useRef(onPaste);
  const folder = useRef(onPickFolder);
  pick.current = onPick;
  paste.current = onPaste;
  folder.current = onPickFolder;
  useEffect(() => {
    if (!active) return;
    const onKey = (e: KeyboardEvent) => {
      if (!(e.metaKey || e.ctrlKey) || e.altKey || dialogOpen()) return;
      const t = e.target as HTMLElement | null;
      const typing = !!t?.closest?.("input, textarea, select, [contenteditable='true']");
      const key = e.key.toLowerCase();
      if (key === "o" && e.shiftKey) {
        if (!folder.current) return;
        e.preventDefault();
        folder.current();
      } else if (e.shiftKey) {
        return;
      } else if (key === "o") {
        e.preventDefault();
        pick.current();
      } else if (key === "v" && !typing) {
        e.preventDefault();
        paste.current();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [active]);
}

/** 稿纸方格底纹：素稿的标志，只用在拖放入口这类「等着放稿子」的地方。 */
const MANUSCRIPT: React.CSSProperties = {
  backgroundImage: "linear-gradient(to right, rgb(184 48 42 / 0.1) 1px, transparent 1px), linear-gradient(to bottom, rgb(184 48 42 / 0.1) 1px, transparent 1px)",
  backgroundSize: "26px 26px",
  backgroundPosition: "center",
};

/** 紧凑入口卡：稿纸底上贴一张说明签，一句话 + 两枚主按钮；格式说明只在悬停时出现。 */
export function DropSurface({
  title,
  hint,
  detail,
  onPick,
  onPickFolder,
  onPaste,
  extra,
  disabled,
  className = "",
}: {
  title: string;
  hint: string;
  /** 支持格式等细节：悬停提示，不常驻。 */
  detail?: string;
  onPick: () => void;
  onPickFolder: () => void;
  onPaste: () => void;
  extra?: ReactNode;
  disabled?: boolean;
  className?: string;
}) {
  return (
    <section
      aria-label="拖入文件、文件夹或粘贴文字"
      className={`flex min-h-0 flex-col items-center justify-center border-[1.5px] border-dashed border-ink-400 bg-white px-6 py-4 text-center ${className}`}
      style={MANUSCRIPT}
    >
      <div className="border border-ink-300 bg-white px-8 py-4 shadow-[0_0_0_8px_rgb(255_253_248)]">
        <h2 className="font-serif text-[20px] font-bold tracking-[0.06em] text-ink-900">{title}</h2>
        <p className="mt-1.5 text-[13px] text-ink-600" title={detail}>
          {hint}
        </p>
        <div className="mt-3.5 flex flex-nowrap items-center justify-center gap-2">
          <Button variant="primary" icon="file" onClick={onPick} disabled={disabled} title={keyHint("Ctrl+O")}>
            选择文件
          </Button>
          <Button icon="folder" onClick={onPickFolder} disabled={disabled} title={keyHint("Ctrl+Shift+O")}>
            选择文件夹
          </Button>
          <Button icon="clipboard" onClick={onPaste} disabled={disabled} title={keyHint("Ctrl+V")}>
            粘贴文字
          </Button>
          {extra}
        </div>
      </div>
    </section>
  );
}
