// 前端接线：精简样例计数、短简称待办条点名、改词合并定位、数值选列的请求形状。
import { test } from "node:test";
import assert from "node:assert/strict";
import type { InspectedFileDto, MaskPlanDto, NumericColumnDto, PlanTermDto } from "../api/types.ts";
import { pendingLine, pendingShort, planRows, type SummaryRow } from "./quick.ts";
import { columnCounts, columnTables, selectKind, selectedColumns, tableLabel, withColumns } from "./numeric.ts";
import { defaultPolicies } from "./risks.ts";
import { editTerm, mergedNotice, mergedTarget } from "../work/planEdits.ts";

const sample = (original: string) => ({ fileId: "f0", fileName: "合成.docx", location: "正文", snippet: original, source: "rule", original, previewTag: "[公司A]" });
const term = (original: string, extra: Partial<PlanTermDto> = {}): PlanTermDto => ({ original, form: "Full", previewTag: "[公司A]", selected: true, confirmed: true, mandatory: false, samples: [sample(original)], ...extra });

test("摘要频次取 occurrenceCount，不取截断后的样例数；旧后端省略时退回样例数", () => {
  const plan: MaskPlanDto = {
    planVersion: 2,
    entities: [
      { entityId: "e1", kind: "Company", full: "合成星屿有限公司", terms: [term("合成星屿有限公司", { occurrenceCount: 240, samples: [1, 2, 3].map(() => sample("合成星屿有限公司")) }), term("星屿", { form: "Short", confirmed: false, selected: false, occurrenceCount: 9 })] },
      { entityId: "e2", kind: "Person", full: "虚拟人甲", terms: [term("虚拟人甲", { samples: [sample("虚拟人甲"), sample("虚拟人甲")] })] },
    ],
  };
  const rows = planRows(plan, [], new Set());
  assert.deepEqual(rows.map((r) => [r.original, r.count]), [["合成星屿有限公司", 240], ["星屿", 9], ["虚拟人甲", 2]]);
});

test("待办条只点名未处理的短简称，最多两个，其余「等 N 个」", () => {
  const row = (original: string, count: number, extra: Partial<SummaryRow> = {}) => ({ key: original, original, count, unconfirmed: true, decided: false }) as SummaryRow & typeof extra;
  const rows = [row("星屿", 3), row("云杉", 9), row("零号", 1), { ...row("海棠", 5), decided: true }, { ...row("合成", 2), unconfirmed: false }];
  const p = pendingShort(rows);
  assert.deepEqual(p.map((r) => r.original), ["云杉", "星屿", "零号"]);
  assert.equal(pendingLine(p), "“云杉”、“星屿” 等 3 个");
  assert.equal(pendingLine(p.slice(0, 1)), "“云杉”");
});

test("改词合并：按 mergedInto.entityId 定位到目标全称所在行；普通改名不定位", async () => {
  const merged: MaskPlanDto = { planVersion: 5, entities: [{ entityId: "e9", kind: "Company", full: "合成星屿有限公司", terms: [term("星屿", { form: "Short" }), term("合成星屿有限公司")] }], mergedInto: { entityId: "e9", original: "合成星屿有限公司" } };
  assert.deepEqual(mergedTarget(merged), { key: "e9:合成星屿有限公司", original: "合成星屿有限公司" });
  assert.equal(mergedTarget({ ...merged, mergedInto: undefined }), null);
  assert.equal(mergedNotice("合成星屿有限公司"), "已取消误抓词，并合并到已有词条“合成星屿有限公司”");
  // editTerm 原样带回整份计划（含 mergedInto），供界面先更新再定位。
  const sent: unknown[] = [];
  const got = await editTerm(async (e) => (sent.push(e), merged), { key: "e1:范围以合成星屿有限公司", original: "范围以合成星屿有限公司", entityId: "e1", form: "Full", kind: "Company" } as SummaryRow, "Company", "合成星屿有限公司");
  assert.equal(got.mergedInto?.entityId, "e9");
  assert.deepEqual(sent, [{ action: "rename_full", entityId: "e1", original: "合成星屿有限公司" }]);
});

const col = (columnRef: string, numericKind: NumericColumnDto["numericKind"], defaultSelected = true): NumericColumnDto => ({ columnRef, headerText: columnRef, sampleCount: 2, defaultSelected, numericKind });
const docx: InspectedFileDto = {
  fileId: "f0", fileName: "合成.docx", path: "/合成.docx", format: "docx", sha256: "", sizeBytes: 1, recommendedAmountMode: "Mask", risks: [],
  wordTables: [
    { sheetName: "word/document.xml#1", hidden: false, candidateAmountColumns: [col("B", "Amount"), col("C", "Ratio"), col("D", "Quantity")] },
    { sheetName: "word/document.xml#2", hidden: false, candidateAmountColumns: [col("B", "Amount"), col("E", "Quantity")] },
    { sheetName: "word/footer1.xml#1", hidden: false, candidateAmountColumns: [] },
  ],
};
const xlsx: InspectedFileDto = { ...docx, fileId: "f1", fileName: "合成.xlsx", format: "xlsx", wordTables: undefined, excelSheets: [
  { sheetName: "利润表", hidden: false, candidateAmountColumns: [col("C", "Amount"), col("D", "Amount", false), col("F", "Quantity")] },
  { sheetName: "附注", hidden: false, candidateAmountColumns: [col("B", "Ratio")] },
] };
const csv: InspectedFileDto = { ...docx, fileId: "f2", fileName: "合成.csv", format: "csv", wordTables: undefined, csvInfo: { candidateAmountColumns: [{ columnRef: "C", headerText: "金额", sampleCount: 3, defaultSelected: true }, col("D", "Quantity")] } };

test("候选列按金额 / 定量 / 比率分组；空表不列；省略 numericKind 视为金额；表名转人话", () => {
  const t = columnTables([docx, xlsx, csv, { ...docx, fileId: "bad", blockingError: { code: "ERR_X", title: "", message: "", retryable: false } }]);
  assert.deepEqual(t.map((x) => [x.fileId, x.label, x.amount.length, x.quantity.length, x.ratio.length]), [["f0", "表1", 1, 1, 1], ["f0", "表2", 1, 1, 0], ["f1", "利润表", 2, 1, 0], ["f1", "附注", 0, 0, 1], ["f2", "CSV", 1, 1, 0]]);
  assert.equal(tableLabel("word", "word/header2.xml#3"), "页眉表3");
});

test("Word 未改动时不显式传选列（后端用推荐列）；改一张表就列出本文件全部表，比率列与金额、定量一样进选择", () => {
  const tables = columnTables([docx]);
  const policies = defaultPolicies([docx]);
  assert.equal(policies.f0.selectedWordColumns, undefined);
  assert.deepEqual(selectedColumns(tables[0], policies.f0), ["B", "C", "D"]);
  const patch = withColumns(tables[0], tables, policies.f0, ["B", "D"]);
  assert.deepEqual(patch, { selectedWordColumns: { "word/document.xml#1": ["B", "D"], "word/document.xml#2": ["B", "E"] } });
  // 取消全部 = 显式空数组，后端据此取消推荐。
  assert.deepEqual(withColumns(tables[1], tables, { fileId: "f0", ...patch }, []), { selectedWordColumns: { "word/document.xml#1": ["B", "D"], "word/document.xml#2": [] } });
});

test("Excel 首次改一张表时连同其他工作表现有选择一起写回；CSV 沿用列数组；selectKind 只恢复该类全表列", () => {
  const tables = columnTables([docx, xlsx, csv]);
  const policies = defaultPolicies([docx, xlsx, csv]);
  assert.deepEqual(policies.f1.selectedExcelColumns, { 利润表: ["C", "F"], 附注: ["B"] });
  const note = tables.find((t) => t.key === "附注")!;
  assert.deepEqual(withColumns(note, tables, { fileId: "f1" }, []), { selectedExcelColumns: { 利润表: ["C", "F"], 附注: [] } }, "未显式选择的其他表按推荐列写回");
  const cut = { ...policies, f1: { ...policies.f1, selectedExcelColumns: { 利润表: ["C"], 附注: [] } }, f2: { ...policies.f2, selectedCsvColumns: [] } };
  const back = selectKind(tables, cut, "ratio");
  assert.deepEqual(back.f1.selectedExcelColumns, { 利润表: ["C"], 附注: ["B"] }, "只恢复比率列，不动已取消的定量列");
  assert.deepEqual(back.f2.selectedCsvColumns, [], "CSV 无比率列不动");
  assert.equal(back.f1.pdfExportMode, cut.f1.pdfExportMode, "不动其他策略字段");
  const q = selectKind(tables, cut, "quantity");
  assert.deepEqual(q.f1.selectedExcelColumns?.利润表, ["C", "F"]);
  assert.deepEqual(q.f2.selectedCsvColumns, ["D"]);
  assert.deepEqual(columnCounts(tables, q), { amount: 5, amountOn: 3, ratio: 2, ratioOn: 1, quantity: 4, quantityOn: 4 });
});

test("Word 混合年份列的金额、比率与定量独立选择", () => {
  const key = "word/document.xml#1";
  const tables = columnTables([{ ...docx, wordTables: [{ sheetName: key, hidden: false, candidateAmountColumns: [
    col("B", "Amount"), col("B:Quantity", "Quantity"), col("B:Ratio", "Ratio"), col("C", "Quantity"),
  ] }] }]);
  const p = defaultPolicies([docx]);
  assert.deepEqual(selectedColumns(tables[0], p.f0), ["B", "B:Ratio", "B:Quantity", "C"]);
  assert.deepEqual(withColumns(tables[0], tables, p.f0, ["B", "C", "B:Ratio", "X"]).selectedWordColumns?.[key], ["B", "C", "B:Ratio"], "未知列键丢弃");
});

test("替换区间重叠只给「知道了」，原样显示后端说明，不再落到「去处理」", async () => {
  const { errorAction, ACTION_LABEL } = await import("./errors.ts");
  const overlap = { code: "ERR_CONFLICT", title: "替换区间不一致", message: "核对原件并另存，或排除此文件", retryable: false, detail: { reason: "Overlap" } } as const;
  assert.equal(errorAction(overlap as never), "dismiss");
  assert.equal(ACTION_LABEL[errorAction(overlap as never)], "知道了");
  // 真正的文件级风险仍回到风险面板。
  assert.equal(errorAction({ ...overlap, detail: { reason: "Images" } } as never), "risks");
});

test("底栏下拉按当前选中项收窄（汉字 1em，其他约 0.62em）", async () => {
  const { selectWidth } = await import("./logic.ts");
  assert.equal(selectWidth("原文件夹"), "calc(4em + var(--select-pad, 36px))");
  assert.equal(selectWidth("随机等比缩放"), "calc(6em + var(--select-pad, 36px))");
  assert.equal(selectWidth("PDF"), "calc(1.86em + var(--select-pad, 36px))");
});
