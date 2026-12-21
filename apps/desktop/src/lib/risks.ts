// 导出前风险摘要的纯逻辑（双模式共用）：图片与修订给出安全默认预选，不阻断一键直出；
// 普通内嵌附件坚持默认阻断，直到显式选择「剥离附件」或「排除此文件」；Word 内嵌表格默认联动脱敏。
// 全部文件被排除或损坏时，明确提示「当前没有可导出文件」，绝不亮绿勾。
import type { DocumentRiskItemDto, FileMaskPolicyDto, InspectedFileDto } from "../api/types.ts";

export type RiskTone = "ok" | "info" | "warn" | "block";
export type Policies = Record<string, FileMaskPolicyDto>;

/** 扫描完成即给出安全默认：修订一并脱敏并保留格式，图片默认移除。 */
export function defaultPolicies(files: InspectedFileDto[]): Policies {
  const out: Policies = {};
  for (const f of files) {
    if (f.blockingError) continue;
    const p: FileMaskPolicyDto = { fileId: f.fileId };
    if (f.risks.some((r) => r.category === "WordRevisionsAndComments")) p.revisionPolicy = "MaskRevisionsKeepTrack";
    if (f.risks.some((r) => r.category === "ImagesPresent")) p.imagePolicy = "RemoveAllImages";
    if (f.format === "pdf") p.pdfExportMode = f.pdfInfo?.defaultExportMode ?? "ExtractText";
    if (f.format === "xlsx") {
      const cols: Record<string, string[]> = {};
      for (const s of f.excelSheets ?? []) {
        const sel = s.candidateAmountColumns.filter((c) => c.defaultSelected).map((c) => c.columnRef);
        if (sel.length) cols[s.sheetName] = sel;
      }
      p.selectedExcelColumns = cols;
    }
    // CSV 金额列按后端建议预选；PPT 内嵌工作簿默认联动脱敏（推荐项）。
    if (f.format === "csv" && f.csvInfo) p.selectedCsvColumns = f.csvInfo.candidateAmountColumns.filter((c) => c.defaultSelected).map((c) => c.columnRef);
    const books = f.risks.find((r) => r.category === "PptEmbeddedWorkbooks");
    if (books?.availableActions.includes("MaskEmbeddedWorkbooks")) p.pptEmbeddedWorkbookPolicy = "MaskEmbeddedWorkbooks";
    out[f.fileId] = p;
  }
  return out;
}

export const excluded = (p?: FileMaskPolicyDto) => p?.olePolicy === "ExcludeFile" || p?.embeddedWorkbookPolicy === "ExcludeFile" || p?.pptEmbeddedWorkbookPolicy === "ExcludeFile";

/**
 * 合并一次改选。其余内嵌附件选了「剥离」时，内嵌工作簿不能再「联动脱敏」（后端会拒绝该组合），
 * 一并改为剥离。
 */
export function withPolicy(prev: FileMaskPolicyDto, patch: Partial<FileMaskPolicyDto>): FileMaskPolicyDto {
  const next = { ...prev, ...patch };
  if (next.olePolicy === "StripEmbeddedOle" && next.pptEmbeddedWorkbookPolicy === "MaskEmbeddedWorkbooks") next.pptEmbeddedWorkbookPolicy = "StripEmbeddedOle";
  return next;
}
/** 仍可导出的文件：未损坏、未排除。 */
export const exportable = (files: InspectedFileDto[], policies: Policies) => files.filter((f) => !f.blockingError && !excluded(policies[f.fileId]));

export type WorkbookChoice = "Mask" | "Strip" | "Exclude";

/** Word 内嵌表格当前处置：剥离普通附件会连带剥离表格，二者不能一保一剥。 */
export function workbookChoice(p?: FileMaskPolicyDto): WorkbookChoice {
  if (excluded(p)) return "Exclude";
  if (p?.olePolicy === "StripEmbeddedOle" || p?.embeddedWorkbookPolicy === "StripEmbeddedOle") return "Strip";
  return "Mask";
}

/** 内嵌表格三选一，同时把同一文件的普通附件阻断项一起处理，保证请求里不会混发「剥离附件 + 保留表格」。 */
export function workbookPolicy(choice: WorkbookChoice, hasOle: boolean): Partial<FileMaskPolicyDto> {
  if (choice === "Exclude") return { olePolicy: "ExcludeFile", embeddedWorkbookPolicy: undefined };
  if (choice === "Strip") return { olePolicy: "StripEmbeddedOle", embeddedWorkbookPolicy: "StripEmbeddedOle" };
  // 同文件还有普通附件时不能保留表格，只能一起剥离或排除。
  if (hasOle) return { olePolicy: "StripEmbeddedOle", embeddedWorkbookPolicy: "StripEmbeddedOle" };
  return { olePolicy: undefined, embeddedWorkbookPolicy: "MaskEmbeddedWorkbooks" };
}

/** 普通附件的处置；选剥离时同文件的内嵌表格随之剥离，选排除则整份排除。 */
export function olePolicy(choice: "Strip" | "Exclude", hasWorkbooks: boolean): Partial<FileMaskPolicyDto> {
  if (choice === "Exclude") return { olePolicy: "ExcludeFile", embeddedWorkbookPolicy: undefined };
  return { olePolicy: "StripEmbeddedOle", embeddedWorkbookPolicy: hasWorkbooks ? "StripEmbeddedOle" : undefined };
}

export interface RiskSummary {
  tone: RiskTone;
  text: string;
  blockCount: number;
  warnCount: number;
  infoCount: number;
}

/** 只需软件自动清理、用户无需选择的类别，在面板里折叠为一行。 */
export const AUTO_CLEAN = new Set(["HiddenContentCleaned", "ExcelFormulaCacheS1", "PublicAnchorForcedMask"]);

function isBlocking(r: DocumentRiskItemDto, p?: FileMaskPolicyDto): boolean {
  if (r.category === "EmbeddedOle") return !p?.olePolicy;
  if (r.category === "PptEmbeddedWorkbooks") return !p?.pptEmbeddedWorkbookPolicy;
  if (r.category === "ExistingTokenCollision") return true;
  return r.severity === "Block";
}

export function riskSummary(files: InspectedFileDto[], policies: Policies): RiskSummary {
  let block = 0;
  let warn = 0;
  let info = 0;
  for (const f of files) {
    if (f.blockingError || excluded(policies[f.fileId])) continue;
    for (const r of f.risks) {
      if (isBlocking(r, policies[f.fileId])) block += 1;
      else if (r.severity === "ActionRequired" || r.category === "EmbeddedOle" || r.category === "WordEmbeddedWorkbooks") warn += 1;
      else info += r.count || 1;
    }
  }
  if (!exportable(files, policies).length) return { tone: "block", text: "当前没有可导出文件", blockCount: Math.max(block, 1), warnCount: warn, infoCount: info };
  if (block) return { tone: "block", text: `有 ${block} 项需处理，暂不能导出`, blockCount: block, warnCount: warn, infoCount: info };
  if (warn) return { tone: "warn", text: `${warn} 项已按安全默认处理，可展开改选`, blockCount: 0, warnCount: warn, infoCount: info };
  if (info) return { tone: "info", text: `导出时自动清理 ${info} 项隐藏信息`, blockCount: 0, warnCount: 0, infoCount: info };
  return { tone: "ok", text: "未发现批注、修订或内嵌附件", blockCount: 0, warnCount: 0, infoCount: 0 };
}
