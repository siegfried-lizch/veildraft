// 前端对接：按冻结契约的两组命令层用例复算底栏三类数值、部分态与顶栏「X 处敏感词 · Y 处数据」。
import { test } from "node:test";
import assert from "node:assert/strict";
import type { FileMaskPolicyDto, InspectedFileDto, NumericColumnDto } from "../api/types.ts";
import { columnTables, kindDetail, numericPlan, selectKind, stateLabel, withColumns, type NumericModes } from "./numeric.ts";
import { summaryTotal, type SummaryRow } from "./quick.ts";

const col = (columnRef: string, numericKind: NumericColumnDto["numericKind"], sampleCount: number, publicAnchorCount = 0): NumericColumnDto => ({ columnRef, headerText: columnRef, sampleCount, publicAnchorCount, defaultSelected: true, numericKind });
// 合成 CSV：A=4、H=3、R=4、Q=4，全部在表内。
const csv: InspectedFileDto = {
  fileId: "f0", fileName: "合成.csv", path: "/合成.csv", format: "csv", sha256: "", sizeBytes: 1, recommendedAmountMode: "Mask", risks: [],
  csvInfo: { candidateAmountColumns: [col("A", "Amount", 4, 3), col("A:Ratio", "Ratio", 1), col("B", "Ratio", 3), col("C", "Quantity", 3), col("D", "Quantity", 1)] },
  numericSummary: { amountCount: 4, tableAmountCount: 4, publicAnchorCount: 3, ratioCount: 4, tableRatioCount: 4, quantityCount: 4, tableQuantityCount: 4 },
};
// 合成 Word：金额 5（表内 1、锚点 2）、比率 7（表内 1）、定量 1（表内 0）。
const word: InspectedFileDto = {
  ...csv, fileId: "f1", fileName: "合成.docx", format: "docx", csvInfo: undefined,
  wordTables: [{ sheetName: "word/document.xml#1", hidden: false, candidateAmountColumns: [col("B", "Amount", 1), col("C", "Ratio", 1)] }],
  numericSummary: { amountCount: 5, tableAmountCount: 1, publicAnchorCount: 2, ratioCount: 7, tableRatioCount: 1, quantityCount: 1, tableQuantityCount: 0 },
};
const ALL: NumericModes = { amount: "Mask", ratio: "Mask", quantity: "Mask" };
const plan = (files: InspectedFileDto[], policies: Record<string, FileMaskPolicyDto>, modes: NumericModes) => numericPlan(files, columnTables(files), policies, modes);

test("CSV：三类全开默认 Y=12；只选 A:Ratio 与 C 时 Y=7；显式清空后只剩强制锚点 Y=3", () => {
  const tables = columnTables([csv]);
  assert.equal(plan([csv], {}, ALL).total, 12);
  const some = { f0: { fileId: "f0", ...withColumns(tables[0], tables, undefined, ["A:Ratio", "C"]) } };
  assert.deepEqual(some.f0.selectedCsvColumns, ["A:Ratio", "C"]);
  const p = plan([csv], some, ALL);
  assert.deepEqual([p.amount.planned, p.ratio.planned, p.quantity.planned, p.total], [3, 1, 3, 7]);
  assert.deepEqual([p.amount.state, p.ratio.state, p.quantity.state], ["anchors", "partial", "partial"]);
  assert.equal(stateLabel(p.amount, "Mask"), "仅遮罩锚点");
  assert.equal(stateLabel(p.ratio, "Mask"), "部分遮罩");
  const none = plan([csv], { f0: { fileId: "f0", selectedCsvColumns: [] } }, ALL);
  assert.equal(none.total, 3, "显式清空后均为强制锚点");
  assert.match(kindDetail("amount", none.amount), /本次只遮罩 3 处/);
});

test("Word：三类直通 Y=2（只剩锚点）；全部遮罩 Y=13；金额改为缩放时 3 处缩放 + 2 处强制遮罩", () => {
  assert.equal(plan([word], {}, { amount: "Pass", ratio: "Pass", quantity: "Pass" }).total, 2);
  assert.equal(plan([word], {}, ALL).total, 13);
  const scale = plan([word], {}, { ...ALL, amount: "Scale" });
  assert.deepEqual([scale.amount.planned, scale.amount.anchors, scale.amount.optionalOn], [5, 2, 3]);
  assert.equal(stateLabel(scale.amount, "Scale"), "随机等比缩放");
  // 取消表内金额列：缩放回显「部分缩放」，只扣可选值。
  const t = columnTables([word]);
  const cut = { f1: { fileId: "f1", ...withColumns(t[0], t, undefined, ["C"]) } };
  const p = plan([word], cut, { ...ALL, amount: "Scale" });
  assert.deepEqual([p.amount.planned, p.amount.state, stateLabel(p.amount, "Scale")], [4, "partial", "部分缩放"]);
  assert.equal(stateLabel(p.amount, "Mask"), "部分遮罩");
  assert.equal(stateLabel(p.amount, "Pass"), "保留");
  assert.equal(plan([word], cut, { ...ALL, amount: "Pass" }).amount.planned, 2, "保留时只计强制锚点");
});

test("多文件按文件逐个求和；被排除的文件不计；比率、定量关闭时不计、勾选保留供重开复用", () => {
  const both = plan([csv, word], {}, ALL);
  assert.equal(both.total, 25);
  assert.equal(both.amount.total, 9);
  assert.match(kindDetail("amount", both.amount), /金额 9 处：正文 4 处 · 表格 5 处\n其中公开基准 5 处始终遮罩/);
  const tables = columnTables([csv]);
  const cut = { f0: { fileId: "f0", selectedCsvColumns: ["A"] } };
  const off = plan([csv], cut, { amount: "Mask", ratio: "Pass", quantity: "Pass" });
  assert.deepEqual([off.ratio.planned, off.ratio.state, off.quantity.planned], [0, "off", 0]);
  // 关闭后重开：沿用原勾选（全取消即提示「列已全取消」），重选遮罩用 selectKind 恢复全表。
  const again = plan([csv], cut, ALL);
  assert.equal(stateLabel(again.ratio, "Mask"), "列已全取消");
  assert.equal(plan([csv], selectKind(tables, cut, "ratio"), ALL).ratio.state, "full");
  assert.equal(plan([], {}, ALL).total, 0, "文件全被排除时 Y 为 0");
  assert.equal(plan([], {}, ALL).any, false);
});

test("粘贴文字或旧后端缺逐文件计数时用顶层汇总", () => {
  const legacy = { ...csv, numericSummary: undefined };
  const p = numericPlan([legacy], [], {}, ALL, { amountCount: 2, publicAnchorCount: 1, ratioCount: 3, quantityCount: 0 });
  assert.deepEqual([p.amount.planned, p.ratio.planned, p.total, p.any], [2, 3, 5, true]);
});

test("顶栏实时加总「将替换 X 处敏感词 · Y 处数据」，悬停给去重词条数与三类分项", () => {
  const rows = [{ key: "a", count: 240 }, { key: "b", count: 9 }, { key: "c", count: 3 }] as SummaryRow[];
  const t = summaryTotal(rows, (r) => r.key !== "b", plan([word], {}, ALL));
  assert.equal(t.line, "将替换 243 处敏感词 · 13 处数据");
  assert.equal(t.detail, "敏感词 2 个（去重），文中共 243 处\n数据 13 处：金额 5 · 比率 7 · 其他定量数据 1");
  assert.equal(summaryTotal(rows, () => true, plan([word], {}, { amount: "Pass", ratio: "Pass", quantity: "Pass" })).line, "将替换 252 处敏感词 · 2 处数据");
});
