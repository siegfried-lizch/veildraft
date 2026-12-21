// 项目加密交接包（.veildraft-pack）导出与两步导入。
// 口令只在提交时交给本地处理组件，提交后立即从界面状态清空；交接包不含本机记密凭据或纸面恢复码。
import { useState } from "react";
import { api, newTaskId, toCommandError } from "../api/client.ts";
import type { CommandError, PackConflictStrategy, PackLocalPasswordMode, PackPasswordMode, VaultExportPackResponse, VaultImportPackResponse, VaultInspectPackResponse } from "../api/types.ts";
import { useApp } from "../app/context.tsx";
import { baseName, dirNameProblem, formatTime, passwordProblem } from "../lib/logic.ts";
import { Button, Checkbox, Dialog, ErrorNotice, Field, Icon, Spinner, Stamp, inputCls } from "../ui/kit.tsx";
import { SaveLocation } from "../work/AuditReportDialog.tsx";
import { PasswordInput, RecoveryDialog } from "./dialogs.tsx";

/** 交接口令：不能为空，也不能把恢复码当口令。 */
export function packPasswordProblem(pass: string, confirm?: string): string | null {
  if (!pass.trim() || pass.trim().toUpperCase().startsWith("AGE-SECRET-KEY-")) return "请设置口令，不要把恢复码填作口令";
  if (confirm !== undefined && pass !== confirm) return "两次输入的交接口令不一致";
  return null;
}

/** 交接包错误的人话。 */
export function packError(e: CommandError, step: "export" | "inspect" | "import"): CommandError {
  switch (e.code) {
    case "ERR_CRYPTO_UNLOCK_FAILED":
      if (step === "inspect") return { ...e, message: "交接口令不正确或交接包已损坏。请核对大小写与输入法后重新输入；若仍无法打开，请让发送方重新导出交接包。" };
      if (step === "export") return { ...e, message: "当前主口令不正确。请核对大小写与输入法后重新输入本项目主口令，或改用独立交接口令。" };
      return { ...e, message: "原项目主口令不正确。覆盖前需要验证本机同名项目的当前主口令。请核对后重新输入，或改为「另存为新项目」。" };
    case "ERR_PACK_INVALID_OR_UNSUPPORTED":
      return { ...e, message: "无法识别这份交接包。文件不是有效的素稿交接包、在传输中已损坏，或由更高版本的素稿生成。请确认文件完整或升级软件后再试。" };
    case "ERR_PACK_OVERWRITE_REQUIRES_AUTH":
      return { ...e, message: "覆盖已有项目前需要先验证身份。为防止误覆盖本机已有对照表，请勾选确认覆盖并输入原项目当前主口令，或改为「另存为新项目」。" };
    case "ERR_SESSION_EXPIRED":
      return { ...e, message: "本次交接包核对已失效。页面停留过久或项目状态已变更，请重新选择交接包文件并输入交接口令。" };
    case "ERR_OUTPUT_EXISTS":
      return { ...e, message: "目标位置已有同名交接包。请更换保存位置，或允许软件自动加序号另存。" };
    case "ERR_CONFLICT":
      return { ...e, message: "本机已有同名项目文件夹。请换一个新项目文件夹名后再导入。" };
    case "ERR_INVALID_INPUT":
      return { ...e, message: step === "export" ? "请设置交接口令并选择一个可写入的保存位置，不要把恢复码填作口令。" : "请检查口令与项目文件夹名，不要把恢复码填作口令。" };
    default:
      return e;
  }
}

export function ExportPackDialog({ dirName, name, onClose }: { dirName: string; name: string; onClose: () => void }) {
  const [mode, setMode] = useState<PackPasswordMode>("DedicatedPassphrase");
  const [pass, setPass] = useState("");
  const [pass2, setPass2] = useState("");
  const [master, setMaster] = useState("");
  const [dir, setDir] = useState<string | null>(null);
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<CommandError | null>(null);
  const [done, setDone] = useState<VaultExportPackResponse | null>(null);
  const dedicated = mode === "DedicatedPassphrase";
  const passErr = tried && dedicated ? packPasswordProblem(pass, pass2) : null;
  const masterErr = tried && !dedicated && !master.trim() ? "请输入本项目当前主口令" : null;
  const submit = async () => {
    setTried(true);
    if (!dir || (dedicated ? packPasswordProblem(pass, pass2) : !master.trim())) return;
    setBusy(true);
    setError(null);
    try {
      setDone(await api.exportProjectPack({ taskId: newTaskId("pack"), passwordMode: mode, password: dedicated ? pass : master, outputDir: dir, autoSuffixOnExists: true }));
      setPass("");
      setPass2("");
    } catch (e) {
      setError(packError(toCommandError(e), "export"));
    } finally {
      setMaster("");
      setBusy(false);
    }
  };
  if (done) {
    return (
      <Dialog
        title={`已导出加密交接包 · ${name}`}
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
              已加密写出 <span className="font-mono text-[12px] text-ink-900">{done.fileName}</span>（{done.entityCount} 个词条 · {done.batchCount} 批外发记录）。
            </p>
            <p className="mt-1 truncate font-mono text-[12px] text-ink-500" title={done.outputPath} data-selectable="true">
              {done.outputPath}
            </p>
            <p className="mt-2 text-ink-600">请将加密包文件与交接口令分两个渠道发给同事（如邮件发包、电话报口令）。</p>
          </div>
        </div>
      </Dialog>
    );
  }
  return (
    <Dialog
      title={`导出项目加密交接包 · ${name}`}
      width="max-w-xl"
      onClose={busy ? undefined : onClose}
      dismissible={!busy}
      footer={
        <>
          <Button onClick={onClose} disabled={busy}>
            取消
          </Button>
          <Button variant="primary" busy={busy} disabled={!dir} onClick={() => void submit()}>
            {busy ? "正在加密生成交接包…" : "加密并导出交接包"}
          </Button>
        </>
      }
    >
      <form
        className="space-y-3 text-[13px] text-ink-700"
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <p className="leading-relaxed">将本项目的全部词条、代号对照表、历史外发批次与金额映射加密打包为单份 .veildraft-pack 文件，发给同组同事导入后即可继续脱敏与还原。不会包含您的本机记密凭据或纸面恢复码。</p>
        {error && <ErrorNotice error={error} />}
        <fieldset className="space-y-2">
          <legend className="mb-1 text-ink-800">交接包加密口令：</legend>
          <label className="flex cursor-pointer items-center gap-2">
            <input type="radio" name="pack-mode" className="h-4 w-4 accent-ink-800" checked={dedicated} onChange={() => setMode("DedicatedPassphrase")} />
            <span className="text-[14px] text-ink-900">设置独立交接口令（推荐，无需告诉同事您的本项目主口令）</span>
          </label>
          {dedicated && (
            <div className="grid grid-cols-2 gap-3 pl-6">
              <Field label="交接口令" error={passErr}>
                {(p) => <PasswordInput fieldProps={p} value={pass} onChange={setPass} placeholder="设置交接口令" autoFocus />}
              </Field>
              <Field label="确认口令">{(p) => <PasswordInput fieldProps={p} value={pass2} onChange={setPass2} placeholder="再次输入" />}</Field>
            </div>
          )}
          <label className="flex cursor-pointer items-center gap-2">
            <input type="radio" name="pack-mode" className="h-4 w-4 accent-ink-800" checked={!dedicated} onChange={() => setMode("ReuseMasterPassword")} />
            <span className="text-[14px] text-ink-900">复用本项目主口令（需重新输入当前主口令以验证身份）</span>
          </label>
          {!dedicated && (
            <div className="pl-6">
              <Field label="当前主口令" error={masterErr}>
                {(p) => <PasswordInput fieldProps={p} value={master} onChange={setMaster} placeholder="输入本项目当前主口令" autoFocus />}
              </Field>
            </div>
          )}
        </fieldset>
        <SaveLocation dir={dir} fallback="请选择保存交接包的文件夹" onChange={setDir} disabled={busy} />
        <p className="text-ink-500">
          文件名预览：<span className="font-mono text-[12px] text-ink-800">{dirName}_交接.veildraft-pack</span>（同名时自动加序号）
        </p>
        <p className="border-t border-dotted border-ink-300 pt-2 text-ink-600">提示：请将加密包文件与交接口令分两个渠道发给同事（如邮件发包、电话报口令）。</p>
        <button type="submit" hidden />
      </form>
    </Dialog>
  );
}

export function ImportPackDialog({ existing, initialPath, onClose, onDone }: { existing: string[]; initialPath?: string; onClose: () => void; onDone: (r: VaultImportPackResponse, name: string) => void }) {
  const { boot } = useApp();
  const [path, setPath] = useState<string | null>(initialPath ?? null);
  const [pass, setPass] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<CommandError | null>(null);
  const [pack, setPack] = useState<VaultInspectPackResponse | null>(null);
  const [strategy, setStrategy] = useState<PackConflictStrategy>("CreateNew");
  const [dir, setDir] = useState("");
  const [confirmed, setConfirmed] = useState(false);
  const [oldPass, setOldPass] = useState("");
  const [local, setLocal] = useState<PackLocalPasswordMode>("ReusePackPassword");
  const [newPass, setNewPass] = useState("");
  const [newPass2, setNewPass2] = useState("");
  const [remember, setRemember] = useState(false);
  const [tried, setTried] = useState(false);
  const [result, setResult] = useState<VaultImportPackResponse | null>(null);

  const inspect = async () => {
    setTried(true);
    if (!path || !pass) return;
    setBusy(true);
    setError(null);
    try {
      const r = await api.inspectProjectPack({ taskId: newTaskId("pack-inspect"), path, password: pass });
      setPack(r);
      setDir(r.suggestedNewDirName);
      setStrategy("CreateNew");
      setConfirmed(false);
      setTried(false);
    } catch (e) {
      setError(packError(toCommandError(e), "inspect"));
    } finally {
      setPass("");
      setBusy(false);
    }
  };

  const conflict = !!pack && pack.conflictKind !== "None";
  const overwrite = conflict && strategy === "OverwriteExisting";
  const dirErr = pack && !overwrite && tried ? dirNameProblem(dir, existing) : null;
  const localErr = tried && !overwrite && local === "SetNewPassword" ? passwordProblem(newPass, newPass2) : null;
  const authErr = tried && overwrite && !pack?.conflictingProjectIsActive && !oldPass ? "请输入本机同名项目的当前主口令" : null;
  const ready = overwrite ? confirmed : true;

  const commit = async () => {
    if (!pack) return;
    setTried(true);
    if (overwrite ? !confirmed || (!pack.conflictingProjectIsActive && !oldPass) : dirNameProblem(dir, existing) || (local === "SetNewPassword" && passwordProblem(newPass, newPass2))) return;
    setBusy(true);
    setError(null);
    try {
      const r = await api.importProjectPack(
        overwrite
          ? { packSessionId: pack.packSessionId, conflictStrategy: "OverwriteExisting", targetDirName: pack.conflictingDirName!, confirmOverwrite: true, existingProjectPassword: pack.conflictingProjectIsActive ? undefined : oldPass }
          : {
              packSessionId: pack.packSessionId,
              conflictStrategy: "CreateNew",
              targetDirName: dir,
              localPasswordMode: local,
              localPassword: local === "SetNewPassword" ? newPass : undefined,
              rememberMode: remember ? "PersonalDevice" : "Disabled",
            },
      );
      if (r.recoveryCode) setResult(r);
      else onDone(r, pack.projectName);
    } catch (e) {
      const err = packError(toCommandError(e), "import");
      setError(err);
      if (err.code === "ERR_SESSION_EXPIRED") setPack(null);
    } finally {
      setOldPass("");
      setNewPass("");
      setNewPass2("");
      setBusy(false);
    }
  };

  // 另存为新项目：必须先抄录全新的一次性纸面恢复码（不可跳过）才进入项目。
  if (result?.recoveryCode) return <RecoveryDialog code={result.recoveryCode} onDone={() => onDone(result, pack?.projectName ?? "")} />;

  if (!pack) {
    return (
      <Dialog
        title="导入项目加密交接包"
        onClose={busy ? undefined : onClose}
        dismissible={!busy}
        footer={
          <>
            <Button onClick={onClose} disabled={busy}>
              取消
            </Button>
            <Button variant="primary" busy={busy} disabled={!path} onClick={() => void inspect()}>
              {busy ? "正在解密并核对交接包…" : "解密并核对内容"}
            </Button>
          </>
        }
      >
        <form
          className="space-y-3 text-[13px] text-ink-700"
          onSubmit={(e) => {
            e.preventDefault();
            void inspect();
          }}
        >
          <p className="leading-relaxed">第 1 步：选择同事发来的 .veildraft-pack 文件并输入交接口令。解密只在内存里核对内容，核对前不会写入本机任何项目。</p>
          {error && <ErrorNotice error={error} />}
          <div className="flex items-center gap-2">
            <span className="shrink-0 text-ink-700">交接包：</span>
            <span className={`min-w-0 flex-1 truncate rounded-sm border border-ink-300 bg-white px-2 py-1 ${path ? "font-mono text-[12px] text-ink-800" : "text-ink-500"}`} title={path ?? undefined}>
              {path ? baseName(path) : "尚未选择文件"}
            </span>
            <Button
              size="sm"
              icon="file"
              disabled={busy}
              onClick={async () => {
                const [p] = await api.pickFiles("ProjectPackImport").catch(() => [] as string[]);
                if (p) setPath(p);
              }}
            >
              {path ? "更换…" : "选择文件…"}
            </Button>
          </div>
          <Field label="交接口令" error={tried && !pass && !error ? "请输入发送方告诉您的交接口令" : null}>
            {(p) => <PasswordInput fieldProps={p} value={pass} onChange={setPass} placeholder="输入交接口令" autoFocus={!!path} />}
          </Field>
          {busy && (
            <p className="flex items-center gap-2" role="status">
              <Spinner className="h-4 w-4 text-seal-700" /> 正在解密并核对交接包…
            </p>
          )}
          <button type="submit" hidden />
        </form>
      </Dialog>
    );
  }

  return (
    <Dialog
      title="核对交接包内容并导入"
      width="max-w-xl"
      onClose={busy ? undefined : onClose}
      dismissible={!busy}
      footer={
        <>
          <Button
            onClick={() => {
              setPack(null);
              setError(null);
            }}
            disabled={busy}
          >
            上一步
          </Button>
          <Button variant={overwrite ? "danger" : "primary"} busy={busy} disabled={!ready} onClick={() => void commit()}>
            {busy ? "正在安全写入项目对照表…" : overwrite ? "确认覆盖并打开项目" : "确认导入并打开项目"}
          </Button>
        </>
      }
    >
      <form
        className="space-y-3 text-[13px] text-ink-700"
        onSubmit={(e) => {
          e.preventDefault();
          void commit();
        }}
      >
        <dl className="grid grid-cols-[auto_1fr_auto_1fr] gap-x-3 gap-y-1 border border-ink-300 bg-white px-3 py-2" aria-label="交接包摘要">
          <dt className="text-ink-500">项目名称</dt>
          <dd className="min-w-0 truncate font-semibold text-ink-900" title={pack.projectName}>
            {pack.projectName}
          </dd>
          <dt className="text-ink-500">导出时间</dt>
          <dd className="tabular-nums text-ink-900">{formatTime(pack.exportedAt)}</dd>
          <dt className="text-ink-500">包含词条</dt>
          <dd className="tabular-nums text-ink-900">
            {pack.entityCount} 个（启用 {pack.activeEntityCount} · 已停用 {pack.retiredEntityCount}）
          </dd>
          <dt className="text-ink-500">外发批次</dt>
          <dd className="tabular-nums text-ink-900">{pack.batchCount} 批</dd>
        </dl>
        {error && <ErrorNotice error={error} />}
        {conflict && (
          <fieldset className="space-y-1.5" data-pack-conflict>
            <legend className="mb-1 flex items-center gap-1.5 font-semibold text-amber-900">
              <Icon name="alert" className="h-4 w-4 text-amber-700" />
              本机已有同名项目文件夹「{pack.conflictingDirName}」
            </legend>
            <label className="flex cursor-pointer items-center gap-2">
              <input type="radio" name="pack-strategy" className="h-4 w-4 accent-ink-800" checked={!overwrite} onChange={() => setStrategy("CreateNew")} />
              <span className="text-[14px] text-ink-900">另存为新项目（推荐，不影响本机已有项目）</span>
            </label>
            <label className="flex cursor-pointer items-center gap-2">
              <input type="radio" name="pack-strategy" className="h-4 w-4 accent-ink-800" checked={overwrite} onChange={() => setStrategy("OverwriteExisting")} />
              <span className="text-[14px] text-ink-900">覆盖本机同名项目（原内容会自动归入最近 10 版历史备份）</span>
            </label>
            {overwrite && (
              <div className="space-y-2 pl-6">
                <label className="flex cursor-pointer items-start gap-2 text-rose-900">
                  <input type="checkbox" className="mt-0.5 h-4 w-4 accent-rose-800" checked={confirmed} onChange={(e) => setConfirmed(e.target.checked)} />
                  <span className="text-[14px] font-medium">我已核对，确认用此交接包覆盖本机同名项目</span>
                </label>
                {pack.conflictingProjectIsActive ? (
                  <p className="text-[12px] text-ink-500">该项目当前已解锁，免填原主口令；覆盖后仍沿用原有纸面恢复码。</p>
                ) : (
                  <Field label="原项目当前主口令" error={authErr}>
                    {(p) => <PasswordInput fieldProps={p} value={oldPass} onChange={setOldPass} placeholder="输入本机同名项目的主口令" />}
                  </Field>
                )}
              </div>
            )}
          </fieldset>
        )}
        {!overwrite && (
          <>
            <Field label="新项目文件夹名" hint={conflict ? "已自动避开本机同名文件夹，可按需修改。" : undefined} error={dirErr}>
              {(p) => <input {...p} className={inputCls} value={dir} onChange={(e) => setDir(e.target.value)} data-autofocus />}
            </Field>
            <fieldset className="space-y-1.5">
              <legend className="mb-1 text-ink-800">本机解锁设置：</legend>
              <label className="flex cursor-pointer items-center gap-2">
                <input type="radio" name="pack-local" className="h-4 w-4 accent-ink-800" checked={local === "ReusePackPassword"} onChange={() => setLocal("ReusePackPassword")} />
                <span className="text-[14px] text-ink-900">沿用本次交接口令作为本机主口令</span>
              </label>
              <label className="flex cursor-pointer items-center gap-2">
                <input type="radio" name="pack-local" className="h-4 w-4 accent-ink-800" checked={local === "SetNewPassword"} onChange={() => setLocal("SetNewPassword")} />
                <span className="text-[14px] text-ink-900">为本机重新设置主口令</span>
              </label>
              {local === "SetNewPassword" && (
                <div className="grid grid-cols-2 gap-3 pl-6">
                  <Field label="新主口令" error={localErr}>
                    {(p) => <PasswordInput fieldProps={p} value={newPass} onChange={setNewPass} placeholder="设置本机主口令" />}
                  </Field>
                  <Field label="确认主口令">{(p) => <PasswordInput fieldProps={p} value={newPass2} onChange={setNewPass2} placeholder="再次输入" />}</Field>
                </div>
              )}
              {boot.rememberSupported && (
                <Checkbox checked={remember} onChange={setRemember}>
                  <span className="text-[14px]">在这台个人电脑上记住口令（公用电脑请勿勾选）</span>
                </Checkbox>
              )}
            </fieldset>
            <p className="text-[12px] text-ink-500">导入后会为本机生成新的一次性纸面恢复码，必须抄录后才能进入项目。</p>
          </>
        )}
        <button type="submit" hidden />
      </form>
    </Dialog>
  );
}
