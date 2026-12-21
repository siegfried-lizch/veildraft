import { test } from "node:test";
import assert from "node:assert/strict";
import type { InspectedFileDto } from "../api/types.ts";
import { defaultPolicies, excluded, withPolicy, olePolicy, riskSummary, workbookChoice, workbookPolicy } from "./risks.ts";

const file = (risks: InspectedFileDto["risks"], extra: Partial<InspectedFileDto> = {}): InspectedFileDto => ({
  fileId: "f0",
  fileName: "合成.docx",
  path: "/tmp/合成.docx",
  format: "docx",
  sha256: "",
  sizeBytes: 1,
  recommendedAmountMode: "Mask",
  risks,
  ...extra,
});
const risk = (category: InspectedFileDto["risks"][number]["category"], severity: "Block" | "ActionRequired" | "Info") => ({ riskId: category, category, severity, count: 2, locations: [], availableActions: [] });

test("修订与图片给出安全默认，不阻断一键直出", () => {
  const f = file([risk("WordRevisionsAndComments", "ActionRequired"), risk("ImagesPresent", "ActionRequired")]);
  const p = defaultPolicies([f]);
  assert.equal(p.f0.revisionPolicy, "MaskRevisionsKeepTrack");
  assert.equal(p.f0.imagePolicy, "RemoveAllImages");
  const s = riskSummary([f], p);
  assert.equal(s.tone, "warn");
  assert.equal(s.blockCount, 0);
});

test("内嵌附件默认阻断，选择剥离或排除后放行", () => {
  const f = file([risk("EmbeddedOle", "Block")]);
  assert.equal(riskSummary([f], defaultPolicies([f])).text, "有 1 项需处理，暂不能导出");
  assert.equal(riskSummary([f], { f0: { fileId: "f0", olePolicy: "StripEmbeddedOle" } }).blockCount, 0);
  // 排除后另一份仍可导出；唯一的文件被排除则明确提示没有可导出文件。
  const g = file([], { fileId: "f1" });
  assert.equal(riskSummary([f, g], { f0: { fileId: "f0", olePolicy: "ExcludeFile" } }).tone, "ok");
  assert.deepEqual(riskSummary([f], { f0: { fileId: "f0", olePolicy: "ExcludeFile" } }).text, "当前没有可导出文件");
});

test("只有自动清理项时为信息提示，零风险时为绿勾文案", () => {
  assert.equal(riskSummary([file([risk("HiddenContentCleaned", "Info")])], {}).text, "导出时自动清理 2 项隐藏信息");
  assert.equal(riskSummary([file([])], {}).text, "未发现批注、修订或内嵌附件");
});

test("Excel 默认勾选识别出的金额列，PDF 默认提取文字", () => {
  const x = file([], { format: "xlsx", excelSheets: [{ sheetName: "利润表", hidden: false, candidateAmountColumns: [{ columnRef: "C", headerText: "收入", sampleCount: 3, defaultSelected: true }, { columnRef: "D", headerText: "", sampleCount: 1, defaultSelected: false }] }] });
  assert.deepEqual(defaultPolicies([x]).f0.selectedExcelColumns, { 利润表: ["C"] });
  const pdf = file([], { format: "pdf", pdfInfo: { pageCount: 1, suspectedScanPages: [], defaultExportMode: "ExtractText" } });
  assert.equal(defaultPolicies([pdf]).f0.pdfExportMode, "ExtractText");
});

test("全部损坏或全部排除时不亮绿勾", () => {
  const broken = file([], { blockingError: { code: "ERR_DOCUMENT_INVALID", title: "无法安全处理文件", message: "", retryable: false } });
  assert.equal(riskSummary([broken], {}).tone, "block");
  assert.ok(riskSummary([broken], {}).blockCount > 0);
});

test("Word 内嵌表格默认联动脱敏；与普通附件并存时只能一起剥离或排除", () => {
  const f = file([risk("WordEmbeddedWorkbooks", "Info")]);
  assert.equal(riskSummary([f], defaultPolicies([f])).blockCount, 0);
  assert.equal(workbookChoice(defaultPolicies([f]).f0), "Mask");
  assert.deepEqual(workbookPolicy("Mask", false), { olePolicy: undefined, embeddedWorkbookPolicy: "MaskEmbeddedWorkbooks" });
  assert.deepEqual(workbookPolicy("Mask", true), { olePolicy: "StripEmbeddedOle", embeddedWorkbookPolicy: "StripEmbeddedOle" });
  assert.deepEqual(workbookPolicy("Exclude", false), { olePolicy: "ExcludeFile", embeddedWorkbookPolicy: undefined });
  // 普通附件选剥离：同文件的内嵌表格一起剥离，绝不出现「剥离附件 + 保留表格」的混发。
  assert.deepEqual(olePolicy("Strip", true), { olePolicy: "StripEmbeddedOle", embeddedWorkbookPolicy: "StripEmbeddedOle" });
  const both = file([risk("WordEmbeddedWorkbooks", "Info"), risk("EmbeddedOle", "Block")]);
  assert.equal(riskSummary([both], defaultPolicies([both])).blockCount, 1);
  const p = { f0: { fileId: "f0", ...olePolicy("Strip", true) } };
  assert.equal(riskSummary([both], p).blockCount, 0);
  assert.equal(workbookChoice(p.f0), "Strip");
});

test("PPT 内嵌工作簿默认联动脱敏，未选择时阻断；其余附件选剥离时一并剥离", () => {
  const books = { ...risk("PptEmbeddedWorkbooks", "ActionRequired"), availableActions: ["MaskEmbeddedWorkbooks", "StripEmbeddedOle", "ExcludeFile"] as const };
  const f = file([{ ...books, availableActions: [...books.availableActions] }, risk("EmbeddedOle", "ActionRequired")], { format: "pptx" });
  const p = defaultPolicies([f]);
  assert.equal(p.f0.pptEmbeddedWorkbookPolicy, "MaskEmbeddedWorkbooks");
  assert.equal(riskSummary([f], { f0: { fileId: "f0", olePolicy: "StripEmbeddedOle" } }).blockCount, 1);
  const next = withPolicy(p.f0, { olePolicy: "StripEmbeddedOle" });
  assert.equal(next.pptEmbeddedWorkbookPolicy, "StripEmbeddedOle");
  assert.equal(riskSummary([f], { f0: next }).blockCount, 0);
  assert.equal(excluded({ fileId: "f0", pptEmbeddedWorkbookPolicy: "ExcludeFile" }), true);
});

test("CSV 预选建议金额列；公式安全校验阻断时只能排除此文件", () => {
  const csv = file([risk("CsvFormulaInjectionGuard", "Block")], {
    format: "csv",
    csvInfo: { detectedEncoding: "GB18030", delimiter: ",", rowCount: 48, columnCount: 5, hasHeaderRow: true, candidateAmountColumns: [{ columnRef: "C", headerText: "交易金额(万元)", sampleCount: 48, defaultSelected: true }, { columnRef: "D", headerText: "年份", sampleCount: 48, defaultSelected: false }] },
  });
  const p = defaultPolicies([csv]);
  assert.deepEqual(p.f0.selectedCsvColumns, ["C"]);
  assert.equal(riskSummary([csv], p).tone, "block");
  assert.equal(riskSummary([csv], { f0: { ...p.f0, olePolicy: "ExcludeFile" } }).tone, "block");
});
