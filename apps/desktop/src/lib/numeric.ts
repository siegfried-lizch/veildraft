// 三类数值（金额 · 比率 · 其他定量数据）的纯界面逻辑，双模式共用。
// 每类一个总开关；总开关打开时，正文值全部处理，表格值按「表格明细」里的列勾选处理（三类列默认全选）。
// 关闭总开关时保留勾选、重开时复用；本批计划处理量 Y 与「部分遮罩 / 部分缩放」都由这里按 公式实时算出。
import type { AmountMode, FileMaskPolicyDto, InspectedFileDto, NumericColumnDto, NumericKind, NumericMode, NumericSummary } from "../api/types.ts";

export type TableSource = "word" | "excel" | "csv";

export interface ColumnTable {
  fileId: string;
  fileName: string;
  source: TableSource;
  /** 原样回传的表键：Word「部件名#表序号」、Excel 表名、CSV 固定为 CSV。 */
  key: string;
  label: string;
  hidden: boolean;
  amount: NumericColumnDto[];
  quantity: NumericColumnDto[];
  ratio: NumericColumnDto[];
}

export const kindOf = (c: NumericColumnDto): NumericKind => c.numericKind ?? "Amount";

const PART: Array<[RegExp, string]> = [
  [/header/i, "页眉"],
  [/footer/i, "页脚"],
  [/footnote/i, "脚注"],
  [/endnote/i, "尾注"],
  [/comment/i, "批注"],
];

/** Word 表键「word/document.xml#3」→「表3」；页眉页脚等部件前缀人话名。 */
export function tableLabel(source: TableSource, key: string): string {
  if (source === "csv") return "CSV";
  if (source === "excel") return key;
  const [part, no] = key.split("#");
  const where = PART.find(([re]) => re.test(part))?.[1] ?? "";
  return `${where}表${no ?? ""}`;
}

/** 有候选数值列的表（损坏文件不列）。只展示有数值常量的列，空表不出现。 */
export function columnTables(files: InspectedFileDto[]): ColumnTable[] {
  const out: ColumnTable[] = [];
  for (const f of files) {
    if (f.blockingError) continue;
    const add = (source: TableSource, key: string, hidden: boolean, cols: NumericColumnDto[]) => {
      if (!cols.length) return;
      out.push({
        fileId: f.fileId,
        fileName: f.fileName,
        source,
        key,
        label: tableLabel(source, key),
        hidden,
        amount: cols.filter((c) => kindOf(c) === "Amount"),
        quantity: cols.filter((c) => kindOf(c) === "Quantity"),
        ratio: cols.filter((c) => kindOf(c) === "Ratio"),
      });
    };
    for (const t of f.wordTables ?? []) add("word", t.sheetName, t.hidden, t.candidateAmountColumns);
    if (f.format === "xlsx") for (const t of f.excelSheets ?? []) add("excel", t.sheetName, t.hidden, t.candidateAmountColumns);
    if (f.csvInfo) add("csv", "CSV", false, f.csvInfo.candidateAmountColumns);
  }
  return out;
}

const allCols = (t: ColumnTable) => [...t.amount, ...t.ratio, ...t.quantity];
/** 推荐列：三类业务列都按后端 defaultSelected（本版均为 true）。 */
const defaults = (t: ColumnTable) => allCols(t).filter((c) => c.defaultSelected).map((c) => c.columnRef);

/** 当前勾选的列键：未显式选择时采用推荐列。 */
export function selectedColumns(t: ColumnTable, p?: FileMaskPolicyDto): string[] {
  if (t.source === "word") return p?.selectedWordColumns?.[t.key] ?? defaults(t);
  if (t.source === "excel") return p?.selectedExcelColumns?.[t.key] ?? defaults(t);
  return p?.selectedCsvColumns ?? defaults(t);
}

/**
 * 改一张表的选择，返回该文件的策略补丁。一旦显式提供就要列出本文件全部表的完整勾选清单（遗漏视为取消），
 * 所以 Word 与 Excel 同文件其余表按当前选择一起写回。
 */
export function withColumns(t: ColumnTable, all: ColumnTable[], p: FileMaskPolicyDto | undefined, refs: string[]): Partial<FileMaskPolicyDto> {
  const allowed = new Set(allCols(t).map((c) => c.columnRef));
  const next = refs.filter((r) => allowed.has(r));
  if (t.source === "csv") return { selectedCsvColumns: next };
  const map: Record<string, string[]> = {};
  for (const x of all.filter((x) => x.fileId === t.fileId && x.source === t.source)) map[x.key] = x.key === t.key ? next : selectedColumns(x, p);
  return t.source === "excel" ? { selectedExcelColumns: map } : { selectedWordColumns: map };
}

export type Kind = "amount" | "ratio" | "quantity";

/** 把某一类的全部表格列勾上（底栏在部分态下重选「遮罩 / 随机等比缩放」时调用），返回整份新策略；其他类与其他字段不动。 */
export function selectKind(tables: ColumnTable[], policies: Record<string, FileMaskPolicyDto>, kind: Kind): Record<string, FileMaskPolicyDto> {
  const out = { ...policies };
  for (const t of tables) {
    const cols = t[kind];
    if (!cols.length) continue;
    const p = out[t.fileId] ?? { fileId: t.fileId };
    const cur = selectedColumns(t, p);
    const add = cols.map((c) => c.columnRef).filter((r) => !cur.includes(r));
    if (add.length) out[t.fileId] = { ...p, ...withColumns(t, tables, p, [...cur, ...add]) };
  }
  return out;
}

/** 选择计数：三类列各「已选 / 总数」。 */
export function columnCounts(tables: ColumnTable[], policies: Record<string, FileMaskPolicyDto>) {
  const n = { amount: 0, amountOn: 0, ratio: 0, ratioOn: 0, quantity: 0, quantityOn: 0 };
  for (const t of tables) {
    const sel = new Set(selectedColumns(t, policies[t.fileId]));
    for (const k of ["amount", "ratio", "quantity"] as const) {
      n[k] += t[k].length;
      n[`${k}On`] += t[k].filter((c) => sel.has(c.columnRef)).length;
    }
  }
  return n;
}

export interface NumericModes {
  amount: AmountMode;
  ratio: NumericMode;
  quantity: NumericMode;
}

/** 每类在底栏的显示状态：保留 / 全部处理 / 部分处理 / 仅剩强制锚点 / 表格列全取消且正文无值。 */
export type KindState = "off" | "full" | "partial" | "anchors" | "none";

export interface KindStat {
  /** 识别总处数（含表格；金额含强制锚点）。 */
  total: number;
  table: number;
  /** 金额强制遮罩的公开基准次数（比率、定量恒为 0）。 */
  anchors: number;
  /** 可选总数与当前实际可选处理数（金额不含锚点）。 */
  optional: number;
  optionalOn: number;
  /** 本次计划处理量（Ya / Yr / Yq）。 */
  planned: number;
  state: KindState;
}

export interface NumericPlan {
  amount: KindStat;
  ratio: KindStat;
  quantity: KindStat;
  /** 数据 Y：三类计划处理量之和。 */
  total: number;
  /** 本批是否识别到任何数值。 */
  any: boolean;
}

/** 参与文件的计数之和：逐文件 numericSummary；没有文件（粘贴文字）或旧后端缺逐文件计数时用顶层汇总。 */
function counts(files: InspectedFileDto[], top: NumericSummary | undefined): NumericSummary {
  const per = files.length && files.every((f) => f.numericSummary) ? files.map((f) => f.numericSummary!) : top ? [top] : [];
  const sum: Required<NumericSummary> = { amountCount: 0, tableAmountCount: 0, publicAnchorCount: 0, ratioCount: 0, quantityCount: 0, tableRatioCount: 0, tableQuantityCount: 0 };
  for (const s of per) for (const k of Object.keys(sum) as Array<keyof NumericSummary>) sum[k] += s[k] ?? 0;
  return sum;
}

/**
 * 实时算本次计划处理量与部分态。files 只传参与导出的文件；tables 为这些文件的表；
 * fallback 为响应顶层 numericSummary（粘贴文字或旧后端无逐文件计数时用；文件全被排除时调用方不传，Y 为 0）。
 *   dA = Σ 取消的金额列 (sampleCount - publicAnchorCount)；dR、dQ = Σ 取消的比率 / 定量列 sampleCount
 *   Ya = 金额保留 ? H : A - dA；Yr = 比率遮罩 ? R - dR : 0；Yq = 定量遮罩 ? Q - dQ : 0
 */
export function numericPlan(files: InspectedFileDto[], tables: ColumnTable[], policies: Record<string, FileMaskPolicyDto>, modes: NumericModes, fallback?: NumericSummary): NumericPlan {
  const s = counts(files.filter((f) => !f.blockingError), fallback);
  const dropped = { amount: 0, ratio: 0, quantity: 0 };
  for (const t of tables) {
    const sel = new Set(selectedColumns(t, policies[t.fileId]));
    for (const k of ["amount", "ratio", "quantity"] as const)
      for (const c of t[k]) if (!sel.has(c.columnRef)) dropped[k] += k === "amount" ? c.sampleCount - (c.publicAnchorCount ?? 0) : c.sampleCount;
  }
  const A = s.amountCount ?? 0;
  const H = Math.min(A, s.publicAnchorCount ?? 0);
  const stat = (total: number, table: number, anchors: number, drop: number, on: boolean): KindStat => {
    const optional = total - anchors;
    const optionalOn = Math.max(0, optional - drop);
    const planned = on ? anchors + optionalOn : anchors;
    const state: KindState = !on ? "off" : optionalOn >= optional ? "full" : optionalOn > 0 ? "partial" : anchors > 0 ? "anchors" : "none";
    return { total, table, anchors, optional, optionalOn, planned, state };
  };
  const amount = stat(A, s.tableAmountCount ?? 0, H, dropped.amount, modes.amount !== "Pass");
  const ratio = stat(s.ratioCount ?? 0, s.tableRatioCount ?? 0, 0, dropped.ratio, modes.ratio === "Mask");
  const quantity = stat(s.quantityCount ?? 0, s.tableQuantityCount ?? 0, 0, dropped.quantity, modes.quantity === "Mask");
  return { amount, ratio, quantity, total: amount.planned + ratio.planned + quantity.planned, any: amount.total + ratio.total + quantity.total > 0 };
}

export const KIND_NAME: Record<Kind, string> = { amount: "金额", ratio: "比率", quantity: "其他定量数据" };
const ON_LABEL = { Mask: "遮罩", Scale: "随机等比缩放" } as const;

/** 底栏下拉当前显示的字样：全部处理时即模式名；部分态「部分遮罩 / 部分缩放」；只剩强制锚点「仅遮罩锚点」。 */
export function stateLabel(st: KindStat, mode: AmountMode | NumericMode): string {
  if (mode === "Pass" || st.state === "off") return "保留";
  if (st.state === "full") return ON_LABEL[mode];
  if (st.state === "anchors") return "仅遮罩锚点";
  if (st.state === "none") return "列已全取消";
  return mode === "Scale" ? "部分缩放" : "部分遮罩";
}

/** 悬停说明：总处数的正文 / 表格拆分，锚点与本次计划处理量。 */
export function kindDetail(kind: Kind, st: KindStat): string {
  const body = st.total - st.table;
  const lines = [`${KIND_NAME[kind]} ${st.total} 处：正文 ${body} 处 · 表格 ${st.table} 处`];
  if (st.anchors) lines.push(`其中公开基准 ${st.anchors} 处始终遮罩`);
  if (st.state === "partial") lines.push(`表格明细取消了 ${st.optional - st.optionalOn} 处，本次处理 ${st.planned} 处`);
  if (st.state === "anchors" || st.state === "none") lines.push(`表格明细已全部取消，本次只遮罩 ${st.planned} 处`);
  return lines.join("\n");
}

/** 本批将替换的敏感词：X = 勾选词条的出现次数之和；同时给出去重词条数（悬停用）。 */
export function termTotal<R extends { count: number }>(rows: R[], isOn: (r: R) => boolean): { occurrences: number; unique: number } {
  const on = rows.filter(isOn);
  return { occurrences: on.reduce((n, r) => n + r.count, 0), unique: on.length };
}
