// 极速批次「并入已有项目」：选项目并解锁 → 词条比对与冲突逐条处置 → 并入。
// 默认处置一律是保护目标项目现有映射；冲突未逐条选定前不能提交。口令只经解锁面板传递，提交后立即清空。
import { useCallback, useEffect, useState } from "react";
import { api, toCommandError } from "../api/client.ts";
import type { CommandError, ProjectListItemDto, QuickBatchListItemDto, QuickMergeConflictAction, QuickMergeConflictDto, QuickMergePreviewResponse } from "../api/types.ts";
import { useApp } from "../app/context.tsx";
import { KIND_LABEL } from "../lib/logic.ts";
import { UnlockPanel } from "../project/dialogs.tsx";
import { Button, Checkbox, Dialog, ErrorNotice, Icon, Spinner, inputCls, useToast } from "../ui/kit.tsx";

/** 并入流程的人话报错。 */
/** 冲突处置项的人话说明。 */
export function actionText(c: QuickMergeConflictDto, a: QuickMergeConflictAction): { label: string; desc: string } {
  const rec = a === c.recommendedAction ? "（推荐）" : "";
  switch (a) {
    case "KeepTargetMapping":
      return { label: `保留原归属${rec}`, desc: `“${c.conflictTerm}”继续归属「${c.targetFull ?? ""}」，本次仅并入「${c.incomingFull}」全称` };
    case "RetireTargetAndUseIncoming":
      return { label: `改用极速归属${rec}`, desc: `停用「${c.targetFull ?? ""}」（其旧代号仍保留用于还原旧文件），将“${c.conflictTerm}”改挂到「${c.incomingFull}」` };
    case "SkipIncomingEntity":
      return { label: `暂不并入${rec}`, desc: `不把「${c.incomingFull}」写入项目词表，仅保留本批次外发文件的还原能力` };
    case "KeepTargetAllowlist":
      return { label: `保持放行${rec}`, desc: "不将该词加入活跃替换词表" };
    case "RemoveFromProjectAllowlist":
      return { label: `改为替换${rec}`, desc: "从该项目「总是放行」移除，后续脱敏按新代号替换" };
  }
}

export function MergeDialog({ batch, onClose, onConvert }: { batch: QuickBatchListItemDto; onClose: () => void; /** 本机没有项目时改走「转为新项目」。 */ onConvert: () => void }) {
  const { snapshot, applyMutation, handleError, setMode, setProjectTab, bumpQuick } = useApp();
  // 比对后目标项目版本变化只需「重新比对」，不锁定项目；其他会话类错误交统一处理。
  const fail = (e: unknown) => {
    const err = toCommandError(e);
    setError(err.code === "ERR_VAULT_STALE" ? err : handleError(err));
  };
  const toast = useToast();
  const [projects, setProjects] = useState<ProjectListItemDto[] | null>(null);
  const [chosen, setChosen] = useState<string | null>(null);
  const [preview, setPreview] = useState<QuickMergePreviewResponse | null>(null);
  const [choice, setChoice] = useState<Record<string, QuickMergeConflictAction>>({});
  const [note, setNote] = useState("");
  const [removeAfter, setRemoveAfter] = useState(true);
  const [busy, setBusy] = useState<"compare" | "merge" | null>(null);
  const [error, setError] = useState<CommandError | null>(null);

  const list = useCallback(async () => {
    try {
      const r = (await api.listProjects()).projects;
      // 已解锁的项目排最前。
      setProjects([...r].sort((a, b) => Number(b.isActive) - Number(a.isActive)));
      setChosen((c) => c ?? r.find((p) => p.isActive)?.dirName ?? r[0]?.dirName ?? null);
    } catch (e) {
      setError(toCommandError(e));
      setProjects([]);
    }
  }, []);
  useEffect(() => {
    void list();
  }, [list]);

  const compare = async () => {
    setBusy("compare");
    setError(null);
    try {
      const r = await api.quickPreviewMerge(batch.batchId);
      setPreview(r);
      setChoice(Object.fromEntries(r.conflicts.map((c) => [c.conflictId, c.recommendedAction])));
      setNote(r.defaultRecipientNote || `并自极速 #${batch.shortCode} · ${batch.displayTitle}`);
    } catch (e) {
      fail(e);
    } finally {
      setBusy(null);
    }
  };
  const merge = async () => {
    if (!preview) return;
    setBusy("merge");
    setError(null);
    try {
      const r = await api.quickMerge({
        mergePreviewId: preview.mergePreviewId,
        batchId: batch.batchId,
        expectedRevision: preview.targetProjectRevision,
        conflictResolutions: preview.conflicts.map((c) => ({ conflictId: c.conflictId, action: choice[c.conflictId] })),
        recipientNote: note.trim() || undefined,
        deleteQuickBatchAfterMerge: removeAfter,
      });
      applyMutation(r);
      toast("ok", `已将极速批次 #${r.mergedFromShortCode} 并入项目「${preview.targetProjectName}」（复用 ${r.reusedEntityCount} 条、新增 ${r.addedEntityCount} 条），该批次外发文件可在本项目直接还原。`);
      if (r.quickDeleteWarning) toast("warn", "已成功并入项目，但原极速临时记录未能立即删除，可在极速「最近处理」中手动销毁。");
      bumpQuick();
      setMode("project");
      setProjectTab("work");
      onClose();
    } catch (e) {
      fail(e);
    } finally {
      setBusy(null);
    }
  };

  const title = `将极速记录 #${batch.shortCode} 并入已有项目`;
  if (projects && projects.length === 0 && !error) {
    return (
      <Dialog
        title={title}
        onClose={onClose}
        footer={
          <>
            <Button onClick={onClose}>取消</Button>
            <Button variant="primary" data-autofocus onClick={onConvert}>
              转为新项目
            </Button>
          </>
        }
      >
        <p className="text-[14px] leading-relaxed text-ink-700">本机还没有已创建的加密项目。您可以先将这条记录「转为新项目」，以后其他极速批次就可以并入该项目。</p>
      </Dialog>
    );
  }

  if (preview) {
    const s = preview.summary;
    const stale = error?.code === "ERR_VAULT_STALE" || error?.code === "ERR_SESSION_EXPIRED";
    const complete = preview.conflicts.every((c) => choice[c.conflictId]);
    return (
      <Dialog
        title={title}
        width="max-w-2xl"
        dismissible={busy !== "merge"}
        onClose={onClose}
        footer={
          <>
            <Button disabled={!!busy} onClick={() => setPreview(null)}>
              上一步
            </Button>
            <Button disabled={!!busy} onClick={onClose}>
              取消
            </Button>
            {stale ? (
              <Button variant="primary" busy={busy === "compare"} onClick={() => void compare()}>
                重新比对
              </Button>
            ) : (
              <Button variant="primary" busy={busy === "merge"} disabled={!complete} onClick={() => void merge()}>
                {busy === "merge" ? "正在加密写入项目…" : `确认并入项目「${preview.targetProjectName}」`}
              </Button>
            )}
          </>
        }
      >
        <div className="space-y-3">
          <dl className="grid grid-cols-3 border-y-[1.5px] border-ink-900 bg-white">
            {[
              ["复用已有词条", s.reusedEntityCount],
              ["新增词条", s.addedEntityCount],
              ["需确认冲突", s.conflictCount],
            ].map(([label, n], i) => (
              <div key={label} className={`px-3 py-1.5 ${i ? "border-l border-dotted border-ink-300" : ""}`}>
                <dt className="text-[12px] text-ink-500">{label}</dt>
                <dd className={`font-serif text-[19px] font-bold tabular-nums leading-tight ${i === 2 && n ? "text-amber-800" : "text-ink-900"}`}>{n}</dd>
              </div>
            ))}
          </dl>
          {error && <ErrorNotice error={error} />}
          {preview.conflicts.length === 0 ? (
            <p className="border border-emerald-300 bg-emerald-50 px-2.5 py-1.5 text-[13px] text-emerald-800">
              未发现简称或放行规则冲突。并入后将新增 {s.addedEntityCount} 个词条、复用 {s.reusedEntityCount} 个已有词条，并保留本批次外发文件的还原对照。
            </p>
          ) : (
            <>
              <p className="border border-amber-300 bg-amber-50 px-2.5 py-1.5 text-[13px] text-amber-900">
                发现 {preview.conflicts.length} 处与目标项目不一致的词条，请逐条选择处理方式（默认优先保护目标项目现有映射，不破坏历史还原）：
              </p>
              <div className="border-y border-ink-200 bg-white">
                {preview.conflicts.map((c) => (
                  <ConflictBlock key={c.conflictId} c={c} value={choice[c.conflictId]} onChange={(a) => setChoice((x) => ({ ...x, [c.conflictId]: a }))} />
                ))}
              </div>
            </>
          )}
          {s.shortAliasReviewCount > 0 && <p className="text-[12px] text-amber-800">其中 {s.shortAliasReviewCount} 条两字以内短简称并入后会标为「待确认」，下次导出前需在摘要中核对。</p>}
          <label className="flex items-center gap-2 text-[13px] text-ink-700">
            <span className="shrink-0">外发记录备注</span>
            <input className={`${inputCls} h-8 min-w-0 flex-1 text-[13px]`} value={note} onChange={(e) => setNote(e.target.value)} />
          </label>
          <Checkbox checked={removeAfter} onChange={setRemoveAfter}>
            并入后删除临时记录
          </Checkbox>
        </div>
      </Dialog>
    );
  }

  const target = projects?.find((p) => p.dirName === chosen) ?? null;
  const ready = !!target && target.isActive && snapshot?.dirName === target.dirName;
  return (
    <Dialog
      title={title}
      width="max-w-2xl"
      onClose={onClose}
      dismissible={!busy}
      footer={
        <>
          <Button onClick={onClose} disabled={!!busy}>
            取消
          </Button>
          <Button variant="primary" busy={busy === "compare"} disabled={!ready} onClick={() => void compare()}>
            比对词条
          </Button>
        </>
      }
    >
      <div className="space-y-3">
        <p className="border border-sky-200 bg-sky-50 px-2.5 py-1.5 text-[13px] leading-relaxed text-sky-900">
          已存在的原文会直接复用目标项目的既有代号，新词条顺延分配新代号；目标项目以往外发的文件还原不受任何影响，这批极速外发文件并入后也可在目标项目中直接还原。
        </p>
        {error && <ErrorNotice error={error} />}
        {!projects ? (
          <p className="flex items-center gap-2 text-[13px] text-ink-500">
            <Spinner /> 正在读取本机项目…
          </p>
        ) : (
          <fieldset className="max-h-[180px] overflow-y-auto border border-ink-200 bg-white" style={{ scrollbarGutter: "stable" }}>
            <legend className="sr-only">选择目标项目</legend>
            {projects.map((p) => {
              const unlocked = p.isActive && snapshot?.dirName === p.dirName;
              return (
                <label key={p.dirName} className={`flex h-9 cursor-pointer items-center gap-2.5 border-b border-dotted border-ink-300 px-3 text-[13px] last:border-b-0 ${chosen === p.dirName ? "bg-seal-50" : "hover:bg-ink-50"}`}>
                  <input type="radio" name="merge-target" data-autofocus={chosen === p.dirName || undefined} className="h-4 w-4 accent-ink-800" checked={chosen === p.dirName} onChange={() => setChosen(p.dirName)} />
                  <Icon name={unlocked ? "unlock" : "lock"} className={`h-4 w-4 shrink-0 ${unlocked ? "text-seal-700" : "text-ink-400"}`} />
                  <span className="min-w-0 flex-1 truncate font-medium text-ink-900">{p.dirName}</span>
                  {unlocked && <span className="shrink-0 rounded-sm border border-emerald-300 px-1.5 text-[12px] leading-[18px] text-emerald-800">当前已解锁</span>}
                </label>
              );
            })}
          </fieldset>
        )}
        {target && !ready && (
          <div className="border-t border-ink-200 pt-3">
            <p className="mb-2 text-[13px] font-medium text-ink-800">解锁「{target.dirName}」后继续</p>
            <UnlockPanel
              key={target.dirName}
              item={target}
              embedded
              onChanged={() => void list()}
              note={snapshot && snapshot.dirName !== target.dirName ? <p className="text-[12px] text-ink-500">解锁「{target.dirName}」将先锁定当前已打开的「{snapshot.name}」。</p> : undefined}
            />
          </div>
        )}
      </div>
    </Dialog>
  );
}

function ConflictBlock({ c, value, onChange }: { c: QuickMergeConflictDto; value?: QuickMergeConflictAction; onChange: (a: QuickMergeConflictAction) => void }) {
  const alias = c.kind === "AliasTargetConflict";
  return (
    <fieldset className="border-b border-dotted border-ink-300 px-3 py-2.5 last:border-b-0">
      <legend className="float-left mb-1.5 w-full font-serif text-[14px] font-bold text-ink-900 [overflow-wrap:anywhere]">{alias ? `简称“${c.conflictTerm}”归属冲突` : `词条“${c.conflictTerm}”在目标项目放行名单中`}</legend>
      {alias && (
        <dl className="clear-both mb-2 grid grid-cols-2 gap-2 text-[12px] [overflow-wrap:anywhere]">
          <div className="border border-ink-200 px-2 py-1">
            <dt className="text-ink-500">极速记录中指向</dt>
            <dd className="text-ink-900">
              {c.incomingFull}（{KIND_LABEL[c.incomingKind]}）
            </dd>
          </div>
          <div className="border border-ink-200 px-2 py-1">
            <dt className="text-ink-500">目标项目已指向</dt>
            <dd className="text-ink-900">
              {c.targetFull}
              {c.targetTag && <span className="ml-1 font-mono text-seal-700">{c.targetTag}</span>}
            </dd>
          </div>
        </dl>
      )}
      <div className="clear-both space-y-1">
        {c.allowedActions.map((a) => {
          const t = actionText(c, a);
          return (
            <label key={a} className="flex cursor-pointer items-start gap-2 text-[13px]">
              <input type="radio" name={`conflict-${c.conflictId}`} className="mt-[3px] h-4 w-4 shrink-0 accent-ink-800" checked={value === a} onChange={() => onChange(a)} />
              <span className="min-w-0 [overflow-wrap:anywhere]">
                <span className="font-medium text-ink-900">{t.label}</span>
                <span className="block text-[12px] text-ink-500">{t.desc}</span>
              </span>
            </label>
          );
        })}
      </div>
    </fieldset>
  );
}
