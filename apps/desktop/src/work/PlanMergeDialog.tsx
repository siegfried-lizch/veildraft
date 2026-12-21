// 把一个实体并入同类的另一个实体（MaskPlan merge_entities）：保留目标代号，来源全称转为目标的简称、曾用名或英文名。
import { useState } from "react";
import type { AliasForm, HexId, MaskPlanDto } from "../api/types.ts";
import { Button, Dialog, inputCls } from "../ui/kit.tsx";

type Form = Exclude<AliasForm, "Full" | "Role">;
const FORMS: Array<{ value: Form; label: string }> = [
  { value: "Short", label: "简称" },
  { value: "Former", label: "曾用名" },
  { value: "English", label: "英文名" },
  { value: "EnglishShort", label: "英文简称" },
];

export function PlanMergeDialog({ plan, sourceId, busy, onClose, onMerge }: { plan: MaskPlanDto; sourceId: HexId; busy?: boolean; onClose: () => void; onMerge: (targetId: HexId, form: Form) => void }) {
  const source = plan.entities.find((e) => e.entityId === sourceId);
  const targets = plan.entities.filter((e) => e.entityId !== sourceId && e.kind === source?.kind && e.terms.some((t) => t.samples.length));
  const [target, setTarget] = useState(targets[0]?.entityId ?? "");
  const [form, setForm] = useState<Form>("Former");
  const tag = (id: string) => plan.entities.find((e) => e.entityId === id)?.terms.find((t) => t.form === "Full")?.previewTag;
  return (
    <Dialog
      title="合并为同一主体"
      dismissible={!busy}
      onClose={onClose}
      footer={
        <>
          <Button disabled={busy} onClick={onClose}>
            取消
          </Button>
          <Button variant="primary" busy={busy} disabled={!target} onClick={() => onMerge(target, form)}>
            合并
          </Button>
        </>
      }
    >
      {!targets.length ? (
        <p className="text-[13px] text-ink-600">本批没有同类的其他主体可以合并。</p>
      ) : (
        <div className="space-y-3 text-[13px] text-ink-700">
          <p>
            “<b className="text-ink-900">{source?.full}</b>”并入：
          </p>
          <select aria-label="合并到" className={inputCls} value={target} onChange={(e) => setTarget(e.target.value)}>
            {targets.map((e) => (
              <option key={e.entityId} value={e.entityId}>
                {e.full}
                {tag(e.entityId) ? `  ${tag(e.entityId)}` : ""}
              </option>
            ))}
          </select>
          <fieldset className="flex flex-wrap gap-x-4 gap-y-1">
            <legend className="mb-1 text-ink-500">作为它的</legend>
            {FORMS.map((f) => (
              <label key={f.value} className="flex cursor-pointer items-center gap-1.5">
                <input type="radio" name="merge-form" className="h-3.5 w-3.5 accent-ink-800" checked={form === f.value} onChange={() => setForm(f.value)} />
                {f.label}
              </label>
            ))}
          </fieldset>
        </div>
      )}
    </Dialog>
  );
}
