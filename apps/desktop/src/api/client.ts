// 只经本地处理组件调用，不发起任何网络请求。请求体统一包在 request 字段里。
import { Channel, invoke } from "@tauri-apps/api/core";
import type * as T from "./types.ts";

export function toCommandError(e: unknown): T.CommandError {
  if (e && typeof e === "object" && "code" in e && "title" in e && "message" in e) {
    return e as T.CommandError;
  }
  return {
    code: "ERR_INTERNAL",
    title: "处理过程中遇到意外问题",
    message: "本次操作未完成，您的原文件未受影响。请重试一次；若反复出现，请保存当前步骤说明联系维护人员。",
    retryable: true,
  };
}

async function call<R>(cmd: string, args?: Record<string, unknown>): Promise<R> {
  try {
    return await invoke<R>(cmd, args);
  } catch (e) {
    throw toCommandError(e);
  }
}

function progress(onProgress?: (p: T.TaskProgress) => void) {
  const ch = new Channel<T.TaskProgress>();
  if (onProgress) ch.onmessage = onProgress;
  return ch;
}

export const api = {
  bootstrap: (retry = false) => call<T.BootstrapDto>("app_get_bootstrap", { retry }),
  readNotices: () => call<{ licenseText: string; thirdPartyNoticesText: string }>("app_read_notices"),
  openInFileManager: (target: "DataDir" | "ActiveProjectDir" | "Path", path?: string) =>
    call<{ opened: true }>("app_open_in_file_manager", { request: { target, path } }),
  pickFiles: (purpose: T.PickPurpose) => call<string[]>("app_pick_files", { purpose }),
  pickFolder: () => call<string | null>("app_pick_folder"),
  watchDrops: (handler: (e: T.DropEvent) => void) => {
    const ch = new Channel<T.DropEvent>();
    ch.onmessage = handler;
    return call<void>("app_watch_file_drops", { onDrop: ch });
  },
  /** 公用电脑内存模式下关闭被拦截时，经命令通道收到原因（不开放事件监听权限）。 */
  watchCloseBlocked: (handler: (e: T.CommandError) => void) => {
    const ch = new Channel<T.CommandError>();
    ch.onmessage = handler;
    return call<void>("app_watch_close_blocked", { onBlocked: ch });
  },
  quit: () => call<void>("app_quit"),

  listProjects: () => call<{ projects: T.ProjectListItemDto[] }>("vault_list_projects"),
  createVault: (request: T.VaultCreateRequest) => call<T.VaultCreateResponse>("vault_create", { request }),
  unlockVault: (request: T.VaultUnlockRequest) => call<T.VaultUnlockResponse>("vault_unlock", { request }),
  lockVault: () => call<{ locked: true }>("vault_lock"),
  snapshot: () => call<T.ProjectSnapshotDto>("vault_get_snapshot"),
  forgetRemembered: (dirName: string) => call<{ forgotten: true }>("vault_forget_remembered", { dirName }),
  listHistory: (dirName?: string) => call<T.VaultHistoryResponse>("vault_list_history", { dirName }),
  acknowledgeScale: () => call<{ acknowledged: true }>("vault_acknowledge_scale_warning"),

  addEntity: (request: { kind: T.EntityKind; full: string; aliases: T.AliasInput[] }) =>
    call<T.ProjectMutationResult & { entityId: T.HexId }>("entity_add", { request }),
  addAliases: (entityId: T.HexId, aliases: T.AliasInput[]) =>
    call<T.ProjectMutationResult>("entity_add_aliases", { request: { entityId, aliases } }),
  confirmAlias: (entityId: T.HexId, original: string) =>
    call<T.ProjectMutationResult>("entity_confirm_alias", { request: { entityId, original } }),
  retireEntity: (entityId: T.HexId) => call<T.ProjectMutationResult>("entity_retire", { entityId }),
  mergeEntity: (sourceEntityId: T.HexId, targetEntityId: T.HexId, targetForm: Exclude<T.AliasForm, "Full" | "Role">) =>
    call<T.ProjectMutationResult>("entity_merge", { request: { sourceEntityId, targetEntityId, targetForm } }),
  /** 两种模式共用的计划原子编辑；极速把 quickSessionId 作为 scanSessionId 传入。成功返回完整计划。 */
  maskPlanUpdate: (scanSessionId: string, planVersion: number, edit: T.PlanEdit) =>
    call<T.MaskPlanDto>("mask_plan_update", { request: { scanSessionId, planVersion, ...edit } }),
  globalRules: () => call<T.GlobalRulesDto>("rules_get_global"),
  saveRules: (rules: T.GlobalRulesDto, applyToActiveProject: boolean, projectOnly = false) =>
    call<T.RulesSaveAndApplyResponse>("rules_save_and_apply", { request: { rules, applyToActiveProject, projectOnly } }),

  inspectFiles: (paths: string[], taskId: string, onProgress?: (p: T.TaskProgress) => void, folderRoot?: string) =>
    call<T.DocInspectResponse>("doc_inspect_files", { request: { paths, taskId, folderRoot }, onProgress: progress(onProgress) }),
  previewMask: (request: {
    scanSessionId: string;
    planVersion: number;
    amountMode: T.AmountMode;
    ratioMode?: T.NumericMode;
    quantityMode?: T.NumericMode;
    recipientNote: string;
    filePolicies: T.FileMaskPolicyDto[];
    targetFileId: string;
    changedOnly: boolean;
    confirmedPublicResidueAllow?: string[];
  }) => call<T.DocPreviewMaskResponse>("doc_preview_mask", { request }),
  exportMasked: (
    request: {
      scanSessionId: string;
      planVersion: number;
      taskId: string;
      amountMode: T.AmountMode;
      ratioMode?: T.NumericMode;
      quantityMode?: T.NumericMode;
      scaleRiskConfirmed: boolean;
      previewRevision: number;
      recipientNote: string;
      filePolicies: T.FileMaskPolicyDto[];
      outputDir?: string;
      autoSuffixOnExists?: boolean;
      /** 来自文件夹时按原相对目录写到新根目录。 */
      preserveDirectoryStructure?: boolean;
      confirmedPublicResidueAllow?: string[];
    },
    onProgress?: (p: T.TaskProgress) => void,
  ) => call<T.DocExportMaskedResponse>("doc_export_masked", { request, onProgress: progress(onProgress) }),
  previewRestore: (
    request: { source: T.RestoreSource; batchId?: string; sourcePath?: string; taskId: string },
    onProgress?: (p: T.TaskProgress) => void,
  ) => call<T.DocPreviewRestoreResponse>("doc_preview_restore", { request, onProgress: progress(onProgress) }),
  saveRestored: (request: { restoreSessionId: string; outputDir?: string; autoSuffixOnExists?: boolean; preserveDirectoryStructure?: boolean; confirmedSuspectIds: string[] }) =>
    call<T.DocSaveRestoredResponse>("doc_save_restored", { request }),

  // ---------- 增量 ----------
  /** 项目粘贴文字进入同屏摘要：返回的识别记录可复用上下文核对、登记与全文补漏。 */
  inspectText: (text: string, taskId: string, onProgress?: (p: T.TaskProgress) => void) =>
    call<T.DocInspectResponse>("doc_inspect_text", { request: { text, taskId }, onProgress: progress(onProgress) }),
  /** 摘要确认后脱敏并记入项目批次，只返回文字，不写任何文件。 */
  exportMaskedText: (
    request: {
      scanSessionId: string;
      planVersion: number;
      taskId: string;
      amountMode: T.AmountMode;
      ratioMode?: T.NumericMode;
      quantityMode?: T.NumericMode;
      scaleRiskConfirmed: boolean;
      previewRevision: number;
      recipientNote: string;
      confirmedPublicResidueAllow?: string[];
    },
    onProgress?: (p: T.TaskProgress) => void,
  ) => call<T.DocExportMaskedTextResponse>("doc_export_masked_text", { request, onProgress: progress(onProgress) }),
  scanDocument: (scanSessionId: string, request: T.ScanDocumentRequest) =>
    call<T.ScanDocumentResponse>("doc_get_scan_document", { request: { scanSessionId, ...request } }),
  quickScanDocument: (quickSessionId: string, request: T.ScanDocumentRequest) =>
    call<T.ScanDocumentResponse>("quick_get_scan_document", { request: { quickSessionId, ...request } }),
  commitRestoredText: (restoreSessionId: string, confirmedSuspectIds: string[]) =>
    call<T.DocCommitRestoredTextResponse>("doc_commit_restored_text", { request: { restoreSessionId, confirmedSuspectIds } }),
  previewBulkImport: (source: T.BulkImportSource, defaultKind: T.EntityKind) =>
    call<T.BulkImportPreviewResponse>("entity_preview_bulk_import", { request: { source, defaultKind } }),
  commitBulkImport: (importSessionId: string, expectedRevision: number) =>
    call<T.BulkImportCommitResponse>("entity_commit_bulk_import", { request: { importSessionId, expectedRevision, skipConflicts: true } }),
  quickPreviewMerge: (batchId: T.HexId) => call<T.QuickMergePreviewResponse>("quick_preview_merge_to_project", { request: { batchId } }),
  quickMerge: (request: T.QuickMergeToProjectRequest) => call<T.QuickMergeToProjectResponse>("quick_merge_to_project", { request }),
  readClipboard: () => call<{ text: string; isEmpty: boolean }>("clipboard_read_text"),
  writeClipboard: (text: string, prependAiNotice: boolean) =>
    call<{ written: true; aiNoticeIncluded: boolean }>("clipboard_write_text", { request: { text, prependAiNotice } }),
  cancelTask: (taskId: string) => call<{ cancelled: boolean }>("task_cancel", { taskId }),

  // ---------- 组 H：极速模式 ----------
  quickInspect: (request: { source: T.QuickInputSource; taskId: string; forceFlow?: "Mask" | "Restore" }, onProgress?: (p: T.TaskProgress) => void) =>
    call<T.QuickInspectResponse>("quick_inspect_input", { request, onProgress: progress(onProgress) }),
  /** 摘要只带前 3 个样例，完整上下文按需分页拉取（offset 从 0 起，limit 上限 200）。 */
  projectContext: (scanSessionId: string, original: string, limit?: number, offset = 0) =>
    call<T.QuickContextSamplesResponse>("doc_get_context_samples", { request: { scanSessionId, original, limit, offset } }),
  quickContext: (quickSessionId: string, original: string, limit?: number, offset = 0) =>
    call<T.QuickContextSamplesResponse>("quick_get_context_samples", { request: { quickSessionId, original, limit, offset } }),
  quickExport: (request: T.QuickExportMaskedRequest, onProgress?: (p: T.TaskProgress) => void) =>
    call<T.QuickExportMaskedResponse>("quick_export_masked", { request, onProgress: progress(onProgress) }),
  quickMatch: (source: T.QuickInputSource) => call<T.QuickMatchBatchesResponse>("quick_match_batches", { request: { source } }),
  quickPreviewRestore: (request: { source: T.QuickInputSource; batchId: T.HexId; taskId: string }, onProgress?: (p: T.TaskProgress) => void) =>
    call<T.QuickPreviewRestoreResponse>("quick_preview_restore", { request, onProgress: progress(onProgress) }),
  quickSaveRestored: (request: { quickRestoreSessionId: string; outputDir?: string; autoSuffixOnExists?: boolean; preserveDirectoryStructure?: boolean; confirmedSuspectIds: string[] }) =>
    call<T.QuickSaveRestoredResponse>("quick_save_restored", { request }),
  quickList: () => call<T.QuickListBatchesResponse>("quick_list_batches"),
  quickDelete: (batchId: T.HexId) => call<T.QuickDeleteBatchResponse>("quick_delete_batch", { batchId }),
  quickClearAll: (scope: "All" | "DiskOnly" | "MemoryOnly" = "All") => call<T.QuickClearAllResponse>("quick_clear_all_batches", { request: { scope } }),
  quickExportKey: (request: { batchId: T.HexId; password: string; outputDir: string }) =>
    call<T.QuickExportKeyFileResponse>("quick_export_key_file", { request }),
  quickImportKey: (request: { path: string; password: string }) => call<T.QuickImportKeyFileResponse>("quick_import_key_file", { request }),
  quickConvert: (request: T.QuickConvertToProjectRequest) => call<T.QuickConvertToProjectResponse>("quick_convert_to_project", { request }),

  // ---------- 组 I：设置、引擎与全局词表 ----------
  getSettings: () => call<T.AppGetSettingsResponse>("app_get_settings"),
  updateSettings: (request: T.QuickSettingsPatch) => call<{ settings: T.QuickSettingsDto; expiredPurgedCount: number }>("app_update_settings", { request }),
  nerStatus: () => call<T.NerEngineStatusDto>("app_get_ner_status"),
  quickRule: (term: string, action: "Allow" | "Block" | "Remove", applyToActiveProject = false) =>
    call<T.RulesQuickUpsertResponse>("rules_quick_upsert", { request: { term, action, applyToActiveProject } }),

  // ---------- VeilDraft 增量 ----------
  /** 只读扫描文件夹结构（不读文件内容），返回可处理文件与跳过原因。 */
  scanFolder: (request: { paths: string[]; mode: "Quick" | "Project"; taskId: string; maxDepth?: number }, onProgress?: (p: T.TaskProgress) => void) =>
    call<T.ScanFolderResponse>("app_scan_folder", { request, onProgress: progress(onProgress) }),
  exportProjectPack: (request: T.VaultExportPackRequest, onProgress?: (p: T.TaskProgress) => void) =>
    call<T.VaultExportPackResponse>("vault_export_pack", { request, onProgress: progress(onProgress) }),
  inspectProjectPack: (request: { taskId: string; path: string; password: string }, onProgress?: (p: T.TaskProgress) => void) =>
    call<T.VaultInspectPackResponse>("vault_inspect_pack", { request, onProgress: progress(onProgress) }),
  importProjectPack: (request: T.VaultImportPackRequest) => call<T.VaultImportPackResponse>("vault_import_pack", { request }),
  exportProjectAuditReport: (request: T.ExportAuditReportRequest) => call<T.ExportAuditReportResponse>("doc_export_audit_report", { request }),
  exportQuickAuditReport: (request: T.ExportAuditReportRequest) => call<T.ExportAuditReportResponse>("quick_export_audit_report", { request }),
};

let seq = 0;
export function newTaskId(prefix: string): string {
  seq += 1;
  return `${prefix}-${Date.now().toString(36)}-${seq}`;
}
