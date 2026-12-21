// 单一脱敏计划：摘要里的勾选、改词、补录、合并与地区切换都是对 MaskPlan 的原子编辑。
// 编辑按版本串行提交，必须带上一次返回的 planVersion；失败时界面回到计划原样，不在前端另记一份选择。
import { useCallback, useRef, useState } from "react";
import { api, toCommandError } from "../api/client.ts";
import type { CommandError, MaskPlanDto, PlanEdit } from "../api/types.ts";

export function useMaskPlan(session: string, initial: MaskPlanDto) {
  const [plan, setPlan] = useState(initial);
  /** 已发出、尚未返回的勾选，按原词即时显示。 */
  const [optimistic, setOptimistic] = useState<Record<string, boolean>>({});
  const [pending, setPending] = useState(0);
  const version = useRef(initial.planVersion);
  const chain = useRef<Promise<unknown>>(Promise.resolve());

  /** 串行提交一次编辑。成功返回新计划；失败抛出后端错误，计划保持原版本。 */
  const update = useCallback(
    (edit: PlanEdit): Promise<MaskPlanDto> => {
      if (edit.action === "toggle") setOptimistic((o) => ({ ...o, [edit.original]: edit.selected }));
      setPending((n) => n + 1);
      const job = chain.current.then(async () => {
        try {
          const next = await api.maskPlanUpdate(session, version.current, edit);
          version.current = next.planVersion;
          setPlan(next);
          return next;
        } catch (e) {
          throw toCommandError(e);
        } finally {
          if (edit.action === "toggle") {
            setOptimistic((o) => {
              const n = { ...o };
              delete n[edit.original];
              return n;
            });
          }
          setPending((n) => n - 1);
        }
      });
      chain.current = job.catch(() => undefined);
      return job;
    },
    [session],
  );

  /** 导出复查把新候选写进计划后，用错误里带回的完整计划替换摘要。 */
  const replace = useCallback((next: MaskPlanDto) => {
    version.current = next.planVersion;
    setPlan(next);
  }, []);

  /** 等待已发出的编辑全部落定，再读版本号提交导出。 */
  const settle = useCallback(() => chain.current.then(() => version.current), []);

  return { plan, update, replace, settle, optimistic, busy: pending > 0 };
}

/** 复查退回摘要：ERR_REVIEW_CANDIDATES 的 detail 里带着已写入新候选的完整计划。 */
export function reviewPlan(e: CommandError | null): MaskPlanDto | null {
  if (e?.code !== "ERR_REVIEW_CANDIDATES") return null;
  const p = e.detail?.plan as MaskPlanDto | undefined;
  return p && Array.isArray(p.entities) ? { ...p, planVersion: Number(e.detail?.planVersion ?? p.planVersion) } : null;
}
