// 摘要左侧 200px 文件栏（双模式共用）：来自文件夹时按相对目录排序，副行等宽灰墨显示子目录。
import type { ReactNode } from "react";
import type { InspectedFileDto } from "../api/types.ts";
import { relDir } from "../lib/files.ts";
import { excluded, type Policies } from "../lib/risks.ts";
import { Icon } from "../ui/kit.tsx";

export function FileColumn({ files, policies, total, onRemove, children }: { files: InspectedFileDto[]; policies: Policies; total: number; onRemove?: (f: InspectedFileDto) => void; children?: ReactNode }) {
  const sorted = [...files].sort((a, b) => (a.relativePath ?? a.fileName).localeCompare(b.relativePath ?? b.fileName, "zh-CN"));
  return (
    <aside className="flex w-[200px] shrink-0 flex-col border-r border-ink-200 bg-ink-50/60" aria-label="文件列表" data-gate="sidebar">
      <p className="flex h-8 shrink-0 items-center px-3 text-[12px] font-semibold text-ink-600">文件（{total}）</p>
      <ul className="min-h-0 flex-1 overflow-y-auto">
        {sorted.map((f) => {
          const dir = relDir(f.relativePath);
          const out = excluded(policies[f.fileId]);
          return (
            <li key={f.fileId} className={`group flex items-center gap-2 px-3 text-[13px] ${dir ? "h-11" : "h-9"}`} title={f.blockingError ? `${f.blockingError.title}：${f.blockingError.message}` : (f.relativePath ?? f.path)}>
              <Icon name={f.blockingError || out ? "cross" : "check"} className={`h-4 w-4 shrink-0 ${f.blockingError ? "text-rose-600" : out ? "text-ink-400" : "text-emerald-600"}`} />
              <span className="flex min-w-0 flex-1 flex-col">
                {dir && <span className="truncate font-mono text-[11px] leading-4 text-ink-500">{dir}</span>}
                <span className={`truncate ${f.blockingError ? "text-rose-800" : out ? "text-ink-400 line-through" : "text-ink-800"}`}>{f.fileName}</span>
              </span>
              {onRemove && total > 1 && (
                <button type="button" className="hidden h-6 shrink-0 rounded px-1 text-[12px] text-ink-500 hover:bg-ink-200 group-hover:block group-focus-within:block" onClick={() => onRemove(f)}>
                  移出
                </button>
              )}
            </li>
          );
        })}
        {children}
      </ul>
    </aside>
  );
}
