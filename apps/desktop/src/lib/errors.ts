// 每个错误都必须有一条前端出路。按 code 与 detail.reason 路由，
// 绝不从中文文案猜类型；标题与说明一律原样显示后端给出的文案，前端不改写。
// 机械守卫见 src/lib/guards.test.ts：新增后端错误码或原因而这里没给动作，测试直接失败。
import type { CommandError, ErrorCode } from "../api/types.ts";

export type ErrorAction = "dismiss" | "retry" | "rescan" | "risks" | "review" | "pickDir" | "memoryMode" | "home";

export const ACTION_LABEL: Record<ErrorAction, string> = {
  dismiss: "知道了",
  retry: "重试",
  rescan: "重新识别",
  risks: "去处理",
  review: "去核对",
  pickDir: "换文件夹",
  memoryMode: "开内存模式",
  home: "返回首页",
};

export const ERROR_ACTION: Record<ErrorCode, ErrorAction> = {
  ERR_INVALID_INPUT: "dismiss",
  ERR_CONFLICT: "review",
  ERR_ALIAS_CONFLICT: "review",
  ERR_BLOCKLIST_REQUIRED: "review",
  ERR_REVIEW_CANDIDATES: "review",
  ERR_RESIDUE_DETECTED: "review",
  ERR_SHORT_ALIAS_UNCONFIRMED: "review",
  ERR_DOCUMENT_RISK: "risks",
  ERR_DOCUMENT_INVALID: "risks",
  ERR_EMBEDDED_OLE_BLOCKED: "risks",
  ERR_SCANNED_PDF_BLOCKED: "risks",
  ERR_PLAN_STALE: "rescan",
  ERR_SESSION_EXPIRED: "rescan",
  ERR_SUSPECT_CONFIRM_MISMATCH: "rescan",
  ERR_VAULT_STALE: "rescan",
  ERR_NEWER_VERSION: "dismiss",
  ERR_CRYPTO_UNLOCK_FAILED: "dismiss",
  ERR_VAULT_CLEANUP_WARN: "dismiss",
  ERR_IO_FAILED: "retry",
  ERR_OUTPUT_EXISTS: "pickDir",
  ERR_CREDENTIALS_UNAVAILABLE: "memoryMode",
  ERR_RANDOM_UNAVAILABLE: "retry",
  ERR_PROJECT_LOCKED: "home",
  ERR_UNSUPPORTED_FORMAT: "dismiss",
  ERR_PORTABLE_DIR_BROKEN: "dismiss",
  ERR_CLIPBOARD_FAILED: "retry",
  ERR_CANCELLED: "dismiss",
  ERR_INTERNAL: "retry",
  ERR_QUICK_PDF_REQUIRES_PROJECT: "dismiss",
  ERR_QUICK_BATCH_NOT_FOUND: "home",
  ERR_QUICK_BATCH_UNDECRYPTABLE_FOREIGN_HOST: "dismiss",
  ERR_QUICK_BATCH_AMBIGUOUS: "dismiss",
  ERR_QUICK_MEMORY_MODE_KEY_REQUIRED: "dismiss",
  ERR_NER_ENGINE_LOADING: "retry",
  ERR_BULK_IMPORT_LIMIT: "dismiss",
  ERR_MERGE_CONFLICT_UNRESOLVED: "dismiss",
  ERR_FOLDER_BATCH_LIMIT: "home",
  ERR_FOLDER_NO_SUPPORTED_FILES: "home",
  ERR_PACK_INVALID_OR_UNSUPPORTED: "dismiss",
  ERR_PACK_OVERWRITE_REQUIRES_AUTH: "dismiss",
  ERR_REPORT_CONTAINS_SENSITIVE_ORIGINALS: "dismiss",
};

/** detail.reason（veildraft-core RiskKind / ConflictKind）优先于外层错误码。 */
export const REASON_ACTION: Record<string, ErrorAction> = {
  // RiskKind：文件层面的拦截，一律回到风险面板选处置或排除此文件。
  RasterRestore: "risks",
  PdfImage: "risks",
  Workbook: "risks",
  PresentationProperties: "risks",
  ChartSource: "risks",
  Thumbnail: "risks",
  Properties: "risks",
  ChartCache: "risks",
  Cdata: "risks",
  Formula: "risks",
  SheetFormula: "risks",
  PivotSource: "risks",
  ExternalLink: "risks",
  ExternalData: "risks",
  Signature: "risks",
  Images: "risks",
  Embedded: "risks",
  Revisions: "risks",
  AmountColumn: "risks",
  EmbeddedFile: "risks",
  Binary: "risks",
  CachedData: "risks",
  ExternalRelation: "risks",
  DanglingRelation: "risks",
  CsvLimit: "risks",
  CsvWidth: "risks",
  CsvFormula: "risks",
  CsvHeader: "risks",
  CsvColumn: "risks",
  // ConflictKind：词条层面回到摘要核对；文件层面回到风险面板；项目层面重新识别。
  Rules: "review",
  Mandatory: "review",
  Duplicate: "review",
  Alias: "review",
  Selection: "review",
  AmountRoundtrip: "review",
  Batch: "rescan",
  VaultIdentity: "home",
  History: "home",
  Literal: "risks",
  AmountTag: "risks",
  // 替换区间重叠是引擎内部的一致性拦截，与图片、表格列等文件风险无关：「去处理」只会把人带去无关面板，
  // 只给「知道了」并原样显示后端说明（核对原件或排除此文件）。
  Overlap: "dismiss",
  DuplicateFile: "risks",
  SheetName: "risks",
  // 两个枚举同名：涂黑范围或文字坐标异常，都改用文字提取或排除此文件。
  Coordinates: "risks",
};

export function errorAction(e: CommandError): ErrorAction {
  const reason = e.detail?.reason;
  if (typeof reason === "string" && reason in REASON_ACTION) return REASON_ACTION[reason];
  return ERROR_ACTION[e.code] ?? "dismiss";
}

/** 后端为冲突带回的结构化明细，拼成一句可读的定位（不改标题与说明）。 */
export function conflictLine(e: CommandError): string | null {
  const c = e.detail?.conflict as { alias?: string; existingFull?: string; incomingFull?: string } | null | undefined;
  if (!c?.alias) return null;
  return `“${c.alias}”同时指向“${c.existingFull ?? "?"}”和“${c.incomingFull ?? "?"}”`;
}
