// 已登记词残留拦截（双模式共用）。只处理真正已登记、仍在导出件里出现的词：按代号聚合展示真实词条与上下文，
// 只有后端给出 allowKey 的代号可在确认后放行；黑名单与金额只给出路不给放行。未登记的疑似词不进这里，
// 而是由复查退回摘要（ERR_REVIEW_CANDIDATES）。放行在本批内累积，由调用方合并后一次提交。
import { useMemo, useState } from "react";
import type { CommandError, ResidueHit } from "../api/types.ts";
import { sliceHighlight } from "../lib/quick.ts";
import { Button, Dialog } from "../ui/kit.tsx";

/** 只收已登记词（有实体、金额或黑名单）。没有归属的命中不能落进放行框，交给复查退回摘要。 */
export function residueHits(e: CommandError | null): ResidueHit[] | null {
  if (e?.code !== "ERR_RESIDUE_DETECTED") return null;
  const hits = ((e.detail?.hits as ResidueHit[] | undefined) ?? []).filter((h) => !!h.entityId || !!h.isAmount || !!h.fromBlocklist);
  return hits.length ? hits : null;
}

/** 后端按代号给出的命中下标；只有命中未被过滤时下标才对得上，否则改由前端按代号聚合。 */
export function residueIndex(e: CommandError | null): Record<string, number[]> | undefined {
  const all = (e?.detail?.hits as unknown[] | undefined) ?? [];
  return residueHits(e)?.length === all.length ? (e?.detail?.groups as Record<string, number[]> | undefined) : undefined;
}

export interface ResidueGroup {
  tag: string;
  original: string;
  hits: ResidueHit[];
  total: number;
  /** 可放行时为后端给出的放行键。 */
  allowKey: string | null;
  why: string | null;
}

/** 按代号聚合；优先使用后端给出的 groups 下标。 */
export function residueGroups(hits: ResidueHit[], groups?: Record<string, number[]>): ResidueGroup[] {
  const map = new Map<string, ResidueHit[]>();
  if (groups && Object.keys(groups).length) {
    for (const [tag, idx] of Object.entries(groups)) map.set(tag, idx.map((i) => hits[i]).filter(Boolean));
  }
  for (const h of hits) {
    if ([...map.values()].some((list) => list.includes(h))) continue;
    map.set(h.matchedTag, [...(map.get(h.matchedTag) ?? []), h]);
  }
  return [...map.entries()]
    .filter(([, list]) => list.length)
    .map(([tag, list]) => {
      const key = list.find((h) => h.allowKey)?.allowKey ?? null;
      const blocked = list.some((h) => h.fromBlocklist);
      const amount = list.some((h) => h.isAmount);
      return {
        tag,
        original: list.find((h) => h.original)?.original ?? "",
        hits: list,
        total: list.reduce((n, h) => n + (h.hitCount || 1), 0),
        allowKey: blocked || amount ? null : key,
        why: blocked ? "黑名单词，不能放行" : amount ? "金额不能放行" : key ? null : "不能放行",
      };
    });
}

export function ResidueDialog({
  hits,
  groups,
  title,
  onClose,
  onRelease,
  onExclude,
}: {
  hits: ResidueHit[];
  groups?: Record<string, number[]>;
  title?: string;
  onClose: () => void;
  onRelease: (keys: string[]) => void;
  /** 把残留所在文件排除出本批（文字粘贴没有此项）。 */
  onExclude?: (fileId: string) => void;
}) {
  const list = useMemo(() => residueGroups(hits, groups), [hits, groups]);
  const [release, setRelease] = useState<Set<string>>(new Set());
  const [confirming, setConfirming] = useState(false);
  const chosen = list.filter((g) => g.allowKey && release.has(g.allowKey));
  if (confirming) {
    return (
      <Dialog
        title="确认放行这些原文？"
        tone="danger"
        onClose={() => setConfirming(false)}
        footer={
          <>
            <Button variant="primary" data-autofocus onClick={() => setConfirming(false)}>
              取消
            </Button>
            <Button variant="danger" onClick={() => onRelease(chosen.map((g) => g.allowKey!))}>
              放行并导出
            </Button>
          </>
        }
      >
        <p className="text-[14px] leading-relaxed text-ink-700">以下原文会原样出现在导出文件里，只在确认属于公开信息时放行：</p>
        <ul className="mt-2 space-y-1 text-[14px]" data-selectable="true">
          {chosen.map((g) => (
            <li key={g.tag} className="flex items-baseline gap-2">
              <span className="font-semibold text-ink-900">{g.original || g.tag}</span>
              <span className="font-mono text-[12px] text-ink-500">{g.tag}</span>
            </li>
          ))}
        </ul>
      </Dialog>
    );
  }
  return (
    <Dialog
      title={title ?? "导出文件里仍有原文，已拦下"}
      tone="danger"
      onClose={onClose}
      width="max-w-2xl"
      footer={
        <>
          <Button variant="primary" data-autofocus onClick={onClose}>
            返回摘要
          </Button>
          <Button variant="danger" disabled={!chosen.length} onClick={() => setConfirming(true)}>
            放行所选
          </Button>
        </>
      }
    >
      <p className="text-[13px] text-ink-600">已登记的词仍出现在以下位置。核对后返回摘要，或放行确属公开的信息。</p>
      <ul className="mt-2 max-h-[46vh] overflow-y-auto border-t border-ink-900" aria-label="残留明细">
        {/* 每行是一组代号（h），放行状态只看这一组的 allowKey。 */}
        {list.map((h) => {
          const files = [...new Map(h.hits.filter((x) => x.fileId).map((x) => [x.fileId!, x.fileName ?? ""])).entries()];
          return (
            <li key={h.tag} className="border-b border-dotted border-ink-300 py-2">
              <div className="flex items-center gap-2 text-[14px]">
                <input
                  type="checkbox"
                  aria-label={`放行 ${h.original || h.tag}`}
                  className="h-4 w-4 shrink-0 accent-rose-700"
                  disabled={!h.allowKey}
                  title={h.why ?? undefined}
                  checked={!!h.allowKey && release.has(h.allowKey)}
                  onChange={(e) => {
                    const n = new Set(release);
                    if (e.target.checked) n.add(h.allowKey!);
                    else n.delete(h.allowKey!);
                    setRelease(n);
                  }}
                />
                <span className="min-w-0 truncate font-semibold text-ink-900" data-selectable="true">{h.original || "（原文未提供）"}</span>
                <span className="shrink-0 rounded-sm border border-seal-200 px-1 font-mono text-[12px] text-seal-700">{h.tag}</span>
                <span className="shrink-0 text-[12px] tabular-nums text-ink-500">×{h.total}</span>
                <span className="flex-1" />
                {h.why && <span className="shrink-0 text-[12px] text-ink-500">{h.why}</span>}
                {onExclude && files.length === 1 && (
                  <button type="button" className="flex h-6 shrink-0 items-center rounded-sm px-1 text-[12px] text-ink-700 underline decoration-ink-300 underline-offset-4 hover:decoration-ink-700" title={files[0][1]} onClick={() => onExclude(files[0][0])}>
                    排除此文件
                  </button>
                )}
              </div>
              <ul className="mt-1 space-y-0.5 pl-6">
                {h.hits.slice(0, 3).map((x, i) => {
                  const at = x.snippet && x.original ? x.snippet.indexOf(x.original) : -1;
                  const [a, b, c] = at >= 0 ? sliceHighlight(x.snippet!, at, at + x.original!.length) : [x.snippet ?? "", "", ""];
                  return (
                    <li key={i} className="flex min-w-0 gap-2 text-[12px] text-ink-600">
                      <span className="max-w-[45%] shrink-0 truncate text-ink-500" title={`${x.fileName ?? ""} · ${x.partLabel}${x.location ? ` · ${x.location}` : ""}`}>
                        {[x.fileName, x.partLabel].filter(Boolean).join(" · ")}
                      </span>
                      <span className="min-w-0 truncate text-ink-800" data-selectable="true">
                        {a}
                        {b && <mark className="bg-amber-200 px-0.5 text-ink-900">{b}</mark>}
                        {c}
                      </span>
                    </li>
                  );
                })}
                {h.hits.length > 3 && <li className="text-[12px] text-ink-500">另有 {h.hits.length - 3} 处</li>}
              </ul>
            </li>
          );
        })}
      </ul>
    </Dialog>
  );
}
