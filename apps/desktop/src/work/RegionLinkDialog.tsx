// 「一键替换地区」含地名公共机构轻确认：默认勾选联动，
// 焦点落在主按钮，Enter 确认、Esc 取消且不改动任何勾选、Space 切换复选框。
import { useState } from "react";
import { regionHint, type RegionConflict } from "../lib/quick.ts";
import { Button, Checkbox, Dialog } from "../ui/kit.tsx";

export function RegionLinkDialog({ conflicts, regionCount, onClose, onConfirm }: { conflicts: RegionConflict[]; regionCount: number; onClose: () => void; onConfirm: (withPublic: boolean) => void }) {
  const [withPublic, setWithPublic] = useState(true);
  return (
    <Dialog
      title="同时替换含这些地名的公共机构？"
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>取消</Button>
          <Button variant="primary" data-autofocus onClick={() => onConfirm(withPublic)}>
            {withPublic ? `替换地区并联动替换（共 ${regionCount + conflicts.length} 项）` : `仅替换地区（${regionCount} 项）`}
          </Button>
        </>
      }
    >
      <p className="text-[13px] leading-relaxed text-ink-700">
        本批有 {conflicts.length} 个默认保留的公共机构名称里带有对应地名。若只替换地区名、保留这些机构原文，导出时会被原文残留复查拦下。
      </p>
      <ul className="mt-3 max-h-52 overflow-y-auto border border-ink-300 bg-white" aria-label="含对应地名的公共机构">
        {conflicts.map((c) => (
          <li key={c.row.key} className="flex h-9 items-center gap-3 border-b border-dotted border-ink-300 px-3 text-[14px] last:border-b-0">
            <span className="min-w-0 flex-1 truncate font-semibold text-ink-900" title={c.row.original}>
              {c.row.original}
            </span>
            <span className="shrink-0 whitespace-nowrap rounded-sm border border-ink-300 px-1.5 text-[12px] leading-[18px] text-ink-600" title={c.regions.join("、")}>
              {regionHint(c.regions)}
            </span>
          </li>
        ))}
      </ul>
      <div className="mt-3">
        <Checkbox checked={withPublic} onChange={setWithPublic}>
          一并替换这些公共机构
          <span className="mt-0.5 block text-[12px] text-ink-500">勾选后这些机构将与地区名一同替换为代号；在地区名组点「取消全选」时同步恢复。</span>
        </Checkbox>
      </div>
      {!withPublic && (
        <p className="mt-2 rounded-sm border border-amber-300 bg-amber-50 px-2.5 py-1.5 text-[12px] leading-relaxed text-amber-900" role="status">
          只替换地区名时，这些机构保留原文；对应地区行会提示机构名里仍有原文，直接导出可能被残留检查拦下。
        </p>
      )}
    </Dialog>
  );
}
