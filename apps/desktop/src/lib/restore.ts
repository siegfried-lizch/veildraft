// 还原摘要的纯界面逻辑：疑似项分类、默认不勾选的人工确认、统计条与风险条文案。
// 不做任何还原判断：能否确认只看后端给的 confirmable，写回位置以本地处理组件的核验结果为准。
import type { RestoreSuspectItemDto, RestoreVerificationReportDto, SuspectKind } from "../api/types.ts";
import type { RiskTone } from "./risks.ts";

export const SUSPECT_LABEL: Record<SuspectKind, string> = {
  BareLabel: "漏写方括号的代号",
  MergedLabels: "被合并简写的代号",
  TranslatedLabel: "被译成英文的代号",
  UnknownBracketTag: "未登记的代号",
  ScaledAmountInferred: "改动后推算的金额",
};

export type RestoreGroup = "suspect" | "confirmed" | "variant" | "exact";

export interface RestoreRow {
  key: string;
  group: RestoreGroup;
  location: string;
  fileName?: string;
  /** 行内主文：疑似项为原文，其他为代号或变体写法。 */
  from: string;
  /** 行内去向：建议原词或已还原的原词；不可推断时为空。 */
  to: string | null;
  /** 疑似项才有。 */
  suspect?: RestoreSuspectItemDto;
}

/** 仅后端判定唯一可推断、且带确认标识的疑似项可勾选。 */
export function confirmable(s: RestoreSuspectItemDto): s is RestoreSuspectItemDto & { suspectId: string } {
  return s.confirmable === true && !!s.suspectId && !!s.suggestedReplacement;
}

export function restoreRows(r: RestoreVerificationReportDto): RestoreRow[] {
  return [
    ...r.suspectItems.map((s, i): RestoreRow => ({
      key: s.suspectId ?? `s${i}`,
      group: "suspect",
      location: s.location,
      fileName: s.fileName,
      from: s.matchedText,
      to: s.suggestedReplacement ?? null,
      suspect: s,
    })),
    ...(r.confirmedSuspectItems ?? []).map((c): RestoreRow => ({ key: `c-${c.suspectId}`, group: "confirmed", location: c.location, fileName: c.fileName, from: c.matchedText, to: c.restoredTo })),
    ...r.variantItems.map((v, i): RestoreRow => ({ key: `v${i}`, group: "variant", location: v.location, from: v.rawVariant, to: v.restoredTo })),
    ...r.exactItems.map((e, i): RestoreRow => ({ key: `e${i}`, group: "exact", location: e.location, from: e.tag, to: e.restoredTo })),
  ];
}

/** 只保留仍有效的勾选：换批次或重新预览后，旧勾选一律作废。 */
export function validChecked(r: RestoreVerificationReportDto, checked: ReadonlySet<string>): string[] {
  return r.suspectItems.filter(confirmable).map((s) => s.suspectId).filter((id) => checked.has(id));
}

export function previewStats(r: RestoreVerificationReportDto, checked: number): string {
  return `精准还原 ${r.totalExactCount} 处 · 自动修正格式变体 ${r.totalVariantCount} 处 · 疑似未还原需核对 ${r.totalSuspectCount} 处${checked ? `（已勾选确认 ${checked} 处）` : ""}`;
}

export function doneStats(r: RestoreVerificationReportDto): string {
  return `精准还原 ${r.totalExactCount} 处 · 人工确认还原 ${r.totalConfirmedSuspectCount ?? 0} 处 · 格式变体 ${r.totalVariantCount} 处 · 仍需核对 ${r.totalSuspectCount} 处`;
}

export function restoreRisk(r: RestoreVerificationReportDto, checked: number, text: boolean): { tone: RiskTone; text: string } {
  const n = r.totalSuspectCount;
  const pickable = r.suspectItems.filter(confirmable).length;
  if (!n) return { tone: "ok", text: text ? "代号已全部还原" : "代号已全部还原，另存为「原名_还原」" };
  // 后端判定无法唯一推断的项不能勾选：只提示人工核对，不再让用户去找不存在的勾选框。
  if (!pickable) return { tone: "warn", text: `${n} 处需人工核对，软件不改动` };
  if (!checked) return { tone: "warn", text: `${n} 处疑似未还原，${pickable} 处可勾选确认` };
  if (checked < n) return { tone: "warn", text: `已确认 ${checked} 处，另 ${n - checked} 处保持原样` };
  return { tone: "ok", text: `已确认全部 ${checked} 处，将一并写回` };
}

/** 完成态主标题：仍有未勾选疑似项时提示核对。 */
export function doneTitle(r: RestoreVerificationReportDto, how: { text: boolean; copied: boolean; fileName?: string }): string {
  const remain = r.totalSuspectCount;
  if (how.text) {
    if (!how.copied) return remain ? `已还原，复制失败，请勿粘贴；另有 ${remain} 处疑似项建议人工核对` : "已还原，复制失败，请勿粘贴";
    return remain ? `已还原并复制，另有 ${remain} 处疑似项建议人工核对` : "已还原并复制到剪贴板";
  }
  return remain ? `已还原并保存，另有 ${remain} 处疑似项建议人工核对` : `已还原并保存 ${how.fileName ?? ""}`.trim();
}

/** 抽屉说明：不可确认的原因，全部用人话。 */
export function suspectExplain(s: RestoreSuspectItemDto): string {
  if (s.kind === "ScaledAmountInferred") return `这处金额被对方或 AI 改写过，按本批倍数推算约 ${s.inferredValue ?? "—"}。因涉及尾数与合计联动，软件不自动写回，请导出后人工核对。`;
  if (s.kind === "UnknownBracketTag") return "当前项目/记录里没有这个代号，可能是选错了批次，或代号已被对方改坏。软件不会改动这一处。";
  if (s.ambiguousCandidates?.length) return "可能对应以下多个词条，为防改错软件不自动替换，请导出后人工改回：";
  if (confirmable(s)) return "默认不勾选。仅在核对上下文确认无误后勾选，导出时将精确写回原词。";
  return s.unconfirmableReason || "无法唯一确定原词，软件不会改动这一处，请导出后人工核对。";
}

export function suspectAria(s: RestoreSuspectItemDto, on: boolean): string {
  const head = `疑似未还原，${s.location}，${s.matchedText}`;
  if (!confirmable(s)) return `${head}，需人工核对，软件不会改动`;
  return `${head}，建议还原为${s.suggestedReplacement}，当前${on ? "已勾选" : "未勾选"}`;
}
