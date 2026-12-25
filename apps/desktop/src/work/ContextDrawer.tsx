// 右侧上下文高亮抽屉：原文 ↔ 脱敏后对照与逐处跳转（F7 / Shift+F7）。
// 逻辑宽度 ≥ 1120px 并排停靠（380px），更窄时右侧浮层滑出，不挤压主列表。
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { barPlacement, correctionOf, sliceHighlight, type Correction, type LineBox } from "../lib/quick.ts";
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

/** 松手时记下的拖选：判定结果、原始选区文字与首末行矩形（列表内容坐标）。 */
type Pick = Correction & {
  raw: string;
  first: LineBox;
  last: LineBox;
  start: Node;
  startOffset: number;
  end: Node;
  endOffset: number;
};

// selectionchange 可能晚于按键到达。Range 是活对象，须逐项比对松手时的端点，避免同文异处误认。
function stillSelected(p: Pick, list: HTMLOListElement | null): boolean {
  const sel = window.getSelection();
  if (!list || sel?.rangeCount !== 1 || sel.isCollapsed) return false;
  const r = sel.getRangeAt(0);
  return list.contains(r.commonAncestorContainer)
    && r.startContainer === p.start && r.startOffset === p.startOffset
    && r.endContainer === p.end && r.endOffset === p.endOffset && r.toString() === p.raw;
}

/** Enter 落在这些控件上时交给控件自己处理，不确认改词。 */
const formTarget = (t: EventTarget | null) => t instanceof HTMLElement && (t.isContentEditable || !!t.closest("input, textarea, select, button, [role=menu]"));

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
  flashHint,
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
  /** 拖选提示行轻闪信号：值变化（非 0）时闪一次。 */
  flashHint?: number;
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
  // 原文拖选修正：只在松开鼠标或 Shift 后读取选区并弹出就地浮条，拖动过程中不闪动。
  const list = useRef<HTMLOListElement>(null);
  const bar = useRef<HTMLLIElement>(null);
  const [pick, setPick] = useState<Pick | null>(null);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  const live = !!onEdit && !busy && !loading && samples.length > 0;
  const word = live && pick && "word" in pick ? pick.word : "";
  useEffect(() => {
    if (!live) {
      setPick(null);
      return;
    }
    let timer: number | undefined;
    let dragging = false;
    const read = () => {
      if (dialogOpen() || !panel.current?.offsetParent) return setPick(null);
      const ol = list.current;
      const sel = window.getSelection();
      const range = ol && sel?.rangeCount === 1 && !sel.isCollapsed ? sel.getRangeAt(0) : null;
      const node = range?.commonAncestorContainer;
      if (!ol || !range || !node || !ol.contains(node)) return setPick(null);
      const origin = (node instanceof Element ? node : node.parentElement)?.closest("[data-original]");
      const raw = range.toString();
      const verdict = correctionOf(raw, title, !!origin && ol.contains(origin));
      const rects = Array.from(range.getClientRects()).filter((r) => r.width > 0 && r.height > 0);
      if (!verdict || !rects.length) return setPick(null);
      const box = ol.getBoundingClientRect();
      const dx = ol.scrollLeft - box.left - ol.clientLeft;
      const dy = ol.scrollTop - box.top - ol.clientTop;
      const toBox = (r: DOMRect): LineBox => ({ left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy });
      setPick({
        ...verdict, raw, first: toBox(rects[0]), last: toBox(rects[rects.length - 1]),
        start: range.startContainer, startOffset: range.startOffset,
        end: range.endContainer, endOffset: range.endOffset,
      });
    };
    const later = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(read, 0);
    };
    const onDown = (e: MouseEvent) => {
      dragging = e.button === 0 && !!list.current?.contains(e.target as Node) && !bar.current?.contains(e.target as Node);
      if (bar.current?.contains(e.target as Node)) return;
      window.clearTimeout(timer);
      setPick(null);
    };
    const onUp = (e: MouseEvent) => {
      if (e.button !== 0) return;
      if (dragging) later();
      dragging = false;
    };
    const onShift = (e: KeyboardEvent) => {
      if (e.key === "Shift" && !dragging) later();
    };
    // 选区一变（重新拖动、点空白收起、Shift+方向键扩选中）就先收起浮条，避免 Enter 确认过期选区。
    const onChange = () => {
      setPick((p) => (p && stillSelected(p, list.current) ? p : null));
    };
    window.addEventListener("mousedown", onDown);
    window.addEventListener("mouseup", onUp);
    window.addEventListener("keyup", onShift);
    document.addEventListener("selectionchange", onChange);
    return () => {
      window.clearTimeout(timer);
      window.removeEventListener("mousedown", onDown);
      window.removeEventListener("mouseup", onUp);
      window.removeEventListener("keyup", onShift);
      document.removeEventListener("selectionchange", onChange);
    };
  }, [live, title]);
  useLayoutEffect(() => {
    const ol = list.current;
    const el = bar.current;
    if (!pick || !ol || !el) return setPos(null);
    setPos(barPlacement(pick.first, pick.last, { width: el.offsetWidth, height: el.offsetHeight }, { width: ol.clientWidth, top: ol.scrollTop, bottom: ol.scrollTop + ol.clientHeight }));
  }, [pick]);
  const clearPick = () => {
    window.getSelection()?.removeAllRanges();
    setPick(null);
  };
  const confirm = () => {
    if (!word || !pick || !onEdit || dialogOpen() || !panel.current?.offsetParent) return;
    if (!stillSelected(pick, list.current)) {
      setPick(null);
      return;
    }
    clearPick();
    onEdit(word);
  };
  useLayoutEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (dialogOpen() || !panel.current?.offsetParent) return;
      if (e.key === "Escape") {
        e.preventDefault();
        // 两层退出：先收起选区与浮条，再按一次才关抽屉。
        const sel = window.getSelection();
        if (pick || (sel && !sel.isCollapsed && list.current?.contains(sel.anchorNode))) clearPick();
        else onClose();
      } else if (e.key === "Enter" && word) {
        if (e.defaultPrevented || e.repeat || e.isComposing || e.keyCode === 229 || e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return;
        if (formTarget(e.target) || formTarget(document.activeElement)) return;
        e.preventDefault();
        confirm();
      } else if (e.key === "F7" && samples.length) {
        e.preventDefault();
        setIndex((i) => (i + (e.shiftKey ? samples.length - 1 : 1)) % samples.length);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });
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
            <span className="min-w-0 flex-1 truncate" aria-live="polite">
              {loading ? "核对中…" : error ? "核对失败" : `共出现 ${count} 处`}{samples.length ? `（第 ${index + 1}/${samples.length} 处）` : ""}
            </span>
            <button type="button" disabled={!samples.length} onClick={() => setIndex((i) => (i + samples.length - 1) % samples.length)} title="上一处 (Shift+F7)" aria-label="上一处 (Shift+F7)" className="flex h-7 w-7 items-center justify-center rounded-md hover:bg-ink-100 disabled:opacity-40">
              <Icon name="chevronUp" className="h-4 w-4" />
            </button>
            <button type="button" disabled={!samples.length} onClick={() => setIndex((i) => (i + 1) % samples.length)} title="下一处 (F7)" aria-label="下一处 (F7)" className="flex h-7 w-7 items-center justify-center rounded-md hover:bg-ink-100 disabled:opacity-40">
              <Icon name="chevronDown" className="h-4 w-4" />
            </button>
            {onToggle && (
              <label className="ml-1 flex shrink-0 items-center gap-1.5 whitespace-nowrap text-[12px] text-ink-700">
                <input type="checkbox" className="h-4 w-4 accent-ink-800" checked={!!checked} onChange={(e) => onToggle(e.target.checked)} />
                替换此词
              </label>
            )}
          </div>
          {onEdit && (
            // 占位隐藏（invisible）而非移除：避免列表上移，让已记下的选区坐标失效。
            <p
              key={flashHint || 0}
              data-drag-hint
              className={`flex h-8 shrink-0 items-center border-b border-ink-200 px-3 text-[12px] text-ink-600 ${busy || word ? "invisible" : ""} ${flashHint ? "vd-flash" : ""}`}
            >
              多截少截？在原文里拖选正确的词
            </p>
          )}
          <ol ref={list} className="relative min-h-0 flex-1 space-y-2 overflow-y-auto p-3" data-selectable="true">
            {live && pick && (
              <li
                ref={bar}
                data-pick={word ? "valid" : "invalid"}
                role="status"
                onMouseDown={(e) => e.preventDefault()}
                style={pos ? { left: pos.left, top: pos.top } : { left: 0, top: 0, visibility: "hidden" }}
                className="absolute z-10 flex h-8 max-w-[calc(100%-16px)] select-none items-center gap-2 whitespace-nowrap rounded-sm border border-ink-300 bg-white px-2 text-[13px] text-ink-800 shadow-[0_4px_14px_-6px_rgb(29_27_24/0.35)]"
              >
                {word ? (
                  <>
                    <span className="min-w-0 truncate" title={`${title} → ${word}`}>
                      <del className="text-ink-500 decoration-ink-400">{title}</del>
                      <span className="mx-1 text-ink-300" aria-hidden="true">→</span>
                      <b className="font-semibold text-ink-900">{word}</b>
                    </span>
                    <button type="button" onClick={confirm} title="确认改词（Enter）" className="h-6 shrink-0 rounded-sm border border-seal-700 bg-white px-2 text-[12px] font-medium text-seal-700 hover:bg-seal-50">
                      确认改词
                    </button>
                    <button type="button" onClick={clearPick} title="取消（Esc）" className="h-6 shrink-0 rounded-sm px-1.5 text-[12px] text-ink-600 hover:bg-ink-100 hover:text-ink-900">
                      取消
                    </button>
                  </>
                ) : (
                  <span className="text-[12px] text-ink-500">请在同一条原文里拖选</span>
                )}
              </li>
            )}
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
                    <span className="mr-1.5 text-[12px] text-ink-500">{checked === false ? "保留原文" : "脱敏后"}</span>
                    {x}
                    <mark className={checked === false ? "border-b border-dashed border-ink-500 px-0.5 text-ink-900" : "border-b border-seal-700 px-0.5 font-mono text-[12px] text-seal-700"}>{y}</mark>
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
