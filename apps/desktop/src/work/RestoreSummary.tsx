// 还原摘要：核验统计条 + 疑似项优先的明细清单 + 右侧上下文抽屉。
// 疑似未还原项默认一律不勾选；只有本地处理组件判定唯一可推断的条目才给复选框，由用户看过所在句子后主动确认。
// 不传 onChecked 时为只读（完成页复看明细）。
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { RestoreSuspectItemDto, RestoreVerificationReportDto } from "../api/types.ts";
import { SUSPECT_LABEL, confirmable, doneStats, previewStats, restoreRows, suspectAria, suspectExplain, type RestoreGroup, type RestoreRow } from "../lib/restore.ts";
import { sliceHighlight } from "../lib/quick.ts";
import { Icon, dialogOpen } from "../ui/kit.tsx";
import { ContextDrawer } from "./ContextDrawer.tsx";

const LABEL: Record<RestoreGroup, string> = { suspect: "疑似未还原", confirmed: "人工确认", variant: "格式变体", exact: "精准还原" };

export function RestoreSummary({
  report,
  header,
  restoredText,
  checked,
  onChecked,
  done,
}: {
  report: RestoreVerificationReportDto;
  header: ReactNode;
  restoredText?: string;
  /** 已勾选「确认按建议还原」的疑似项。 */
  checked?: ReadonlySet<string>;
  onChecked?: (next: Set<string>) => void;
  /** 完成页：统计条单列人工确认还原。 */
  done?: boolean;
}) {
  const list = useMemo(() => restoreRows(report), [report]);
  const [open, setOpen] = useState<string | null>(null);
  const listRef = useRef<HTMLUListElement>(null);
  const section = useRef<HTMLElement>(null);
  const row = list.find((r) => r.key === open) ?? null;
  const on = (s?: RestoreSuspectItemDto) => !!s?.suspectId && !!checked?.has(s.suspectId);
  const nChecked = report.suspectItems.filter((s) => confirmable(s) && on(s)).length;
  const set = (s: RestoreSuspectItemDto, value: boolean) => {
    if (!onChecked || !confirmable(s)) return;
    const next = new Set(checked);
    if (value) next.add(s.suspectId);
    else next.delete(s.suspectId);
    onChecked(next);
  };
  const focusRow = (key: string) => listRef.current?.querySelector<HTMLElement>(`[data-key="${CSS.escape(key)}"]`)?.focus();
  const suspects = list.filter((r) => r.group === "suspect");
  const pickable = suspects.filter((r) => r.suspect && confirmable(r.suspect));

  // F7 / Shift+F7：只在疑似项之间跳转并联动抽屉。
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "F7" || !suspects.length || dialogOpen() || !section.current?.offsetParent) return;
      e.preventDefault();
      const i = suspects.findIndex((r) => r.key === open);
      const next = suspects[(i < 0 ? (e.shiftKey ? suspects.length - 1 : 0) : i + (e.shiftKey ? suspects.length - 1 : 1)) % suspects.length];
      setOpen(next.key);
      focusRow(next.key);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [suspects, open]);

  const onRowKey = (e: React.KeyboardEvent<HTMLLIElement>, r: RestoreRow) => {
    if (e.target !== e.currentTarget) return;
    if (e.key === "Enter") {
      e.preventDefault();
      setOpen(r.key);
    } else if (e.key === " ") {
      e.preventDefault();
      if (r.suspect && confirmable(r.suspect) && onChecked) set(r.suspect, !on(r.suspect));
      else setOpen(r.key);
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const all = Array.from(listRef.current?.querySelectorAll<HTMLElement>("[data-key]") ?? []);
      const i = all.indexOf(e.currentTarget);
      all[Math.max(0, Math.min(all.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))]?.focus();
    }
  };

  return (
    <div className="relative flex min-h-0 flex-1">
      <section ref={section} className="flex min-h-0 min-w-0 flex-1 flex-col bg-white" aria-label="还原摘要" data-gate="main">
        {header}
        <div className="flex h-8 shrink-0 flex-nowrap items-center gap-2 border-b border-ink-200 px-3 text-[13px] text-ink-700">
          <Icon name={report.totalSuspectCount ? "alert" : "check"} className={`h-4 w-4 shrink-0 ${report.totalSuspectCount ? "text-amber-700" : "text-emerald-700"}`} />
          <p className="min-w-0 flex-1 truncate" aria-live="polite" title={done ? doneStats(report) : previewStats(report, nChecked)}>
            {done ? doneStats(report) : previewStats(report, nChecked)}
            {report.wordRevisionsPreserved && <span className="text-ink-500"> · 已保留对方的修订痕迹</span>}
          </p>
          {onChecked && pickable.length > 1 && (
            <span className="flex shrink-0 items-center gap-1 text-[12px]">
              <button type="button" className="flex h-6 items-center rounded-sm px-1.5 text-seal-800 underline decoration-seal-200 underline-offset-4 hover:decoration-seal-700" onClick={() => onChecked(new Set(pickable.map((r) => r.suspect!.suspectId!)))}>
                全选可确认项
              </button>
              <button type="button" className="flex h-6 items-center rounded-sm px-1.5 text-ink-600 underline decoration-ink-300 underline-offset-4 hover:decoration-ink-600" onClick={() => onChecked(new Set(pickable.filter((r) => !on(r.suspect)).map((r) => r.suspect!.suspectId!)))}>
                反选
              </button>
            </span>
          )}
        </div>
        {restoredText !== undefined && (
          <div className="flex max-h-[30%] shrink-0 flex-col border-b border-ink-200">
            {nChecked > 0 && (
              <p className="flex h-7 shrink-0 items-center border-b border-amber-200 bg-amber-50 px-3 text-[12px] text-amber-900">
                已勾选 {nChecked} 处疑似项，点击「还原并复制」时将一并精确写回并复制最终结果。
              </p>
            )}
            <div className="min-h-0 overflow-y-auto whitespace-pre-wrap bg-ink-50/60 px-3 py-2 text-[13px] leading-relaxed text-ink-800" data-selectable="true" aria-label="还原后的文字">
              {restoredText}
            </div>
          </div>
        )}
        <ul ref={listRef} className="min-h-0 flex-1 overflow-y-auto" style={{ scrollbarGutter: "stable" }} aria-label="还原核验明细（↑↓ 移动，空格勾选，Enter 查看上下文，F7 跳到下一处疑似项）">
          {list.length === 0 && <li className="p-6 text-center text-[13px] text-ink-500">这份内容里没有需要还原的代号。</li>}
          {list.map((r, i) => (
            <Row key={r.key} r={r} first={i === 0} active={open === r.key} on={on(r.suspect)} editable={!!onChecked} onKey={(e) => onRowKey(e, r)} onOpen={() => setOpen(r.key)} onSet={(v) => r.suspect && set(r.suspect, v)} />
          ))}
        </ul>
      </section>
      {row && (
        <ContextDrawer
          key={row.key}
          title={row.suspect ? SUSPECT_LABEL[row.suspect.kind] : LABEL[row.group]}
          samples={[]}
          onClose={() => {
            setOpen(null);
            focusRow(row.key);
          }}
        >
          <SuspectDetail row={row} on={on(row.suspect)} editable={!!onChecked} onSet={(v) => row.suspect && set(row.suspect, v)} />
        </ContextDrawer>
      )}
    </div>
  );
}

function Row({ r, first, active, on, editable, onKey, onOpen, onSet }: { r: RestoreRow; first: boolean; active: boolean; on: boolean; editable: boolean; onKey: (e: React.KeyboardEvent<HTMLLIElement>) => void; onOpen: () => void; onSet: (v: boolean) => void }) {
  const s = r.suspect;
  const pick = !!s && confirmable(s);
  const tone = s ? (on ? (active ? "bg-seal-50" : "bg-white") : "bg-amber-50 hover:bg-amber-100/70") : active ? "bg-seal-50" : "hover:bg-ink-50";
  const where = r.fileName && r.fileName !== "粘贴的文字" ? `${r.fileName} · ${r.location}` : r.location;
  return (
    <li
      data-key={r.key}
      tabIndex={first ? 0 : -1}
      aria-current={active ? "true" : undefined}
      aria-label={s ? suspectAria(s, on) : `${LABEL[r.group]}，${r.location}，${r.from} 还原为 ${r.to ?? ""}`}
      onKeyDown={onKey}
      className={`mx-3 flex h-9 items-center gap-2 border-b border-dotted border-ink-300 px-1.5 text-[13px] ${tone}`}
    >
      {s ? (
        pick && editable ? (
          <input type="checkbox" tabIndex={-1} className="h-4 w-4 shrink-0 accent-seal-700" checked={on} aria-label={`确认按建议还原 ${s.matchedText}`} onChange={(e) => onSet(e.target.checked)} />
        ) : (
          <span className="w-4 shrink-0 text-center text-ink-400" aria-hidden="true">—</span>
        )
      ) : (
        <span className="w-4 shrink-0" aria-hidden="true" />
      )}
      <button type="button" tabIndex={-1} onClick={onOpen} className="flex min-w-0 flex-1 items-center gap-2 self-stretch text-left">
        <GroupTag group={r.group} on={on} pick={pick} />
        <span className="w-24 shrink-0 truncate text-ink-500" title={where}>
          {r.location}
        </span>
        <span className="min-w-0 flex-1 truncate text-ink-800" title={`${r.from} → ${r.to ?? ""}`}>
          <span className="font-mono text-[12.5px] text-ink-900">{r.from}</span>
          {r.to ? (
            <>
              <span className="mx-1.5 text-ink-300" aria-hidden="true">→</span>
              {s && <span className="text-ink-500">{on ? "" : "建议："}</span>}
              <span className={s && on ? "font-semibold text-seal-700" : "text-ink-800"}>{r.to}</span>
            </>
          ) : s ? (
            <span className="ml-2 text-ink-500">{s.kind === "ScaledAmountInferred" ? `推算约 ${s.inferredValue ?? "—"}，请人工核对` : s.kind === "UnknownBracketTag" ? "（本项目/记录无此代号）" : s.ambiguousCandidates?.length ? "（可能对应多个词条）" : "（无法唯一确定原词）"}</span>
          ) : null}
        </span>
      </button>
    </li>
  );
}

function GroupTag({ group, on, pick }: { group: RestoreGroup; on: boolean; pick: boolean }) {
  const [label, cls] =
    group === "suspect"
      ? on
        ? ["已确认写回", "border-seal-300 bg-white text-seal-700"]
        : pick
          ? ["疑似未还原", "border-amber-300 text-amber-800"]
          : ["需人工核对", "border-amber-300 text-amber-800"]
      : group === "confirmed"
        ? ["人工确认", "border-seal-300 bg-white text-seal-700"]
        : group === "variant"
          ? ["格式变体", "border-sky-200 text-sky-800"]
          : ["精准还原", "border-emerald-300 text-emerald-800"];
  return <span className={`w-[76px] shrink-0 rounded-sm border px-1 text-center text-[12px] leading-[18px] ${cls}`}>{label}</span>;
}

function SuspectDetail({ row, on, editable, onSet }: { row: RestoreRow; on: boolean; editable: boolean; onSet: (v: boolean) => void }) {
  const s = row.suspect;
  const where = row.fileName ? `${row.location}（${row.fileName}）` : row.location;
  if (!s) {
    return (
      <div className="min-h-0 flex-1 space-y-2 overflow-y-auto p-3 text-[13px] leading-relaxed text-ink-700" data-selectable="true">
        <p className="text-[12px] text-ink-500">位置：{where}</p>
        <p>
          <span className="font-mono">{row.from}</span> → <span className="font-semibold text-ink-900">{row.to}</span>
        </p>
        {row.group === "confirmed" && <p className="text-ink-600">这一处由您在核对上下文后确认，已按建议原词精确写回。</p>}
      </div>
    );
  }
  const has = !!s.contextSnippet && s.highlightStart !== undefined && s.highlightEnd !== undefined;
  const [a, b, c] = has ? sliceHighlight(s.contextSnippet!, s.highlightStart!, s.highlightEnd!) : ["", "", ""];
  const pick = confirmable(s);
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="min-h-0 flex-1 space-y-3 overflow-y-auto p-3 text-[13px] leading-relaxed text-ink-800">
        <p className="text-[12px] text-ink-500">位置：{where}</p>
        <figure className="border border-ink-200 bg-white px-3 py-2" data-selectable="true">
          <figcaption className="mb-1 text-[12px] text-ink-500">所在句子</figcaption>
          {has ? (
            <p className="[overflow-wrap:anywhere]">
              {a}
              <mark className={`px-0.5 text-ink-900 ${on ? "bg-seal-50 underline decoration-seal-700 underline-offset-4" : "bg-amber-50 underline decoration-amber-700 decoration-dashed underline-offset-4"}`}>{b}</mark>
              {c}
            </p>
          ) : (
            <p className="text-ink-600">未能提取该处前后文，建议导出后在原文件中直接核对。</p>
          )}
        </figure>
        {pick ? (
          <div>
            <p className="text-[12px] text-ink-500">建议还原为：</p>
            <p className="mt-0.5 [overflow-wrap:anywhere]">
              <span className={`font-semibold ${on ? "text-seal-700" : "text-ink-900"}`}>{s.suggestedReplacement}</span>
              {s.suggestedTag && <span className="ml-1.5 rounded-sm border border-seal-200 px-1 font-mono text-[12px] text-seal-700">{s.suggestedTag}</span>}
            </p>
          </div>
        ) : (
          <div className="border border-amber-300 bg-amber-50 px-2.5 py-2 text-amber-900">
            <p>{suspectExplain(s)}</p>
            {!!s.ambiguousCandidates?.length && (
              <ul className="mt-1 list-disc pl-5" data-selectable="true">
                {s.ambiguousCandidates.map((x) => (
                  <li key={x}>{x}</li>
                ))}
              </ul>
            )}
          </div>
        )}
      </div>
      {pick && (
        <div className="shrink-0 border-t border-ink-200 px-3 py-2.5">
          {editable ? (
            <label className="flex items-center gap-2 text-[13px] font-medium text-ink-900">
              <input type="checkbox" className="h-4 w-4 accent-seal-700" checked={on} onChange={(e) => onSet(e.target.checked)} />
              确认按建议还原这一处
            </label>
          ) : (
            <p className="text-[13px] text-ink-700">{on ? "已确认按建议还原。" : "未勾选，这一处保持原样。"}</p>
          )}
          <p className="mt-1 text-[12px] leading-relaxed text-ink-500">{editable ? suspectExplain(s) : "未勾选时软件不会改动此处。"}</p>
        </div>
      )}
    </div>
  );
}
