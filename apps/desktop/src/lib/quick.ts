// 极速模式与双模式共用摘要的纯界面逻辑：按 MaskPlan 生成词条行、分组、汇总、保留期与时间文案。不做任何脱敏判断。
import type { AliasForm, DetectedCandidateDto, EntityKind, HexId, MaskPlanDto, QuickBatchListItemDto, QuickRetentionPolicy, ReviewBadgeKind } from "../api/types.ts";
import { termTotal, type NumericPlan } from "./numeric.ts";

export type GroupKey = "review" | "company" | "person" | "ids" | "other" | "public" | "region";
/** 摘要里的全部分组：普通分组 + 最后的「低置信」核对区。 */
export type SummaryGroup = GroupKey | "low";

/** 摘要分组：note 为分组名后的小字口径（地区名按当前勾选动态给出）。 */
export const GROUPS: Array<{ key: GroupKey; label: string; note?: string }> = [
  { key: "review", label: "复查新发现" },
  { key: "company", label: "公司与机构" },
  { key: "person", label: "人员" },
  { key: "ids", label: "编号与联系方式" },
  { key: "other", label: "地址与其他" },
  { key: "public", label: "公共机构", note: "默认保留" },
  { key: "region", label: "地区名" },
];

export function groupOf(kind: EntityKind, isPublic: boolean): GroupKey {
  if (isPublic) return "public";
  if (kind === "Region") return "region";
  if (kind === "Company" || kind === "Organization") return "company";
  if (kind === "Person") return "person";
  if (kind === "Identifier") return "ids";
  return "other";
}

/** 摘要行：计划词条与未登记的低置信提示映射到同一结构，供 BatchSummary 双模式复用。 */
export interface SummaryRow {
  key: string;
  original: string;
  /** 勾选时的代号，未勾选界面显示「保留原文」。 */
  tag: string | null;
  kind: EntityKind;
  /** 「low」：低置信核对区（未登记提示与已勾选的本地模型提示）。 */
  group: SummaryGroup;
  count: number;
  checking?: "loading" | "error";
  confidence: "High" | "Medium" | "Low";
  reason?: string;
  isPublic: boolean;
  isRegion?: boolean;
  isSurnameTitle?: boolean;
  /** 两字以内公司或机构简称。 */
  isShort: boolean;
  /** 短简称尚未确认：需明确「确认替换」或「不替换」才能导出。 */
  unconfirmed?: boolean;
  /** 未确认短简称已选「不替换」。 */
  decided?: boolean;
  /** false：全局黑名单，必须替换，不能取消。 */
  checkable?: boolean;
  /** 低置信提示类别（六类）；有则行内显示「疑似人名 / 疑似机构 …」。 */
  badge?: ReviewBadgeKind;
  /** 疑似简称关联的本批全称。 */
  linked?: string;
  /** 冲突备选：模型给出与规则不同的人名范围，勾选后按此范围替换。 */
  conflict?: boolean;
  /** 计划里的勾选状态；低置信提示未登记，恒为 false。 */
  selected: boolean;
  /** 计划实体与写法，用于改词与合并；未登记提示没有。 */
  entityId?: HexId;
  form?: AliasForm;
  /** 导出复查时新发现并退回摘要的词。 */
  fromReview?: boolean;
  /** 第一处上下文（复查新词展示位置用）。 */
  where?: string;
}

export function badgeCounts(rows: SummaryRow[]): Array<{ badge: ReviewBadgeKind; label: string; n: number }> {
  return (Object.keys(BADGE_LABEL) as ReviewBadgeKind[])
    .map((badge) => ({ badge, label: BADGE_LABEL[badge], n: rows.filter((r) => r.badge === badge).length }))
    .filter((x) => x.n > 0);
}

export const isShortAlias = (s: string) => Array.from(s.trim()).length <= 2;
export const isRegionCandidate = (c: DetectedCandidateDto) => !!c.isRegion || c.suggestedKind === "Region";
const norm = (s: string) => s.normalize("NFKC").replace(/\s+/g, "");

/** 六类低置信提示的显示名。 */
export const BADGE_LABEL: Record<ReviewBadgeKind, string> = {
  SuspectedPerson: "疑似人名",
  SuspectedOrg: "疑似机构",
  SuspectedAlias: "疑似简称",
  SuspectedAddress: "疑似地址",
  SuspectedSecurityName: "疑似证券简称",
  SuspectedPublic: "疑似公共机构",
};
/** 冲突备选沿用 SuspectedPerson，靠后端固定原因文案区分（契约未另设字段）。 */
export const CONFLICT_REASON = "可能是人名，勾选后按此范围替换";

/** 提示类别：后端给的 reviewBadge 优先；旧后端的本地模型人名提示回退为疑似人名。 */
export function badgeOf(c: DetectedCandidateDto): ReviewBadgeKind | undefined {
  if (c.reviewBadge) return c.reviewBadge;
  return c.source === "ModelFusion" && c.suggestedKind === "Person" ? "SuspectedPerson" : undefined;
}
const hintMeta = (c: DetectedCandidateDto) => ({ badge: badgeOf(c), linked: c.linkedEntityOriginal || undefined, conflict: c.reason === CONFLICT_REASON || undefined });

/** 未登记的低置信提示（本地模型六类提示、两字短词）：默认不替换，勾选即由计划确认登记。 */
export function rowFromCandidate(c: DetectedCandidateDto): SummaryRow {
  const isPublic = !!c.isPublicInstitution;
  const isRegion = isRegionCandidate(c);
  return {
    key: c.candidateId,
    ...hintMeta(c),
    original: c.original,
    tag: c.previewTag || c.existingTag || null,
    kind: c.suggestedKind,
    group: isRegion ? "region" : groupOf(c.suggestedKind, isPublic),
    count: c.occurrenceCount,
    confidence: c.confidence ?? (c.needsReview ? "Medium" : "High"),
    reason: c.reason,
    isPublic,
    isRegion,
    isSurnameTitle: c.isSurnameTitle,
    // 短简称提示只针对公司与机构简称；「王总」「李律师」等姓氏称谓按 D2 默认替换，不算短简称。
    isShort: (c.suggestedKind === "Company" || c.suggestedKind === "Organization") && !c.isSurnameTitle && isShortAlias(c.original),
    // 全局黑名单词只能替换，摘要里不给取消入口。
    checkable: c.source !== "GlobalBlocklist",
    selected: c.source === "GlobalBlocklist",
  };
}

/**
 * MaskPlan → 摘要行。只列本批真实命中（有样本）的词条，零命中的历史短简称不会出现，更不会阻断导出。
 * 公共机构、姓氏称谓、置信度等识别口径取自同名候选；勾选、代号、确认与黑名单一律以计划为准。
 */
export function planRows(plan: MaskPlanDto, candidates: DetectedCandidateDto[], kept: ReadonlySet<string>, hints: DetectedCandidateDto[] = []): SummaryRow[] {
  const byWord = new Map(candidates.map((c) => [norm(c.original), c]));
  // 已勾选（已登记进计划）的本地模型提示仍留在「低置信」核对区，可随时取消；绝不并入公共机构或地区名分组。
  const review = new Map(hints
    .filter((c) => c.source === "ModelFusion" || (c.source === "OrgOrPersonRule" && c.reviewBadge === "SuspectedPerson"))
    .map((c) => [norm(c.original), c]));
  const out: SummaryRow[] = [];
  for (const e of plan.entities) {
    for (const t of e.terms) {
      // samples 只含前 3 个样例，命中总数看 occurrenceCount（旧后端省略时退回样例数）。
      const hits = t.occurrenceCount ?? t.samples.length;
      if (!hits && !t.samples.length) continue;
      const c = byWord.get(norm(t.original));
      const isPublic = !!c?.isPublicInstitution;
      const isRegion = e.kind === "Region" || (!!c && isRegionCandidate(c));
      const fromReview = t.samples.some((x) => x.source === "review");
      const unconfirmed = !t.confirmed && !isRegion && !isPublic;
      const hint = fromReview ? undefined : review.get(norm(t.original));
      if (hint) {
        out.push({
          ...rowFromCandidate(hint),
          key: `${e.entityId}:${t.original}`,
          original: t.original,
          tag: t.previewTag,
          kind: e.kind,
          group: "low",
          count: t.occurrenceCount ?? (hint.occurrenceCount || t.samples.length),
          checkable: !t.mandatory,
          selected: t.selected || t.mandatory,
          entityId: e.entityId,
          form: t.form,
        });
        continue;
      }
      out.push({
        key: `${e.entityId}:${t.original}`,
        original: t.original,
        tag: t.previewTag,
        kind: e.kind,
        group: fromReview ? "review" : isRegion ? "region" : groupOf(e.kind, isPublic),
        count: t.occurrenceCount ?? (c && norm(c.original) === norm(t.original) && c.occurrenceCount ? c.occurrenceCount : t.samples.length),
        confidence: c?.confidence === "Medium" ? "Medium" : "High",
        reason: t.mandatory ? "全局黑名单词，必须替换" : fromReview ? "导出复查新发现" : c?.reason,
        isPublic,
        isRegion,
        isSurnameTitle: c?.isSurnameTitle,
        isShort: (e.kind === "Company" || e.kind === "Organization") && !isPublic && !c?.isSurnameTitle && isShortAlias(t.original),
        unconfirmed,
        decided: unconfirmed && kept.has(t.original),
        checkable: !t.mandatory,
        selected: t.selected || t.mandatory,
        entityId: e.entityId,
        form: t.form,
        fromReview,
        where: t.samples[0] ? [t.samples[0].fileName, t.samples[0].location].filter(Boolean).join(" · ") : undefined,
      });
    }
  }
  return out;
}

/** 低置信提示里尚未进入计划的词条。 */
export function hintRows(plan: MaskPlanDto, hints: DetectedCandidateDto[]): SummaryRow[] {
  const known = new Set(plan.entities.flatMap((e) => e.terms.map((t) => norm(t.original))));
  return hints.filter((c) => !known.has(norm(c.original))).map(rowFromCandidate);
}

/**
 * 摘要两段：普通分组行与「低置信」核对区行（已登记的模型提示 + 未登记提示）。
 * hints：极速取 lowConfidenceCandidates，项目取 confidence="Low" 的候选。
 */
export function summaryRows(plan: MaskPlanDto, candidates: DetectedCandidateDto[], hints: DetectedCandidateDto[], kept: ReadonlySet<string>): { rows: SummaryRow[]; lowRows: SummaryRow[] } {
  const all = planRows(plan, candidates, kept, hints);
  return { rows: all.filter((r) => r.group !== "low"), lowRows: [...all.filter((r) => r.group === "low"), ...hintRows(plan, hints)] };
}

/** 分组头「全选 / 取消全选」：可勾选项是否已全部勾选（黑名单必替项不计）。没有可勾选项返回 null（不显示按钮）。 */
export function allSelected(rows: SummaryRow[], isOn: (r: SummaryRow) => boolean): boolean | null {
  const free = rows.filter((r) => r.checkable !== false);
  return free.length ? free.every(isOn) : null;
}

/** 点「全选」（on=true）或「取消全选」（on=false）时要切换的行：只动状态不同的可勾选项，必替项原样保留。 */
export function selectTargets(rows: SummaryRow[], isOn: (r: SummaryRow) => boolean, on: boolean): SummaryRow[] {
  return rows.filter((r) => r.checkable !== false && isOn(r) !== on);
}

/** 本批仍待明确「确认替换 / 不替换」的两字以内短简称，按摘要顺序（频次高的在前）。 */
export function pendingShort(rows: SummaryRow[]): SummaryRow[] {
  return rows.filter((r) => r.unconfirmed && !r.decided).sort((a, b) => b.count - a.count);
}

/** 顶部待办条的点名文字：最多点名 2 个，其余以「等 N 个」收尾。 */
export function pendingLine(rows: SummaryRow[]): string {
  const names = rows.slice(0, 2).map((r) => `“${r.original}”`).join("、");
  return rows.length > 2 ? `${names} 等 ${rows.length} 个` : names;
}

/** 与后端残留扫描一致的比较口径：NFKC 归一化并去掉全部空白。 */
export const foldText = (s: string) => s.normalize("NFKC").replace(/\s+/g, "");
const contains = (outer: string, inner: string) => {
  const i = foldText(inner);
  return !!i && foldText(outer).includes(i);
};

/** 勾选替换的地区名，仍原样出现在保留原文的公共机构名称里（导出时会被残留扫描拦下）。 */
export function regionInKeptPublic(r: SummaryRow, rows: SummaryRow[], isOn: (r: SummaryRow) => boolean): SummaryRow[] {
  if (!r.isRegion || !isOn(r)) return [];
  return rows.filter((p) => p.isPublic && !isOn(p) && contains(p.original, r.original));
}

export interface RegionConflict {
  row: SummaryRow;
  regions: string[];
}

/**
 * 「一键替换地区」冲突集合：本批地区名全部改为替换后，
 * 仍保留原文、且名称里含其中任一地区名的公共机构。已手动勾选替换的机构不计入。
 */
export function regionConflicts(rows: SummaryRow[], isOn: (r: SummaryRow) => boolean, regions = rows.filter((r) => r.isRegion)): RegionConflict[] {
  return rows
    .filter((p) => p.isPublic && !isOn(p))
    .map((row) => ({ row, regions: regions.filter((r) => contains(row.original, r.original)).map((r) => r.original) }))
    .filter((c) => c.regions.length > 0);
}

/** 冲突行尾「含「江苏省」」：多个地名顿号拼接，最多 2 个后加「等」。 */
export function regionHint(regions: string[]): string {
  return `含${regions.slice(0, 2).map((r) => `「${r}」`).join("、")}${regions.length > 2 ? "等" : ""}`;
}

/** 复查新词排最前；每组内待确认排最前，其后按频次降序。 */
export function groupRows(rows: SummaryRow[], query = ""): Array<{ key: GroupKey; label: string; note?: string; rows: SummaryRow[] }> {
  const q = query.trim().toLowerCase();
  const hit = (r: SummaryRow) => !q || r.original.toLowerCase().includes(q) || (r.tag ?? "").toLowerCase().includes(q);
  const pending = (r: SummaryRow) => Number(r.confidence === "Medium" || (!!r.unconfirmed && !r.decided));
  return GROUPS.map((g) => ({
    ...g,
    rows: rows.filter((r) => r.group === g.key && hit(r)).sort((a, b) => pending(b) - pending(a) || b.count - a.count),
  })).filter((g) => g.rows.length > 0);
}

export interface SummaryTotal {
  /** 敏感词 X：勾选词条的出现次数之和。 */
  terms: number;
  /** 去重词条数（悬停用）。 */
  unique: number;
  /** 数据 Y：参与导出的金额 + 比率 + 其他定量数据计划处理量；本批无数值时为 null（顶栏不显示该段）。 */
  data: number | null;
  line: string;
  /** 悬停明细：去重词条数与三类分项。 */
  detail: string;
}

/** 顶栏实时加总「将替换 X 处敏感词 · Y 处数据」。 */
export function summaryTotal(rows: SummaryRow[], isOn: (r: SummaryRow) => boolean, numeric: NumericPlan | null): SummaryTotal {
  const { occurrences: terms, unique } = termTotal(rows, isOn);
  const data = numeric?.any ? numeric.total : null;
  const line = `将替换 ${terms} 处敏感词${data === null ? "" : ` · ${data} 处数据`}`;
  const parts = numeric?.any ? `\n数据 ${numeric.total} 处：金额 ${numeric.amount.planned} · 比率 ${numeric.ratio.planned} · 其他定量数据 ${numeric.quantity.planned}` : "";
  return { terms, unique, data, line, detail: `敏感词 ${unique} 个（去重），文中共 ${terms} 处${parts}` };
}

/** 本批仍保留原文的地区名数量。 */
export const keptRegions = (rows: SummaryRow[], isOn: (r: SummaryRow) => boolean) => rows.filter((r) => r.isRegion && !isOn(r)).length;

export const RETENTION_LABEL: Record<QuickRetentionPolicy, string> = {
  OnExit: "关闭即销毁",
  Days7: "7 天",
  Days30: "30 天",
  Manual: "至手动删除",
};

export function expiryLabel(b: Pick<QuickBatchListItemDto, "expiresAt" | "memoryOnly" | "retentionAtCreation">, now: number): string {
  if (b.memoryOnly || b.retentionAtCreation === "OnExit") return "关闭即毁";
  if (b.expiresAt === null) return "手动保留";
  const days = Math.ceil((b.expiresAt - now) / 86400);
  return days <= 1 ? "今天到期" : `剩 ${days} 天`;
}

const pad = (n: number) => String(n).padStart(2, "0");

/** 今天 14:20 / 昨天 09:10 / 12月3日 14:20（本机时区）。 */
export function whenLabel(at: number, now: number): string {
  const d = new Date(at * 1000);
  const n = new Date(now * 1000);
  const day = (x: Date) => new Date(x.getFullYear(), x.getMonth(), x.getDate()).getTime();
  const diff = Math.round((day(n) - day(d)) / 86400000);
  const hm = `${pad(d.getHours())}:${pad(d.getMinutes())}`;
  if (diff === 0) return `今天 ${hm}`;
  if (diff === 1) return `昨天 ${hm}`;
  return `${d.getMonth() + 1}月${d.getDate()}日 ${hm}`;
}

/** 列表标题：多文件时「首文件名 等 N 份」。 */
export function batchTitle(b: Pick<QuickBatchListItemDto, "displayTitle" | "fileCount" | "inputKind" | "decryptableOnThisHost">): string {
  if (!b.decryptableOnThisHost || b.inputKind === "Text" || b.fileCount <= 1) return b.displayTitle;
  return `${b.displayTitle} 等 ${b.fileCount} 份`;
}

/** 方括号代号检测（含全角/方头括号变体），用于项目模式粘贴文字自动判流。 */
const LABEL_RE = /[[［【〔]\s*(?:(?:公司|机构|人员|标识|地址|地区|敏感词)[A-Z]{1,3}[^\]］】〕\n]{0,8}|金额\d{1,5})\s*[\]］】〕]/;
export function hasLabel(text: string): boolean {
  return LABEL_RE.test(text);
}

/** 按 UTF-16 起止下标切出高亮片段（后端按 UTF-16 计数，与 JS 字符串下标一致）。 */
export function sliceHighlight(text: string, start: number, end: number): [string, string, string] {
  const s = Math.max(0, Math.min(start, text.length));
  const e = Math.max(s, Math.min(end, text.length));
  return [text.slice(0, s), text.slice(s, e), text.slice(e)];
}

/** 只接受一个原文片段中的有效单行选区。 */
export function correctionText(raw: string, current: string): string {
  const word = raw.trim();
  return word !== current && !/[\p{Cc}\u2028\u2029]/u.test(raw) && /[\p{L}\p{N}]/u.test(word) ? word : "";
}

/** 原文抽屉里的一次拖选：同一条原文里的有效新词，或跨片段 / 落在「脱敏后」行的无效选区。 */
export type Correction = { word: string } | { invalid: true };

/**
 * 判定拖选结果。inOriginal：选区整段落在同一条原文（`[data-original]`）里。
 * 没选到文字、或只选中当前词本身时返回 null（不弹浮条）。
 */
export function correctionOf(raw: string, current: string, inOriginal: boolean): Correction | null {
  if (!/[\p{L}\p{N}]/u.test(raw)) return null;
  if (!inOriginal) return { invalid: true };
  const word = correctionText(raw, current);
  if (word) return { word };
  return raw.trim() === current ? null : { invalid: true };
}

/** 列表内容坐标里的一行选区矩形（相对 `<ol>` 内容左上角，已计入滚动）。 */
export interface LineBox {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/**
 * 选区浮条位置（内容坐标）。默认贴在选区末行下方 gap；可视区下方放不下且上方放得下时，翻到首行上方。
 * 水平以所贴那一行的中点居中，再夹紧在列表宽度内（两侧各留 inset）。浮条只在选区上下方，绝不压住选中文字。
 * view：列表内容宽度与当前可视的纵向范围（scrollTop 起止）。
 */
export function barPlacement(
  first: LineBox,
  last: LineBox,
  bar: { width: number; height: number },
  view: { width: number; top: number; bottom: number },
  gap = 6,
  inset = 8,
): { left: number; top: number; above: boolean } {
  const below = last.bottom + gap;
  const aboveTop = first.top - gap - bar.height;
  const above = below + bar.height > view.bottom && aboveTop >= view.top;
  const line = above ? first : last;
  const max = view.width - inset - bar.width;
  const left = Math.max(inset, Math.min((line.left + line.right) / 2 - bar.width / 2, max));
  return { left, top: above ? aboveTop : below, above };
}
