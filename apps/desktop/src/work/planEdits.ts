// 摘要上的词条编辑一律落成 MaskPlan 原子操作（双模式共用）。
import type { EntityKind, MaskPlanDto, PlanEdit } from "../api/types.ts";
import { planRows, type SummaryRow } from "../lib/quick.ts";

// 对齐核心 normalized：计划按规范词勾选，摘要行键仍保留计划返回的实际写法。
const planWord = (s: string) => s.normalize("NFKC").replace(/[\p{White_Space}\u200b-\u200f\u2060\ufeff\u00ad]/gu, "");

type Update = (edit: PlanEdit) => Promise<MaskPlanDto>;

/**
 * 改词：全称在原编号上改名，简称与已确认短简称跟随，代号立即刷新；
 * 简称等其他写法改词时补录新词并取消原词（只改类别时整张卡改类）。
 */
export async function editTerm(update: Update, row: SummaryRow, kind: EntityKind, word: string): Promise<MaskPlanDto> {
  const renamed = word !== row.original;
  if (row.entityId && (row.form === "Full" || !renamed)) {
    return update({ action: "rename_full", entityId: row.entityId, ...(renamed ? { original: word } : {}), ...(kind !== row.kind ? { kind } : {}) });
  }
  const added = await update({ action: "add_term", original: word, kind });
  // 等价写法在后端是同一项，取消原词会把刚勾选的新词一起取消。
  if (row.entityId && row.selected && planWord(word) !== planWord(row.original) && termKey(added, word)) {
    return update({ action: "toggle", original: row.original, selected: false });
  }
  return added;
}

/**
 * 改词命中本批已有全称、后端自动合并时，返回目标词条所在摘要行的键（`实体:原词`）。
 * 先用整份返回计划更新状态，再按 mergedInto.entityId 定位；目标写法以计划里的全称为准。
 */
export function mergedTarget(plan: MaskPlanDto): { key: string; original: string } | null {
  const m = plan.mergedInto;
  if (!m) return null;
  const e = plan.entities.find((x) => x.entityId === m.entityId);
  const t = e?.terms.find((x) => x.original === m.original) ?? e?.terms.find((x) => x.form === "Full") ?? e?.terms[0];
  const original = t?.original ?? m.original;
  return { key: `${m.entityId}:${original}`, original };
}

/**
 * 改词后新词所在摘要行的键（`实体:原词`）。同名词条有多个时取已勾选的那条；计划里没有或零命中返回 null。
 */
export function termKey(plan: MaskPlanDto, original: string): string | null {
  const wanted = planWord(original);
  const hits = planRows(plan, [], new Set()).filter((row) => planWord(row.original) === wanted);
  return (hits.find((row) => row.selected) ?? hits[0])?.key ?? null;
}

/** 改词成功（未自动合并）的轻提示。 */
export const renamedNotice = (original: string) => `已改为“${original}”`;

/** 合并后的轻提示原文（不打断，不报错）。 */
export const mergedNotice = (original: string) => `已取消误抓词，并合并到已有词条“${original}”`;

/** 补录（手动或全文划词）：已在摘要里的词直接勾选，新词登记进本批计划。返回是否为已有词。 */
export async function addTerm(update: Update, rows: SummaryRow[], word: string, kind: EntityKind): Promise<boolean> {
  const known = rows.find((r) => r.original === word);
  if (known) {
    if (known.checkable !== false && !known.selected) await update({ action: "toggle", original: word, selected: true });
    return true;
  }
  await update({ action: "add_term", original: word, kind });
  return false;
}

/** 复查新增的词：一键全部改为保留。 */
export async function keepReview(update: Update, rows: SummaryRow[]): Promise<void> {
  for (const r of rows.filter((x) => x.fromReview && x.selected && x.checkable !== false)) await update({ action: "toggle", original: r.original, selected: false });
}
