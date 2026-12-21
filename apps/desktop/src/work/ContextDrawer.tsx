// 右侧上下文高亮抽屉：原文 ↔ 脱敏后对照与逐处跳转（F7 / Shift+F7）。
// 逻辑宽度 ≥ 1120px 并排停靠（380px），更窄时右侧浮层滑出，不挤压主列表。
import { useEffect, useRef, useState, type ReactNode } from "react";
import { correctionText, sliceHighlight } from "../lib/quick.ts";
import { Button, Icon, Spinner, dialogOpen, useWindowWidth } from "../ui/kit.tsx";

export interface DrawerSample {
  fileName: string;
  location: string;
  before: string;
  beforeRange: [number, number];
  after: string;
  afterRange: [number, number];
}

export const DOCK_WIDTH = 1120;

export function useDocked(): boolean {
  return useWindowWidth() >= DOCK_WIDTH;
}

export function ContextDrawer({
  title,
  tag,
  checked,
  onToggle,
  samples,
  total,
  loading,
  error,
  onClose,
  onAlways,
  onEdit,
  busy,
  badge,
  children,
  more,
  onMore,
}: {
  title: string;
  tag?: string | null;
  checked?: boolean;
  onToggle?: (on: boolean) => void;
  samples: DrawerSample[];
  total?: number;
  loading?: boolean;
  error?: string | null;
  onClose: () => void;
  onEdit?: (selected?: string) => void;
  busy?: boolean;
  onAlways?: (action: "Allow" | "Block") => void;
  /** 可疑词：徽标人话与原因说明，显示在抽屉顶部。 */
  badge?: { label: string; reason?: string; linked?: string };
  /** 非实体条目（还原疑似项、风险项）用自定义正文。 */
  children?: ReactNode;
  /** 正在续取下一页上下文。 */
  more?: boolean;
  /** 已显示的少于总数时，按 offset 续取下一页。 */
  onMore?: () => void;
}) {
  const docked = useDocked();
  const [index, setIndex] = useState(0);
  const refs = useRef<Array<HTMLLIElement | null>>([]);
  const panel = useRef<HTMLElement>(null);
  // 换词回到第一处；续取下一页时保持当前位置，只在列表变短时收回。
  useEffect(() => setIndex(0), [title]);
  useEffect(() => setIndex((i) => (i < samples.length ? i : 0)), [samples.length]);
  useEffect(() => {
    refs.current[index]?.scrollIntoView({ block: "nearest" });
  }, [index]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (dialogOpen() || !panel.current?.offsetParent) return;
      if (e.key === "Escape") {
        e.preventDefault();
        onClose();
      } else if (e.key === "F7" && samples.length) {
        e.preventDefault();
        setIndex((i) => (i + (e.shiftKey ? samples.length - 1 : 1)) % samples.length);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose, samples.length]);
  const [selected, setSelected] = useState("");
  const editable = !!onEdit;
  useEffect(() => {
    if (!editable) return;
    const read = () => {
      const selection = window.getSelection();
      const range = selection?.rangeCount === 1 ? selection.getRangeAt(0) : null;
      const node = range?.commonAncestorContainer;
      const origin = (node instanceof Element ? node : node?.parentElement)?.closest("[data-original]");
      setSelected(origin && panel.current?.contains(origin) && range ? correctionText(range.toString(), title) : "");
    };
    document.addEventListener("selectionchange", read);
    return () => document.removeEventListener("selectionchange", read);
  }, [editable, title]);
  const count = total ?? samples.length;
  return (
    <aside
      ref={panel}
      aria-label="上下文对照"
      data-gate={docked ? "drawer" : undefined}
      data-gate-overlay={docked ? undefined : true}
      className={`flex min-h-0 w-[380px] shrink-0 flex-col border-l-[1.5px] border-ink-900 bg-ink-50 ${docked ? "" : "absolute inset-y-0 right-0 z-30 shadow-[-10px_0_28px_-14px_rgb(29_27_24/0.35)]"}`}
    >
      <div className="flex h-11 shrink-0 items-center gap-2 border-b border-ink-200 px-3">
        <p className="min-w-0 flex-1 truncate font-serif text-[17px] font-bold text-ink-900" title={title}>
          {title}
          {tag !== undefined && (
            <span className={`ml-2 rounded-sm border px-1.5 align-[2px] font-mono text-[12px] font-normal ${checked === false ? "border-ink-200 text-ink-500" : "border-seal-200 bg-white text-seal-700"}`}>{checked === false ? "保留原文" : (tag ?? "自动分配代号")}</span>
          )}
        </p>
        {onEdit && <Button size="sm" variant="ghost" disabled={busy} onClick={() => onEdit()}>改词</Button>}
        <button type="button" onClick={onClose} aria-label="关闭（Esc）" title="关闭（Esc）" className="flex h-7 w-7 items-center justify-center rounded-md text-ink-500 hover:bg-ink-100">
          <Icon name="cross" className="h-4 w-4" />
        </button>
      </div>
      {badge && (
        <p className="flex min-h-8 shrink-0 items-center gap-2 border-b border-ink-200 bg-amber-50/60 px-3 py-1 text-[12px] text-ink-700">
          <span className="shrink-0 rounded-sm border border-amber-300 bg-amber-50 px-1.5 leading-[18px] text-amber-800">{badge.label}</span>
          <span className="min-w-0 flex-1 truncate" title={[badge.reason, badge.linked && `关联：${badge.linked}`].filter(Boolean).join("\n")}>
            {[badge.reason, badge.linked && `关联：${badge.linked}`].filter(Boolean).join(" · ") || "默认不替换，勾选后只替换这一处原文"}
          </span>
        </p>
      )}
      {children ?? (
        <>
          <div className="flex h-9 shrink-0 items-center gap-1.5 border-b border-ink-200 px-3 text-[12px] text-ink-600">
            {selected && onEdit ? (
                <button type="button" disabled={busy} title={selected}
                  className="min-w-0 flex-1 truncate rounded border border-seal-200 bg-white px-2 py-1 text-[13px] text-seal-700 hover:bg-seal-50"
                  onMouseDown={(e) => e.preventDefault()}
                  onClick={() => {
                    window.getSelection()?.removeAllRanges();
                    onEdit(selected);
                  }}>
                  改为替换“{selected}”
                </button>
            ) : (
              <>
                <span className="min-w-0 flex-1 truncate" aria-live="polite">
                  {loading ? "核对中…" : error ? "核对失败" : `共出现 ${count} 处`}{samples.length ? `（第 ${index + 1}/${samples.length} 处）` : ""}
                </span>
                <button type="button" disabled={!samples.length} onClick={() => setIndex((i) => (i + samples.length - 1) % samples.length)} title="上一处 (Shift+F7)" aria-label="上一处 (Shift+F7)" className="flex h-7 w-7 items-center justify-center rounded-md hover:bg-ink-100 disabled:opacity-40">
                  <Icon name="chevronUp" className="h-4 w-4" />
                </button>
                <button type="button" disabled={!samples.length} onClick={() => setIndex((i) => (i + 1) % samples.length)} title="下一处 (F7)" aria-label="下一处 (F7)" className="flex h-7 w-7 items-center justify-center rounded-md hover:bg-ink-100 disabled:opacity-40">
                  <Icon name="chevronDown" className="h-4 w-4" />
                </button>
              </>
            )}
            {onToggle && (
              <label className="ml-1 flex shrink-0 items-center gap-1.5 whitespace-nowrap text-[12px] text-ink-700">
                <input type="checkbox" className="h-4 w-4 accent-ink-800" checked={!!checked} onChange={(e) => onToggle(e.target.checked)} />
                替换此词
              </label>
            )}
          </div>
          <ol className="min-h-0 flex-1 space-y-2 overflow-y-auto p-3" data-selectable="true">
            {loading && (
              <li className="flex items-center gap-2 text-[13px] text-ink-500">
                <Spinner /> 正在读取上下文…
              </li>
            )}
            {error && <li className="text-[13px] text-rose-700">{error}</li>}
            {!loading && !error && samples.length === 0 && <li className="text-[13px] text-ink-500">没有可显示的上下文片段。</li>}
            {samples.map((s, i) => {
              const [a, b, c] = sliceHighlight(s.before, ...s.beforeRange);
              const [x, y, z] = checked === false ? [a, b, c] : sliceHighlight(s.after, ...s.afterRange);
              return (
                <li
                  key={i}
                  ref={(el) => {
                    refs.current[i] = el;
                  }}
                  onClick={() => setIndex(i)}
                  className={`[overflow-wrap:anywhere] border bg-white px-3 py-2 text-[13px] leading-relaxed ${i === index ? "border-seal-700 ring-1 ring-seal-700" : "border-ink-200"}`}
                >
                  <p className="mb-1 truncate text-[12px] text-ink-500" title={`${s.fileName} · ${s.location}`}>
                    {s.fileName} · {s.location}
                  </p>
                  <p className="text-ink-800">
                    <span className="mr-1.5 text-[12px] text-ink-500">原文</span>
                    <span data-original>
                      {a}<mark className="bg-amber-200 px-0.5 text-ink-900">{b}</mark>{c}
                    </span>
                  </p>
                  <p className="mt-0.5 text-ink-800">
                    <span className="mr-1.5 text-[12px] text-ink-500">脱敏后</span>
                    {x}
                    <mark className="border-b border-seal-700 px-0.5 font-mono text-[12px] text-seal-700">{y}</mark>
                    {z}
                  </p>
                </li>
              );
            })}
            {onMore && !loading && !error && samples.length > 0 && count > samples.length && (
              <li className="flex h-9 items-center justify-between gap-2 border-t border-dotted border-ink-300 px-1 text-[12px] text-ink-500" data-more>
                <span className="tabular-nums">
                  已显示 {samples.length}/{count} 处
                </span>
                <button type="button" disabled={more} onClick={onMore} className="flex h-7 items-center gap-1.5 rounded-sm px-1.5 text-[13px] font-medium text-ink-800 underline decoration-ink-300 underline-offset-4 hover:decoration-ink-800 disabled:no-underline disabled:opacity-60">
                  {more && <Spinner className="h-3.5 w-3.5" />}
                  加载更多
                </button>
              </li>
            )}
          </ol>
          {onAlways && (
            <div className="flex h-11 shrink-0 items-center gap-2 border-t border-ink-200 px-3">
              <Button size="sm" variant="ghost" onClick={() => onAlways("Allow")} title="写入本机加密全局词表，以后不再替换">
                总是放行
              </Button>
              <Button size="sm" variant="ghost" onClick={() => onAlways("Block")} title="写入本机加密全局词表，以后总是替换">
                总是替换
              </Button>
            </div>
          )}
        </>
      )}
    </aside>
  );
}
