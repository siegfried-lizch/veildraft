// 项目模式「处理」页签：100% 复用极速模式的 DropSurface + BatchSummary + ContextDrawer + ActionBar，
// 额外解锁文字版 PDF、金额等比例缩放（弱保护强确认）、归并到已有实体与确认两字以内短简称；
// 拖入含代号的回传件自动走项目批次还原（复用同一还原摘要组件）。
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { TaskSlot } from "../lib/task.ts";
import { api, newTaskId, toCommandError } from "../api/client.ts";
import type {
  CommandError,
  DocExportMaskedResponse,
  DocExportMaskedTextResponse,
  DocInspectResponse,
  DocPreviewRestoreResponse,
  DocSaveRestoredResponse,
  EntityKind,
  PdfExportMode,
  RestoreSource, ScanFolderResponse,
  RestoreVerificationReportDto,
  ScanDocumentRequest,
  TaskProgress,
} from "../api/types.ts";
import { useProject } from "../app/context.tsx";
import { baseName, fileExt, formatTime, isLegalDocument, KIND_LABEL, MODE_LABEL } from "../lib/logic.ts";
import { doneStats, doneTitle, restoreRisk, validChecked } from "../lib/restore.ts";
import { FULLTEXT_EVENT } from "../lib/shell.ts";
import { hasLabel, summaryRows, summaryTotal, type SummaryRow } from "../lib/quick.ts";
import { errorAction } from "../lib/errors.ts";
import { FormatNote, OutputName, SavedFiles, savedRows, copyResult, dirName, phaseLabel, type CopyResult } from "../quick/QuickMode.tsx";
import { ManualTermDialog, PasteDialog } from "../quick/dialogs.tsx";
import { Button, Checkbox, Dialog, ErrorNotice, Icon, InlineSelect, Progress, Stamp, useToast } from "../ui/kit.tsx";
import { ActionBar } from "../work/ActionBar.tsx";
import { BatchSummary, FullTextButton, ReviewBanner } from "../work/BatchSummary.tsx";
import { ErrorBar } from "../work/ErrorBar.tsx";
import { PlanMergeDialog } from "../work/PlanMergeDialog.tsx";
import { addTerm, editTerm, keepReview, mergedNotice, mergedTarget, renamedNotice, termKey } from "../work/planEdits.ts";
import { columnTables, numericPlan } from "../lib/numeric.ts";
import { NumericColumns, NumericControls, useNumeric } from "../work/numeric.tsx";
import { reviewPlan, useMaskPlan } from "../work/useMaskPlan.ts";
import { FullTextView } from "../work/FullTextView.tsx";
import { useTermContext } from "../work/useTermContext.ts";
import { ContextDrawer } from "../work/ContextDrawer.tsx";
import { DropSurface, useDropTarget, useEntryShortcuts } from "../work/DropSurface.tsx";
import { ResidueDialog, residueHits, residueIndex } from "../work/ResidueDialog.tsx";
import { RestoreSummary } from "../work/RestoreSummary.tsx";
import { FolderDialog, OutputSelect, PreserveToggle, scanFolder, type FolderCtx } from "../work/FolderDialog.tsx";
import { FileColumn } from "../work/FileColumn.tsx";
import { AuditReportDialog } from "../work/AuditReportDialog.tsx";
import { PROJECT_FORMATS, mayBeFolder, unsupportedError } from "../lib/files.ts";
import { IMPORT_PACK_EVENT } from "../lib/shell.ts";
import { exportable, riskSummary } from "../lib/risks.ts";
import { RiskPanel } from "../work/risks.tsx";

type Source = RestoreSource;

type View =
  | { k: "home" }
  | { k: "busy"; taskId: string; label: string; current?: number; total?: number; paths?: string[]; cancel?: string }
  | { k: "mixed"; maskPaths: string[]; restorePaths: string[]; folder?: FolderCtx }
  | { k: "mask"; scan: DocInspectResponse; again: () => void; folder?: FolderCtx }
  | { k: "maskDone"; result: DocExportMaskedResponse }
  | { k: "textDone"; result: DocExportMaskedTextResponse; copy: CopyResult }
  | { k: "restore"; source: Source; preview: DocPreviewRestoreResponse; batchId?: string; queue: string[]; folder?: FolderCtx }
  | { k: "restoreDone"; saved: DocSaveRestoredResponse | null; text?: TextRestored; queue: string[] };

/** 粘贴文字还原的结果：复制失败时只重试写剪贴板，不再提交。 */
type TextRestored = { restoredText: string; report: RestoreVerificationReportDto; copied: boolean };


export function ProjectWork({ active }: { active: boolean }) {
  const { handleError, handoff, setHandoff } = useProject();
  const toast = useToast();
  const [view, setView] = useState<View>({ k: "home" });
  const [error, setError] = useState<CommandError | null>(null);
  const [paste, setPaste] = useState(false);
  const [pickFor, setPickFor] = useState<{ source: Source; ids: string[]; queue: string[]; folder?: FolderCtx } | null>(null);
  const [folderScan, setFolderScan] = useState<ScanFolderResponse | null>(null);
  const [tasks] = useState(() => new TaskSlot());

  const home = () => setView({ k: "home" });
  const fail = (e: unknown) => {
    const err = handleError(toCommandError(e));
    if (err.code === "ERR_CANCELLED") toast("ok", "已取消本次识别，未改动任何文件。");
    else setError(err);
    setView({ k: "home" });
  };
  const onProgress = (p: TaskProgress) => setView((v) => (v.k === "busy" && v.taskId === p.taskId ? { ...v, label: phaseLabel(p, v.paths), current: p.phase === "ScanningFolder" ? undefined : p.current, total: p.phase === "ScanningFolder" ? undefined : p.total } : v));

  const restore = useCallback(
    async (source: Source, queue: string[], batchId?: string, folder?: FolderCtx) => {
      const taskId = newTaskId("restore");
      tasks.begin(taskId);
      setView({ k: "busy", taskId, label: "正在匹配项目代号并还原内容…" });
      try {
        const preview = await api.previewRestore({ source, batchId, taskId }, onProgress);
        if (tasks.cancelled(taskId)) return;
        if (preview.report.requiresBatchSelection) {
          setPickFor({ source, ids: preview.report.candidateBatchIds ?? [], queue, folder });
          setView({ k: "home" });
        } else setView({ k: "restore", source, preview, batchId, queue, folder });
      } catch (e) {
        if (tasks.cancelled(taskId)) return;
        fail(e);
      }
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [],
  );

  const inspect = useCallback(
    async (paths: string[], force?: "mask", folder?: FolderCtx) => {
      setError(null);
      const taskId = newTaskId("inspect");
      tasks.begin(taskId);
      setView({ k: "busy", taskId, label: phaseLabel({ phase: "Reading", current: 0, total: paths.length }, paths), paths });
      try {
        const scan = await api.inspectFiles(paths, taskId, onProgress, folder?.root);
        if (tasks.cancelled(taskId)) return;
        if (scan.skippedDuplicates.length) toast("warn", `${scan.skippedDuplicates.join("、")} 内容重复，已自动跳过。`);
        const usable = scan.files.filter((f) => !f.blockingError);
        const back = usable.filter((f) => f.risks.some((r) => r.category === "ExistingTokenCollision")).map((f) => f.path);
        const fresh = usable.filter((f) => !back.includes(f.path)).map((f) => f.path);
        if (!force && back.length && fresh.length) {
          setView({ k: "mixed", maskPaths: fresh, restorePaths: back, folder });
          return;
        }
        if (!force && back.length && !fresh.length) {
          // 来自文件夹的回传件一次批量还原并按原相对目录输出；零散文件仍逐份还原。
          if (folder) void restore({ kind: "Files", paths: back, folderRoot: folder.root }, [], undefined, folder);
          else {
            if (back.length > 1) toast("warn", `项目模式一次还原一份文件，将依次处理这 ${back.length} 份。`);
            void restore({ kind: "File", path: back[0] }, back.slice(1));
          }
          return;
        }
        // 识别结果只进本次会话的计划，导出成功后才写入项目映射本。
        setView({ k: "mask", scan, folder, again: () => void inspect(paths, "mask", folder) });
      } catch (e) {
        if (tasks.cancelled(taskId)) return;
        fail(e);
      }
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [restore, toast],
  );

  /** 文件夹先只读扫描目录结构，确认筛选后再识别内容。 */
  const scanPaths = useCallback(async (paths: string[]) => {
    setError(null);
    const taskId = newTaskId("folder");
    tasks.begin(taskId);
    setView({ k: "busy", taskId, label: "正在扫描文件夹结构（已发现 0 份）…", cancel: "取消扫描" });
    try {
      const scan = await scanFolder(paths, "Project", taskId, onProgress);
      if (tasks.cancelled(taskId)) return;
      setView({ k: "home" });
      setFolderScan(scan);
    } catch (e) {
      if (tasks.cancelled(taskId)) return;
      fail(e);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const take = useCallback(
    (paths: string[]) => {
      if (paths.length && paths.every((p) => fileExt(p) === "veildraft-pack")) {
        window.dispatchEvent(new CustomEvent(IMPORT_PACK_EVENT, { detail: paths[0] }));
        return;
      }
      if (mayBeFolder(paths)) {
        void scanPaths(paths);
        return;
      }
      const ok = paths.filter((p) => PROJECT_FORMATS.includes(fileExt(p)));
      if (!ok.length) {
        setError(unsupportedError(paths));
        return;
      }
      if (ok.length < paths.length) toast("warn", "部分文件格式不支持，已跳过。");
      void inspect(ok);
    },
    [inspect, toast, scanPaths],
  );

  // 极速模式转交过来的文件（PDF、无匹配记录的回传件），解锁后自动开始。
  useEffect(() => {
    if (!handoff?.length) return;
    setHandoff(null);
    take(handoff);
  }, [handoff, setHandoff, take]);

  const pick = async () => {
    const paths = await api.pickFiles("Mask").catch(() => [] as string[]);
    if (paths.length) take(paths);
  };
  const pickFolder = async () => {
    const dir = await api.pickFolder().catch(() => null);
    if (dir) void scanPaths([dir]);
  };
  const pasteText = async () => {
    const r = await api.readClipboard().catch(() => ({ text: "", isEmpty: true }));
    if (!r.isEmpty && r.text.trim()) void handleText(r.text);
    else setPaste(true);
  };
  /** 粘贴文字：含代号走还原预览，否则先识别进同屏摘要（与文件一致），确认后才脱敏并记账。 */
  const handleText = async (text: string) => {
    setError(null);
    if (hasLabel(text)) {
      void restore({ kind: "Text", text }, []);
      return;
    }
    const taskId = newTaskId("inspect-text");
    tasks.begin(taskId);
    setView({ k: "busy", taskId, label: "正在识别公司、人员与敏感标识…" });
    try {
      let scan: DocInspectResponse;
      for (;;) {
        try {
          scan = await api.inspectText(text, taskId, onProgress);
          break;
        } catch (e) {
          const err = toCommandError(e);
          if (err.code !== "ERR_NER_ENGINE_LOADING" || tasks.cancelled(taskId)) throw err;
          setView((v) => (v.k === "busy" && v.taskId === taskId ? { ...v, label: "正在准备本地识别引擎，准备完成后自动开始识别…" } : v));
          await new Promise((r) => setTimeout(r, 600));
          if (tasks.cancelled(taskId)) return;
        }
      }
      if (tasks.cancelled(taskId)) return;
      setView({ k: "mask", scan, again: () => void handleText(text) });
    } catch (e) {
      if (tasks.cancelled(taskId)) return;
      const err = toCommandError(e);
      if (err.code === "ERR_CANCELLED") {
        toast("ok", "已取消本次识别。");
        setView({ k: "home" });
      } else if (err.code === "ERR_INVALID_INPUT") {
        setError(err);
        setView({ k: "home" });
      } else fail(err);
    }
  };

  const idle = active && (view.k === "home" || view.k === "maskDone" || view.k === "textDone" || view.k === "restoreDone" || view.k === "mixed");
  useDropTarget(idle && !paste && !pickFor && !folderScan ? take : null);
  useEntryShortcuts(idle && !paste && !pickFor && !folderScan, () => void pick(), () => void pasteText(), () => void pickFolder());

  let body: React.ReactNode;
  switch (view.k) {
    case "mask":
      body = (
        <ProjectMaskView
          key={view.scan.scanSessionId}
          scan={view.scan}
          folder={view.folder}
          onBack={home}
          onReinspect={(p) => (p.length ? void inspect(p, "mask", view.folder) : home())}
          onRescan={view.again}
          onDone={(result) => setView({ k: "maskDone", result })}
          onTextDone={(result, copy) => setView({ k: "textDone", result, copy })}
        />
      );
      break;
    case "restore":
      body = (
        <ProjectRestoreView
          key={view.preview.restoreSessionId}
          source={view.source}
          preview={view.preview}
          batchId={view.batchId}
          queue={view.queue}
          folder={view.folder}
          onBack={home}
          onDone={(saved, text) => setView({ k: "restoreDone", saved, text, queue: view.queue })}
        />
      );
      break;
    case "maskDone":
    case "textDone":
    case "restoreDone":
      body = <Done view={view} onNext={home} onNextRestore={(q) => void restore({ kind: "File", path: q[0] }, q.slice(1))} />;
      break;
    default:
      body = (
        <div className="flex h-full min-h-0 flex-col gap-3 p-3" data-gate="main">
          {error && <ErrorNotice error={error} actions={<Button size="sm" variant="ghost" onClick={() => setError(null)}>知道了</Button>} />}
          {view.k === "busy" ? (
            <section className="flex min-h-[150px] flex-[0_1_42%] flex-col justify-center rounded-xl border border-ink-200 bg-white px-6">
              <Progress
                label={view.label}
                current={view.total ? view.current : undefined}
                total={view.total}
                cancelLabel={view.cancel ?? "取消识别"}
                onCancel={() => {
                  tasks.cancel(view.taskId);
                  void api.cancelTask(view.taskId).catch(() => {});
                  toast("ok", view.cancel ? "已取消扫描，未读取任何文件内容。" : "已取消本次识别，未改动任何文件。");
                  home();
                }}
              />
            </section>
          ) : view.k === "mixed" ? (
            <section className="flex min-h-[150px] flex-[0_1_42%] flex-col justify-center rounded-xl border border-amber-300 bg-amber-50/70 px-6 py-4" role="status">
              <p className="font-serif text-[17px] font-bold tracking-[0.04em] text-ink-900">同时有原件和回传件</p>
              <p className="mt-1.5 text-[13px] text-ink-700">
                回传件 {view.restorePaths.length} 份、原件 {view.maskPaths.length} 份，请选这次做哪件事
              </p>
              <div className="mt-3 flex flex-wrap gap-2">
                <Button variant="primary" onClick={() => view.folder ? void restore({ kind: "Files", paths: view.restorePaths, folderRoot: view.folder.root }, [], undefined, view.folder) : void restore({ kind: "File", path: view.restorePaths[0] }, view.restorePaths.slice(1))}>
                  还原回传件
                </Button>
                <Button onClick={() => void inspect(view.maskPaths, "mask", view.folder)}>脱敏原件</Button>
                <Button variant="ghost" onClick={home}>
                  重新选择
                </Button>
              </div>
            </section>
          ) : (
            <DropSurface
              className="min-h-[170px] flex-[0_1_42%]"
              title="拖入文件或粘贴文字"
              hint="按本项目代号脱敏或还原"
              detail="支持文件夹、.docx、.xlsx、.pptx、.csv、.txt、.md 和文字版 PDF；同一项目共用一套代号"
              onPick={() => void pick()}
              onPickFolder={() => void pickFolder()}
              onPaste={() => void pasteText()}
            />
          )}
          <ProjectBatches />
        </div>
      );
  }
  return (
    <>
      {body}
      {paste && (
        <PasteDialog
          onClose={() => setPaste(false)}
          onSubmit={(text) => {
            setPaste(false);
            void handleText(text);
          }}
        />
      )}
      {pickFor && (
        <ProjectPickBatch
          ids={pickFor.ids}
          onClose={() => setPickFor(null)}
          onPick={(id) => {
            const p = pickFor;
            setPickFor(null);
            void restore(p.source, p.queue, id, p.folder);
          }}
        />
      )}
      {folderScan && (
        <FolderDialog
          scan={folderScan}
          onClose={() => setFolderScan(null)}
          onRepick={() => {
            setFolderScan(null);
            void pickFolder();
          }}
          onStart={(paths) => {
            const scan = folderScan;
            setFolderScan(null);
            void inspect(paths, undefined, scan.folderRoot ? { root: scan.folderRoot, name: scan.displayRootName } : undefined);
          }}
        />
      )}
    </>
  );
}

/** 本项目最近外发批次（只读，不显示缩放倍数）。 */
function ProjectBatches() {
  const { snapshot } = useProject();
  const list = [...snapshot.batches].reverse();
  return (
    <section className="flex min-h-0 flex-1 flex-col rounded-xl border border-ink-200 bg-white" aria-label="本项目外发记录">
      <h2 className="flex h-10 shrink-0 items-center border-b border-ink-200 px-3 font-serif text-[15px] font-bold tracking-[0.04em] text-ink-900">本项目外发记录</h2>
      {list.length === 0 ? (
        <p className="flex flex-1 items-center justify-center px-4 text-[13px] text-ink-500">还没有外发记录</p>
      ) : (
        <ul className="min-h-0 flex-1 overflow-y-auto" style={{ scrollbarGutter: "stable" }}>
          {list.map((b) => (
            <li key={b.id} className="flex h-9 items-center gap-3 border-b border-ink-100 px-3 text-[13px]">
              <Icon name="file" className="h-4 w-4 shrink-0 text-ink-500" />
              <span className="w-32 shrink-0 tabular-nums text-ink-600">{formatTime(b.exportedAt)}</span>
              <span className="shrink-0 text-ink-800">{b.fileCount} 份文件</span>
              <span className="shrink-0 text-ink-500">{b.hasFactor ? "已启用随机等比缩放" : `金额${MODE_LABEL[b.mode]}`}</span>
              <span className="min-w-0 flex-1 truncate text-ink-500">{b.recipientNote}</span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function ProjectPickBatch({ ids, onClose, onPick }: { ids: string[]; onClose: () => void; onPick: (id: string) => void }) {
  const { snapshot } = useProject();
  const batches = snapshot.batches.filter((b) => ids.includes(b.id));
  const [chosen, setChosen] = useState(batches[0]?.id ?? "");
  return (
    <Dialog
      title="请选择这份文件对应的外发批次"
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>取消</Button>
          <Button variant="primary" disabled={!chosen} onClick={() => onPick(chosen)}>
            还原
          </Button>
        </>
      }
    >
      <p className="mb-3 text-[13px] text-ink-600">金额经过随机等比缩放，请按外发时间与备注选对批次</p>
      <fieldset className="space-y-1.5">
        {batches.map((b) => (
          <label key={b.id} className={`flex h-10 cursor-pointer items-center gap-2.5 rounded-lg border px-3 text-[13px] ${chosen === b.id ? "border-ink-900 bg-seal-50/60" : "border-ink-200"}`}>
            <input type="radio" name="project-batch" className="h-4 w-4 accent-ink-800" checked={chosen === b.id} onChange={() => setChosen(b.id)} />
            <span className="tabular-nums text-ink-700">{formatTime(b.exportedAt)}</span>
            <span className="text-ink-600">{b.fileCount} 份</span>
            <span className="min-w-0 flex-1 truncate text-ink-500">{b.recipientNote || "未填写备注"}</span>
          </label>
        ))}
      </fieldset>
    </Dialog>
  );
}

// ---------- 项目脱敏摘要 ----------

function ProjectMaskView({
  scan,
  onBack,
  folder,
  onReinspect,
  onRescan,
  onDone,
  onTextDone,
}: {
  scan: DocInspectResponse;
  onBack: () => void;
  folder?: FolderCtx;
  onReinspect: (paths: string[]) => void;
  /** 全局规则变更或会话失效后按原输入重新识别。 */
  onRescan: () => void;
  onDone: (r: DocExportMaskedResponse) => void;
  onTextDone: (r: DocExportMaskedTextResponse, copy: CopyResult) => void;
}) {
  /** 粘贴文字：不写文件，确认后脱敏并复制，记入项目外发批次。 */
  const text = scan.inputKind === "Text";
  const { snapshot, applyMutation, handleError, ensureScale, scaleConfirmed, settings } = useProject();
  const toast = useToast();
  // 改词与核对只在本次会话的计划里进行，导出成功后才写入项目映射本。
  const mp = useMaskPlan(scan.scanSessionId, scan.plan);
  const plan = mp.plan;
  /** 未确认短简称里选了「不替换」的词。 */
  const [kept, setKept] = useState<Set<string>>(new Set());
  const legal = isLegalDocument(scan.files);
  // 三类数值开关与文件策略（比率、其他定量数据初值取设置偏好；表格列默认全选）。
  const num = useNumeric(scan.files, settings, () => ensureScale(legal));
  const { policies, setPolicy, modes } = num;
  const { amount: mode, ratio: ratioMode, quantity: quantityMode } = modes;
  const [reveal, setReveal] = useState<{ key: string; n: number } | null>(null);
  const [note, setNote] = useState("");
  const [outputDir, setOutputDir] = useState<string | null>(null);
  const [preserve, setPreserve] = useState(true);
  const [filesOpen, setFilesOpen] = useState(!!folder || scan.files.length > 1);
  const ctx = useTermContext("project", scan.scanSessionId);
  const { openKey } = ctx;
  const [editing, setEditing] = useState<SummaryRow | null>(null);
  const [adding, setAdding] = useState(false);
  const [merging, setMerging] = useState<SummaryRow | null>(null);
  const [exporting, setExporting] = useState(false);
  const [error, setError] = useState<CommandError | null>(null);
  const [allowed, setAllowed] = useState<string[]>([]);
  const [copyNotice, setCopyNotice] = useState(true);
  const [full, setFull] = useState(false);
  const [fullVersion, setFullVersion] = useState(0);
  const [riskSignal, setRiskSignal] = useState(0);

  const base = useMemo(() => summaryRows(plan, scan.candidates, scan.candidates.filter((c) => c.confidence === "Low"), kept), [plan, scan.candidates, kept]);
  const rows = base.rows.map(ctx.counted);
  const hints = base.lowRows.map(ctx.counted);
  const allRows = [...rows, ...hints];
  const isOn = (r: SummaryRow) => mp.optimistic[r.original] ?? r.selected;

  // 计划每变一版：后端已清空旧放行授权，全文高亮也要刷新。
  useEffect(() => {
    setAllowed([]);
    setFullVersion((v) => v + 1);
  }, [plan.planVersion]);

  const editFailed = (e: unknown) => {
    const err = handleError(toCommandError(e));
    if (errorAction(err) === "rescan") setError(err);
    else toast("block", `${err.title}：${err.message}`);
  };
  const toggle = (r: SummaryRow, on: boolean) => {
    if (r.checkable === false) return;
    // 「不替换」只在计划确实记下后才算已处理；失败时退回待确认。
    const mark = (decided: boolean) => setKept((k) => (decided ? new Set(k).add(r.original) : new Set([...k].filter((x) => x !== r.original))));
    if (r.unconfirmed) mark(!on);
    mp.update({ action: "toggle", original: r.original, selected: on }).catch((e) => {
      if (r.unconfirmed) mark(false);
      editFailed(e);
    });
  };
  const toggleRegions = (on: boolean) => void mp.update({ action: "toggle_regions", selected: on }).catch(editFailed);
  /** 只看本批真实命中的短简称：零命中的历史短简称不进摘要，也不会锁住导出。 */
  const pendingShort = rows.filter((r) => r.unconfirmed && !r.decided);
  const openRow = allRows.find((r) => r.key === openKey) ?? null;

  /** 改词：全称原号改名、简称跟随并刷新代号；其余写法补录新词并取消原词。 */
  const correct = async (from: SummaryRow | null, kind: EntityKind, original: string) => {
    try {
      const next = from ? await editTerm(mp.update, from, kind, original) : null;
      if (!from && (await addTerm(mp.update, allRows, original, kind))) toast("ok", `“${original}”已在摘要中，已勾选替换。`);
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
  const loadDoc = useCallback((r: ScanDocumentRequest) => api.scanDocument(scan.scanSessionId, r), [scan.scanSessionId]);
  /** 全文划词补录：已在摘要中直接勾选，新词登记进本批计划（导出成功后才写入项目）。 */
  const addFromText = async (word: string, kind: EntityKind) => {
    try {
      await addTerm(mp.update, allRows, word, kind);
    } catch (e) {
      const err = handleError(toCommandError(e));
      throw { ...err, message: `${err.title}：${err.message}` };
    }
    const n = await ctx.check(word);
    toast("ok", `已补录“${word}”（${KIND_LABEL[kind]}），文中 ${n ?? "若干"} 处。`);
  };

  const always = async (r: SummaryRow, action: "Allow" | "Block") => {
    try {
      const res = await api.quickRule(r.original, action, true);
      if (res.snapshot) applyMutation({ snapshot: res.snapshot, cleanupWarning: res.cleanupWarning });
      toast("ok", res.persisted ? "已写入全局词表，正在按新词表重新识别。" : "内存模式下仅本次运行有效，正在重新识别。");
      onRescan();
    } catch (err) {
      toast("block", handleError(toCommandError(err)).message);
    }
  };

  const usable = exportable(scan.files, policies);
  const pdfs = usable.filter((f) => f.format === "pdf");
  const sheets = usable.filter((f) => f.format === "xlsx" && f.excelSheets?.length);
  const tables = text ? [] : columnTables(usable);
  const numeric = numericPlan(usable, tables, policies, modes, text || usable.length ? (scan.numericSummary ?? scan.summary) : undefined);
  const blocked = scan.files.filter((f) => f.blockingError);
  const risk = riskSummary(scan.files, policies);
  const total = summaryTotal(allRows, isOn, numeric);
  // 底栏只管文件风险；未确认短简称由摘要顶部待办条处理，同时锁住导出。
  const none = !text && !usable.length;
  // 粘贴文字没有文件风险：短简称未处理时不亮绿勾，免得与禁用的主按钮相矛盾。
  const tone = none ? "block" : text ? (pendingShort.length ? "info" : "ok") : risk.tone;
  const riskText = none ? risk.text : text ? `${total.line}，确认后复制` : risk.text;
  const reviewCount = rows.filter((r) => r.fromReview).length;

  const run = async (opts: { allow?: string[] } = {}) => {
    setExporting(true);
    setError(null);
    try {
      const planVersion = await mp.settle();
      if (text) {
        const r = await api.exportMaskedText({
          scanSessionId: scan.scanSessionId,
          planVersion,
          taskId: newTaskId("export-text"),
          amountMode: mode,
          ratioMode,
          quantityMode,
          previewRevision: snapshot.revision,
          scaleRiskConfirmed: mode === "Scale" && (scaleConfirmed || snapshot.scaleWarningAcknowledged),
          recipientNote: note,
          confirmedPublicResidueAllow: opts.allow ?? allowed,
        });
        applyMutation({ snapshot: r.snapshot, cleanupWarning: r.cleanupWarning ?? undefined });
        // 已记账：剪贴板失败只在结果页重试写入，绝不再次提交。
        onTextDone(r, await copyResult(r.maskedText, copyNotice));
        return;
      }
      const r = await api.exportMasked({
        scanSessionId: scan.scanSessionId,
        planVersion,
        taskId: newTaskId("export"),
        amountMode: mode,
        ratioMode,
        quantityMode,
        previewRevision: snapshot.revision,
        scaleRiskConfirmed: mode === "Scale" && (scaleConfirmed || snapshot.scaleWarningAcknowledged),
        recipientNote: note,
        filePolicies: scan.files.filter((f) => !f.blockingError).map((f) => policies[f.fileId] ?? { fileId: f.fileId }),
        outputDir: outputDir ?? undefined,
        autoSuffixOnExists: true,
        ...(folder ? { preserveDirectoryStructure: preserve } : {}),
        confirmedPublicResidueAllow: opts.allow ?? allowed,
      });
      applyMutation(r);
      onDone(r);
    } catch (e) {
      const err = handleError(toCommandError(e));
      const back = reviewPlan(err);
      if (back) {
        mp.replace(back);
        toast("warn", "复查发现新的疑似词，已退回摘要并默认替换。");
      } else setError(err);
    } finally {
      setExporting(false);
    }
  };
  const hits = residueHits(error);

  const noteField = (
    <label className="flex items-center gap-2 text-[13px] text-ink-700">
      <span className="shrink-0">外发备注</span>
      <input className="h-8 min-w-0 flex-1 rounded-sm border border-ink-300 bg-white px-2 text-[13px]" value={note} placeholder="选填，如：发给律所审阅" onChange={(e) => setNote(e.target.value)} />
    </label>
  );
  const panel = text ? (
    noteField
  ) : (
    <div className="space-y-2">
      {blocked.map((f) => (
        <p key={f.fileId} className="flex min-h-9 items-center gap-2 border border-rose-200 bg-rose-50/60 px-2.5 py-1.5 text-[13px] text-rose-900">
          <span className="min-w-0 flex-1 truncate" title={f.blockingError!.message}>
            {f.fileName}：{f.blockingError!.title}
          </span>
          <button type="button" className="flex h-6 shrink-0 items-center rounded-sm px-1 font-medium underline-offset-2 hover:underline" onClick={() => onReinspect(scan.files.filter((x) => x !== f).map((x) => x.path))}>
            移出此文件
          </button>
        </p>
      ))}
      <RiskPanel files={scan.files} policies={policies} setPolicy={setPolicy} onRemove={(f) => onReinspect(scan.files.filter((x) => x !== f).map((x) => x.path))} />
      {sheets.map((f) => (
        <div key={f.fileId} className="flex items-center gap-2 px-0.5 text-[13px]">
          <Checkbox checked={!!policies[f.fileId]?.maskSheetNames} onChange={(v) => setPolicy(f.fileId, { maskSheetNames: v })}>
            <span className="text-[13px]">同步脱敏表名</span>
          </Checkbox>
          <span className="min-w-0 truncate text-[12px] text-ink-500">{f.fileName}</span>
        </div>
      ))}
      {folder && <PreserveToggle preserve={preserve} setPreserve={setPreserve} outputDir={outputDir} setOutputDir={setOutputDir} />}
      {noteField}
    </div>
  );

  return (
    <div ref={root} className="flex h-full min-h-0 flex-col">
      <div className="relative flex min-h-0 flex-1" inert={exporting}>
        {!text && filesOpen && (
          <FileColumn files={scan.files} policies={policies} total={scan.files.length} onRemove={(f) => onReinspect(scan.files.filter((x) => x !== f).map((x) => x.path))} />
        )}
        <div className="flex min-h-0 min-w-0 flex-1 flex-col" data-gate="main">
          {full ? (
            <FullTextView load={loadDoc} version={fullVersion} busy={exporting || mp.busy} onBack={toggleFull} onHome={onBack} onAdd={addFromText} />
          ) : (
            <BatchSummary
              rows={rows}
              lowRows={hints}
              isOn={isOn}
              onToggle={toggle}
              onRegions={toggleRegions}
              onOpen={ctx.open}
              onEdit={setEditing}
              onDecide={toggle}
              activeKey={openKey}
              total={total}
              onBack={onBack}
              busy={exporting}
              reveal={reveal}
              headerRight={<>
                <FullTextButton onClick={toggleFull} />
                {!text && (folder || scan.files.length > 1) && (
                  <button type="button" aria-pressed={filesOpen} onClick={() => setFilesOpen((v) => !v)} className="h-7 shrink-0 whitespace-nowrap rounded-md px-2 text-[13px] hover:bg-ink-100">
                    {folder && `「${folder.name}」`}文件 {scan.files.length}
                  </button>
                )}
              </>}
              banner={
                <>
                  {reviewCount > 0 && <ReviewBanner count={reviewCount} busy={mp.busy || exporting} onKeepAll={() => void keepReview(mp.update, rows).catch(editFailed)} />}
                  {legal && !text && mode === "Mask" && <p className="h-7 shrink-0 truncate border-b border-sky-100 bg-sky-50/70 px-3 py-1 text-[12px] text-sky-900">合同类文件，金额默认遮罩</p>}
                </>
              }
              menu={(r) => [
                ...(r.entityId && r.form === "Full" ? [{ label: "合并到…", onSelect: () => setMerging(r) }] : []),
                { label: "总是放行", onSelect: () => void always(r, "Allow") },
                { label: "总是替换", onSelect: () => void always(r, "Block") },
              ]}
              empty={
                <div className="flex flex-col items-center px-6 py-10 text-center">
                  <p className="font-serif text-[16px] font-bold tracking-[0.04em] text-ink-900">未发现需要替换的词</p>
                  <p className="mt-1 text-[13px] text-ink-600">{text ? "有遗漏可全文划词补录" : "有遗漏可全文补录，或直接导出清理隐藏信息"}</p>
                  <div className="mt-3 flex gap-2">
                    <Button icon="search" onClick={toggleFull}>
                      全文补漏
                    </Button>
                    <Button icon="plus" onClick={() => setAdding(true)}>
                      补充词条
                    </Button>
                    {text && (
                      <Button variant="ghost" onClick={onBack}>
                        返回
                      </Button>
                    )}
                  </div>
                </div>
              }
              footer={
                allRows.length > 0 && (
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
            title={openRow.original}
            tag={openRow.tag}
            checked={isOn(openRow)}
            onToggle={openRow.checkable === false ? undefined : (on) => toggle(openRow, on)}
            key={openRow.key}
            {...ctx.drawer}
            onMore={() => void ctx.more(openRow.original)}
            flashHint={ctx.hint}
            busy={mp.busy || exporting}
            onEdit={openRow.checkable === false ? undefined : (word) => (word ? void correct(openRow, openRow.kind, word) : setEditing(openRow))}
            onClose={ctx.close}
            onAlways={(a) => void always(openRow, a)}
          />
        )}
      </div>
      {error && !hits && (
        <ErrorBar
          error={projectExportError(error)}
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
          }}
        />
      )}
      <ActionBar
        autoOpen={risk.blockCount > 0 && usable.length > 0}
        openSignal={riskSignal}
        tone={tone}
        risk={riskText}
        panel={panel}
        columns={tables.length ? <NumericColumns tables={tables} policies={policies} setPolicy={setPolicy} modes={modes} /> : undefined}
        controls={<NumericControls plan={numeric} modes={modes} onMode={num.onMode} onRestore={num.restore(tables)} disabled={exporting} />}
        output={
          <>
            {pdfs.length > 0 && (
              <InlineSelect<PdfExportMode>
                label="PDF："
                squeeze="first"
                value={policies[pdfs[0].fileId]?.pdfExportMode ?? "ExtractText"}
                title="提取文字：导出可还原的 .txt；单向涂黑：转为图片 PDF，不可还原"
                options={[
                  { value: "ExtractText", label: "提取文字" },
                  { value: "RasterRedact", label: "单向涂黑" },
                ]}
                onChange={(v) => pdfs.forEach((f) => setPolicy(f.fileId, { pdfExportMode: v }))}
              />
            )}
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
          label: text ? (exporting ? "正在脱敏…" : "脱敏并复制") : exporting ? "正在导出…" : "一键导出",
          onClick: () => void run(),
          busy: exporting,
          disabled: mp.busy || tone === "block" || pendingShort.length > 0,
          hint: pendingShort.length ? "请先处理顶部待确认短简称" : undefined,
        }}
      />
      {(adding || editing) && (
        <ManualTermDialog
          project
          editing={editing}
          busy={mp.busy}
          onClose={() => {
            setAdding(false);
            setEditing(null);
          }}
          onAdd={(kind, word) => void correct(editing, kind, word)}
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
          plan={plan}
          sourceId={merging.entityId}
          busy={mp.busy}
          onClose={() => setMerging(null)}
          onMerge={(targetEntityId, targetForm) =>
            void mp.update({ action: "merge_entities", sourceEntityId: merging.entityId!, targetEntityId, targetForm }).then(() => setMerging(null), editFailed)
          }
        />
      )}
      {hits && (
        <ResidueDialog
          hits={hits}
          groups={residueIndex(error)}
          title={text ? "脱敏结果里仍有原文，已拦下" : undefined}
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
            void run({ allow: next });
          }}
        />
      )}
    </div>
  );
}

/**
 * 项目导出报错：标题与说明一律原样保留后端文案（禁止前端改写标题）。
 * 映射本已保存但输出未全部发布时（detail.mappingSaved），补一句核对提示，避免重复导出。
 */
function projectExportError(e: CommandError): CommandError {
  return e.detail?.mappingSaved === true ? { ...e, message: `${e.message} 本批记录已保存，请先核对输出文件夹，不要重复导出。` } : e;
}

// ---------- 项目还原 ----------

function ProjectRestoreView({ source, preview, batchId: _batchId, queue, folder, onBack, onDone }: { source: Source; preview: DocPreviewRestoreResponse; batchId?: string; queue: string[]; folder?: FolderCtx; onBack: () => void; onDone: (s: DocSaveRestoredResponse | null, text?: TextRestored) => void }) {
  const { applyMutation, handleError } = useProject();
  const toast = useToast();
  const [outputDir, setOutputDir] = useState<string | null>(null);
  const [preserve, setPreserve] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<CommandError | null>(null);
  const [checked, setChecked] = useState<Set<string>>(new Set());
  const text = source.kind === "Text";
  const ids = validChecked(preview.report, checked);
  const risk = restoreRisk(preview.report, ids.length, text);
  const save = async () => {
    setSaving(true);
    setError(null);
    try {
      if (text) {
        // 只把用户勾选的疑似项交给本地处理组件按原位置复核后写回；未勾选的保持原样。
        const r = await api.commitRestoredText(preview.restoreSessionId, ids);
        applyMutation({ snapshot: r.snapshot, cleanupWarning: r.cleanupWarning ?? undefined });
        const copy = await copyResult(r.restoredText, false);
        onDone(null, { restoredText: r.restoredText, report: r.report, copied: copy.copied });
      } else {
        const r = await api.saveRestored({ restoreSessionId: preview.restoreSessionId, outputDir: outputDir ?? undefined, autoSuffixOnExists: true, ...(folder ? { preserveDirectoryStructure: preserve } : {}), confirmedSuspectIds: ids });
        applyMutation(r);
        onDone(r);
      }
    } catch (e) {
      const err = handleError(toCommandError(e));
      setError(err);
      toast("block", err.title);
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
          <div className="flex h-10 shrink-0 items-center gap-2 border-b border-ink-200 px-2">
            <button type="button" onClick={onBack} aria-label="返回重新选择" title="返回重新选择" className="flex h-8 w-8 shrink-0 items-center justify-center rounded-md text-ink-600 hover:bg-ink-100">
              <Icon name="arrowLeft" className="h-4 w-4" />
            </button>
            <p className="min-w-0 flex-1 truncate text-[13px] text-ink-800">
              还原：{source.kind === "File" ? baseName(source.path) : source.kind === "Files" ? `${source.paths.length} 份文件${folder ? ` · 来自文件夹「${folder.name}」` : ""}` : "粘贴的文字"}
              {queue.length > 0 && <span className="text-ink-500">（还有 {queue.length} 份）</span>}
            </p>
          </div>
        }
      />
      {error && (
        <div className="shrink-0 border-t border-ink-200 bg-white px-3 py-2">
          <ErrorNotice
            error={error}
            actions={
              error.code === "ERR_SESSION_EXPIRED" || error.code === "ERR_SUSPECT_CONFIRM_MISMATCH" ? (
                <Button size="sm" onClick={onBack}>
                  重新开始
                </Button>
              ) : undefined
            }
          />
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

function Done({ view, onNext, onNextRestore }: { view: Extract<View, { k: "maskDone" | "textDone" | "restoreDone" }>; onNext: () => void; onNextRestore: (queue: string[]) => void }) {
  const toast = useToast();
  const [copied, setCopied] = useState(view.k === "textDone" ? view.copy.copied : view.k === "restoreDone" ? (view.text?.copied ?? true) : true);
  const [notice, setNotice] = useState(view.k === "textDone" ? view.copy.notice : true);
  // 还有待核对项时直接摊开明细；多份文件先给逐份结果。
  const [showReport, setShowReport] = useState(view.k === "restoreDone" && (view.saved ?? view.text)!.report.totalSuspectCount > 0 && (view.saved?.savedFiles?.length ?? 0) <= 1);
  const [audit, setAudit] = useState(false);
  /** 只重写剪贴板，不再提交批次。 */
  const recopy = async (value: string, withNotice: boolean) => {
    const r = await copyResult(value, withNotice);
    setCopied(r.copied);
    if (r.copied) toast("ok", withNotice ? "已复制脱敏文字（含给 AI 的代号提醒）。" : "已复制。");
    else toast("block", "剪贴板未写入，请关闭占用剪贴板的程序后重试。");
  };
  let title = "";
  let sub: React.ReactNode = null;
  let stamp: { label: string; amber: boolean } = { label: "已核对", amber: false };
  let lines: React.ReactNode = null;
  let primary: React.ReactNode = null;
  if (view.k === "maskDone") {
    title = `已导出 ${view.result.exportedFiles.length} 份`;
    sub = view.result.outputRootDir ? `已按原文件夹层级输出到：${view.result.outputRootDir}` : "登记词已复查 · 改完拖回即可还原";
    lines = (
      <ul className="min-h-0 flex-1 overflow-y-auto">
        {view.result.exportedFiles.map((f) => (
          <li key={f.outputPath} className="flex min-h-9 items-center gap-2 border-b border-ink-100 px-4 py-1.5 text-[13px]">
            <Icon name="file" className="h-4 w-4 shrink-0 text-ink-500" />
            <OutputName file={f} />
            <span className="shrink-0 text-ink-500" title={f.excelRecalcNotice ? "已清空公式旧结果，打开 Excel 或 WPS 后自动重算" : undefined}>
              替换 {f.replacementCount} 处 · 金额 {f.amountProcessedCount} 处{f.excelRecalcNotice ? " · 公式待重算" : ""}
            </span>
            <FormatNote file={f} />
            {f.maskedText !== undefined && (
              <Button size="sm" variant="ghost" icon="copy" onClick={() => void recopy(f.maskedText!, true)}>
                复制给 AI
              </Button>
            )}
          </li>
        ))}
      </ul>
    );
    primary = (
      <Button variant="primary" icon="folder" onClick={() => api.openInFileManager("Path", view.result.outputRootDir ?? view.result.exportedFiles[0]?.outputPath).catch((e) => toast("block", toCommandError(e).message))}>
        打开文件夹
      </Button>
    );
  } else if (view.k === "textDone") {
    const masked = view.result.maskedText;
    title = copied ? "已脱敏并复制" : "已脱敏，复制失败，请勿粘贴原文";
    stamp = { label: "已核对", amber: !copied };
    sub = copied ? "已记入本项目 · 改完粘贴回即可还原" : null;
    lines = (
      <>
        {!copied && (
          <p className="shrink-0 border-b border-rose-200 bg-rose-50 px-4 py-1.5 text-[13px] text-rose-800" role="alert">
            剪贴板可能仍是原文。请点「重试复制」，或在下方手动全选复制。
          </p>
        )}
        <div className="min-h-0 flex-1 overflow-y-auto whitespace-pre-wrap px-4 py-2 text-[13px] leading-relaxed text-ink-700" data-selectable="true" aria-label="脱敏后的文字">
          {masked}
        </div>
      </>
    );
    primary = (
      <>
        <Button variant="primary" icon="copy" onClick={() => void recopy(masked, notice)}>
          {copied ? "再次复制" : "重试复制"}
        </Button>
        <span title="复制时附带「请保留方括号代号」提醒">
          <Checkbox checked={notice} onChange={setNotice}>
            <span className="whitespace-nowrap text-[13px]">附代号提醒</span>
          </Checkbox>
        </span>
      </>
    );
  } else {
    const s = view.saved;
    const t = view.text;
    const report = (s ?? t)!.report;
    const confirmed = report.totalConfirmedSuspectCount ?? 0;
    title = doneTitle(report, { text: !!t, copied, fileName: s?.outputFileName });
    stamp = { label: report.totalSuspectCount ? "待核对" : "已还原", amber: report.totalSuspectCount > 0 || (!!t && !copied) };
    sub = (
      <>
        {!showReport && doneStats(report)}
        {!showReport && confirmed > 0 && !report.totalSuspectCount ? `；含人工确认还原 ${confirmed} 处` : ""}
        {s?.outputRootDir && (
          <span className="mt-0.5 block truncate" title={s.outputRootDir}>
            已按原文件夹层级输出到：<span className="font-mono text-[12px] text-ink-800" data-selectable="true">{s.outputRootDir}</span>
          </span>
        )}
      </>
    );
    lines = showReport ? (
      <div className="flex min-h-0 flex-1 overflow-hidden">
        <RestoreSummary report={report} restoredText={t?.restoredText} header={null} done />
      </div>
    ) : s ? (
      <SavedFiles files={savedRows(s)} />
    ) : t ? (
      <div className="min-h-0 flex-1 overflow-y-auto whitespace-pre-wrap px-4 py-2 text-[13px] leading-relaxed text-ink-700" data-selectable="true" aria-label="还原后的文字">
        {t.restoredText}
      </div>
    ) : (
      <span className="flex-1" />
    );
    primary = (
      <>
        {s && (
          <Button variant="primary" icon="folder" onClick={() => api.openInFileManager("Path", s.outputRootDir ?? s.outputPath).catch((e) => toast("block", toCommandError(e).message))}>
            {s.outputRootDir ? "打开输出文件夹" : "打开文件夹"}
          </Button>
        )}
        {t && !copied && (
          <Button variant="primary" icon="copy" onClick={() => void recopy(t.restoredText, false)}>
            重试复制
          </Button>
        )}
        {(report.totalSuspectCount > 0 || confirmed > 0) && (
          <Button aria-expanded={showReport} onClick={() => setShowReport((v) => !v)}>
            {showReport ? "收起明细" : "查看明细"}
          </Button>
        )}
      </>
    );
  }
  const queue = view.k === "restoreDone" ? view.queue : [];
  const batch = view.k === "maskDone" || view.k === "textDone" ? view.result.batch : null;
  const outDir = view.k === "maskDone" ? (view.result.outputRootDir ?? (view.result.exportedFiles[0] ? dirName(view.result.exportedFiles[0].outputPath) : null)) : null;
  return (
    <div className="flex h-full min-h-0 flex-col gap-3 p-3">
      <section className="flex min-h-0 flex-1 flex-col border-y-[1.5px] border-ink-900 bg-white" aria-live="polite" data-gate="main">
        <div className={`shrink-0 border-b border-ink-900 px-4 pb-3 pt-4 ${stamp.amber ? "bg-amber-50" : ""}`}>
          <p className="flex items-center gap-3 font-serif text-[19px] font-bold tracking-[0.04em] text-ink-900">
            <Stamp tone={stamp.amber ? "amber" : "seal"}>{stamp.label}</Stamp>
            {title}
          </p>
          {sub && <p className="mt-2.5 text-[13px] text-ink-600">{sub}</p>}
        </div>
        {lines}
      </section>
      <div className="flex shrink-0 flex-nowrap items-center gap-2" data-gate="actionbar">
        {primary}
        <span className="flex-1" />
        {batch && (
          <Button icon="list" onClick={() => setAudit(true)} title="导出脱敏处理核对单（不含任何敏感原文）">
            导出核对单
          </Button>
        )}
        {queue.length > 0 && (
          <Button variant="primary" onClick={() => onNextRestore(queue)} title={`还有 ${queue.length} 份`}>
            还原下一份
          </Button>
        )}
        <Button onClick={onNext}>继续处理</Button>
      </div>
      {audit && batch && <AuditReportDialog batchId={batch.id} label={`${formatTime(batch.exportedAt)} 外发批次`} defaultDir={outDir} onClose={() => setAudit(false)} />}
    </div>
  );
}
