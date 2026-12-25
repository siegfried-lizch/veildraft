// 项目词表批量导入：粘贴多行或选 .txt / .csv → 预检重复与冲突 → 一次加密写入。
// 原文只在弹窗内存与本地处理组件之间传递，关闭或导入成功后随组件丢弃。
import { useState } from "react";
import { api, toCommandError } from "../api/client.ts";
import type { BulkImportPreviewResponse, BulkImportPreviewRowDto, BulkImportRowStatus, CommandError, EntityKind } from "../api/types.ts";
import { useProject } from "../app/context.tsx";
import { KIND_LABEL, VAULT_KINDS, baseName } from "../lib/logic.ts";
import { keyHint } from "../lib/shell.ts";
import { Button, Dialog, ErrorNotice, Spinner, Tabs, inputCls, useToast } from "../ui/kit.tsx";

const STATUS: Record<BulkImportRowStatus, { label: string; cls: string }> = {
  WillAdd: { label: "新增", cls: "border-emerald-300 text-emerald-800" },
  WillAppendAliases: { label: "追加别称", cls: "border-sky-200 text-sky-800" },
  SkippedDuplicate: { label: "重复跳过", cls: "border-ink-200 text-ink-500" },
  ConflictOrInvalid: { label: "冲突跳过", cls: "border-rose-200 text-rose-700" },
};
const PLACEHOLDER = "每行一条，支持直接粘贴词表或表格内容：\n华星科技有限公司\n启明投资管理有限公司,公司,启明投资;启明\n张三,人员";


export function BulkImportDialog({ onClose }: { onClose: () => void }) {
  const { applyMutation, handleError: globalError } = useProject();
  // 预检后词表版本变化只需在弹窗内「重新检查」，不必像别处改动那样锁定整个项目。
  const handleError = (e: CommandError) => (e.code === "ERR_VAULT_STALE" ? e : globalError(e));
  const toast = useToast();
  const [source, setSource] = useState<"Text" | "File">("Text");
  const [text, setText] = useState("");
  const [path, setPath] = useState<string | null>(null);
  const [kind, setKind] = useState<EntityKind>("Company");
  const [preview, setPreview] = useState<BulkImportPreviewResponse | null>(null);
  const [filter, setFilter] = useState<"all" | "ok" | "skip">("all");
  const [busy, setBusy] = useState<"check" | "commit" | null>(null);
  const [error, setError] = useState<CommandError | null>(null);
  const ready = source === "Text" ? !!text.trim() : !!path;

  const check = async () => {
    if (!ready || busy) return;
    setBusy("check");
    setError(null);
    try {
      const r = await api.previewBulkImport(source === "Text" ? { kind: "Text", text } : { kind: "File", path: path! }, kind);
      setPreview(r);
      setFilter("all");
    } catch (e) {
      setError(handleError(toCommandError(e)));
    } finally {
      setBusy(null);
    }
  };
  const commit = async () => {
    if (!preview || busy) return;
    setBusy("commit");
    setError(null);
    try {
      const r = await api.commitBulkImport(preview.importSessionId, preview.projectRevision);
      applyMutation({ snapshot: r.snapshot });
      const skipped = r.skippedDuplicateCount + r.skippedConflictCount;
      toast("ok", `已导入 ${r.addedEntityCount} 条新词条${r.appendedAliasCount ? `、补充 ${r.appendedAliasCount} 条别称` : ""}${skipped ? `，跳过 ${skipped} 条重复或冲突项` : ""}`);
      if (r.cleanupWarning) toast("warn", "词表已安全保存，旧备份暂时被占用，下次保存时自动清理。");
      onClose();
    } catch (e) {
      setError(handleError(toCommandError(e)));
    } finally {
      setBusy(null);
    }
  };
  const pick = async () => {
    const p = await api.pickFiles("GlossaryImport").catch(() => [] as string[]);
    if (p[0]) setPath(p[0]);
  };

  if (preview) {
    const s = preview.summary;
    const importable = s.willAddCount + s.willAppendAliasCount;
    const skip = (r: BulkImportPreviewRowDto) => r.status === "SkippedDuplicate" || r.status === "ConflictOrInvalid";
    const rows = preview.rows.filter((r) => (filter === "all" ? true : filter === "ok" ? !skip(r) : skip(r)));
    const stale = error?.code === "ERR_VAULT_STALE" || error?.code === "ERR_SESSION_EXPIRED";
    return (
      <Dialog
        title="批量导入 · 检查结果"
        width="max-w-2xl"
        dismissible={busy !== "commit"}
        onClose={onClose}
        footer={
          <>
            <Button disabled={!!busy} onClick={() => setPreview(null)}>
              返回修改
            </Button>
            {stale ? (
              <Button variant="primary" busy={busy === "check"} onClick={() => void check()}>
                重新检查
              </Button>
            ) : (
              <Button variant="primary" busy={busy === "commit"} disabled={!importable} onClick={() => void commit()}>
                {busy === "commit" ? "正在加密写入项目词表…" : `确认导入（共 ${importable} 项）`}
              </Button>
            )}
          </>
        }
      >
        <div className="space-y-3">
          <dl className="grid grid-cols-4 border-y-[1.5px] border-ink-900 bg-white">
            {[
              ["将新增", s.willAddCount],
              ["追加别称", s.willAppendAliasCount],
              ["重复已跳过", s.skippedDuplicateCount],
              ["冲突/无效", s.conflictCount],
            ].map(([label, n], i) => (
              <div key={label} className={`px-3 py-1.5 ${i ? "border-l border-dotted border-ink-300" : ""}`}>
                <dt className="text-[12px] text-ink-500">{label}</dt>
                <dd className={`font-serif text-[19px] font-bold tabular-nums leading-tight ${i === 3 && n ? "text-rose-700" : "text-ink-900"}`}>{n}</dd>
              </div>
            ))}
          </dl>
          {error && <ErrorNotice error={error} />}
          {!importable && <p className="border border-amber-300 bg-amber-50 px-2.5 py-1.5 text-[13px] text-amber-900">没有可新增或追加的词条（全部为重复项或格式冲突），请返回修改后再试。</p>}
          {s.shortAliasReviewCount > 0 && (
            <p className="border border-amber-300 bg-amber-50 px-2.5 py-1.5 text-[13px] text-amber-900">其中 {s.shortAliasReviewCount} 条两字以内短简称导入后会标为「待确认」，导出文件前需在摘要中核对。</p>
          )}
          <div className="flex flex-nowrap items-center gap-3">
            <Tabs
              label="检查结果筛选"
              size="sm"
              value={filter}
              onChange={setFilter}
              items={[
                { key: "all", label: "全部" },
                { key: "ok", label: "可导入" },
                {
                  key: "skip",
                  label: (
                    <span className="inline-flex items-center gap-1">
                      冲突与跳过
                      {s.conflictCount > 0 && <span className="h-1.5 w-1.5 rounded-full bg-amber-500" aria-label="有冲突" />}
                    </span>
                  ),
                },
              ]}
            />
            <span className="min-w-0 flex-1 truncate text-right text-[12px] text-ink-500">
              共 {s.totalLines} 行{preview.headerSkipped ? " · 已跳过表头" : ""}
              {preview.truncated ? ` · 仅显示前 ${preview.rows.length.toLocaleString()} 行，其余按同样规则处理` : ""}
            </span>
          </div>
          <div className="max-h-[260px] overflow-y-auto border border-ink-200 bg-white" style={{ scrollbarGutter: "stable" }}>
            <table className="w-full table-fixed text-left text-[13px]">
              <thead className="sticky top-0 bg-ink-50 text-[12px] text-ink-500">
                <tr className="h-8">
                  <th className="w-12 px-2 font-medium">行号</th>
                  <th className="w-[76px] px-2 font-medium">状态</th>
                  <th className="px-2 font-medium">原文与简称</th>
                  <th className="w-14 px-2 font-medium">类别</th>
                  <th className="w-[34%] px-2 font-medium">说明</th>
                </tr>
              </thead>
              <tbody>
                {rows.length === 0 && (
                  <tr>
                    <td colSpan={5} className="px-2 py-4 text-center text-ink-500">
                      这一类没有条目。
                    </td>
                  </tr>
                )}
                {rows.map((r) => (
                  <tr key={r.lineNumber} className="h-[34px] border-t border-dotted border-ink-300">
                    <td className="px-2 tabular-nums text-ink-500">{r.lineNumber}</td>
                    <td className="px-2">
                      <span className={`inline-block w-[60px] rounded-sm border text-center text-[12px] leading-[18px] ${STATUS[r.status].cls}`}>{STATUS[r.status].label}</span>
                    </td>
                    <td className="truncate px-2 text-ink-900" title={[r.full, ...r.aliases].join("；")}>
                      {r.full || "（空）"}
                      {r.aliases.length > 0 && <span className="text-ink-500"> · {r.aliases.join("、")}</span>}
                      {r.existingTag && <span className="ml-1.5 rounded-sm border border-seal-200 px-1 font-mono text-[11px] text-seal-700">{r.existingTag}</span>}
                    </td>
                    <td className="px-2 text-ink-700">{r.kind ? KIND_LABEL[r.kind] : "—"}</td>
                    <td className="truncate px-2 text-ink-600" title={r.reason}>
                      {r.reason}
                      {r.hasShortAliasNeedingConfirm && <span className="ml-1 text-amber-800">（短简称待确认）</span>}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </Dialog>
    );
  }

  return (
    <Dialog
      title="批量导入词条"
      width="max-w-2xl"
      onClose={onClose}
      dismissible={!busy}
      footer={
        <>
          <Button onClick={onClose} disabled={!!busy}>
            取消
          </Button>
          <Button variant="primary" busy={busy === "check"} disabled={!ready} onClick={() => void check()} title={keyHint("Ctrl+Enter")}>
            {busy === "check" ? "正在检查重复与冲突…" : "检查导入内容"}
          </Button>
        </>
      }
    >
      <div className="space-y-3">
        <div className="flex flex-wrap items-center gap-3">
          <Tabs
            label="导入方式"
            size="sm"
            value={source}
            onChange={setSource}
            items={[
              { key: "Text", label: "直接粘贴多行" },
              { key: "File", label: "导入文件" },
            ]}
          />
          <label className="ml-auto flex items-center gap-1.5 text-[13px] text-ink-600">
            默认类别
            <select className="h-8 rounded-sm border border-ink-300 bg-white pl-2 pr-6 text-[13px] text-ink-900" value={kind} onChange={(e) => setKind(e.target.value as EntityKind)}>
              {VAULT_KINDS.map((k) => (
                <option key={k} value={k}>
                  {KIND_LABEL[k]}
                </option>
              ))}
            </select>
          </label>
        </div>
        {error && <ErrorNotice error={error} />}
        {source === "Text" ? (
          <textarea
            data-autofocus
            aria-label="粘贴词表，每行一条"
            className={`${inputCls} h-[180px] resize-none font-sans leading-relaxed`}
            value={text}
            placeholder={PLACEHOLDER}
            spellCheck={false}
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
                e.preventDefault();
                void check();
              }
            }}
          />
        ) : (
          <div className="space-y-1.5">
            <div className="flex h-11 items-center gap-2 border border-ink-200 bg-white px-3 text-[13px]">
              <span className="min-w-0 flex-1 truncate text-ink-800" title={path ?? ""} data-selectable="true">
                {path ? baseName(path) : <span className="text-ink-500">尚未选择文件（支持 .txt、.csv）</span>}
              </span>
              <Button size="sm" data-autofocus onClick={() => void pick()}>
                {path ? "重新选择" : "选择 .txt 或 .csv 文件"}
              </Button>
            </div>
            <p className="text-[12px] text-ink-500">支持常见中文编码与 Excel 导出的 CSV；单次最多 5,000 行、4 MB。</p>
          </div>
        )}
        <p className="text-[12px] leading-relaxed text-ink-500">
          每行写「原文」，也可写「原文,类别,简称」；多个简称用分号或顿号隔开。导入前会先检查重复和冲突，确认后才写入加密词表。
        </p>
        {busy === "check" && (
          <p className="flex items-center gap-2 text-[13px] text-ink-600" role="status">
            <Spinner /> 正在检查重复与冲突…
          </p>
        )}
      </div>
    </Dialog>
  );
}
