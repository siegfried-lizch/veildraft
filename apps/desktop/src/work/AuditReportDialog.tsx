// 「脱敏处理核对单」导出轻弹窗：双模式共用。核对单只记处理时间、文件清单、
// 类别统计、代号清单、风险处置与残留核验结论；本地处理组件写出前做零原文自检，命中即中止。
import { useState } from "react";
import { api, toCommandError } from "../api/client.ts";
import type { AuditReportFormat, CommandError, ExportAuditReportResponse } from "../api/types.ts";
import { Button, Dialog, ErrorNotice, Spinner, Stamp } from "../ui/kit.tsx";

const LEGACY = "该批次由早期版本生成，未保存单文件级风险处置明细，其余指纹、代号与金额模式信息完整有效。";

/** 核对单导出错误的人话。 */
export function auditError(e: CommandError): CommandError {
  switch (e.code) {
    case "ERR_REPORT_CONTAINS_SENSITIVE_ORIGINALS":
      return { ...e, message: "核对单自检发现疑似原文残留，已阻止写出。生成的核对单内容未能通过零原文自检，为防敏感信息外泄已中止导出。请检查项目名或外发备注后重试。" };
    case "ERR_IO_FAILED":
    case "ERR_INVALID_INPUT":
      return { ...e, message: "未能保存核对单。目标文件夹没有写入权限或磁盘空间不足，请更换保存位置后重试。" };
    case "ERR_QUICK_BATCH_NOT_FOUND":
    case "ERR_QUICK_BATCH_UNDECRYPTABLE_FOREIGN_HOST":
      return { ...e, message: "找不到该处理记录。这条极速记录可能已到期销毁或无法在本机解密，无法导出核对单。" };
    default:
      return e;
  }
}

/** 保存位置行：显示当前目录，「更改…」走系统文件夹选择框。 */
export function SaveLocation({ dir, fallback, onChange, disabled }: { dir: string | null; fallback: string; onChange: (d: string) => void; disabled?: boolean }) {
  return (
    <div className="flex items-center gap-2 text-[13px]">
      <span className="shrink-0 text-ink-700">保存位置：</span>
      <span className={`min-w-0 flex-1 truncate rounded-sm border border-ink-300 bg-white px-2 py-1 ${dir ? "font-mono text-[12px] text-ink-800" : "text-ink-500"}`} title={dir ?? fallback}>
        {dir ?? fallback}
      </span>
      <Button
        size="sm"
        disabled={disabled}
        onClick={async () => {
          const d = await api.pickFolder().catch(() => null);
          if (d) onChange(d);
        }}
      >
        {dir ? "更改…" : "选择…"}
      </Button>
    </div>
  );
}

export function AuditReportDialog({ quick, batchId, label, defaultDir, onClose }: { quick?: boolean; batchId: string; label: string; defaultDir: string | null; onClose: () => void }) {
  const [format, setFormat] = useState<AuditReportFormat>("Markdown");
  const [dir, setDir] = useState<string | null>(defaultDir);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<CommandError | null>(null);
  const [done, setDone] = useState<ExportAuditReportResponse | null>(null);
  const run = async () => {
    if (!dir) return;
    setBusy(true);
    setError(null);
    try {
      const req = { batchId, format, outputDir: dir, autoSuffixOnExists: true };
      setDone(await (quick ? api.exportQuickAuditReport(req) : api.exportProjectAuditReport(req)));
    } catch (e) {
      setError(auditError(toCommandError(e)));
    } finally {
      setBusy(false);
    }
  };
  if (done) {
    return (
      <Dialog
        title="已导出脱敏处理核对单"
        onClose={onClose}
        footer={
          <>
            <Button icon="folder" onClick={() => void api.openInFileManager("Path", done.outputPath).catch(() => undefined)}>
              打开文件夹
            </Button>
            <Button variant="primary" data-autofocus onClick={onClose}>
              完成
            </Button>
          </>
        }
      >
        <div className="flex items-start gap-3" role="status">
          <Stamp>已核对</Stamp>
          <div className="min-w-0 text-[13px] leading-relaxed text-ink-700">
            <p>
              已导出脱敏处理核对单（<span className="font-mono text-[12px] text-ink-900">{done.fileName}</span>），经复查不含任何敏感原文。
            </p>
            <p className="mt-1 truncate font-mono text-[12px] text-ink-500" title={done.outputPath} data-selectable="true">
              {done.outputPath}
            </p>
            {done.isLegacyBatchSummary && <p className="mt-2 border border-amber-300 bg-amber-50 px-2.5 py-1.5 text-[12px] text-amber-900">{LEGACY}</p>}
          </div>
        </div>
      </Dialog>
    );
  }
  const ext = format === "Markdown" ? "md" : "txt";
  return (
    <Dialog
      title="导出脱敏处理核对单"
      onClose={busy ? undefined : onClose}
      dismissible={!busy}
      footer={
        <>
          <Button onClick={onClose} disabled={busy}>
            取消
          </Button>
          <Button variant="primary" data-autofocus busy={busy} disabled={!dir} onClick={() => void run()}>
            {busy ? "正在生成…" : "导出核对单"}
          </Button>
        </>
      }
    >
      <div className="space-y-3 text-[13px] leading-relaxed text-ink-700">
        <p>生成一份可用于项目底稿留痕的脱敏处理核对单，仅记录处理时间、文件清单、类别替换统计、代号清单、风险处置与残留核验结论（{label}）。</p>
        <p className="border border-ink-300 bg-white px-3 py-2">
          <b className="text-ink-900">安全承诺：</b>核对单默认绝不含任何未脱敏敏感原文，也不含金额缩放倍数；文件名或备注里若出现已脱敏词条，会自动替换为对应代号并通过复查后才写出。
        </p>
        <fieldset>
          <legend className="mb-1 text-ink-800">导出格式：</legend>
          {(
            [
              ["Markdown", "Markdown 文档 (.md)", "排版清晰，便于归档与转 PDF"],
              ["Text", "纯文本 (.txt)", "通用记事本与内控系统均可直接打开"],
            ] as const
          ).map(([v, name, why]) => (
            <label key={v} className="flex min-h-8 cursor-pointer items-center gap-2">
              <input type="radio" name="audit-format" className="h-4 w-4 accent-ink-800" checked={format === v} onChange={() => setFormat(v)} />
              <span className="text-[14px] text-ink-900">{name}</span>
              <span className="text-ink-500">— {why}</span>
            </label>
          ))}
        </fieldset>
        <SaveLocation dir={dir} fallback="请选择保存核对单的文件夹" onChange={setDir} disabled={busy} />
        <p className="text-ink-500">
          文件名预览：<span className="font-mono text-[12px] text-ink-800">脱敏处理核对单_{batchId.slice(0, 8)}.{ext}</span>（同名时自动加序号）
        </p>
        {busy && (
          <p className="flex items-center gap-2 text-ink-700" role="status">
            <Spinner className="h-4 w-4 text-seal-700" /> 正在生成并复查合规核对单…
          </p>
        )}
        {error && <ErrorNotice error={error} />}
      </div>
    </Dialog>
  );
}
