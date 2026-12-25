// 文件夹批量确认与格式筛选：只读扫描目录结构后弹出，确认后才读取文件内容。
// 双模式共用；跳过原因逐条列出相对路径，系统临时或隐藏文件合并计数。
import { useMemo, useState } from "react";
import { api, toCommandError } from "../api/client.ts";
import type { FolderSkippedFileDto, ScanFolderResponse, TaskProgress } from "../api/types.ts";
import { SKIP_LABEL, batchLimitText, countLine, formatGroups, pickedFiles, siblingName, type FormatGroup } from "../lib/files.ts";
import { baseName } from "../lib/logic.ts";
import { Button, Checkbox, Dialog, Icon, InlineSelect } from "../ui/kit.tsx";

/** 来自文件夹扫描的一批文件：后端据 root 计算相对路径并按原目录导出。 */
export type FolderCtx = { root: string; name: string };

/** 只读扫描；文件夹里没有可处理文件时也返回清单，弹窗里展开跳过原因并给「重选文件夹」。 */
export async function scanFolder(paths: string[], mode: "Quick" | "Project", taskId: string, onProgress: (p: TaskProgress) => void): Promise<ScanFolderResponse> {
  try {
    return await api.scanFolder({ paths, mode, taskId }, onProgress);
  } catch (e) {
    const err = toCommandError(e);
    if (err.code !== "ERR_FOLDER_NO_SUPPORTED_FILES") throw err;
    const skippedFiles = (Array.isArray(err.detail?.skippedFiles) ? err.detail.skippedFiles : []) as FolderSkippedFileDto[];
    return {
      folderRoot: null,
      displayRootName: paths.length === 1 ? baseName(paths[0]) : `${paths.length} 个文件夹与文件`,
      maxDepthReached: 0,
      limits: { maxFiles: 200, maxTotalBytes: 512 << 20, maxFileBytes: 128 << 20, maxDepth: 16 },
      files: [],
      formatCounts: {},
      totalSizeBytes: 0,
      skippedFiles,
      skippedTruncated: false,
      ignoredSystemFileCount: Math.max(0, Number(err.detail?.skippedCount ?? 0) - skippedFiles.length),
      exceedsBatchLimit: false,
    };
  }
}

/**
 * 底栏「输出到」：普通文件默认写回原文件夹；来自文件夹时默认「原目录旁新建文件夹」，
 * 绝不往原文件夹里混写。
 */
export function OutputSelect({ folder, suffix, outputDir, setOutputDir }: { folder?: FolderCtx | null; suffix: "脱敏" | "还原"; outputDir: string | null; setOutputDir: (d: string | null) => void }) {
  const base = folder ? { value: "source", label: "原目录旁新建文件夹" } : { value: "source", label: "原文件夹" };
  return (
    <InlineSelect
      label="输出到："
      squeeze="first"
      value={outputDir ? "custom" : "source"}
      title={outputDir ?? (folder ? `原目录旁新建「${siblingName(folder.root, suffix)}」` : "原文件所在文件夹")}
      options={[base, ...(outputDir ? [{ value: "custom", label: baseName(outputDir) }] : []), { value: "pick", label: "选择其他文件夹…" }]}
      onChange={async (v) => {
        if (v === "source") setOutputDir(null);
        else if (v === "pick") {
          const d = await api.pickFolder().catch(() => null);
          if (d) setOutputDir(d);
        }
      }}
    />
  );
}

/** 展开面板里的「按原文件夹层级结构导出」：取消勾选即平铺，需先指定一个输出文件夹。 */
export function PreserveToggle({ preserve, setPreserve, outputDir, setOutputDir }: { preserve: boolean; setPreserve: (v: boolean) => void; outputDir: string | null; setOutputDir: (d: string) => void }) {
  return (
    <div className="rounded-lg border border-ink-200 bg-white px-2.5 py-1">
      <Checkbox
        checked={preserve}
        onChange={async (v) => {
          if (v || outputDir) return setPreserve(v);
          const d = await api.pickFolder().catch(() => null);
          if (!d) return;
          setOutputDir(d);
          setPreserve(false);
        }}
      >
        <span className="text-[13px]">按原文件夹层级结构导出</span>
        <span className="block text-[12px] text-ink-500">{preserve ? "输出目录里保留原来的子文件夹。" : `全部平铺写到「${baseName(outputDir ?? "")}」根目录，同名文件自动加序号。`}</span>
      </Checkbox>
    </div>
  );
}

export function FolderDialog({
  scan,
  quick,
  onClose,
  onStart,
  onRepick,
  onToProject,
}: {
  scan: ScanFolderResponse;
  /** 极速模式：PDF 已归入跳过，并提示可切到项目模式。 */
  quick?: boolean;
  onClose: () => void;
  onStart: (paths: string[]) => void;
  onRepick: () => void;
  onToProject?: () => void;
}) {
  const groups = useMemo(() => formatGroups(scan), [scan]);
  const [on, setOn] = useState<Set<FormatGroup>>(() => new Set(groups.map((g) => g.key)));
  const files = pickedFiles(scan, on);
  const empty = scan.files.length === 0;
  const [open, setOpen] = useState(empty);
  const pdf = scan.skippedFiles.filter((f) => f.reason === "QuickModePdfSkipped");
  /** 有业务意义的跳过项逐条列出；系统临时或隐藏文件只在清单末尾合并计数。 */
  const skipped = scan.skippedFiles.length;
  const over = files.length > scan.limits.maxFiles || files.reduce((s, f) => s + f.sizeBytes, 0) > scan.limits.maxTotalBytes;
  const root = scan.folderRoot ?? scan.displayRootName;
  const toggle = (k: FormatGroup, v: boolean) =>
    setOn((s) => {
      const n = new Set(s);
      if (v) n.add(k);
      else n.delete(k);
      return n;
    });
  return (
    <Dialog
      title={`文件夹批量处理 · ${scan.displayRootName}`}
      width="max-w-2xl"
      onClose={onClose}
      footer={
        empty ? (
          <>
            <Button onClick={onClose}>取消</Button>
            <Button variant="primary" data-autofocus icon="folder" onClick={onRepick}>
              重选文件夹
            </Button>
          </>
        ) : (
          <>
            <Button onClick={onClose}>取消</Button>
            <Button variant="primary" data-autofocus disabled={!files.length || over} onClick={() => onStart(files.map((f) => f.path))}>
              扫描 {files.length} 份
            </Button>
          </>
        )
      }
    >
      <div className="space-y-3 text-[13px] text-ink-700">
        {empty ? (
          <div className="border border-amber-300 bg-amber-50 px-3 py-2" role="status">
            <p className="font-semibold text-ink-900">所选文件夹中没有可处理的文档</p>
            <p className="mt-0.5 leading-relaxed">文件夹内没有支持的文档格式，或全部文件因旧版格式、权限或安全规则被跳过。请查看跳过原因清单，或更换文件夹重试。</p>
          </div>
        ) : (
          <p>
            已扫描 {scan.maxDepthReached} 层子目录：发现 <b className="font-serif text-[15px] tabular-nums text-ink-900">{scan.files.length}</b> 份可处理文件
            {skipped > 0 && (
              <>
                ，跳过 <b className="font-serif text-[15px] tabular-nums text-ink-900">{skipped}</b> 份不支持或受限文件
              </>
            )}
            。
          </p>
        )}
        {groups.length > 0 && (
          <fieldset>
            <legend className="mb-1.5 text-ink-800">按格式筛选（共选中 {countLine(files)}）：</legend>
            <div className="flex flex-wrap gap-x-5 gap-y-1.5">
              {groups.map((g) => (
                <label key={g.key} className="flex cursor-pointer items-center gap-1.5 whitespace-nowrap text-[14px] text-ink-800">
                  <input type="checkbox" className="h-4 w-4 accent-ink-800" checked={on.has(g.key)} onChange={(e) => toggle(g.key, e.target.checked)} />
                  {g.label}
                  <span className="tabular-nums text-ink-500">{g.n}</span>
                </label>
              ))}
            </div>
          </fieldset>
        )}
        {over && (
          <p className="border border-rose-300 bg-rose-50 px-3 py-2 leading-relaxed text-rose-900" role="alert">
            <b>文件夹内待处理文件超出单批上限。</b>
            {batchLimitText(files, scan.limits)}
          </p>
        )}
        {quick && pdf.length > 0 && (
          <p className="flex flex-wrap items-center gap-x-2 border border-amber-300 bg-amber-50 px-3 py-1.5 text-amber-900">
            极速模式暂不支持 PDF（共 {pdf.length} 份），如需一并处理请切到项目模式
            {onToProject && (
              <button type="button" onClick={onToProject} className="-my-0.5 flex h-6 items-center rounded-sm font-medium text-seal-800 underline decoration-seal-200 underline-offset-4 hover:decoration-seal-700">
                转到项目处理
              </button>
            )}
          </p>
        )}
        {skipped === 0 && scan.ignoredSystemFileCount > 0 && <p className="text-ink-500">系统临时或隐藏文件（已自动忽略 {scan.ignoredSystemFileCount} 项）</p>}
        {skipped > 0 && (
          <div>
            <button type="button" aria-expanded={open} onClick={() => setOpen((v) => !v)} className="flex min-h-6 items-center gap-1 rounded-sm text-ink-800 hover:text-ink-900">
              <Icon name={open ? "chevronDown" : "chevronRight"} className="h-4 w-4" />
              已跳过 {skipped} 份文件{open ? "" : "（点此查看原因）"}
            </button>
            {open && <SkipList files={scan.skippedFiles} system={scan.ignoredSystemFileCount} truncated={scan.skippedTruncated} />}
          </div>
        )}
        {!empty && (
          <p className="border-t border-dotted border-ink-300 pt-2 leading-relaxed text-ink-600">
            输出方式：将按原文件夹层级结构输出到新目录（默认同级「{siblingName(root, "脱敏")}」，还原时为「{siblingName(root, "还原")}」），绝不修改或覆盖原文件夹中的任何文件。
          </p>
        )}
      </div>
    </Dialog>
  );
}

function SkipList({ files, system, truncated }: { files: FolderSkippedFileDto[]; system: number; truncated: boolean }) {
  return (
    <ul className="mt-1.5 max-h-40 overflow-y-auto border border-ink-300 bg-white" aria-label="跳过原因">
      {files.map((f) => (
        <li key={f.path} className="flex h-8 items-center gap-3 border-b border-dotted border-ink-300 px-3 last:border-b-0">
          <span className="min-w-0 flex-1 truncate font-mono text-[12px] text-ink-800" title={f.relativePath}>
            {f.relativePath}
          </span>
          <span className="shrink-0 whitespace-nowrap text-[12px] text-ink-600">{SKIP_LABEL[f.reason]}</span>
        </li>
      ))}
      {system > 0 && (
        <li className="flex h-8 items-center px-3 text-[12px] text-ink-500">系统临时或隐藏文件（已自动忽略 {system} 项）</li>
      )}
      {truncated && <li className="flex h-8 items-center px-3 text-[12px] text-ink-500">跳过项较多，仅列出前 {files.length} 条。</li>}
    </ul>
  );
}
