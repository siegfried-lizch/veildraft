// 最近处理（本机加密暂存）：36px 紧凑行，还原 / 打开文件夹 / 转为新项目 / 删除；跨机不可解行只读。
import { useRef, useState } from "react";
import { api } from "../api/client.ts";
import type { CommandError, QuickBatchListItemDto } from "../api/types.ts";
import { useApp } from "../app/context.tsx";
import { RETENTION_LABEL, batchTitle, expiryLabel, whenLabel } from "../lib/quick.ts";
import { Dialog, Button, Icon, MenuButton, Spinner, useToast, useWindowWidth } from "../ui/kit.tsx";
import { ConfirmDialog, ConvertDialog, KeyExportDialog } from "./dialogs.tsx";
import { AuditReportDialog } from "../work/AuditReportDialog.tsx";
import { MergeDialog } from "./MergeDialog.tsx";

/** 窄窗把低频行尾操作收进「…」菜单，防止 880px 下挤压标题。 */
const WIDE_ROW = 1040;

const FOREIGN_WHY = "便携文件夹拷到另一台电脑后，原电脑生成的极速临时记录无法跨机打开。请回原电脑点击「转为新项目」设口令后跨机使用。";

export function RecentList({ items, loading, error, onRestore, onChanged }: { items: QuickBatchListItemDto[]; loading: boolean; error: CommandError | null; onRestore: (b: QuickBatchListItemDto) => void; onChanged: () => void }) {
  const { settings } = useApp();
  const toast = useToast();
  const [deleting, setDeleting] = useState<QuickBatchListItemDto | null>(null);
  const [clearing, setClearing] = useState(false);
  const [converting, setConverting] = useState<QuickBatchListItemDto | null>(null);
  const [merging, setMerging] = useState<QuickBatchListItemDto | null>(null);
  const wide = useWindowWidth() >= WIDE_ROW;
  const [keyFor, setKeyFor] = useState<QuickBatchListItemDto | null>(null);
  const [auditFor, setAuditFor] = useState<QuickBatchListItemDto | null>(null);
  const [why, setWhy] = useState(false);
  const rows = useRef<HTMLUListElement>(null);
  const now = Math.floor(Date.now() / 1000);

  const remove = async (b: QuickBatchListItemDto) => {
    try {
      const r = await api.quickDelete(b.batchId);
      toast(r.cleanupWarning ? "warn" : "ok", r.cleanupWarning ? "记录已销毁，部分文件暂时被占用，下次打开软件时会再清理。" : `已销毁临时记录 #${b.shortCode}。`);
    } catch (e) {
      toast("block", (e as CommandError).message);
    }
    setDeleting(null);
    onChanged();
  };

  return (
    <section className="flex min-h-0 flex-1 flex-col border-t-[1.5px] border-ink-900 bg-white" aria-label="最近处理">
      <div className="flex h-11 shrink-0 items-center gap-3 border-b border-ink-200 px-3">
        <h2 className="font-serif text-[15px] font-bold tracking-[0.04em] text-ink-900">最近处理（本机加密暂存）</h2>
        <span className="min-w-0 flex-1 truncate text-[12px] text-ink-500">
          {settings.memoryOnlyMode ? "公用电脑内存模式 · 关闭软件即销毁" : `默认保留 ${RETENTION_LABEL[settings.retention]}`}
        </span>
        {items.length > 0 && (
          <Button size="sm" variant="ghost" onClick={() => setClearing(true)}>
            清空全部
          </Button>
        )}
      </div>
      {loading && items.length === 0 ? (
        <p className="flex items-center gap-2 p-4 text-[13px] text-ink-500">
          <Spinner /> 正在读取最近处理…
        </p>
      ) : error ? (
        <p className="p-4 text-[13px] text-rose-700">{error.title}：{error.message}</p>
      ) : items.length === 0 ? (
        <ol className="flex flex-1 flex-nowrap items-center justify-center gap-3 px-4 text-[13px] text-ink-600" aria-label="使用步骤">
          {["拖入合同、表格或粘贴文字", "核对摘要、取消误报，一键导出", "对方或 AI 改完后拖回来，自动匹配还原"].map((s, i) => (
            <li key={s} className="flex min-w-0 items-center gap-2">
              {i > 0 && <Icon name="chevronRight" className="h-4 w-4 shrink-0 text-ink-300" />}
              <span className="flex h-5 w-5 shrink-0 items-center justify-center rounded-sm border border-ink-300 font-serif text-[13px] font-bold text-ink-800">{i + 1}</span>
              <span className="truncate">{s}</span>
            </li>
          ))}
        </ol>
      ) : (
        <ul ref={rows} className="min-h-0 flex-1 overflow-y-auto" style={{ scrollbarGutter: "stable" }} aria-label="最近处理（↑↓ 移动）">
          {items.map((b, i) => (
            <li
              key={b.batchId}
              tabIndex={i === 0 ? 0 : -1}
              onKeyDown={(e) => {
                if (e.target !== e.currentTarget || (e.key !== "ArrowDown" && e.key !== "ArrowUp")) return;
                e.preventDefault();
                const all = Array.from(rows.current?.querySelectorAll<HTMLElement>(":scope > li") ?? []);
                all[Math.max(0, Math.min(all.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))]?.focus();
              }}
              className="mx-3 flex h-9 items-center gap-2 border-b border-dotted border-ink-300 px-1 text-[13px] hover:bg-ink-50"
            >
              <Icon name={!b.decryptableOnThisHost ? "lock" : b.inputKind === "Text" ? "text" : "file"} className={`h-4 w-4 shrink-0 ${b.decryptableOnThisHost ? "text-ink-500" : "text-ink-400"}`} />
              <span className="shrink-0 rounded-sm border border-ink-300 px-1.5 font-mono text-[12px] font-semibold text-ink-700">#{b.shortCode}</span>
              <span className={`min-w-0 flex-1 truncate ${b.decryptableOnThisHost ? "text-ink-900" : "text-ink-500"}`} title={b.decryptableOnThisHost ? batchTitle(b) : FOREIGN_WHY}>
                {b.decryptableOnThisHost ? batchTitle(b) : "由其他电脑生成，本机无法解密"}
              </span>
              {b.memoryOnly && <span className="shrink-0 rounded-sm bg-amber-100 px-1.5 text-[12px] text-amber-900">仅内存</span>}
              <span className="hidden shrink-0 tabular-nums text-ink-500 min-[1000px]:inline">{whenLabel(b.createdAt, now)}</span>
              <span className="w-16 shrink-0 text-right text-ink-500">{expiryLabel(b, now)}</span>
              {/* 操作区定宽、缺项留空位：每行的时间、到期与同名操作上下对齐。 */}
              <span className={`flex shrink-0 items-center gap-0.5 ${wide ? "min-w-[347px]" : "min-w-[190px]"}`}>
                {b.decryptableOnThisHost ? (
                  <>
                    <RowButton label="还原" main onClick={() => onRestore(b)} />
                    <span className="flex w-[84px] justify-center">
                      {b.inputKind === "Files" && b.exportedPaths.length > 0 && (
                        <RowButton label="打开文件夹" onClick={() => api.openInFileManager("Path", b.exportedPaths[0]).catch((e) => toast("block", (e as CommandError).message))} />
                      )}
                    </span>
                    {wide ? (
                      <>
                        <RowButton label="并入项目" onClick={() => setMerging(b)} />
                        <RowButton label="转为新项目" onClick={() => setConverting(b)} />
                        {b.memoryOnly && !b.exportedKeyFile && <RowButton label="导出钥匙" onClick={() => setKeyFor(b)} />}
                        <MenuButton label={`#${b.shortCode} 的更多操作`} items={[{ label: "导出脱敏核对单…", onSelect: () => setAuditFor(b) }]} />
                      </>
                    ) : (
                      <MenuButton
                        label={`#${b.shortCode} 的更多操作`}
                        items={[
                          { label: "转为新项目", onSelect: () => setConverting(b) },
                          { label: "并入已有项目", onSelect: () => setMerging(b) },
                          ...(b.memoryOnly && !b.exportedKeyFile ? [{ label: "导出钥匙", onSelect: () => setKeyFor(b) }] : []),
                          { label: "导出脱敏核对单…", onSelect: () => setAuditFor(b) },
                        ]}
                      />
                    )}
                  </>
                ) : (
                  <RowButton label="查看原因" onClick={() => setWhy(true)} />
                )}
                <button
                  type="button"
                  onClick={() => setDeleting(b)}
                  title="立即销毁这条临时记录"
                  aria-label={`立即销毁临时记录 #${b.shortCode}`}
                  className="ml-auto flex h-7 w-7 items-center justify-center rounded-md text-ink-500 hover:bg-rose-50 hover:text-rose-700"
                >
                  <Icon name="trash" className="h-4 w-4" />
                </button>
              </span>
            </li>
          ))}
        </ul>
      )}
      {deleting && (
        <ConfirmDialog title={`立即销毁临时记录 #${deleting.shortCode}？`} confirm="立即销毁" onClose={() => setDeleting(null)} onConfirm={() => remove(deleting)}>
          销毁后不可恢复：这批已外发的文件将无法再自动还原。如需保留，请先「转为新项目」。
        </ConfirmDialog>
      )}
      {clearing && (
        <ConfirmDialog
          title="清空全部临时记录"
          confirm="立即销毁全部"
          onClose={() => setClearing(false)}
          onConfirm={async () => {
            try {
              const r = await api.quickClearAll("All");
              toast(r.failedCount ? "warn" : "ok", r.failedCount ? `已销毁 ${r.deletedCount} 条，另有 ${r.failedCount} 条未能删除（可能由其他电脑生成），请稍后重试。` : `已销毁全部 ${r.deletedCount} 条极速临时记录。`);
            } catch (e) {
              toast("block", (e as CommandError).message);
            }
            setClearing(false);
            onChanged();
          }}
        >
          确定立即销毁全部 {items.length} 条极速临时记录？销毁后已外发但未转为项目的文件将无法再自动还原。
        </ConfirmDialog>
      )}
      {why && (
        <Dialog title="由其他电脑生成，本机无法解密" onClose={() => setWhy(false)} footer={<Button variant="primary" data-autofocus onClick={() => setWhy(false)}>知道了</Button>}>
          <p className="text-[14px] leading-relaxed text-ink-700">{FOREIGN_WHY}</p>
        </Dialog>
      )}
      {converting && (
        <ConvertDialog
          batch={converting}
          onClose={() => setConverting(null)}
          onDone={() => {
            setConverting(null);
            onChanged();
          }}
        />
      )}
      {merging && (
        <MergeDialog
          batch={merging}
          onClose={() => {
            setMerging(null);
            onChanged();
          }}
          onConvert={() => {
            setConverting(merging);
            setMerging(null);
          }}
        />
      )}
      {auditFor && (
        <AuditReportDialog
          quick
          batchId={auditFor.batchId}
          label={`#${auditFor.shortCode}`}
          defaultDir={auditFor.exportedPaths[0] ? auditFor.exportedPaths[0].replace(/[\\/][^\\/]*$/, "") : null}
          onClose={() => setAuditFor(null)}
        />
      )}
      {keyFor && (
        <KeyExportDialog
          batch={keyFor}
          onClose={() => setKeyFor(null)}
          onDone={() => {
            setKeyFor(null);
            onChanged();
          }}
        />
      )}
    </section>
  );
}

/** 行内操作只有「还原」用朱红，其余墨色，免得整列都像主操作。 */
function RowButton({ label, onClick, main }: { label: string; onClick: () => void; main?: boolean }) {
  return (
    <button type="button" onClick={onClick} className={`h-7 whitespace-nowrap rounded-sm px-2 text-[13px] underline underline-offset-4 ${main ? "font-medium text-seal-800 decoration-seal-200 hover:bg-seal-50 hover:decoration-seal-700" : "text-ink-700 decoration-ink-300 hover:bg-ink-100 hover:text-ink-900 hover:decoration-ink-700"}`}>
      {label}
    </button>
  );
}
