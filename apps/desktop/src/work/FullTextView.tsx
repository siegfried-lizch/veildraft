// 「查看全文补漏」：在摘要主区内原位切换，不开第三层弹窗。
// 顶栏 44px（返回 · 文件 · 搜索 · 命中跳转）+ 固定 40px 划词补录条 + 工作纸面全文（内部独立滚动，按 80 段分页续载）。
// 全文只放在组件内存里：切回摘要、换文件、锁定或卸载时随组件丢弃，不写任何本地存储。
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { toCommandError } from "../api/client.ts";
import type { CommandError, EntityKind, ScanDocumentBlockDto, ScanDocumentRequest, ScanDocumentResponse } from "../api/types.ts";
import { SELECTION_HINT, checkSelection, guessKind, segments } from "../lib/fulltext.ts";
import { KIND_LABEL, PICK_KINDS } from "../lib/logic.ts";
import { FIND_EVENT, keyHint } from "../lib/shell.ts";
import { Button, Icon, Spinner, dialogOpen } from "../ui/kit.tsx";

const PAGE = 80;

type Picked = { blockIndex: number; start: number; end: number; word: string } | { problem: string } | null;

export function FullTextView({
  load,
  version,
  busy,
  onBack,
  onHome,
  onAdd,
}: {
  /** 已绑定本次识别记录的只读读取（项目 / 极速各自的命令）。 */
  load: (r: ScanDocumentRequest) => Promise<ScanDocumentResponse>;
  /** 计划每变一版递增，重新取当前已显示的分段以刷新高亮（高亮状态以后端计划为准）。 */
  version: number;
  busy?: boolean;
  onBack: () => void;
  /** 本次识别记录已失效时回到首页。 */
  onHome: () => void;
  /** 补录：由摘要负责登记、勾选与命中核对；失败时抛出人话错误。 */
  onAdd: (word: string, kind: EntityKind) => Promise<void>;
}) {
  const [fileId, setFileId] = useState<string | undefined>(undefined);
  const [input, setInput] = useState("");
  const [query, setQuery] = useState("");
  const [page, setPage] = useState<ScanDocumentResponse | null>(null);
  const [blocks, setBlocks] = useState<ScanDocumentBlockDto[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<CommandError | null>(null);
  const [current, setCurrent] = useState(0);
  const [picked, setPicked] = useState<Picked>(null);
  const [kind, setKind] = useState<EntityKind>("Company");
  const [adding, setAdding] = useState(false);
  const body = useRef<HTMLDivElement>(null);
  const search = useRef<HTMLInputElement>(null);
  const root = useRef<HTMLDivElement>(null);
  const token = useRef(0);
  const loaded = useRef(0);
  loaded.current = blocks.length;

  /** 取前 count 段（服务端单页上限 200）。 */
  const fetchFirst = useCallback(
    async (count: number) => {
      const mine = ++token.current;
      setLoading(true);
      try {
        let res: ScanDocumentResponse | null = null;
        const all: ScanDocumentBlockDto[] = [];
        do {
          res = await load({ fileId, query: query || undefined, offset: all.length, limit: Math.min(200, Math.max(PAGE, count - all.length)) });
          all.push(...res.blocks);
        } while (res.hasMore && all.length < count && res.blocks.length);
        if (mine !== token.current) return;
        setPage(res);
        setBlocks(all);
        setError(null);
      } catch (e) {
        if (mine === token.current) setError(toCommandError(e));
      } finally {
        if (mine === token.current) setLoading(false);
      }
    },
    [load, fileId, query],
  );

  // 换文件或换关键词：回到顶部从头读；词条变化：保留已显示段数与滚动位置，只刷新高亮。
  useEffect(() => {
    setCurrent(0);
    setPicked(null);
    body.current?.scrollTo({ top: 0 });
    void fetchFirst(PAGE);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [fileId, query]);
  const first = useRef(true);
  useEffect(() => {
    if (first.current) {
      first.current = false;
      return;
    }
    void fetchFirst(Math.max(PAGE, loaded.current));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [version]);

  useEffect(() => {
    const t = setTimeout(() => setQuery(input.trim()), 200);
    return () => clearTimeout(t);
  }, [input]);

  const more = async () => {
    if (!page?.hasMore || loading) return;
    const mine = ++token.current;
    setLoading(true);
    try {
      const res = await load({ fileId, query: query || undefined, offset: blocks.length, limit: PAGE });
      if (mine !== token.current) return;
      setPage(res);
      setBlocks((b) => [...b, ...res.blocks]);
    } catch (e) {
      if (mine === token.current) setError(toCommandError(e));
    } finally {
      if (mine === token.current) setLoading(false);
    }
  };

  const matches = useMemo(() => blocks.flatMap((b) => b.searchMatches.map((_, i) => `${b.blockIndex}:${i}`)), [blocks]);
  const go = (step: number) => {
    if (!matches.length) return;
    const next = (current + step + matches.length) % matches.length;
    // 走到已加载命中的末尾时先续载，再跳到下一处。
    if (step > 0 && current === matches.length - 1 && page?.hasMore) {
      void more().then(() => setCurrent(current + 1));
      return;
    }
    setCurrent(next);
  };
  useEffect(() => {
    body.current?.querySelector(`[data-match="${matches[current]}"]`)?.scrollIntoView({ block: "center" });
  }, [current, matches]);

  // Ctrl+F 聚焦搜索；F7 / Shift+F7 跳命中；不在输入框时 Esc 返回摘要。
  useEffect(() => {
    const onFind = () => {
      if (!root.current?.offsetParent) return;
      search.current?.focus();
      search.current?.select();
    };
    const onKey = (e: KeyboardEvent) => {
      if (dialogOpen() || !root.current?.offsetParent) return;
      if (e.key === "F7") {
        e.preventDefault();
        go(e.shiftKey ? -1 : 1);
      } else if (e.key === "Enter" && e.altKey && picked && "word" in picked) {
        e.preventDefault();
        void add();
      } else if (e.key === "Escape" && !(e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement) && !e.defaultPrevented) {
        e.preventDefault();
        if (picked) clearPick();
        else onBack();
      }
    };
    window.addEventListener(FIND_EVENT, onFind);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener(FIND_EVENT, onFind);
      window.removeEventListener("keydown", onKey);
    };
  });

  // 划词：只认正文容器内、同一段里的选区。
  useEffect(() => {
    const read = () => {
      const sel = window.getSelection();
      if (!sel || sel.rangeCount !== 1) return;
      const range = sel.getRangeAt(0);
      const inBody = (n: Node | null) => !!n && !!body.current?.contains(n);
      if (!inBody(range.startContainer) && !inBody(range.endContainer)) return;
      if (range.collapsed) {
        setPicked(null);
        return;
      }
      const el = (n: Node) => (n instanceof Element ? n : n.parentElement)?.closest<HTMLElement>("[data-text]");
      const a = el(range.startContainer);
      const b = el(range.endContainer);
      if (!a || a !== b) {
        setPicked({ problem: SELECTION_HINT });
        return;
      }
      const lead = document.createRange();
      lead.setStart(a, 0);
      lead.setEnd(range.startContainer, range.startOffset);
      const r = checkSelection(range.toString(), lead.toString().length);
      setPicked(r && "word" in r ? { ...r, blockIndex: Number(a.dataset.text) } : r);
      if (r && "word" in r) setKind((k) => guessKind(r.word, k));
    };
    document.addEventListener("selectionchange", read);
    return () => document.removeEventListener("selectionchange", read);
  }, []);
  const clearPick = () => {
    window.getSelection()?.removeAllRanges();
    setPicked(null);
  };

  const add = async () => {
    if (!picked || !("word" in picked) || adding || busy) return;
    setAdding(true);
    try {
      // 只读复核：确认选区仍与本次识别记录里的原文逐字一致。
      await load({ fileId, offset: 0, limit: 1, selection: { blockIndex: picked.blockIndex, start: picked.start, end: picked.end, original: picked.word } }).catch((e) => {
        const err = toCommandError(e);
        throw err.code === "ERR_INVALID_INPUT" ? { ...err, message: SELECTION_HINT } : err;
      });
      await onAdd(picked.word, kind);
      clearPick();
    } catch (e) {
      const err = toCommandError(e);
      if (err.code === "ERR_SESSION_EXPIRED") setError(err);
      else setPicked({ problem: err.message });
    } finally {
      setAdding(false);
    }
  };

  const files = page?.files ?? [];
  const name = page?.fileName ?? "";
  const total = query ? (page?.matchedBlockCount ?? 0) : (page?.totalBlocks ?? 0);
  const expired = error?.code === "ERR_SESSION_EXPIRED";

  return (
    <div ref={root} className="flex min-h-0 min-w-0 flex-1 flex-col bg-white">
      <div className="flex h-11 shrink-0 flex-nowrap items-center gap-2 border-b border-ink-200 px-2">
        <button type="button" onClick={onBack} aria-label="返回脱敏摘要" title="返回摘要（Esc）" className="flex h-8 shrink-0 items-center gap-1 whitespace-nowrap rounded-md px-1.5 text-[13px] text-ink-700 hover:bg-ink-100">
          <Icon name="arrowLeft" className="h-4 w-4" />
          返回摘要
        </button>
        {files.length > 1 ? (
          <span className="relative inline-flex min-w-0 max-w-[200px] shrink">
            <select
              aria-label="切换文件"
              value={page?.fileId}
              onChange={(e) => {
                // 换文件：上一份文件里的划词选区作废，不能带到新文件里补录。
                clearPick();
                setFileId(e.target.value);
              }}
              className="h-7 w-full min-w-0 appearance-none truncate rounded-sm border border-ink-300 bg-white pl-2 pr-6 text-[13px] text-ink-900 hover:border-ink-600"
            >
              {files.map((f) => (
                <option key={f.fileId} value={f.fileId} disabled={f.excluded}>
                  {f.fileName}
                  {f.excluded ? "（已排除）" : ""}
                </option>
              ))}
            </select>
            <Icon name="chevronDown" className="pointer-events-none absolute right-1.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-ink-500" />
          </span>
        ) : (
          <span className="min-w-0 max-w-[180px] shrink truncate text-[13px] text-ink-600" title={name}>
            {name}
          </span>
        )}
        <span className="relative ml-auto min-w-[150px] max-w-[260px] flex-1">
          <Icon name="search" className="pointer-events-none absolute left-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-ink-400" />
          <input
            ref={search}
            value={input}
            maxLength={120}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                e.preventDefault();
                go(e.shiftKey ? -1 : 1);
              } else if (e.key === "Escape") {
                e.preventDefault();
                if (input) setInput("");
                else onBack();
              }
            }}
            placeholder="搜索原文"
            aria-label="搜索原文关键词（Enter 下一处，Shift+Enter 上一处）"
            className="h-7 w-full rounded-sm border border-ink-300 bg-ink-50 pl-7 pr-7 text-[13px] placeholder:text-ink-500 hover:border-ink-600 focus:bg-white"
          />
          {input && (
            <button type="button" aria-label="清空搜索" onClick={() => setInput("")} className="absolute right-0.5 top-1/2 flex h-6 w-6 -translate-y-1/2 items-center justify-center rounded-sm text-ink-500 hover:bg-ink-100">
              <Icon name="cross" className="h-3 w-3" />
            </button>
          )}
        </span>
        {query && page && (
          <span className="shrink-0 whitespace-nowrap text-[12px] tabular-nums text-ink-600" aria-live="polite" title={`共 ${page.totalMatches} 处匹配（涉及 ${page.matchedBlockCount} 段）`}>
            <b className="font-serif text-[15px] text-ink-900">{matches.length ? current + 1 : 0}</b>/{page.totalMatches} 处 · {page.matchedBlockCount} 段
          </span>
        )}
        <button type="button" disabled={!matches.length} onClick={() => go(-1)} title="上一处 (Shift+Enter / Shift+F7)" aria-label="上一处 (Shift+Enter / Shift+F7)" className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md hover:bg-ink-100 disabled:opacity-40">
          <Icon name="chevronUp" className="h-4 w-4" />
        </button>
        <button type="button" disabled={!matches.length} onClick={() => go(1)} title="下一处 (Enter / F7)" aria-label="下一处 (Enter / F7)" className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md hover:bg-ink-100 disabled:opacity-40">
          <Icon name="chevronDown" className="h-4 w-4" />
        </button>
      </div>
      <div className={`flex h-10 shrink-0 flex-nowrap items-center gap-2 border-b border-ink-200 px-3 text-[13px] ${picked && "word" in picked ? "bg-seal-50" : picked ? "bg-amber-50 text-amber-900" : "bg-ink-50 text-ink-600"}`} aria-live="polite">
        {picked && "word" in picked ? (
          <>
            <span className="min-w-0 shrink truncate text-ink-800" title={picked.word}>
              补录“<b className="font-semibold text-ink-900">{picked.word}</b>”为：
            </span>
            <select aria-label="补录类别" value={kind} onChange={(e) => setKind(e.target.value as EntityKind)} className="h-7 shrink-0 rounded-sm border border-ink-300 bg-white pl-2 pr-6 text-[13px]">
              {PICK_KINDS.map((k) => (
                <option key={k} value={k}>
                  {KIND_LABEL[k]}
                </option>
              ))}
            </select>
            <Button size="sm" busy={adding} disabled={busy} onMouseDown={(e) => e.preventDefault()} onClick={() => void add()} title={keyHint("Alt+Enter")}>
              加入替换
            </Button>
            <Button size="sm" variant="ghost" onMouseDown={(e) => e.preventDefault()} onClick={clearPick}>
              取消选区
            </Button>
          </>
        ) : picked ? (
          <>
            <Icon name="info" className="h-4 w-4 shrink-0" />
            <span className="min-w-0 flex-1 truncate">{picked.problem}</span>
            <Button size="sm" variant="ghost" onClick={clearPick}>
              重新选择
            </Button>
          </>
        ) : (
          <span className="min-w-0 flex-1 truncate">在正文里拖选漏掉的词，即可补录</span>
        )}
      </div>
      <div
        ref={body}
        role="region"
        aria-label="原文全文（可划词补录）"
        data-fulltext-body
        data-selectable="true"
        className="min-h-0 flex-1 overflow-y-auto px-5 py-3"
        style={{ scrollbarGutter: "stable" }}
        onScroll={(e) => {
          const el = e.currentTarget;
          if (el.scrollTop + el.clientHeight > el.scrollHeight - 160) void more();
        }}
      >
        {error ? (
          <div className="mx-auto max-w-md py-10 text-center">
            <p className="font-serif text-[16px] font-bold text-ink-900">{expired ? "本次扫描会话已失效" : error.title}</p>
            <p className="mt-1 text-[13px] text-ink-600">{expired ? "项目已锁定或本次会话已结束，请返回重新选择文件后再查看全文。" : error.message}</p>
            <Button className="mt-3" onClick={expired ? onHome : () => void fetchFirst(PAGE)}>
              {expired ? "返回首页" : "重试"}
            </Button>
          </div>
        ) : loading && !blocks.length ? (
          <p className="flex items-center gap-2 py-6 text-[13px] text-ink-500">
            <Spinner className="h-3.5 w-3.5" /> 正在读取原文内容…
          </p>
        ) : !blocks.length ? (
          query ? (
            <div className="py-10 text-center text-[13px] text-ink-600">
              <p>
                在「{name}」中没有搜到“{query}”，请换个关键词或切换其他文件。
              </p>
              <Button size="sm" className="mt-3" onClick={() => setInput("")}>
                清空搜索
              </Button>
            </div>
          ) : (
            <p className="py-10 text-center text-[13px] text-ink-600">这份文件没有可显示的文字内容。</p>
          )
        ) : (
          <>
            {blocks.map((b, i) => (
              <Block key={b.blockIndex} b={b} current={matches[current]} head={i === 0 || blocks[i - 1].location !== b.location} />
            ))}
            {page?.hasMore && (
              <button type="button" disabled={loading} onClick={() => void more()} title={`已显示 ${blocks.length}/${total} 段`} className="my-3 flex h-8 w-full items-center justify-center gap-2 border border-dashed border-ink-300 text-[13px] text-ink-600 hover:border-ink-600 hover:text-ink-900">
                {loading && <Spinner className="h-3.5 w-3.5" />}
                加载更多
              </button>
            )}
          </>
        )}
      </div>
    </div>
  );
}

const TONE = {
  WillMask: "bg-seal-50 underline decoration-seal-700 decoration-1 underline-offset-[3px]",
  NeedsReview: "bg-amber-50 underline decoration-amber-700 decoration-dashed decoration-1 underline-offset-[3px]",
  Excluded: "underline decoration-ink-500 decoration-dashed decoration-1 underline-offset-[3px]",
  PublicKept: "underline decoration-ink-500 decoration-dashed decoration-1 underline-offset-[3px]",
} as const;
const TIP = { WillMask: "", NeedsReview: "待核对（当前不替换），可返回摘要勾选", Excluded: "已取消替换（保留原文）", PublicKept: "默认保留原文" } as const;

/** 同一段落拆出的多行共用一个位置标签；空行只留行距。 */
function Block({ b, current, head }: { b: ScanDocumentBlockDto; current?: string; head: boolean }) {
  if (!b.text.trim()) return <div className="h-2" aria-hidden="true" />;
  const segs = segments(b.text, b.highlights, b.searchMatches);
  return (
    <div className={head ? "mt-2 border-t border-dotted border-ink-300 pt-2 first:mt-0 first:border-t-0 first:pt-0" : ""}>
      {head && <p className="mb-0.5 select-none text-[12px] tracking-[0.04em] text-ink-500">{b.location}</p>}
      <p data-text={b.blockIndex} className="whitespace-pre-wrap text-[14px] leading-[1.9] text-ink-900 [overflow-wrap:anywhere]">
        {segs.map((s) => {
            const id = s.match === undefined ? undefined : `${b.blockIndex}:${s.match}`;
            const cls = [s.hl ? TONE[s.hl.state] : "", id ? `bg-[#f3d98b] ${id === current ? "outline outline-[1.5px] outline-seal-700" : ""}` : ""].join(" ").trim();
            if (!cls) return <span key={s.start}>{s.text}</span>;
            const tag = s.hl?.state === "WillMask" && s.hlEnd && s.hl.tag ? s.hl.tag : undefined;
            return (
              <span
                key={s.start}
                data-match={id}
                data-tag={tag}
                title={s.hl ? (s.hl.state === "WillMask" ? `将替换为 ${s.hl.tag ?? "自动分配代号"}` : TIP[s.hl.state]) : undefined}
                className={`${cls} ${tag ? "after:ml-0.5 after:rounded-[2px] after:border after:border-seal-200 after:px-0.5 after:align-[1px] after:font-mono after:text-[11px] after:text-seal-700 after:no-underline after:content-[attr(data-tag)]" : ""}`}
              >
                {s.text}
              </span>
            );
          })}
      </p>
    </div>
  );
}
