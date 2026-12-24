// 极速模式弹窗：粘贴文字、选择外发批次、手动补充词条、还原钥匙导入导出、转为新项目、确认销毁。
import { useEffect, useState } from "react";
import { api } from "../api/client.ts";
import type { CommandError, EntityKind, QuickBatchListItemDto, QuickBatchMatchCandidateDto } from "../api/types.ts";
import { useApp } from "../app/context.tsx";
import { KIND_LABEL, PICK_KINDS, baseName } from "../lib/logic.ts";
import { whenLabel, type SummaryRow } from "../lib/quick.ts";
import { keyHint } from "../lib/shell.ts";
import { ProjectForm, PasswordInput } from "../project/dialogs.tsx";
import { Button, Checkbox, Dialog, ErrorNotice, Field, Notice, inputCls, useToast } from "../ui/kit.tsx";

const now = () => Math.floor(Date.now() / 1000);

/** 剪贴板为空或读取失败时，在紧凑浮层里直接粘贴或输入文字。 */
export function PasteDialog({ initial = "", title = "粘贴文字", onClose, onSubmit }: { initial?: string; title?: string; onClose: () => void; onSubmit: (text: string) => void }) {
  const [text, setText] = useState(initial);
  return (
    <Dialog
      title={title}
      onClose={onClose}
      width="max-w-2xl"
      footer={
        <>
          <Button onClick={onClose}>取消</Button>
          <Button variant="primary" disabled={!text.trim()} onClick={() => onSubmit(text)} title={keyHint("Ctrl+Enter")}>
            开始识别
          </Button>
        </>
      }
    >
      <p className="mb-2 text-[13px] text-ink-600">粘贴原文会自动识别要替换的内容；粘贴 AI 或对方改完的含代号文字，会自动匹配批次还原。</p>
      <textarea
        data-autofocus
        className={`${inputCls} h-56 resize-none font-sans leading-relaxed`}
        value={text}
        placeholder="在这里粘贴或输入文字"
        onChange={(e) => setText(e.target.value)}
        onKeyDown={(e) => {
          if ((e.metaKey || e.ctrlKey) && e.key === "Enter" && text.trim()) {
            e.preventDefault();
            onSubmit(text);
          }
        }}
      />
    </Dialog>
  );
}

const BAND = { High: "高吻合", Medium: "中吻合", Low: "低吻合" } as const;

export function PickBatchDialog({ candidates, onClose, onPick }: { candidates: QuickBatchMatchCandidateDto[]; onClose: () => void; onPick: (batchId: string) => void }) {
  const [chosen, setChosen] = useState(candidates[0]?.batch.batchId ?? "");
  return (
    <Dialog
      title="请选择这份文件对应的外发记录"
      onClose={onClose}
      width="max-w-2xl"
      footer={
        <>
          <Button onClick={onClose}>取消</Button>
          <Button variant="primary" disabled={!chosen} onClick={() => onPick(chosen)}>
            还原
          </Button>
        </>
      }
    >
      <p className="mb-3 text-[13px] leading-relaxed text-ink-600">找到多个可能对应的极速处理记录，请根据时间和文件名确认正确批次，避免把代号还原成错误的公司或人员。</p>
      <fieldset className="space-y-1.5">
        <legend className="sr-only">候选外发记录</legend>
        {candidates.map((c) => (
          <label
            key={c.batch.batchId}
            className={`flex h-10 cursor-pointer items-center gap-2.5 rounded-lg border px-3 text-[13px] ${chosen === c.batch.batchId ? "border-ink-900 bg-seal-50/60" : "border-ink-200 hover:border-ink-300"}`}
          >
            <input type="radio" name="pick-batch" className="h-4 w-4 accent-ink-800" checked={chosen === c.batch.batchId} onChange={() => setChosen(c.batch.batchId)} />
            <span className="font-mono text-[13px] font-semibold text-ink-900">#{c.batch.shortCode}</span>
            <span className="shrink-0 text-ink-500">{whenLabel(c.batch.createdAt, now())}</span>
            <span className="min-w-0 flex-1 truncate text-ink-800" title={c.batch.displayTitle}>
              {c.batch.displayTitle}
            </span>
            <span className={`shrink-0 rounded-sm px-1.5 py-px text-[12px] ${c.scoreBand === "High" ? "bg-emerald-50 text-emerald-800" : c.scoreBand === "Medium" ? "bg-amber-100 text-amber-900" : "bg-ink-100 text-ink-600"}`}>
              {BAND[c.scoreBand]} {c.similarityPercent}%
            </span>
            <span className="shrink-0 text-[12px] text-ink-500">{c.basisLabel}</span>
          </label>
        ))}
      </fieldset>
    </Dialog>
  );
}

export function ManualTermDialog({ editing, project, busy, onClose, onAdd, onDrag }: {
  editing?: SummaryRow | null;
  project?: boolean;
  busy?: boolean;
  onClose: () => void;
  onAdd: (kind: EntityKind, original: string) => void;
  /** 「去原文拖选」：关弹窗、打开该词原文抽屉并轻闪拖选提示。只在改已有且文中有命中的词时给。 */
  onDrag?: () => void;
}) {
  const [kind, setKind] = useState<EntityKind>(editing?.kind ?? "Company");
  const initial = editing?.original ?? "";
  const [text, setText] = useState(initial);
  const ok = !busy && !!text.trim() && text.trim() !== initial && !/\p{Cc}/u.test(text);
  return (
    <Dialog
      title={editing ? "修改词条" : "手动补充词条"}
      dismissible={!busy}
      onClose={onClose}
      footer={
        <>
          <Button disabled={busy} onClick={onClose}>取消</Button>
          <Button variant="primary" disabled={!ok} onClick={() => onAdd(kind, text.trim())}>
            {editing ? "保存修改" : "加入本批替换"}
          </Button>
        </>
      }
    >
      <div className="space-y-3">
        <Field label="要隐藏的原文">{(p) => <input {...p} data-autofocus className={inputCls} value={text} onChange={(e) => setText(e.target.value)} placeholder="例如：某专有名词或项目代号" />}</Field>
        {editing && editing.count > 0 && onDrag && (
          <p className="-mt-2 flex items-center gap-1 text-[12px] text-ink-500" data-drag-entry>
            只是多截或少截几个字？
            <button type="button" disabled={busy} onClick={onDrag} className="flex h-6 items-center rounded-sm px-1 font-medium text-seal-800 underline decoration-seal-200 underline-offset-4 hover:decoration-seal-700 disabled:opacity-50">
              去原文拖选
            </button>
          </p>
        )}
        <Field label="类别">
          {(p) => (
            <select {...p} className={inputCls} value={kind} onChange={(e) => setKind(e.target.value as EntityKind)}>
              {PICK_KINDS.map((k) => (
                <option key={k} value={k}>
                  {KIND_LABEL[k]}
                </option>
              ))}
            </select>
          )}
        </Field>
        <p className="text-[12px] text-ink-500">{project ? "新词将登记到项目。原词若是唯一别称会停用，历史代号仍可还原。多别称仅本批取消替换原词。" : "只对本批生效。可在词条菜单里选「总是替换」。"}</p>
      </div>
    </Dialog>
  );
}

/** 将极速批次用独立口令导出为 .vdkey 还原钥匙。 */
export function KeyExportDialog({ batch, onClose, onDone, dismissible = true }: { batch: QuickBatchListItemDto; onClose: () => void; onDone: () => void; dismissible?: boolean }) {
  const toast = useToast();
  const [pass, setPass] = useState("");
  const [pass2, setPass2] = useState("");
  const [busy, setBusy] = useState(false);
  const [tried, setTried] = useState(false);
  const [error, setError] = useState<CommandError | null>(null);
  const passErr = tried && !pass.trim() ? "请设置钥匙口令，不能只输入空格。" : tried && pass !== pass2 ? "两次输入的口令不一致，请重新核对。" : null;
  const submit = async () => {
    setTried(true);
    if (!pass.trim() || pass !== pass2) return;
    const dir = await api.pickFolder().catch(() => null);
    if (!dir) return;
    setBusy(true);
    setError(null);
    try {
      const r = await api.quickExportKey({ batchId: batch.batchId, password: pass, outputDir: dir });
      toast("ok", `已导出还原钥匙「${r.fileName}」。请与外发文件分开保存，口令另行记好。`);
      onDone();
    } catch (e) {
      setError(e as CommandError);
    } finally {
      setPass("");
      setPass2("");
      setBusy(false);
    }
  };
  return (
    <Dialog
      title={`导出批次 #${batch.shortCode} 的加密还原钥匙`}
      onClose={busy ? undefined : onClose}
      dismissible={dismissible && !busy}
      footer={
        <>
          <Button onClick={onClose} disabled={busy}>
            取消
          </Button>
          <Button variant="primary" busy={busy} onClick={submit} data-autofocus={!dismissible || undefined}>
            选位置导出
          </Button>
        </>
      }
    >
      <div className="space-y-3">
        <p className="text-[13px] leading-relaxed text-ink-600">钥匙文件用您设置的口令加密，可在其他电脑或软件重启后用「导入还原钥匙」还原这一批外发文件。软件从不覆盖已有文件。</p>
        {error && <ErrorNotice error={error} />}
        <Field label="钥匙口令" error={passErr}>
          {(p) => <PasswordInput fieldProps={p} value={pass} onChange={setPass} placeholder="请设置钥匙口令" autoFocus={dismissible} />}
        </Field>
        <Field label="确认口令">{(p) => <PasswordInput fieldProps={p} value={pass2} onChange={setPass2} placeholder="请再次输入" />}</Field>
      </div>
    </Dialog>
  );
}

export function KeyImportDialog({ onClose, onDone }: { onClose: () => void; onDone: (b: QuickBatchListItemDto) => void }) {
  const [path, setPath] = useState<string | null>(null);
  const [pass, setPass] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<CommandError | null>(null);
  useEffect(() => {
    void api.pickFiles("QuickKeyFile").then((p) => setPath(p[0] ?? null), () => undefined);
  }, []);
  const submit = async () => {
    if (!path || !pass) return;
    setBusy(true);
    setError(null);
    try {
      const r = await api.quickImportKey({ path, password: pass });
      onDone(r.batch);
    } catch (e) {
      setError(e as CommandError);
    } finally {
      setPass("");
      setBusy(false);
    }
  };
  return (
    <Dialog
      title="导入还原钥匙"
      onClose={busy ? undefined : onClose}
      dismissible={!busy}
      footer={
        <>
          <Button onClick={onClose} disabled={busy}>
            取消
          </Button>
          <Button variant="primary" busy={busy} disabled={!path || !pass} onClick={submit}>
            导入并还原
          </Button>
        </>
      }
    >
      <form
        className="space-y-3"
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <p className="text-[13px] leading-relaxed text-ink-600">导入的钥匙只在本次运行的内存中生效，关闭软件后自动清除，不会写入磁盘。</p>
        {error && <ErrorNotice error={error} />}
        <div className="flex items-center gap-2 rounded-lg border border-ink-200 bg-ink-50 px-3 py-2 text-[13px]">
          <span className="min-w-0 flex-1 truncate" data-selectable="true" title={path ?? ""}>
            {path ? baseName(path) : "尚未选择钥匙文件（.vdkey）"}
          </span>
          <Button size="sm" onClick={() => api.pickFiles("QuickKeyFile").then((p) => p[0] && setPath(p[0]), () => undefined)}>
            {path ? "重新选择" : "选择文件"}
          </Button>
        </div>
        <Field label="钥匙口令">{(p) => <PasswordInput fieldProps={p} value={pass} onChange={setPass} placeholder="请输入导出钥匙时设置的口令" autoFocus />}</Field>
        <button type="submit" hidden />
      </form>
    </Dialog>
  );
}

/** 一键「转为新项目」：复用新建项目字段，必经恢复码强保管，成功后进入项目模式。 */
export function ConvertDialog({ batch, onClose, onDone }: { batch: QuickBatchListItemDto; onClose: () => void; onDone: () => void }) {
  const { setSnapshot, setMode, setProjectTab } = useApp();
  const toast = useToast();
  const [names, setNames] = useState<string[]>([]);
  const [removeAfter, setRemoveAfter] = useState(true);
  useEffect(() => {
    api.listProjects().then((r) => setNames(r.projects.map((p) => p.dirName)), () => undefined);
  }, []);
  const d = new Date();
  const fallback = `极速转存_${d.getFullYear()}${String(d.getMonth() + 1).padStart(2, "0")}${String(d.getDate()).padStart(2, "0")}`;
  const initial = batch.inputKind === "Files" && batch.decryptableOnThisHost ? batch.displayTitle.replace(/\.[^.]+$/, "") : fallback;
  return (
    <ProjectForm
      title={`将批次 #${batch.shortCode} 转为加密项目`}
      intro={<Notice tone="brand">原批次内的代号（如 [公司A]、[人员A]）将原样继承，已经发出去的文件以后在项目里照样可以还原。</Notice>}
      existing={names}
      initialName={initial}
      submitLabel="转为项目"
      extra={
        <Checkbox checked={removeAfter} onChange={setRemoveAfter}>
          转换后删除临时记录
        </Checkbox>
      }
      onSubmit={async (req) => {
        const r = await api.quickConvert({ ...req, batchId: batch.batchId, deleteQuickBatchAfterConvert: removeAfter });
        if (r.quickDeleteWarning) toast("warn", "项目已创建，但原极速临时记录未能删除，可在最近处理里手动删除。");
        if (r.rememberWarning) toast("warn", "项目已创建，但本机记住口令失败；下次请手动输入主口令解锁。");
        return r;
      }}
      onClose={onClose}
      onDone={(r) => {
        setSnapshot(r.snapshot);
        setMode("project");
        setProjectTab("work");
        onDone();
      }}
    />
  );
}

export function ConfirmDialog({ title, children, confirm, danger = true, onClose, onConfirm }: { title: string; children: React.ReactNode; confirm: string; danger?: boolean; onClose: () => void; onConfirm: () => Promise<void> | void }) {
  const [busy, setBusy] = useState(false);
  return (
    <Dialog
      title={title}
      tone={danger ? "danger" : undefined}
      onClose={busy ? undefined : onClose}
      footer={
        <>
          <Button data-autofocus onClick={onClose} disabled={busy}>
            取消
          </Button>
          <Button
            variant={danger ? "danger" : "secondary"}
            busy={busy}
            onClick={async () => {
              setBusy(true);
              try {
                await onConfirm();
              } finally {
                setBusy(false);
              }
            }}
          >
            {confirm}
          </Button>
        </>
      }
    >
      <div className="text-[14px] leading-relaxed text-ink-700">{children}</div>
    </Dialog>
  );
}
