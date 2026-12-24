// 极速模式：拖入/粘贴 → 自动判流 → 同屏摘要一键导出（≤ 2 步），
// 回传件拖回 → 按短码与内容自动匹配 → 一键还原（≤ 2 步）。无需建项，本地加密暂存。
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { TaskSlot } from "../lib/task.ts";
import { api, newTaskId, toCommandError } from "../api/client.ts";
import type {
  CommandError,
  EntityKind,
  QuickBatchListItemDto,
  QuickBatchMatchCandidateDto,
  QuickExportMaskedResponse,
  QuickInputSource,
  QuickMaskInspectPayload,
  QuickPdfRedirectItemDto,
  QuickPreviewRestoreResponse,
  QuickSaveRestoredResponse,
  ScanDocumentRequest,
  RestoreVerificationReportDto,
  SavedRestoredFileDto,
  ScanFolderResponse,
  TaskProgress,
} from "../api/types.ts";
import { useApp } from "../app/context.tsx";
import { KIND_LABEL, baseName, fileExt } from "../lib/logic.ts";
import { FULLTEXT_EVENT } from "../lib/shell.ts";
import { RETENTION_LABEL, summaryRows, summaryTotal, whenLabel, type SummaryRow } from "../lib/quick.ts";
import { errorAction } from "../lib/errors.ts";
import { Button, Checkbox, ErrorNotice, Icon, MenuButton, Progress, Stamp, useToast } from "../ui/kit.tsx";
import { ActionBar } from "../work/ActionBar.tsx";
import { BatchSummary, FullTextButton, ReviewBanner } from "../work/BatchSummary.tsx";
import { ErrorBar } from "../work/ErrorBar.tsx";
import { PlanMergeDialog } from "../work/PlanMergeDialog.tsx";
import { addTerm, editTerm, keepReview, mergedNotice, mergedTarget, renamedNotice, termKey } from "../work/planEdits.ts";
import { columnTables, numericPlan } from "../lib/numeric.ts";
import { NumericColumns, NumericControls, useNumeric } from "../work/numeric.tsx";
import { reviewPlan, useMaskPlan } from "../work/useMaskPlan.ts";
import { useTermContext } from "../work/useTermContext.ts";
import { ContextDrawer } from "../work/ContextDrawer.tsx";
import { FullTextView } from "../work/FullTextView.tsx";
import { DropSurface, useDropTarget, useEntryShortcuts } from "../work/DropSurface.tsx";
import { ResidueDialog, residueHits, residueIndex } from "../work/ResidueDialog.tsx";
import { RestoreSummary } from "../work/RestoreSummary.tsx";
import { FolderDialog, OutputSelect, PreserveToggle, scanFolder, type FolderCtx } from "../work/FolderDialog.tsx";
import { FileColumn } from "../work/FileColumn.tsx";
import { AuditReportDialog } from "../work/AuditReportDialog.tsx";
import { QUICK_FORMATS, mayBeFolder, relDir, unsupportedError } from "../lib/files.ts";
import { exportable, riskSummary } from "../lib/risks.ts";
import { doneStats, doneTitle, restoreRisk, validChecked } from "../lib/restore.ts";
import { RiskPanel } from "../work/risks.tsx";
import { ConvertDialog, KeyExportDialog, KeyImportDialog, ManualTermDialog, PasteDialog, PickBatchDialog } from "./dialogs.tsx";
import { RecentList } from "./RecentList.tsx";
import { MergeDialog } from "./MergeDialog.tsx";

// 导出与复制是两个独立操作。重试只写剪贴板，不能再次消费导出会话。
export type CopyResult = { copied: boolean; notice: boolean };

export async function copyResult(value: string | undefined, notice: boolean): Promise<CopyResult> {
  try {
    if (value !== undefined) {
      await api.writeClipboard(value, notice);
      return { copied: true, notice };
    }
  } catch {
    // 剪贴板可能仍是原文，由结果页常驻警示，直到重试成功。
  }
  return { copied: false, notice };
}

type View =
  | { k: "home" }
  | { k: "busy"; taskId: string; label: string; current?: number; total?: number; paths?: string[]; cancel?: string }
  | { k: "pdfOnly"; items: QuickPdfRedirectItemDto[] }
  | { k: "mixed"; maskPaths: string[]; restorePaths: string[]; folder?: FolderCtx }
  | { k: "mask"; data: QuickMaskInspectPayload; source: QuickInputSource; folder?: FolderCtx }
  | { k: "maskDone"; result: QuickExportMaskedResponse; copy: CopyResult | null }
  | { k: "restore"; preview: QuickPreviewRestoreResponse; source: QuickInputSource; folder?: FolderCtx }
  | { k: "restoreDone"; saved: QuickSaveRestoredResponse; preview: QuickPreviewRestoreResponse; copy: CopyResult | null }
  | { k: "noMatch"; source: QuickInputSource };

/** 极速模式入口接受的扩展名（PDF 交给后端引导到项目模式）。 */
const QUICK_EXT = [...QUICK_FORMATS, "pdf"];
const now = () => Math.floor(Date.now() / 1000);

export function phaseLabel(p: Pick<TaskProgress, "phase" | "current" | "total">, paths: string[] = []): string {
  const n = `（${Math.min(p.current + 1, Math.max(p.total, 1))}/${Math.max(p.total, 1)}）`;
  const ext = fileExt(paths[Math.min(p.current, paths.length - 1)] ?? "");
  switch (p.phase) {
    case "PreparingEngine":
      return "正在准备本地识别引擎（首次需数秒）…";
    case "Reading":
      // 演示文稿与表格给出更具体的读取说明。
      if (ext === "pptx") return `正在读取幻灯片与备注${n}…`;
      if (ext === "csv") return `正在读取表格并识别金额列${n}…`;
      return `正在读取文件${n}…`;
    case "DetectingEntities":
    case "DetectingAmounts":
      return `正在识别公司、人员与敏感标识${n}…`;
    case "CheckingRisks":
      return `正在检查批注、修订与隐藏内容${n}…`;
    case "MatchingBatch":
      return "正在匹配历史外发批次…";
    case "Restoring":
      return "正在还原并核对代号…";
    case "SavingVault":
      return "正在加密保存临时对照表…";
    case "ScanningResidue":
      return "正在复查导出文件是否残留原文…";
    case "WritingOutput":
      return "正在写出脱敏文件…";
    case "ScanningFolder":
      return `正在扫描文件夹结构（已发现 ${p.current} 份）…`;
    case "PackingProject":
      return "正在加密生成交接包…";
    case "UnpackingProject":
      return "正在解密并核对交接包…";
    case "GeneratingReport":
      return "正在生成并复查合规核对单…";
  }
}

export function QuickMode({ active }: { active: boolean }) {
  const { settings, setMode, setHandoff, quickRevision, bumpQuick } = useApp();
  const toast = useToast();
  const [view, setView] = useState<View>({ k: "home" });
  const [error, setError] = useState<CommandError | null>(null);
  const [pick, setPick] = useState<{ candidates: QuickBatchMatchCandidateDto[]; source: QuickInputSource } | null>(null);
  const [paste, setPaste] = useState<{ batch?: QuickBatchListItemDto; initial: string } | null>(null);
  const [importing, setImporting] = useState<QuickInputSource | true | null>(null);
  const [folderScan, setFolderScan] = useState<{ scan: ScanFolderResponse; paths: string[] } | null>(null);
  const [recent, setRecent] = useState<QuickBatchListItemDto[]>([]);
  const [recentLoading, setRecentLoading] = useState(true);
  const [recentError, setRecentError] = useState<CommandError | null>(null);
  const [tasks] = useState(() => new TaskSlot());

  const refresh = useCallback(async () => {
    setRecentLoading(true);
    try {
      setRecent((await api.quickList()).batches);
      setRecentError(null);
    } catch (e) {
      setRecentError(toCommandError(e));
    } finally {
      setRecentLoading(false);
    }
  }, []);
  useEffect(() => {
    void refresh();
  }, [refresh, quickRevision]);

  const home = useCallback(() => {
    setView({ k: "home" });
    void refresh();
  }, [refresh]);

  const busy = (taskId: string, label: string, paths?: string[], cancel?: string) => setView({ k: "busy", taskId, label, paths, cancel });
  const onProgress = (p: TaskProgress) => setView((v) => (v.k === "busy" && v.taskId === p.taskId ? { ...v, label: phaseLabel(p, v.paths), current: p.phase === "ScanningFolder" ? undefined : p.current, total: p.phase === "ScanningFolder" ? undefined : p.total } : v));

  /** 引擎冷启动中时排队等待，准备好后自动开始。 */
  const withEngine = async <R,>(taskId: string, run: () => Promise<R>): Promise<R> => {
    for (;;) {
      try {
        return await run();
      } catch (e) {
        const err = toCommandError(e);
        if (err.code !== "ERR_NER_ENGINE_LOADING" || tasks.cancelled(taskId)) throw err;
        setView((v) => (v.k === "busy" && v.taskId === taskId ? { ...v, label: "正在准备本地识别引擎，准备完成后自动开始识别…" } : v));
        await new Promise((r) => setTimeout(r, 600));
        if (tasks.cancelled(taskId)) throw err;
      }
    }
  };

  const previewRestore = useCallback(
    async (source: QuickInputSource, batchId: string) => {
      const taskId = newTaskId("quick-restore");
      tasks.begin(taskId);
      busy(taskId, "正在还原并核对代号…");
      try {
        const preview = await api.quickPreviewRestore({ source, batchId, taskId }, onProgress);
        if (tasks.cancelled(taskId)) return;
        setView({ k: "restore", preview, source, folder: source.kind === "Files" && source.folderRoot ? { root: source.folderRoot, name: baseName(source.folderRoot) } : undefined });
      } catch (e) {
        if (tasks.cancelled(taskId)) return;
        fail(toCommandError(e));
      }
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [],
  );

  const fail = (err: CommandError) => {
    if (err.code === "ERR_CANCELLED") toast("ok", "已取消本次识别，未改动任何文件。");
    else setError(err);
    setView({ k: "home" });
  };

  const inspect = useCallback(
    async (source: QuickInputSource, forceFlow?: "Mask" | "Restore", folder?: FolderCtx) => {
      setError(null);
      const taskId = newTaskId("quick-inspect");
      tasks.begin(taskId);
      busy(taskId, source.kind === "Files" ? phaseLabel({ phase: "Reading", current: 0, total: source.paths.length }, source.paths) : "正在识别公司、人员与敏感标识…", source.kind === "Files" ? source.paths : undefined);
      try {
        const r = await withEngine(taskId, () => api.quickInspect({ source, taskId, forceFlow }, onProgress));
        if (tasks.cancelled(taskId)) return;
        if (r.mask?.skippedDuplicates.length) toast("warn", `${r.mask.skippedDuplicates.join("、")} 内容重复，已自动跳过。`);
        if (r.detectedFlow === "UnsupportedOnly") setView({ k: "pdfOnly", items: r.mask?.pdfRedirects ?? [] });
        else if (r.detectedFlow === "Mixed" && r.mixed) setView({ k: "mixed", ...r.mixed, folder });
        else if (r.detectedFlow === "Restore" && r.restore) {
          const m = r.restore;
          if (m.resolution === "UniqueHighConfidence" && m.restorePreview) setView({ k: "restore", preview: m.restorePreview, source, folder });
          else if (m.resolution === "AmbiguousNeedPick" && m.candidates.length) {
            setView({ k: "home" });
            setPick({ candidates: m.candidates, source });
          } else setView({ k: "noMatch", source });
          if (r.mask?.pdfRedirects.length) toast("warn", "同批的 PDF 文件已跳过：极速模式暂不支持 PDF，请到项目模式处理。");
        } else if (r.mask) setView({ k: "mask", data: r.mask, source, folder });
        else setView({ k: "home" });
      } catch (e) {
        if (tasks.cancelled(taskId)) return;
        fail(toCommandError(e));
      }
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [toast],
  );

  /** 文件夹（或文件夹与文件混合）先只读扫描目录结构，确认筛选后再识别内容。 */
  const scanPaths = useCallback(async (paths: string[]) => {
    setError(null);
    const taskId = newTaskId("quick-folder");
    tasks.begin(taskId);
    busy(taskId, "正在扫描文件夹结构（已发现 0 份）…", undefined, "取消扫描");
    try {
      const scan = await scanFolder(paths, "Quick", taskId, onProgress);
      if (tasks.cancelled(taskId)) return;
      setView({ k: "home" });
      setFolderScan({ scan, paths });
    } catch (e) {
      if (tasks.cancelled(taskId)) return;
      fail(toCommandError(e));
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const takeFiles = useCallback(
    (paths: string[]) => {
      if (mayBeFolder(paths)) {
        void scanPaths(paths);
        return;
      }
      const odd = paths.filter((p) => !QUICK_EXT.includes(fileExt(p)));
      if (odd.length === paths.length) {
        setError(unsupportedError(odd));
        return;
      }
      if (odd.length) toast("warn", `${odd.map(baseName).join("、")} 格式不支持，已跳过。`);
      void inspect({ kind: "Files", paths: paths.filter((p) => !odd.includes(p)) });
    },
    [inspect, toast, scanPaths],
  );
  const pickFolder = useCallback(async () => {
    const dir = await api.pickFolder().catch(() => null);
    if (dir) void scanPaths([dir]);
  }, [scanPaths]);

  const pickFiles = useCallback(async () => {
    const paths = await api.pickFiles("QuickMask").catch(() => [] as string[]);
    if (paths.length) takeFiles(paths);
  }, [takeFiles]);

  const pasteText = useCallback(async (batch?: QuickBatchListItemDto) => {
    const r = await api.readClipboard().catch(() => ({ text: "", isEmpty: true }));
    if (!batch && !r.isEmpty && r.text.trim()) void inspect({ kind: "Text", text: r.text });
    else setPaste({ batch, initial: r.isEmpty ? "" : r.text });
  }, [inspect]);

  const idle = active && (view.k === "home" || view.k === "pdfOnly" || view.k === "noMatch" || view.k === "maskDone" || view.k === "restoreDone" || view.k === "mixed");
  useDropTarget(idle && !pick && !paste && !folderScan ? takeFiles : null);
  useEntryShortcuts(idle && !pick && !paste && !folderScan, () => void pickFiles(), () => void pasteText(), () => void pickFolder());

  const restoreFromRecent = async (b: QuickBatchListItemDto) => {
    if (b.inputKind === "Text") {
      setPaste({ batch: b, initial: "" });
      return;
    }
    const paths = await api.pickFiles("Restore").catch(() => [] as string[]);
    if (paths.length) void previewRestore({ kind: "Files", paths }, b.batchId);
  };

  const sourcePaths = (s: QuickInputSource) => (s.kind === "Files" ? s.paths : []);

  let body: React.ReactNode;
  switch (view.k) {
    case "mask":
      body = (
        <QuickMaskView
          key={view.data.quickSessionId}
          data={view.data}
          text={view.source.kind === "Text"}
          folder={view.folder}
          onBack={home}
          onReinspect={(paths) => (paths.length ? void inspect({ kind: "Files", paths, folderRoot: view.folder?.root }, undefined, view.folder) : home())}
          onRescan={() => void inspect(view.source, undefined, view.folder)}
          onToProject={(paths) => {
            setHandoff(paths);
            setMode("project");
          }}
          onDone={(result, copy) => {
            bumpQuick();
            setView({ k: "maskDone", result, copy });
          }}
        />
      );
      break;
    case "maskDone":
      body = <MaskDone result={view.result} copy={view.copy} onNext={home} />;
      break;
    case "restore":
      body = (
        <QuickRestoreView
          key={view.preview.quickRestoreSessionId}
          preview={view.preview}
          source={view.source}
          folder={view.folder}
          onBack={home}
          onChangeBatch={async () => {
            try {
              const m = await api.quickMatch(view.source);
              if (m.candidates.length) setPick({ candidates: m.candidates, source: view.source });
              else toast("warn", "没有其他可选的外发记录。");
            } catch (e) {
              toast("block", toCommandError(e).message);
            }
          }}
          onSaved={(saved, copy) => setView({ k: "restoreDone", saved, preview: view.preview, copy })}
        />
      );
      break;
    case "restoreDone":
      body = <RestoreDone saved={view.saved} preview={view.preview} copy={view.copy} onNext={home} />;
      break;
    default:
      body = (
        <div className="flex h-full min-h-0 flex-col gap-3 p-3" data-gate="main">
          {error && (
            <ErrorNotice
              error={error}
              actions={
                <>
                  <Button size="sm" onClick={() => void pickFiles()}>
                    选择文件
                  </Button>
                  <Button size="sm" variant="ghost" onClick={() => setError(null)}>
                    知道了
                  </Button>
                </>
              }
            />
          )}
          {view.k === "busy" ? (
            <section className="flex min-h-[150px] flex-[0_1_42%] flex-col justify-center rounded-xl border border-ink-200 bg-white px-6" aria-label="识别进度">
              <Progress
                label={view.label}
                current={view.total ? view.current : undefined}
                total={view.total}
                cancelLabel={view.cancel ?? "取消识别"}
                onCancel={() => {
                  tasks.cancel(view.taskId);
                  void api.cancelTask(view.taskId).catch(() => {});
                  toast("ok", view.cancel ? "已取消扫描，未读取任何文件内容。" : "已取消本次识别，未改动任何文件。");
                  setView({ k: "home" });
                }}
              />
            </section>
          ) : view.k === "pdfOnly" ? (
            <InlineCard
              tone="warn"
              title="极速模式不支持 PDF"
              body={`请到项目模式处理：${view.items.map((i) => i.fileName).join("、")}`}
              actions={
                <>
                  <Button
                    variant="primary"
                    onClick={() => {
                      setHandoff(view.items.map((i) => i.path));
                      setMode("project");
                      setView({ k: "home" });
                    }}
                  >
                    去项目模式
                  </Button>
                  <Button onClick={home}>返回</Button>
                </>
              }
            />
          ) : view.k === "mixed" ? (
            <InlineCard
              tone="warn"
              title="同时有原件和回传件"
              body={`回传件 ${view.restorePaths.length} 份、原件 ${view.maskPaths.length} 份，请选这次做哪件事`}
              actions={
                <>
                  <Button variant="primary" onClick={() => void inspect({ kind: "Files", paths: view.restorePaths, folderRoot: view.folder?.root }, "Restore", view.folder)}>
                    还原回传件
                  </Button>
                  <Button onClick={() => void inspect({ kind: "Files", paths: view.maskPaths, folderRoot: view.folder?.root }, "Mask", view.folder)}>脱敏原件</Button>
                  <Button variant="ghost" onClick={home}>
                    重新选择
                  </Button>
                </>
              }
            />
          ) : view.k === "noMatch" ? (
            <InlineCard
              tone="warn"
              title="没找到对应的外发记录"
              body="可能属于加密项目、已过期销毁，或在别的电脑导出"
              actions={
                <>
                  <Button
                    variant="primary"
                    onClick={() => {
                      setHandoff(sourcePaths(view.source));
                      setMode("project");
                      setView({ k: "home" });
                    }}
                  >
                    去项目还原
                  </Button>
                  <Button icon="key" onClick={() => setImporting(view.source)}>
                    导入钥匙
                  </Button>
                  <Button variant="ghost" onClick={home}>
                    返回
                  </Button>
                </>
              }
            />
          ) : (
            <DropSurface
              className="min-h-[170px] flex-[0_1_42%]"
              title="拖入文件或粘贴文字"
              hint={`自动判断脱敏或还原 · ${settings.memoryOnlyMode ? "关闭即销毁" : "本机加密暂存"}`}
              detail="支持文件夹、.docx、.xlsx、.pptx、.csv、.txt、.md 和粘贴文字；PDF 请用项目模式"
              onPick={() => void pickFiles()}
              onPickFolder={() => void pickFolder()}
              onPaste={() => void pasteText()}
              extra={
                <Button variant="quiet" size="sm" onClick={() => setImporting(true)} title="导入别处导出的 .vdkey 还原钥匙">
                  导入钥匙
                </Button>
              }
            />
          )}
          <RecentList items={recent} loading={recentLoading} error={recentError} onRestore={(b) => void restoreFromRecent(b)} onChanged={refresh} />
        </div>
      );
  }

  return (
    <>
      {body}
      {folderScan && (
        <FolderDialog
          scan={folderScan.scan}
          quick
          onClose={() => setFolderScan(null)}
          onRepick={() => {
            setFolderScan(null);
            void pickFolder();
          }}
          onToProject={() => {
            const paths = folderScan.paths;
            setFolderScan(null);
            setHandoff(paths);
            setMode("project");
          }}
          onStart={(paths) => {
            const { scan } = folderScan;
            setFolderScan(null);
            const folder = scan.folderRoot ? { root: scan.folderRoot, name: scan.displayRootName } : undefined;
            void inspect({ kind: "Files", paths, folderRoot: folder?.root }, undefined, folder);
          }}
        />
      )}
      {pick && (
        <PickBatchDialog
          candidates={pick.candidates}
          onClose={() => setPick(null)}
          onPick={(id) => {
            const src = pick.source;
            setPick(null);
            void previewRestore(src, id);
          }}
        />
      )}
      {paste && (
        <PasteDialog
          initial={paste.initial}
          title={paste.batch ? `粘贴要还原的文字（批次 #${paste.batch.shortCode}）` : "粘贴文字"}
          onClose={() => setPaste(null)}
          onSubmit={(text) => {
            const b = paste.batch;
            setPaste(null);
            if (b) void previewRestore({ kind: "Text", text }, b.batchId);
            else void inspect({ kind: "Text", text });
          }}
        />
      )}
      {importing && (
        <KeyImportDialog
          onClose={() => setImporting(null)}
          onDone={(b) => {
            const src = importing;
            setImporting(null);
            toast("ok", `已导入还原钥匙 #${b.shortCode}，仅本次运行有效，关闭软件后自动清除。`);
            bumpQuick();
            if (src !== true) void previewRestore(src, b.batchId);
          }}
        />
      )}
    </>
  );
}

function InlineCard({ tone, title, body, actions }: { tone: "warn" | "info"; title: string; body: string; actions: React.ReactNode }) {
  return (
    <section className={`flex min-h-[150px] flex-[0_1_42%] flex-col justify-center rounded-xl border px-6 py-4 ${tone === "warn" ? "border-amber-300 bg-amber-50/70" : "border-ink-200 bg-white"}`} role="status">
      <p className="flex items-center gap-2 font-serif text-[17px] font-bold tracking-[0.04em] text-ink-900">
        <Icon name="alert" className="h-5 w-5 text-amber-600" />
        {title}
      </p>
      <p className="mt-1.5 max-w-3xl text-[13px] leading-relaxed text-ink-700">{body}</p>
      <div className="mt-3 flex flex-wrap gap-2">{actions}</div>
    </section>
  );
}

// ---------- 同屏脱敏摘要 ----------

function QuickMaskView({
  data,
  text,
  folder,
  onBack,
  onReinspect,
  onRescan,
  onToProject,
  onDone,
}: {
  data: QuickMaskInspectPayload;
  text: boolean;
  folder?: FolderCtx;
  onBack: () => void;
  onReinspect: (paths: string[]) => void;
  /** 全局规则变更或会话失效后按原输入重新识别。 */
  onRescan: () => void;
  onToProject: (paths: string[]) => void;
  onDone: (r: QuickExportMaskedResponse, copy: CopyResult | null) => void;
}) {
  const { settings, setSettings, ensureScale } = useApp();
  const toast = useToast();
  const plan = useMaskPlan(data.quickSessionId, data.plan);
  /** 未确认短简称里选了「不替换」的词。 */
  const [kept, setKept] = useState<Set<string>>(new Set());
  const [adding, setAdding] = useState(false);
  const [editing, setEditing] = useState<SummaryRow | null>(null);
  const [merging, setMerging] = useState<SummaryRow | null>(null);
  // 三类数值开关与文件策略（比率、其他定量数据初值取设置偏好；表格列默认全选）。极速开放随机等比缩放，首次确认后记住。
  // 极速检查把每份文件都推荐为遮罩，不能据此判合同类；确认过一次即记住。
  const num = useNumeric(data.files, settings, () => ensureScale(false, true));
  const { policies, setPolicy, modes } = num;
  const { amount: amountMode, ratio: ratioMode, quantity: quantityMode } = modes;
  const [reveal, setReveal] = useState<{ key: string; n: number } | null>(null);
  const [outputDir, setOutputDir] = useState<string | null>(!folder && settings.defaultOutputMode === "CustomDir" ? settings.customOutputDir : null);
  const [preserve, setPreserve] = useState(true);
  const ctx = useTermContext("quick", data.quickSessionId);
  const { openKey } = ctx;
  const [filesOpen, setFilesOpen] = useState(!!folder || data.files.length + data.pdfRedirects.length > 1);
  const [pdfs, setPdfs] = useState(data.pdfRedirects);
  const [exporting, setExporting] = useState(false);
  const [error, setError] = useState<CommandError | null>(null);
  const [allowed, setAllowed] = useState<string[]>([]);
  const [copyNotice, setCopyNotice] = useState(true);
  const [full, setFull] = useState(false);
  const [fullVersion, setFullVersion] = useState(0);
  const [riskSignal, setRiskSignal] = useState(0);

  const base = useMemo(() => summaryRows(plan.plan, data.candidates, data.lowConfidenceCandidates, kept), [plan.plan, data.candidates, data.lowConfidenceCandidates, kept]);
  const rows = base.rows.map(ctx.counted);
  const lowRows = base.lowRows.map(ctx.counted);
  const allRows = [...rows, ...lowRows];
  const isOn = (r: SummaryRow) => plan.optimistic[r.original] ?? r.selected;

  // 计划每变一版：后端已清空旧放行授权，全文高亮也要刷新。
  const version = plan.plan.planVersion;
  useEffect(() => {
    setAllowed([]);
    setFullVersion((v) => v + 1);
  }, [version]);

  const editFailed = (e: unknown) => {
    const err = toCommandError(e);
    if (errorAction(err) === "rescan") setError(err);
    else toast("block", `${err.title}：${err.message}`);
  };
  const toggle = (r: SummaryRow, on: boolean) => {
    if (r.checkable === false) return;
    // 「不替换」只在计划确实记下后才算已处理；失败时退回待确认。
    const mark = (decided: boolean) => setKept((k) => (decided ? new Set(k).add(r.original) : new Set([...k].filter((x) => x !== r.original))));
    if (r.unconfirmed) mark(!on);
    plan.update({ action: "toggle", original: r.original, selected: on }).catch((e) => {
      if (r.unconfirmed) mark(false);
      editFailed(e);
    });
  };
  const toggleRegions = (on: boolean) => void plan.update({ action: "toggle_regions", selected: on }).catch(editFailed);

  const open = ctx.open;
  /** 改词：全称原号改名、简称跟随并刷新代号；其余写法补录新词并取消原词。 */
  const saveTerm = async (from: SummaryRow | null, kind: EntityKind, original: string) => {
    try {
      const next = from ? await editTerm(plan.update, from, kind, original) : null;
      if (!from && (await addTerm(plan.update, allRows, original, kind))) toast("ok", `“${original}”已在摘要中，已勾选替换。`);
      setEditing(null);
      setAdding(false);
      // 改词命中本批已有全称：后端已停用误抓词并合并，抽屉与焦点切到目标词条。
      const merged = next && mergedTarget(next);
      if (merged) {
        toast("ok", mergedNotice(merged.original));
        setReveal({ key: merged.key, n: Date.now() });
        void ctx.check(merged.original, merged.key);
        return;
      }
      // 改词成功（全称或其他写法）：抽屉跟到新词，摘要定位并高亮新行，轻提示改成了什么。
      const key = next && termKey(next, original);
      if (key) {
        toast("ok", renamedNotice(original));
        setReveal({ key, n: Date.now() });
        void ctx.check(original, key);
        return;
      }
      if (from && openKey === from.key) ctx.close();
      void ctx.check(original);
    } catch (e) {
      editFailed(e);
    }
  };
  const openRow = allRows.find((r) => r.key === openKey) ?? null;

  const toggleFull = useCallback(() => {
    ctx.close();
    setFull((v) => !v);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const root = useRef<HTMLDivElement>(null);
  useEffect(() => {
    // 另一模式隐藏着的摘要不响应快捷键。
    const onToggle = () => root.current?.offsetParent && toggleFull();
    window.addEventListener(FULLTEXT_EVENT, onToggle);
    return () => window.removeEventListener(FULLTEXT_EVENT, onToggle);
  }, [toggleFull]);
  const loadDoc = useCallback((r: ScanDocumentRequest) => api.quickScanDocument(data.quickSessionId, r), [data.quickSessionId]);
  /** 全文划词补录：已在摘要中直接勾选，新词登记进本批计划。 */
  const addFromText = async (word: string, kind: EntityKind) => {
    try {
      await addTerm(plan.update, allRows, word, kind);
    } catch (e) {
      const err = toCommandError(e);
      throw { ...err, message: `${err.title}：${err.message}` };
    }
    const n = await ctx.check(word);
    toast("ok", `已补录“${word}”（${KIND_LABEL[kind]}），文中 ${n ?? "若干"} 处。`);
  };

  const always = async (r: SummaryRow, action: "Allow" | "Block") => {
    try {
      const res = await api.quickRule(r.original, action);
      toast("ok", res.persisted ? "已写入全局词表，正在按新词表重新识别。" : "内存模式下仅本次运行有效，正在重新识别。");
      onRescan();
    } catch (e) {
      const err = toCommandError(e);
      toast("block", err.message);
    }
  };

  const usable = exportable(data.files, policies);
  // 粘贴文字没有文件风险，只看词条。
  const risk = text ? { tone: "ok" as const, text: "", blockCount: 0, warnCount: 0, infoCount: 0 } : riskSummary(data.files, policies);
  const tables = text ? [] : columnTables(usable);
  const numeric = numericPlan(usable, tables, policies, modes, text || usable.length ? (data.numericSummary ?? data.summary) : undefined);
  const total = summaryTotal(allRows, isOn, numeric);
  const reviewCount = rows.filter((r) => r.fromReview).length;
  /** 本批命中的两字以内短简称必须先明确「确认替换」或「不替换」：由摘要顶部待办条处理，底栏只管文件风险。 */
  const pending = rows.filter((r) => r.unconfirmed && !r.decided).length;
  const none = !text && !usable.length;
  // 粘贴文字没有文件风险：短简称未处理时不亮绿勾，免得与禁用的主按钮相矛盾。
  const tone = none ? "block" : text && pending ? "info" : risk.tone;
  const riskText = none ? risk.text : text ? `${total.line}，确认后复制` : risk.text;

  const run = async (allow = allowed) => {
    setExporting(true);
    setError(null);
    try {
      const planVersion = await plan.settle();
      const r = await api.quickExport({
        quickSessionId: data.quickSessionId,
        planVersion,
        taskId: newTaskId("quick-export"),
        excludedOriginals: [],
        includedPublicOriginals: [],
        amountMode,
        ratioMode,
        quantityMode,
        // 只有过了风险确认才可能选到缩放；每次导出都须显式确认。
        scaleRiskConfirmed: amountMode === "Scale",
        filePolicies: data.files.filter((f) => !f.blockingError).map((f) => policies[f.fileId] ?? { fileId: f.fileId }),
        outputDir: outputDir ?? undefined,
        fallbackToDocumentsOnReadonly: true,
        autoSuffixOnExists: true,
        ...(folder ? { preserveDirectoryStructure: preserve } : {}),
        confirmedPublicResidueAllow: allow,
      });
      onDone(r, text ? await copyResult(r.maskedText, copyNotice) : null);
    } catch (e) {
      const err = toCommandError(e);
      const back = reviewPlan(err);
      if (back) {
        plan.replace(back);
        toast("warn", "复查发现新的疑似词，已退回摘要并默认替换。");
      } else setError(err);
    } finally {
      setExporting(false);
    }
  };
  const hits = residueHits(error);

  const noHits = !rows.length && !lowRows.length;
  const fileList = filesOpen && !text && (
    <FileColumn files={data.files} policies={policies} total={data.files.length + pdfs.length} onRemove={(f) => onReinspect([...data.files.filter((x) => x !== f).map((x) => x.path), ...pdfs.map((p) => p.path)])}>
      {pdfs.map((p) => (
        <li key={p.fileId} className="flex h-9 items-center gap-2 px-3 text-[13px] text-ink-500" title="极速模式暂不支持 PDF，已自动排除">
          <Icon name="alert" className="h-4 w-4 shrink-0 text-amber-500" />
          <span className="min-w-0 flex-1 truncate">{p.fileName}</span>
        </li>
      ))}
    </FileColumn>
  );

  return (
    <div ref={root} className="flex h-full min-h-0 flex-col">
      <div className="relative flex min-h-0 flex-1">
        {fileList}
        <div className="flex min-h-0 min-w-0 flex-1 flex-col" data-gate="main">
          {full ? (
            <FullTextView load={loadDoc} version={fullVersion} busy={exporting || plan.busy} onBack={toggleFull} onHome={onBack} onAdd={addFromText} />
          ) : (
            <BatchSummary
              rows={rows}
              lowRows={lowRows}
              isOn={isOn}
              onToggle={toggle}
              onRegions={toggleRegions}
              onOpen={open}
              onEdit={setEditing}
              onDecide={toggle}
              activeKey={openKey}
              total={total}
              onBack={onBack}
              busy={exporting}
              reveal={reveal}
              headerRight={
                <>
                  <FullTextButton onClick={toggleFull} />
                  {!text && (folder || data.files.length + pdfs.length > 1) && (
                    <button type="button" aria-pressed={filesOpen} onClick={() => setFilesOpen((v) => !v)} className={`h-7 shrink-0 whitespace-nowrap rounded-md px-2 text-[13px] ${filesOpen ? "bg-ink-200 text-ink-900" : "text-ink-600 hover:bg-ink-100"}`}>
                      {folder && `「${folder.name}」`}文件 {data.files.length + pdfs.length}
                    </button>
                  )}
                </>
              }
              banner={
                <>
                  {reviewCount > 0 && <ReviewBanner count={reviewCount} busy={plan.busy || exporting} onKeepAll={() => void keepReview(plan.update, rows).catch(editFailed)} />}
                  {pdfs.map((p) => (
                    <div key={p.fileId} className="flex h-8 shrink-0 items-center gap-2 border-b border-amber-200 bg-amber-50/70 px-3 text-[12px] text-amber-900">
                      <span className="min-w-0 flex-1 truncate" title={`${p.fileName}：极速模式不支持 PDF，已跳过`}>
                        {p.fileName}：已跳过，PDF 需项目模式
                      </span>
                      <button type="button" className="flex h-6 shrink-0 items-center rounded-sm px-1 font-medium underline-offset-2 hover:underline" onClick={() => onToProject([p.path])}>
                        去项目模式
                      </button>
                      <button type="button" className="flex h-6 shrink-0 items-center rounded-sm px-1 underline-offset-2 hover:underline" onClick={() => setPdfs((x) => x.filter((y) => y !== p))}>
                        移出
                      </button>
                    </div>
                  ))}
                </>
              }
              menu={(r) => [
                ...(r.entityId && r.form === "Full" ? [{ label: "合并到…", onSelect: () => setMerging(r) }] : []),
                { label: "总是放行", onSelect: () => void always(r, "Allow") },
                { label: "总是替换", onSelect: () => void always(r, "Block") },
              ]}
              empty={
                noHits ? (
                  <div className="flex flex-col items-center px-6 py-10 text-center">
                    <Icon name="search" className="h-6 w-6 text-ink-400" />
                    <p className="mt-2 font-serif text-[16px] font-bold tracking-[0.04em] text-ink-900">未发现需要替换的词</p>
                    <p className="mt-1 text-[13px] text-ink-600">有遗漏可全文划词补录</p>
                    <div className="mt-3 flex gap-2">
                      <Button icon="search" onClick={toggleFull}>
                        全文补漏
                      </Button>
                      <Button icon="plus" onClick={() => setAdding(true)}>
                        补充词条
                      </Button>
                      <Button variant="ghost" onClick={onBack}>
                        返回
                      </Button>
                    </div>
                  </div>
                ) : undefined
              }
              footer={
                !noHits && (
                  <div className="flex h-10 items-center px-3">
                    <Button size="sm" variant="ghost" icon="plus" onClick={() => setAdding(true)}>
                      补充词条
                    </Button>
                  </div>
                )
              }
            />
          )}
        </div>
        {openRow && !full && (
          <ContextDrawer
            key={openRow.key}
            onEdit={openRow.checkable === false ? undefined : (word) => (word ? void saveTerm(openRow, openRow.kind, word) : setEditing(openRow))}
            title={openRow.original}
            tag={openRow.tag}
            checked={isOn(openRow)}
            onToggle={openRow.checkable === false ? undefined : (on) => toggle(openRow, on)}
            {...ctx.drawer}
            onMore={() => void ctx.more(openRow.original)}
            flashHint={ctx.hint}
            busy={plan.busy || exporting}
            onClose={ctx.close}
            onAlways={(a) => void always(openRow, a)}
          />
        )}
      </div>
      {error && !hits && (
        <ErrorBar
          error={error}
          on={{
            dismiss: () => setError(null),
            retry: () => void run(),
            rescan: onRescan,
            home: onBack,
            risks: () => {
              setError(null);
              setRiskSignal((n) => n + 1);
            },
            review: () => setError(null),
            pickDir: async () => {
              const d = await api.pickFolder().catch(() => null);
              if (d) {
                setOutputDir(d);
                setError(null);
              }
            },
            memoryMode: async () => {
              try {
                const r = await api.updateSettings({ memoryOnlyMode: true });
                setSettings(r.settings);
                setError(null);
                toast("ok", "已开启公用电脑内存模式，关闭前请导出还原钥匙。");
              } catch (e) {
                toast("block", toCommandError(e).message);
              }
            },
          }}
        />
      )}
      <ActionBar
        autoOpen={risk.blockCount > 0 && usable.length > 0}
        openSignal={riskSignal}
        tone={tone}
        risk={riskText}
        panel={!text && (folder || data.files.some((f) => f.risks.length)) ? <>{folder && <PreserveToggle preserve={preserve} setPreserve={setPreserve} outputDir={outputDir} setOutputDir={setOutputDir} />}<RiskPanel files={data.files} policies={policies} setPolicy={setPolicy} onRemove={(f) => onReinspect(data.files.filter((x) => x !== f).map((x) => x.path))} /></> : undefined}
        columns={tables.length ? <NumericColumns tables={tables} policies={policies} setPolicy={setPolicy} modes={modes} /> : undefined}
        controls={<NumericControls plan={numeric} modes={modes} onMode={num.onMode} onRestore={num.restore(tables)} disabled={exporting} />}
        output={
          <>
            {!text && (
              <OutputSelect folder={folder} suffix="脱敏" outputDir={outputDir} setOutputDir={(d) => {
                setOutputDir(d);
                if (d === null) setPreserve(true);
              }} />
            )}
            {text && (
              <span title="复制时附带「请保留方括号代号」提醒">
                <Checkbox checked={copyNotice} onChange={setCopyNotice}>
                  <span className="whitespace-nowrap text-[13px]">附代号提醒</span>
                </Checkbox>
              </span>
            )}
          </>
        }
        primary={{
          label: exporting ? "正在导出…" : text ? "脱敏并复制" : "一键导出",
          onClick: () => void run(),
          busy: exporting,
          disabled: tone === "block" || pending > 0 || plan.busy,
          hint: pending ? "请先处理顶部待确认短简称" : undefined,
        }}
      />
      {(adding || editing) && (
        <ManualTermDialog
          editing={editing}
          busy={plan.busy}
          onClose={() => {
            setAdding(false);
            setEditing(null);
          }}
          onAdd={(kind, original) => void saveTerm(editing, kind, original)}
          onDrag={
            editing
              ? () => {
                  setEditing(null);
                  ctx.drag(editing);
                }
              : undefined
          }
        />
      )}
      {merging?.entityId && (
        <PlanMergeDialog
          plan={plan.plan}
          sourceId={merging.entityId}
          busy={plan.busy}
          onClose={() => setMerging(null)}
          onMerge={(targetEntityId, targetForm) =>
            void plan
              .update({ action: "merge_entities", sourceEntityId: merging.entityId!, targetEntityId, targetForm })
              .then(() => setMerging(null), editFailed)
          }
        />
      )}
      {hits && (
        <ResidueDialog
          hits={hits}
          groups={residueIndex(error)}
          onClose={() => setError(null)}
          onExclude={
            text
              ? undefined
              : (fileId) => {
                  setPolicy(fileId, { olePolicy: "ExcludeFile", embeddedWorkbookPolicy: undefined });
                  setError(null);
                }
          }
          onRelease={(tags) => {
            const next = [...new Set([...allowed, ...tags])];
            setAllowed(next);
            setError(null);
            void run(next);
          }}
        />
      )}
    </div>
  );
}

// ---------- 导出完成 ----------

function MaskDone({ result, copy, onNext }: { result: QuickExportMaskedResponse; copy: CopyResult | null; onNext: () => void }) {
  const text = copy !== null;
  const [copied, setCopied] = useState(copy?.copied);
  const toast = useToast();
  const [converting, setConverting] = useState(false);
  const [merging, setMerging] = useState(false);
  const [keyOpen, setKeyOpen] = useState(false);
  const [audit, setAudit] = useState(false);
  const [withNotice, setWithNotice] = useState(copy?.notice ?? true);
  const outDir = result.outputRootDir ?? (result.exportedFiles[0] ? dirName(result.exportedFiles[0].outputPath) : null);
  const { bumpQuick } = useApp();
  const n = result.exportedFiles.length;
  const keyNeeded = result.memoryOnly && !result.batch.exportedKeyFile;
  return (
    <div className="flex h-full min-h-0 flex-col gap-3 p-3">
      <section className="flex min-h-0 flex-1 flex-col border-y-[1.5px] border-ink-900 bg-white" aria-live="polite" data-gate="main">
        <div className="shrink-0 border-b border-ink-900 px-4 pb-3 pt-4">
          <p className="flex items-center gap-3 font-serif text-[19px] font-bold tracking-[0.04em] text-ink-900">
            <Stamp>已核对</Stamp>
            {text ? (copied ? "已脱敏并复制" : "已脱敏，复制失败，请勿粘贴原文") : `已导出 ${n} 份`}
            <span className="rounded-sm border border-ink-300 px-1.5 font-mono text-[12px] font-normal tracking-normal text-ink-600">#{result.batch.shortCode}</span>
          </p>
          <p className={`mt-2.5 text-[13px] ${keyNeeded ? "flex w-fit items-center gap-1.5 rounded-sm border border-amber-300 bg-amber-50 px-2 py-1 font-medium text-amber-900" : "text-ink-600"}`} title={result.memoryOnly ? "内存模式：关闭软件后对照表立即销毁" : `对照表已加密暂存 ${RETENTION_LABEL[result.retention]}`}>
            {keyNeeded && <Icon name="alert" className="h-4 w-4 shrink-0 text-amber-700" />}
            {keyNeeded ? "关闭即销毁，需还原请先导出钥匙" : `登记词已复查 · 改完${text ? "粘贴" : "拖"}回即可还原`}
          </p>
          {result.outputRootDir && (
            <p className="mt-1 truncate text-[13px] text-ink-600" title={result.outputRootDir}>
              已按原文件夹层级输出到：<span className="font-mono text-[12px] text-ink-800" data-selectable="true">{result.outputRootDir}</span>
            </p>
          )}
          {result.usedFallbackOutputDir && <p className="mt-1.5 rounded-md bg-amber-50 px-2 py-1 text-[13px] text-amber-900">原文件夹不可写，已存到「文档/素稿输出」</p>}
        </div>
        {!text && (
          <ul className="min-h-0 flex-1 overflow-y-auto" aria-label="导出结果">
            {result.exportedFiles.map((f) => (
              <li key={f.outputPath} className="flex min-h-9 items-center gap-2 border-b border-ink-100 px-4 py-1.5 text-[13px]">
                <Icon name="file" className="h-4 w-4 shrink-0 text-ink-500" />
                <OutputName file={f} />
                <FormatNote file={f} />
                <span className="shrink-0 text-ink-500" title={f.excelRecalcNotice ? "已清空公式旧结果，打开 Excel 或 WPS 后自动重算" : undefined}>
                  替换 {f.replacementCount} 处{f.excelRecalcNotice ? " · 公式待重算" : ""}
                </span>
              </li>
            ))}
          </ul>
        )}
        {text && <div className="min-h-0 flex-1 overflow-y-auto whitespace-pre-wrap px-4 py-2 text-[13px] leading-relaxed text-ink-700" data-selectable="true">{result.maskedText}</div>}
      </section>
      <div className="flex shrink-0 flex-nowrap items-center gap-2" data-gate="actionbar">
        {text ? (
          <>
            <Button
              variant="primary"
              icon="copy"
              onClick={async () => {
                const next = await copyResult(result.maskedText, withNotice);
                setCopied(next.copied);
                if (next.copied) toast("ok", withNotice ? "已复制（含代号提醒）。" : "已复制。");
                else toast("block", "剪贴板未写入，请关闭占用剪贴板的程序后重试。");
              }}
            >
              {copied ? "再次复制" : "重试复制"}
            </Button>
            <span title="复制时附带「请保留方括号代号」提醒">
              <Checkbox checked={withNotice} onChange={setWithNotice}>
                <span className="whitespace-nowrap text-[13px]">附代号提醒</span>
              </Checkbox>
            </span>
          </>
        ) : (
          <Button variant="primary" icon="folder" onClick={() => api.openInFileManager("Path", result.outputRootDir ?? result.exportedFiles[0]?.outputPath).catch((e) => toast("block", toCommandError(e).message))}>
            {result.outputRootDir ? "打开输出文件夹" : "打开文件夹"}
          </Button>
        )}
        {keyNeeded && (
          <Button icon="key" onClick={() => setKeyOpen(true)}>
            导出钥匙
          </Button>
        )}
        <span className="flex-1" />
        <Button onClick={onNext}>继续处理</Button>
        <MoreButton
          items={[
            { label: "导出核对单", onSelect: () => setAudit(true) },
            { label: "并入已有项目", onSelect: () => setMerging(true) },
            { label: "转为新项目", onSelect: () => setConverting(true) },
            ...(!keyNeeded && !result.batch.exportedKeyFile ? [{ label: "导出还原钥匙", onSelect: () => setKeyOpen(true) }] : []),
          ]}
        />
      </div>
      {converting && <ConvertDialog batch={result.batch} onClose={() => setConverting(false)} onDone={() => setConverting(false)} />}
      {merging && (
        <MergeDialog
          batch={result.batch}
          onClose={() => setMerging(false)}
          onConvert={() => {
            setMerging(false);
            setConverting(true);
          }}
        />
      )}
      {audit && <AuditReportDialog quick batchId={result.batch.batchId} label={`#${result.batch.shortCode}`} defaultDir={outDir} onClose={() => setAudit(false)} />}
      {keyOpen && (
        <KeyExportDialog
          batch={result.batch}
          onClose={() => setKeyOpen(false)}
          onDone={() => {
            setKeyOpen(false);
            bumpQuick();
          }}
        />
      )}
    </div>
  );
}

/** 完成页的次要动作统一收进「更多」。 */
export function MoreButton({ items }: { items: Array<{ label: string; onSelect: () => void }> }) {
  return (
    <MenuButton label="更多" text="更多" items={items} />
  );
}

// ---------- 自动判流还原 ----------

function QuickRestoreView({ preview, source, folder, onBack, onChangeBatch, onSaved }: { preview: QuickPreviewRestoreResponse; source: QuickInputSource; folder?: FolderCtx; onBack: () => void; onChangeBatch: () => void; onSaved: (s: QuickSaveRestoredResponse, copy: CopyResult | null) => void }) {
  const [outputDir, setOutputDir] = useState<string | null>(null);
  const [preserve, setPreserve] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<CommandError | null>(null);
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const text = source.kind === "Text";
  const b = preview.matchedBatch;
  const ids = validChecked(preview.report, checked);
  const risk = restoreRisk(preview.report, ids.length, text);
  const save = async () => {
    setSaving(true);
    setError(null);
    try {
      const r = await api.quickSaveRestored({ quickRestoreSessionId: preview.quickRestoreSessionId, outputDir: outputDir ?? undefined, autoSuffixOnExists: true, ...(folder ? { preserveDirectoryStructure: preserve } : {}), confirmedSuspectIds: ids });
      onSaved(r, text ? await copyResult(r.restoredText ?? preview.restoredText, false) : null);
    } catch (e) {
      setError(toCommandError(e));
    } finally {
      setSaving(false);
    }
  };
  return (
    <div className="flex h-full min-h-0 flex-col">
      <RestoreSummary
        report={preview.report}
        restoredText={text ? preview.restoredText : undefined}
        checked={checked}
        onChecked={setChecked}
        header={
          <div className="flex h-10 shrink-0 flex-nowrap items-center gap-2 border-b border-ink-200 px-2">
            <button type="button" onClick={onBack} title="返回重新选择" aria-label="返回重新选择" className="flex h-8 w-8 shrink-0 items-center justify-center rounded-md text-ink-600 hover:bg-ink-100">
              <Icon name="arrowLeft" className="h-4 w-4" />
            </button>
            <p className="min-w-0 flex-1 truncate text-[13px] text-ink-800" title={b.displayTitle}>
              已匹配 <span className="font-mono font-semibold">#{b.shortCode}</span> · {whenLabel(b.createdAt, now())} · {b.displayTitle}
            </p>
            {preview.matchBasisLabel && <span className="shrink-0 rounded-sm border border-emerald-300 px-1.5 text-[12px] leading-[18px] text-emerald-800">{preview.matchBasisLabel}</span>}
            <Button size="sm" variant="ghost" onClick={onChangeBatch}>
              换批次
            </Button>
          </div>
        }
      />
      {error && (
        <div className="shrink-0 border-t border-ink-200 bg-white px-3 py-2">
          <ErrorNotice error={error} />
        </div>
      )}
      <ActionBar
        tone={risk.tone}
        risk={risk.text}
        panel={folder ? <PreserveToggle preserve={preserve} setPreserve={setPreserve} outputDir={outputDir} setOutputDir={setOutputDir} /> : undefined}
        output={
          !text && (
              <OutputSelect folder={folder} suffix="还原" outputDir={outputDir} setOutputDir={(d) => {
                setOutputDir(d);
                if (d === null) setPreserve(true);
              }} />
          )
        }
        primary={{ label: saving ? "正在还原…" : text ? "还原并复制" : "一键还原", icon: "restore", onClick: () => void save(), busy: saving }}
      />
    </div>
  );
}

function RestoreDone({ saved, copy, onNext }: { saved: QuickSaveRestoredResponse; preview: QuickPreviewRestoreResponse; copy: CopyResult | null; onNext: () => void }) {
  const text = copy !== null;
  const [copied, setCopied] = useState(copy?.copied ?? false);
  const toast = useToast();
  const suspect = saved.report.totalSuspectCount;
  const many = (saved.savedFiles?.length ?? 0) > 1;
  // 还有待核对项时直接摊开明细；多份文件先给逐份结果。
  const [showReport, setShowReport] = useState(suspect > 0 && !many);
  const confirmed = saved.report.totalConfirmedSuspectCount ?? 0;
  const title = doneTitle(saved.report, { text, copied, fileName: saved.outputFileName });
  return (
    <div className="flex h-full min-h-0 flex-col gap-3 p-3">
      <section className={`shrink-0 border-y-[1.5px] px-4 pb-3 pt-4 ${suspect ? "border-amber-600 bg-amber-50" : "border-ink-900 bg-white"}`} aria-live="polite" data-gate="main">
        <p className="flex items-center gap-3 font-serif text-[19px] font-bold tracking-[0.04em] text-ink-900">
          <Stamp tone={suspect ? "amber" : "seal"}>{suspect ? "待核对" : "已还原"}</Stamp>
          {title}
        </p>
        <p className="mt-2.5 text-[13px] text-ink-600">
          对应外发记录 #{saved.matchedBatchShortCode}{!showReport && ` · ${doneStats(saved.report)}`}
        </p>
        {!text && (saved.outputRootDir ?? saved.outputPath) && (
          <p className="mt-1 truncate text-[13px] text-ink-600" title={saved.outputRootDir ?? saved.outputPath}>
            {saved.outputRootDir ? "已按原文件夹层级输出到：" : "输出到："}
            <span className="font-mono text-[12px] text-ink-800" data-selectable="true">{saved.outputRootDir ?? saved.outputPath}</span>
          </p>
        )}
        {confirmed > 0 && !suspect && <p className="mt-0.5 text-[13px] text-ink-600">含人工确认还原 {confirmed} 处。</p>}
      </section>
      {showReport ? (
        <div className="flex min-h-0 flex-1 overflow-hidden border border-ink-200">
          <RestoreSummary report={saved.report} restoredText={text ? saved.restoredText : undefined} header={null} done />
        </div>
      ) : text ? (
        <div className="min-h-0 flex-1 overflow-y-auto whitespace-pre-wrap border border-ink-200 bg-white px-4 py-2 text-[13px] leading-relaxed text-ink-700" data-selectable="true" aria-label="还原后的文字">
          {saved.restoredText}
        </div>
      ) : (
        <SavedFiles files={savedRows(saved)} />
      )}
      <div className="flex shrink-0 flex-nowrap items-center gap-2" data-gate="actionbar">
        {text && !copied && (
          <Button variant="primary" icon="copy" onClick={async () => {
            const next = await copyResult(saved.restoredText, false);
            setCopied(next.copied);
            if (!next.copied) toast("block", "剪贴板未写入，请关闭占用剪贴板的程序后重试。");
          }}>
            重试复制
          </Button>
        )}
        {!text && saved.outputPath && (
          <Button variant="primary" icon="folder" onClick={() => api.openInFileManager("Path", saved.outputRootDir ?? saved.outputPath).catch((e) => toast("block", toCommandError(e).message))}>
            {saved.outputRootDir ? "打开输出文件夹" : "打开文件夹"}
          </Button>
        )}
        {(suspect > 0 || confirmed > 0) && (
          <Button aria-expanded={showReport} onClick={() => setShowReport((v) => !v)}>
            {showReport ? "收起明细" : "查看明细"}
          </Button>
        )}
        <span className="flex-1" />
        <Button onClick={onNext}>继续处理</Button>
      </div>
    </div>
  );
}

/** 完成页输出文件名：来自文件夹时以等宽灰墨前缀显示相对子目录。 */
export function OutputName({ file }: { file: { outputPath: string; outputFileName: string; relativePath?: string } }) {
  const dir = relDir(file.relativePath);
  return (
    <span className="min-w-0 flex-1 truncate" title={file.relativePath ?? file.outputPath} data-selectable="true">
      {dir && <span className="font-mono text-[12px] text-ink-500">{dir}</span>}
      <span className="font-medium text-ink-900">{file.outputFileName}</span>
    </span>
  );
}

/** PPT / CSV 导出条目的行尾轻说明。 */
export function FormatNote({ file }: { file: { format: string; encodingPreserved?: boolean } }) {
  if (file.format === "csv" && file.encodingPreserved) return <span className="shrink-0 text-ink-500">· 已保留原文字编码与分列格式</span>;
  if (file.format === "pptx") return <span className="shrink-0 text-ink-500">· 演讲者备注与版式已保留</span>;
  return null;
}

export const dirName = (path: string) => path.replace(/[\\/][^\\/]*$/, "");

/** 单份还原也列一行结果，与多份同款。 */
export function savedRows(s: { outputPath: string; outputFileName: string; report: RestoreVerificationReportDto; savedFiles?: SavedRestoredFileDto[] }): SavedRestoredFileDto[] {
  if (s.savedFiles?.length) return s.savedFiles;
  return [{ sourceFileName: s.outputFileName, outputPath: s.outputPath, outputFileName: s.outputFileName, exactCount: s.report.totalExactCount, confirmedSuspectCount: s.report.totalConfirmedSuspectCount ?? 0, remainingSuspectCount: s.report.totalSuspectCount }];
}

/** 批量还原逐份结果：相对路径 + 还原数与待核对数。 */
export function SavedFiles({ files }: { files: SavedRestoredFileDto[] }) {
  return (
    <ul className="min-h-0 flex-1 overflow-y-auto border-y border-ink-200 bg-white" aria-label="还原结果">
      {files.map((f) => (
        <li key={f.outputPath} className="flex min-h-9 items-center gap-2 border-b border-ink-100 px-4 py-1.5 text-[13px]">
          <Icon name="file" className="h-4 w-4 shrink-0 text-ink-500" />
          <OutputName file={f} />
          <span className="shrink-0 text-ink-500">还原 {f.exactCount} 处</span>
          {f.remainingSuspectCount > 0 && <span className="shrink-0 rounded-sm border border-amber-300 bg-amber-50 px-1.5 text-[12px] text-amber-800">待核对 {f.remainingSuspectCount} 处</span>}
        </li>
      ))}
    </ul>
  );
}
