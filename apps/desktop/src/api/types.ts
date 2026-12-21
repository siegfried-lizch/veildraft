// 前后端共用的桌面命令数据结构。
export type HexId = string;
export type HexSha256 = string;
export type DecimalString = string;
export type UnixSeconds = number;

export type EntityKind = "Company" | "Organization" | "Person" | "Identifier" | "Address" | "Region" | "Sensitive";
export type AliasForm = "Full" | "Short" | "English" | "EnglishShort" | "Former" | "Role";
export type AmountMode = "Pass" | "Mask" | "Scale";
export type RememberMode = "Disabled" | "PersonalDevice";
export type SupportedFormat = "docx" | "xlsx" | "pptx" | "csv" | "txt" | "md" | "pdf";
export type PdfExportMode = "ExtractText" | "RasterRedact";

export interface AliasDto {
  form: AliasForm;
  original: string;
  tag: string | null;
  confirmed: boolean;
  allowed?: boolean;
}

export interface EntityDto {
  id: HexId;
  kind: EntityKind;
  serial: number;
  aliases: AliasDto[];
  active: boolean;
  fromBlocklist: boolean;
}

export interface GlobalRulesDto {
  allow: string[];
  block: string[];
}

export interface BatchSummaryDto {
  id: HexId;
  fileCount: number;
  files: HexSha256[];
  mode: AmountMode;
  hasFactor: boolean;
  amountCount: number;
  exportedAt: UnixSeconds;
  recipientNote: string;
}

export type OperationDto =
  | { type: "Created" }
  | { type: "RulesUpdated" }
  | { type: "Added"; entityId: HexId }
  | { type: "AliasAdded"; entityId: HexId }
  | { type: "Confirmed"; entityId: HexId }
  | { type: "Retired"; entityId: HexId }
  | { type: "Exported"; batchId: HexId }
  | { type: "Restored" };

export interface EventDto {
  at: UnixSeconds;
  action: OperationDto;
}

export interface ProjectSnapshotDto {
  dirName: string;
  id: HexId;
  name: string;
  revision: number;
  entities: EntityDto[];
  rules: GlobalRulesDto;
  batches: BatchSummaryDto[];
  events: EventDto[];
  builtinRoles: string[];
  scaleWarningAcknowledged: boolean;
}

export type ErrorCode =
  | "ERR_INVALID_INPUT"
  | "ERR_CONFLICT"
  | "ERR_CRYPTO_UNLOCK_FAILED"
  | "ERR_VAULT_STALE"
  | "ERR_VAULT_CLEANUP_WARN"
  | "ERR_IO_FAILED"
  | "ERR_OUTPUT_EXISTS"
  | "ERR_CREDENTIALS_UNAVAILABLE"
  | "ERR_RANDOM_UNAVAILABLE"
  | "ERR_RESIDUE_DETECTED"
  | "ERR_SHORT_ALIAS_UNCONFIRMED"
  | "ERR_PROJECT_LOCKED"
  | "ERR_UNSUPPORTED_FORMAT"
  | "ERR_SCANNED_PDF_BLOCKED"
  | "ERR_EMBEDDED_OLE_BLOCKED"
  | "ERR_PORTABLE_DIR_BROKEN"
  | "ERR_CLIPBOARD_FAILED"
  | "ERR_CANCELLED"
  | "ERR_INTERNAL"
  // 极速模式
  | "ERR_QUICK_PDF_REQUIRES_PROJECT"
  | "ERR_QUICK_BATCH_NOT_FOUND"
  | "ERR_QUICK_BATCH_UNDECRYPTABLE_FOREIGN_HOST"
  | "ERR_QUICK_BATCH_AMBIGUOUS"
  | "ERR_QUICK_MEMORY_MODE_KEY_REQUIRED"
  | "ERR_NER_ENGINE_LOADING"
  // VeilDraft 增量
  | "ERR_SESSION_EXPIRED"
  | "ERR_SUSPECT_CONFIRM_MISMATCH"
  | "ERR_BULK_IMPORT_LIMIT"
  | "ERR_MERGE_CONFLICT_UNRESOLVED"
  // VeilDraft 增量
  | "ERR_FOLDER_BATCH_LIMIT"
  | "ERR_FOLDER_NO_SUPPORTED_FILES"
  | "ERR_PACK_INVALID_OR_UNSUPPORTED"
  | "ERR_PACK_OVERWRITE_REQUIRES_AUTH"
  | "ERR_REPORT_CONTAINS_SENSITIVE_ORIGINALS"
  | "ERR_ALIAS_CONFLICT"
  | "ERR_BLOCKLIST_REQUIRED"
  | "ERR_REVIEW_CANDIDATES"
  | "ERR_DOCUMENT_RISK"
  | "ERR_DOCUMENT_INVALID"
  | "ERR_PLAN_STALE"
  | "ERR_NEWER_VERSION";

export interface CommandError {
  code: ErrorCode;
  title: string;
  message: string;
  retryable: boolean;
  detail?: Record<string, unknown>;
}

export interface ProjectMutationResult {
  snapshot: ProjectSnapshotDto;
  cleanupWarning?: CommandError;
}

// ---------- 组 A ----------
export interface BootstrapDto {
  appVersion: string;
  selfCheckPassed: boolean;
  storageMode: "Portable" | "Standard";
  dataDirDisplay: string | null;
  portableError: CommandError | null;
  rememberSupported: boolean;
  activeProject: { dirName: string; name: string } | null;
  offlineOnly: true;
  // 扩展
  brandName: "素稿 · VeilDraft";
  appIdentifier: "org.veildraft.desktop";
  nerEngine: NerEngineStatusDto;
  quickSettings: QuickSettingsDto;
  windowBounds?: WindowBoundsDto | null;
  globalRulesEncrypted: boolean;
}

// ---------- 组 B ----------
export interface ProjectListItemDto {
  dirName: string;
  updatedAt: UnixSeconds;
  hasMasterKey: boolean;
  hasProjectFile: boolean;
  hasRememberedPassword: boolean;
  isActive: boolean;
}

export interface VaultCreateRequest {
  dirName: string;
  name: string;
  password: string;
  rememberMode: RememberMode;
  applyGlobalRules: boolean;
}

export interface VaultCreateResponse {
  snapshot: ProjectSnapshotDto;
  recoveryCode: string;
  rememberSaved: boolean;
  rememberWarning?: CommandError;
}

export type VaultUnlockRequest =
  | { dirName: string; method: "Password"; password: string; rememberOnPersonalDevice?: boolean }
  | { dirName: string; method: "RecoveryCode"; recoveryCode: string }
  | { dirName: string; method: "Remembered" };

export interface VaultUnlockResponse {
  snapshot: ProjectSnapshotDto;
  unlockedBy: "Password" | "RecoveryCode" | "Remembered";
  rememberWarning?: CommandError;
}

export interface HistoryBackupDto {
  fileName: string;
  revision: number;
  sizeBytes: number;
  modifiedAt: UnixSeconds;
}

export interface VaultHistoryResponse {
  dirName: string;
  currentRevision: number;
  maxKeep: 10;
  backups: HistoryBackupDto[];
}

// ---------- 组 C ----------
export type AliasInput = { form: Exclude<AliasForm, "Full">; original: string };


export interface RulesSaveAndApplyResponse {
  rules: GlobalRulesDto;
  snapshot?: ProjectSnapshotDto;
  cleanupWarning?: CommandError;
}

// ---------- 组 D ----------
export type RiskCategory =
  | "WordRevisionsAndComments"
  | "ImagesPresent"
  | "EmbeddedOle"
  | "HiddenContentCleaned"
  | "ExcelFormulaCacheS1"
  | "PublicAnchorForcedMask"
  | "ExistingTokenCollision"
  /** Word 内嵌 .xlsx（默认联动脱敏并保留表格/图表）。 */
  | "PptNotesAndComments"
  | "PptChartCacheCleaned"
  | "PptEmbeddedWorkbooks"
  | "CsvFormulaInjectionGuard"
  | "WordEmbeddedWorkbooks";

export type RiskAction =
  | "MaskRevisionsKeepTrack"
  | "StripRevisionsAndAuthors"
  | "RemoveAllImages"
  | "KeepImagesConfirmed"
  | "StripEmbeddedOle"
  | "ExcludeFile"
  | "MaskEmbeddedWorkbooks";

export interface DocumentRiskItemDto {
  riskId: string;
  category: RiskCategory;
  severity: "Block" | "ActionRequired" | "Info";
  count: number;
  locations: string[];
  availableActions: RiskAction[];
  metadata?: Record<string, unknown>;
}

export interface InspectedFileDto {
  fileId: string;
  fileName: string;
  path: string;
  /** 不支持的扩展名为 null（契约增补：原契约为必填）。 */
  format: SupportedFormat | null;
  sha256: HexSha256;
  sizeBytes: number;
  recommendedAmountMode: AmountMode;
  blockingError?: CommandError;
  excelSheets?: TableColumnsDto[];
  /** Word 表格候选数值列，与 excelSheets 同构；sheetName 为「部件名#表序号」。 */
  wordTables?: TableColumnsDto[];
  /** CSV 文件的候选数值列。 */
  relativePath?: string;
  csvInfo?: { detectedEncoding?: string; delimiter?: string; rowCount?: number; columnCount?: number; hasHeaderRow?: boolean; candidateAmountColumns: NumericColumnDto[] };
  pdfInfo?: { pageCount: number; suspectedScanPages: number[]; defaultExportMode: PdfExportMode };
  risks: DocumentRiskItemDto[];
  /** 单文件数值计数，与响应顶层 numericSummary 同结构。 */
  numericSummary?: NumericSummary;
}

/** 数值列类别。金额随金额模式；比率随 ratioMode 统一控制；定量列默认不勾选，勾选即遮罩为 [数值N]。 */
export type NumericKind = "Amount" | "Ratio" | "Quantity";
/** 比率与正文定量数据的本批处理方式，省略为 Pass。 */
export type NumericMode = "Pass" | "Mask";

export interface NumericColumnDto {
  columnRef: string;
  headerText: string;
  sampleCount: number;
  defaultSelected: boolean;
  /** 该列金额中强制遮罩的公开基准次数，非金额列为 0。 */
  publicAnchorCount?: number;
  /** 及更早后端省略，视为金额列。 */
  numericKind?: NumericKind;
}

export interface TableColumnsDto {
  sheetName: string;
  hidden: boolean;
  candidateAmountColumns: NumericColumnDto[];
}

/** 数值识别计数（与是否勾选无关；总数含表格）。含金额 A、表内金额与公开基准 H。 */
export interface NumericSummary {
  amountCount?: number;
  tableAmountCount?: number;
  publicAnchorCount?: number;
  ratioCount?: number;
  quantityCount?: number;
  tableRatioCount?: number;
  tableQuantityCount?: number;
}

export type ConfidenceLevel = "High" | "Medium" | "Low";

/** 「低置信」核对区六类提示。 */
export type ReviewBadgeKind = "SuspectedPerson" | "SuspectedOrg" | "SuspectedAlias" | "SuspectedAddress" | "SuspectedSecurityName" | "SuspectedPublic";

export type CandidateSource =
  | "ProjectVault"
  | "StructuredRule"
  | "OrgOrPersonRule"
  | "DefinitionOrGlossary"
  | "ModelFusion"
  | "PublicInstitutionList"
  | "GlobalBlocklist"
  | "RuleAliasHint";

export interface DetectedCandidateDto {
  candidateId: string;
  isPublicInstitution?: boolean;
  /** 独立地区名（省/市/区县/开发区），只在勾选时替换。 */
  isRegion?: boolean;
  defaultSelected?: boolean;
  confidence?: ConfidenceLevel;
  reason?: string;
  isSurnameTitle?: boolean;
  previewTag?: string | null;
  /** 低置信提示类别，模型与规则简称提示都带；旧后端省略。 */
  reviewBadge?: ReviewBadgeKind;
  /** 疑似简称所关联的本批全称原文。 */
  linkedEntityOriginal?: string;
  source: CandidateSource;
  suggestedKind: EntityKind;
  suggestedForm: AliasForm;
  original: string;
  suggestedTargetEntityId?: HexId;
  suggestedGroupKey?: string;
  occurrenceCount: number;
  samples: Array<{ fileId: string; location: string; snippet: string }>;
  needsReview: boolean;
  existingTag?: string | null;
}

export interface DetectedAmountDto {
  amountId: string;
  fileId: string;
  location: string;
  original: string;
  numericValue?: DecimalString;
  currencyOrUnit?: string;
  pairedGroupId?: string;
  publicAnchor: boolean;
  anchorReason?: string;
}

// ---------- 单一脱敏计划 MaskPlan ----------
export interface PlanSampleDto {
  fileId: string | null;
  fileName: string | null;
  location: string;
  snippet: string;
  /** review = 导出复查新发现；manual = 手动修正；其余沿用识别类别。 */
  source: string;
  original: string;
  previewTag: string | null;
}

export interface PlanTermDto {
  original: string;
  form: AliasForm;
  previewTag: string | null;
  selected: boolean;
  confirmed: boolean;
  /** 全局黑名单：必须替换，不能取消。 */
  mandatory: boolean;
  /** 本计划内该词的命中总数；samples 只含前 3 个样例，计数一律用它。 */
  occurrenceCount?: number;
  samples: PlanSampleDto[];
}

export interface PlanEntityDto {
  entityId: HexId;
  kind: EntityKind;
  full: string;
  terms: PlanTermDto[];
}

export interface MaskPlanDto {
  planVersion: number;
  entities: PlanEntityDto[];
  /** 改词命中本批已有全称时自动合并，仅该次响应附带合并目标。 */
  mergedInto?: { entityId: HexId; original: string };
}

export type PlanEdit =
  | { action: "toggle"; original: string; selected: boolean }
  | { action: "toggle_regions"; selected: boolean }
  | { action: "add_term"; original: string; kind: EntityKind }
  | { action: "rename_full"; entityId: HexId; original?: string; kind?: EntityKind }
  | { action: "merge_entities"; sourceEntityId: HexId; targetEntityId: HexId; targetForm: Exclude<AliasForm, "Full" | "Role"> };

export interface DocInspectResponse {
  scanSessionId: string;
  /** 扫描即生成的单一脱敏计划。 */
  planVersion: number;
  plan: MaskPlanDto;
  /** 粘贴文字扫描为 "Text"，文件扫描为 "Files"（旧版省略）。 */
  inputKind?: "Files" | "Text";
  files: InspectedFileDto[];
  candidates: DetectedCandidateDto[];
  amounts: DetectedAmountDto[];
  summary: NumericSummary & {
    totalFiles: number;
    blockedFiles: number;
    unconfirmedShortAliases: number;
    publicInstitutionCount?: number;
    /** 按原文去重的地区名数量。 */
    regionCount?: number;
    publicAnchorCount: number;
  };
  /** 本次检查数值汇总。 */
  numericSummary?: NumericSummary;
  /** 契约增补：内容完全相同而跳过的文件名。 */
  skippedDuplicates: string[];
}

export interface FileMaskPolicyDto {
  fileId: string;
  pdfExportMode?: PdfExportMode;
  selectedExcelColumns?: Record<string, string[]>;
  /** Word 表格选列（表键 → 列号）。省略采用推荐金额列；显式提供时列出本文件需要的全部金额与定量列。 */
  selectedWordColumns?: Record<string, string[]>;
  /** CSV 选列（列号）。 */
  selectedCsvColumns?: string[];
  revisionPolicy?: "MaskRevisionsKeepTrack" | "StripRevisionsAndAuthors";
  imagePolicy?: "RemoveAllImages" | "KeepImagesConfirmed";
  olePolicy?: "StripEmbeddedOle" | "ExcludeFile";
  /** Word 内嵌工作簿。缺省即联动脱敏；不可与 olePolicy=StripEmbeddedOle 同时显式保留。 */
  embeddedWorkbookPolicy?: "MaskEmbeddedWorkbooks" | "StripEmbeddedOle" | "ExcludeFile";
  maskSheetNames?: boolean;
  /** .pptx 内嵌工作簿处置；有该风险而未提供时后端阻断。 */
  pptEmbeddedWorkbookPolicy?: "MaskEmbeddedWorkbooks" | "StripEmbeddedOle" | "ExcludeFile";
}

export interface DiffSegmentDto {
  location: string;
  before: string;
  after: string;
  replacementCount: number;
}

export interface DocPreviewMaskResponse {
  fileId: string;
  totalReplacements: number;
  segments: DiffSegmentDto[];
  pendingBlockers: CommandError[];
}

export interface ExportedFileResultDto {
  fileId: string;
  sourceFileName: string;
  outputPath: string;
  outputFileName: string;
  format: SupportedFormat;
  pdfExportMode?: PdfExportMode;
  replacementCount: number;
  amountProcessedCount: number;
  publicAnchorMaskedCount: number;
  residueScanPassed: true;
  excelRecalcNotice?: boolean;
  /** 契约增补：纯文本类导出件的脱敏正文，供「一键复制给 AI」。 */
  maskedText?: string;
  /** 按原目录导出时相对输出根目录的路径。 */
  relativePath?: string;
  /** 纯文本 / CSV 已按原文字编码写回。 */
  encodingPreserved?: boolean;
}

export interface DocExportMaskedResponse {
  batch: BatchSummaryDto;
  snapshot: ProjectSnapshotDto;
  exportedFiles: ExportedFileResultDto[];
  cleanupWarning?: CommandError;
  /** 按原目录导出时的输出根目录。 */
  outputRootDir?: string;
}

export interface ResidueHit {
  fileId: string | null;
  fileName: string | null;
  partLabel: string;
  /** 部件路径。 */
  location?: string;
  matchedTag: string;
  entityId: HexId | null;
  /** 真实词条与上下文，只在本机会话展示。 */
  original?: string;
  snippet?: string;
  fromBlocklist?: boolean;
  isAmount?: boolean;
  /** 非空才可经用户明确确认后放行；金额、黑名单、未确认短称为 null。 */
  allowKey?: string | null;
  hitCount: number;
}

// ---------- 组 E ----------
export type SuspectKind =
  | "BareLabel"
  | "MergedLabels"
  | "TranslatedLabel"
  | "UnknownBracketTag"
  | "ScaledAmountInferred";

export interface RestoreExactItemDto {
  location: string;
  tag: string;
  restoredTo: string;
  isAmount: boolean;
}

export interface RestoreVariantItemDto {
  location: string;
  rawVariant: string;
  canonicalTag: string;
  restoredTo: string;
}

export interface RestoreSuspectItemDto {
  location: string;
  kind: SuspectKind;
  matchedText: string;
  inferredValue?: DecimalString;
  hint: string;
  // ---- 增量 ----
  /** 本次还原预览内唯一标识，仅用于提交人工确认。 */
  suspectId?: string;
  fileId?: string;
  fileName?: string;
  /** 所在句子（单行），matchedText 位于 [highlightStart, highlightEnd)。 */
  contextSnippet?: string;
  highlightStart?: number;
  highlightEnd?: number;
  suggestedTag?: string | null;
  suggestedReplacement?: string | null;
  /** 唯一可推断才为 true；前端默认一律不勾选。 */
  confirmable?: boolean;
  unconfirmableReason?: string | null;
  ambiguousCandidates?: string[];
}

export interface RestoreConfirmedSuspectItemDto {
  suspectId: string;
  fileId?: string;
  fileName?: string;
  location: string;
  kind: SuspectKind;
  matchedText: string;
  restoredTo: string;
}

export interface RestoreVerificationReportDto {
  totalExactCount: number;
  totalVariantCount: number;
  totalSuspectCount: number;
  wordRevisionsPreserved?: boolean;
  requiresBatchSelection?: boolean;
  candidateBatchIds?: HexId[];
  exactItems: RestoreExactItemDto[];
  variantItems: RestoreVariantItemDto[];
  suspectItems: RestoreSuspectItemDto[];
  /** 本次人工确认并精确写回的疑似项（预览阶段为 0）。 */
  totalConfirmedSuspectCount?: number;
  confirmedSuspectItems?: RestoreConfirmedSuspectItemDto[];
}

export interface DocPreviewRestoreResponse {
  restoreSessionId: string;
  restoredText?: string;
  report: RestoreVerificationReportDto;
}

/** 批量还原逐份结果。 */
export interface SavedRestoredFileDto {
  sourceFileName: string;
  relativePath?: string;
  outputPath: string;
  outputFileName: string;
  exactCount: number;
  confirmedSuspectCount: number;
  remainingSuspectCount: number;
}

export interface DocSaveRestoredResponse {
  outputPath: string;
  outputFileName: string;
  report: RestoreVerificationReportDto;
  snapshot: ProjectSnapshotDto;
  cleanupWarning?: CommandError;
  outputRootDir?: string;
  savedFiles?: SavedRestoredFileDto[];
}

/** 组 E：项目粘贴文字还原的人工确认提交。 */
export interface DocCommitRestoredTextResponse {
  restoredText: string;
  report: RestoreVerificationReportDto;
  snapshot: ProjectSnapshotDto;
  cleanupWarning?: CommandError | null;
}

/** 组 D：项目粘贴文字脱敏提交（不写盘）。 */
export interface DocExportMaskedTextResponse {
  batch: BatchSummaryDto;
  snapshot: ProjectSnapshotDto;
  maskedText: string;
  replacementCount: number;
  amountProcessedCount: number;
  publicAnchorMaskedCount: number;
  residueScanPassed: true;
  cleanupWarning?: CommandError | null;
}

// ---------- 查看全文补漏（双模式共用） ----------
export type ScanHighlightState = "WillMask" | "NeedsReview" | "Excluded" | "PublicKept";

export interface ScanDocumentFileTabDto {
  fileId: string;
  fileName: string;
  format: SupportedFormat;
  blockCount: number;
  excluded: boolean;
}

/** UTF-16 半开区间，相对当前分段正文。 */
export interface ScanRangeDto {
  start: number;
  end: number;
}

export interface ScanTextHighlightDto extends ScanRangeDto {
  original: string;
  tag: string | null;
  state: ScanHighlightState;
}

export interface ScanDocumentBlockDto {
  blockIndex: number;
  location: string;
  text: string;
  highlights: ScanTextHighlightDto[];
  searchMatches: ScanRangeDto[];
}


export interface ScanDocumentRequest {
  fileId?: string;
  query?: string;
  offset: number;
  limit?: number;
  /** 只读复核单段选区。 */
  selection?: { blockIndex: number; start: number; end: number; original: string };
}

export interface ScanDocumentResponse {
  fileId: string;
  fileName: string;
  files: ScanDocumentFileTabDto[];
  totalBlocks: number;
  query: string | null;
  totalMatches: number;
  matchedBlockCount: number;
  offset: number;
  limit: number;
  hasMore: boolean;
  blocks: ScanDocumentBlockDto[];
}

// ---------- 项目词表批量导入 ----------
export type BulkImportSource = { kind: "Text"; text: string } | { kind: "File"; path: string };
export type BulkImportRowStatus = "WillAdd" | "WillAppendAliases" | "SkippedDuplicate" | "ConflictOrInvalid";

export interface BulkImportPreviewRowDto {
  lineNumber: number;
  status: BulkImportRowStatus;
  kind: EntityKind | null;
  full: string;
  aliases: string[];
  existingTag?: string | null;
  hasShortAliasNeedingConfirm: boolean;
  reason: string;
}

export interface BulkImportPreviewResponse {
  importSessionId: string;
  projectRevision: number;
  headerSkipped: boolean;
  summary: {
    totalLines: number;
    willAddCount: number;
    willAppendAliasCount: number;
    skippedDuplicateCount: number;
    conflictCount: number;
    shortAliasReviewCount: number;
  };
  rows: BulkImportPreviewRowDto[];
  truncated: boolean;
}

export interface BulkImportCommitResponse extends ProjectMutationResult {
  addedEntityCount: number;
  appendedAliasCount: number;
  skippedDuplicateCount: number;
  skippedConflictCount: number;
  shortAliasReviewCount: number;
}

// ---------- 极速批次并入已有项目 ----------
export type QuickMergeConflictKind = "AliasTargetConflict" | "AllowlistConflict";
export type QuickMergeConflictAction = "KeepTargetMapping" | "RetireTargetAndUseIncoming" | "SkipIncomingEntity" | "KeepTargetAllowlist" | "RemoveFromProjectAllowlist";

export interface QuickMergeEntityDiffDto {
  original: string;
  kind: EntityKind;
  aliases: string[];
  targetTag: string;
  quickTag: string | null;
}

export interface QuickMergeConflictDto {
  conflictId: string;
  kind: QuickMergeConflictKind;
  conflictTerm: string;
  incomingFull: string;
  incomingKind: EntityKind;
  incomingAliases: string[];
  targetEntityId?: HexId;
  targetFull?: string;
  targetTag?: string;
  allowedActions: QuickMergeConflictAction[];
  recommendedAction: QuickMergeConflictAction;
  reason: string;
}

export interface QuickMergePreviewResponse {
  mergePreviewId: string;
  batch: QuickBatchListItemDto;
  targetProjectDirName: string;
  targetProjectName: string;
  targetProjectRevision: number;
  defaultRecipientNote: string;
  summary: { reusedEntityCount: number; addedEntityCount: number; addedAliasCount: number; conflictCount: number; shortAliasReviewCount: number };
  reusedItems: QuickMergeEntityDiffDto[];
  addedItems: QuickMergeEntityDiffDto[];
  conflicts: QuickMergeConflictDto[];
}

export interface QuickMergeToProjectRequest {
  mergePreviewId: string;
  batchId: HexId;
  expectedRevision: number;
  conflictResolutions: Array<{ conflictId: string; action: QuickMergeConflictAction }>;
  recipientNote?: string;
  deleteQuickBatchAfterMerge: boolean;
}

export interface QuickMergeToProjectResponse extends ProjectMutationResult {
  mergedBatch: BatchSummaryDto;
  mergedFromBatchId: HexId;
  mergedFromShortCode: string;
  reusedEntityCount: number;
  addedEntityCount: number;
  addedAliasCount: number;
  resolvedConflictCount: number;
  quickBatchDeleted: boolean;
  quickDeleteWarning?: CommandError;
}

// ---------- 组 G ----------
export type TaskPhase =
  | "PreparingEngine"
  | "MatchingBatch"
  | "Reading"
  | "DetectingEntities"
  | "DetectingAmounts"
  | "CheckingRisks"
  | "SavingVault"
  | "WritingOutput"
  | "ScanningResidue"
  | "Restoring"
  // VeilDraft 增量
  | "ScanningFolder"
  | "PackingProject"
  | "UnpackingProject"
  | "GeneratingReport";

export interface TaskProgress {
  taskId: string;
  phase: TaskPhase;
  current: number;
  total: number;
  label: string;
  cancellable: boolean;
}

/** 契约增补：原生拖放事件，经命令通道送达（不开放事件监听权限）。 */
export interface DropEvent {
  kind: "Over" | "Leave" | "Drop";
  paths: string[];
}

// ---------- 组 H / I ----------
export type NerEngineState = "Loading" | "Ready" | "RuleOnlyDegraded";

/** 三档本地识别模式。 */
export type RecognitionModeDto = "ruleOnly" | "localLite" | "localLarge";

export interface NerEngineStatusDto {
  state: NerEngineState;
  engineLabel: string;
  /** 发生降级时的人话原因；已回退到另一模型的 Ready 状态也会带。 */
  degradedReason?: string;
  // 以下为 双模型新增字段，旧后端省略。
  supportedBadges?: ReviewBadgeKind[];
  /** 实际驻留档：加载中恒为 ruleOnly。 */
  activeMode?: RecognitionModeDto;
  /** 用户所选档。 */
  requestedMode?: RecognitionModeDto;
  /** 启动校验通过的档位（含 ruleOnly）。 */
  availableModes?: RecognitionModeDto[];
  recommendedMode?: "localLite" | "localLarge";
  /** 物理内存（GiB 取整），探测失败为 null。 */
  systemMemoryGb?: number | null;
}

export type QuickRetentionPolicy = "OnExit" | "Days7" | "Days30" | "Manual";

export interface QuickSettingsDto {
  /** 比率与正文定量数据的默认处理（每批开始时的初值）。 */
  ratioMode?: NumericMode;
  quantityMode?: NumericMode;
  /** 三档识别模式（新字段优先，保存时后端同步 personHints）。 */
  recognitionMode?: RecognitionModeDto;
  personHints: boolean;
  /** 只决定扫描时地区名的初始勾选。 */
  maskRegionsByDefault: boolean;
  retention: QuickRetentionPolicy;
  memoryOnlyMode: boolean;
  defaultOutputMode: "SourceDir" | "CustomDir";
  customOutputDir: string | null;
  /** 极速随机等比缩放风险提示是否已确认过（旧配置缺省为 false）。 */
  scaleWarningAcknowledged?: boolean;
}

export interface WindowBoundsDto {
  x: number;
  y: number;
  width: number;
  height: number;
  maximized: boolean;
}

export type QuickInputSource = { kind: "Files"; paths: string[]; folderRoot?: string } | { kind: "Text"; text: string };
/** 项目还原来源；新增 Files 支持文件夹批量还原。 */
export type RestoreSource = { kind: "File"; path: string } | { kind: "Files"; paths: string[]; folderRoot?: string } | { kind: "Text"; text: string };
export type QuickInputKind = "Files" | "Text";
export type QuickDetectedFlow = "Mask" | "Restore" | "Mixed" | "UnsupportedOnly";
export type QuickMatchBasis = "ShortCodeAndContent" | "ShortCodeOnly" | "ContentSimilarity" | "LatestTextFallback";
export type QuickScoreBand = "High" | "Medium" | "Low";
/** 极速开放随机等比缩放，须逐次传 scaleRiskConfirmed。 */
export type QuickAmountMode = AmountMode;

export interface QuickBatchListItemDto {
  batchId: HexId;
  shortCode: string;
  createdAt: UnixSeconds;
  expiresAt: UnixSeconds | null;
  retentionAtCreation: QuickRetentionPolicy;
  memoryOnly: boolean;
  decryptableOnThisHost: boolean;
  inputKind: QuickInputKind;
  fileCount: number;
  displayTitle: string;
  exportedPaths: string[];
  exportedKeyFile: boolean;
  amountMode: QuickAmountMode;
}

export interface QuickBatchMatchCandidateDto {
  batch: QuickBatchListItemDto;
  basis: QuickMatchBasis;
  scoreBand: QuickScoreBand;
  similarityPercent: number;
  basisLabel: string;
}

export interface QuickManualTermInput {
  kind: EntityKind;
  original: string;
}

export interface QuickPdfRedirectItemDto {
  fileId: string;
  fileName: string;
  path: string;
  error: CommandError;
}

export interface QuickMaskInspectPayload {
  quickSessionId: string;
  /** 扫描即生成的单一脱敏计划。 */
  planVersion: number;
  plan: MaskPlanDto;
  files: InspectedFileDto[];
  pdfRedirects: QuickPdfRedirectItemDto[];
  skippedDuplicates: string[];
  candidates: DetectedCandidateDto[];
  lowConfidenceCandidates: DetectedCandidateDto[];
  amounts: DetectedAmountDto[];
  recommendedAmountMode: "Mask";
  summary: NumericSummary & {
    totalFiles: number;
    validFiles: number;
    blockedFiles: number;
    pdfRedirectCount: number;
    publicInstitutionCount: number;
    regionCount?: number;
    lowConfidenceCount: number;
    publicAnchorCount: number;
  };
  /** 本次检查数值汇总。 */
  numericSummary?: NumericSummary;
}

export type QuickResolution = "UniqueHighConfidence" | "AmbiguousNeedPick" | "NoMatch";

export interface QuickRestoreMatchPayload {
  resolution: QuickResolution;
  candidates: QuickBatchMatchCandidateDto[];
  restorePreview?: QuickPreviewRestoreResponse;
}

export interface QuickInspectResponse {
  detectedFlow: QuickDetectedFlow;
  nerEngine: NerEngineStatusDto;
  mask?: QuickMaskInspectPayload;
  restore?: QuickRestoreMatchPayload;
  mixed?: { maskPaths: string[]; restorePaths: string[] };
}

export interface QuickContextSampleDto {
  fileId: string;
  fileName: string;
  location: string;
  beforeSnippet: string;
  afterSnippet: string;
  highlightStart: number;
  highlightEnd: number;
  afterHighlightStart: number;
  afterHighlightEnd: number;
}

export interface QuickContextSamplesResponse {
  original: string;
  previewTag: string | null;
  totalOccurrences: number;
  samples: QuickContextSampleDto[];
}

export interface QuickExportMaskedRequest {
  quickSessionId: string;
  /** 版本化导出，选择以计划为准，旧数组置空。 */
  planVersion: number;
  taskId: string;
  excludedOriginals: string[];
  includedPublicOriginals: string[];
  includedRegionOriginals?: string[];
  includedLowConfidenceOriginals?: string[];
  extraManualTerms?: QuickManualTermInput[];
  amountMode: QuickAmountMode;
  ratioMode?: NumericMode;
  quantityMode?: NumericMode;
  /** 选择 Scale 时每次都须为 true，省略按 false。 */
  scaleRiskConfirmed?: boolean;
  filePolicies: FileMaskPolicyDto[];
  outputDir?: string;
  fallbackToDocumentsOnReadonly?: boolean;
  autoSuffixOnExists?: boolean;
  /** 来自文件夹时按原相对目录写到新根目录。 */
  preserveDirectoryStructure?: boolean;
  confirmedPublicResidueAllow?: string[];
}

export interface QuickExportMaskedResponse {
  batch: QuickBatchListItemDto;
  exportedFiles: ExportedFileResultDto[];
  maskedText?: string;
  usedFallbackOutputDir: boolean;
  fallbackOutputDirDisplay?: string;
  memoryOnly: boolean;
  retention: QuickRetentionPolicy;
  outputRootDir?: string;
}

export interface QuickMatchBatchesResponse {
  resolution: QuickResolution;
  candidates: QuickBatchMatchCandidateDto[];
}

export interface QuickPreviewRestoreResponse {
  quickRestoreSessionId: string;
  matchedBatch: QuickBatchListItemDto;
  matchBasisLabel?: string;
  restoredText?: string;
  report: RestoreVerificationReportDto;
}

export interface QuickSaveRestoredResponse {
  outputPath: string;
  outputFileName: string;
  matchedBatchShortCode: string;
  /** 文本还原时返回写回人工确认项后的最终正文。 */
  restoredText?: string;
  report: RestoreVerificationReportDto;
  outputRootDir?: string;
  savedFiles?: SavedRestoredFileDto[];
}

export interface QuickListBatchesResponse {
  batches: QuickBatchListItemDto[];
  purgedExpiredCount: number;
  diskBatchCount: number;
  memoryBatchCount: number;
}

export interface QuickDeleteBatchResponse {
  deleted: true;
  batchId: HexId;
  cleanupWarning?: CommandError;
}

export interface QuickClearAllResponse {
  deletedCount: number;
  failedCount: number;
  cleanupWarning?: CommandError;
}

export interface QuickExportKeyFileResponse {
  batchId: HexId;
  outputPath: string;
  fileName: string;
}

export interface QuickImportKeyFileResponse {
  batch: QuickBatchListItemDto;
}

export interface QuickConvertToProjectRequest extends VaultCreateRequest {
  batchId: HexId;
  deleteQuickBatchAfterConvert?: boolean;
}

export interface QuickConvertToProjectResponse extends VaultCreateResponse {
  convertedFromBatchId: HexId;
  quickBatchDeleted: boolean;
  quickDeleteWarning?: CommandError;
}

export interface AppGetSettingsResponse {
  settings: QuickSettingsDto;
  memoryBatchCount: number;
  diskBatchCount: number;
}

export interface QuickSettingsPatch {
  ratioMode?: NumericMode;
  quantityMode?: NumericMode;
  recognitionMode?: RecognitionModeDto;
  personHints?: boolean;
  maskRegionsByDefault?: boolean;
  retention?: QuickRetentionPolicy;
  memoryOnlyMode?: boolean;
  defaultOutputMode?: "SourceDir" | "CustomDir";
  customOutputDir?: string | null;
  windowBounds?: WindowBoundsDto;
  scaleWarningAcknowledged?: boolean;
}

export interface RulesQuickUpsertResponse {
  rules: GlobalRulesDto;
  encryptedAtRest: boolean;
  persisted: boolean;
  snapshot?: ProjectSnapshotDto;
  cleanupWarning?: CommandError;
}

// ---------- VeilDraft 增量命令 ----------
export type PickPurpose = "GlossaryImport" | "QuickMask" | "QuickKeyFile" | "Mask" | "Restore" | "ProjectPackImport";

export type FolderSkipReason = "LegacyFormat" | "UnsupportedFormat" | "QuickModePdfSkipped" | "SymbolicLink" | "FileTooLarge" | "DepthExceeded" | "PermissionDenied" | "SystemOrTempFile";

export interface FolderDiscoveredFileDto {
  path: string;
  fileName: string;
  relativePath: string;
  format: SupportedFormat;
  sizeBytes: number;
}

export interface FolderSkippedFileDto {
  path: string;
  fileName: string;
  relativePath: string;
  reason: FolderSkipReason;
  extension?: string;
}

export interface ScanFolderResponse {
  folderRoot: string | null;
  displayRootName: string;
  maxDepthReached: number;
  limits: { maxFiles: number; maxTotalBytes: number; maxFileBytes: number; maxDepth: number };
  files: FolderDiscoveredFileDto[];
  formatCounts: Partial<Record<SupportedFormat, number>>;
  totalSizeBytes: number;
  skippedFiles: FolderSkippedFileDto[];
  skippedTruncated: boolean;
  ignoredSystemFileCount: number;
  exceedsBatchLimit: boolean;
}

export type PackPasswordMode = "DedicatedPassphrase" | "ReuseMasterPassword";

export interface VaultExportPackRequest {
  taskId: string;
  passwordMode: PackPasswordMode;
  password: string;
  outputDir: string;
  autoSuffixOnExists?: boolean;
}

export interface VaultExportPackResponse {
  outputPath: string;
  fileName: string;
  sizeBytes: number;
  sha256: HexSha256;
  exportedAt: UnixSeconds;
  entityCount: number;
  batchCount: number;
}

export type PackConflictKind = "None" | "DirNameExists" | "SameActiveProject";

export interface VaultInspectPackResponse {
  packSessionId: string;
  projectId: HexId;
  projectName: string;
  sourceDirName: string;
  suggestedNewDirName: string;
  sourceRevision: number;
  exportedAt: UnixSeconds;
  exportedByAppVersion: string;
  entityCount: number;
  activeEntityCount: number;
  retiredEntityCount: number;
  batchCount: number;
  conflictKind: PackConflictKind;
  conflictingDirName: string | null;
  conflictingProjectIsActive: boolean;
}

export type PackConflictStrategy = "CreateNew" | "OverwriteExisting";
export type PackLocalPasswordMode = "ReusePackPassword" | "SetNewPassword";

export interface VaultImportPackRequest {
  packSessionId: string;
  conflictStrategy: PackConflictStrategy;
  targetDirName: string;
  targetProjectName?: string;
  localPasswordMode?: PackLocalPasswordMode;
  localPassword?: string;
  rememberMode?: RememberMode;
  confirmOverwrite?: boolean;
  existingProjectPassword?: string;
}

export interface VaultImportPackResponse {
  snapshot: ProjectSnapshotDto;
  appliedStrategy: PackConflictStrategy;
  recoveryCode?: string;
  rememberSaved: boolean;
  rememberWarning?: CommandError | null;
  cleanupWarning?: CommandError | null;
}

export type AuditReportFormat = "Markdown" | "Text";

export interface ExportAuditReportRequest {
  batchId: HexId;
  format: AuditReportFormat;
  outputDir: string;
  autoSuffixOnExists?: boolean;
}

export interface ExportAuditReportResponse {
  batchId: HexId;
  format: AuditReportFormat;
  outputPath: string;
  fileName: string;
  sha256: HexSha256;
  generatedAt: UnixSeconds;
  zeroSensitiveOriginalVerified: true;
  isLegacyBatchSummary: boolean;
}
