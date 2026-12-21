// 项目模式共用的表单与弹窗：新建/转为新项目、纸面恢复码强保管、内嵌解锁面板、历史备份说明。
import { useEffect, useState } from "react";
import { api } from "../api/client.ts";
import type { CommandError, ProjectListItemDto, ProjectSnapshotDto, VaultCreateRequest, VaultHistoryResponse } from "../api/types.ts";
import { useApp } from "../app/context.tsx";
import { dirNameProblem, formatSize, formatTime, groupRecoveryCode, passwordProblem, suggestDirName } from "../lib/logic.ts";
import { Badge, Button, Checkbox, Dialog, ErrorNotice, Field, Icon, Notice, Spinner, Tabs, inputCls, useToast } from "../ui/kit.tsx";

export function PasswordInput({ value, onChange, placeholder, fieldProps, autoFocus }: { value: string; onChange: (v: string) => void; placeholder: string; fieldProps: object; autoFocus?: boolean }) {
  const [show, setShow] = useState(false);
  return (
    <div className="relative">
      <input
        {...fieldProps}
        type={show ? "text" : "password"}
        className={`${inputCls} pr-12`}
        value={value}
        placeholder={placeholder}
        autoComplete="off"
        spellCheck={false}
        data-autofocus={autoFocus || undefined}
        onChange={(e) => onChange(e.target.value)}
      />
      <button
        type="button"
        onClick={() => setShow((s) => !s)}
        aria-label={show ? "隐藏口令" : "显示口令"}
        className="absolute right-1 top-1/2 -translate-y-1/2 rounded-lg p-2 text-ink-500 hover:bg-ink-100"
      >
        <Icon name={show ? "eyeOff" : "eye"} />
      </button>
    </div>
  );
}

export interface ProjectFormResult {
  recoveryCode: string;
  snapshot: ProjectSnapshotDto;
  rememberWarning?: CommandError;
}

/**
 * 新建项目与「转为新项目」共用的表单；成功后必须经过一次性纸面恢复码强保管弹窗。
 * 口令只在提交时传给本地处理组件，提交后立即从界面状态清空。
 */
export function ProjectForm({
  title,
  intro,
  existing,
  initialName = "",
  submitLabel,
  extra,
  onSubmit,
  onClose,
  onDone,
}: {
  title: string;
  intro?: React.ReactNode;
  existing: string[];
  initialName?: string;
  submitLabel: string;
  extra?: React.ReactNode;
  onSubmit: (req: VaultCreateRequest) => Promise<ProjectFormResult>;
  onClose: () => void;
  onDone: (r: ProjectFormResult) => void;
}) {
  const { boot } = useApp();
  const [name, setName] = useState(initialName);
  const [dir, setDir] = useState("");
  const [dirTouched, setDirTouched] = useState(false);
  const [pass, setPass] = useState("");
  const [pass2, setPass2] = useState("");
  const [remember, setRemember] = useState(false);
  const [applyRules, setApplyRules] = useState(true);
  const [tried, setTried] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<CommandError | null>(null);
  const [result, setResult] = useState<ProjectFormResult | null>(null);

  const dirName = dirTouched ? dir : suggestDirName(name);
  const nameErr = tried && !name.trim() ? "请输入项目名称" : null;
  const dirErr = tried ? dirNameProblem(dirName, existing) : null;
  const passErr = tried ? passwordProblem(pass, pass2) : null;

  const submit = async () => {
    setTried(true);
    if (!name.trim() || dirNameProblem(dirName, existing) || passwordProblem(pass, pass2)) return;
    setBusy(true);
    setError(null);
    try {
      setResult(
        await onSubmit({
          dirName,
          name: name.trim(),
          password: pass,
          rememberMode: remember ? "PersonalDevice" : "Disabled",
          applyGlobalRules: applyRules,
        }),
      );
    } catch (e) {
      setError(e as CommandError);
    } finally {
      setPass("");
      setPass2("");
      setBusy(false);
    }
  };

  if (result) return <RecoveryDialog code={result.recoveryCode} onDone={() => onDone(result)} />;

  return (
    <Dialog
      title={title}
      onClose={busy ? undefined : onClose}
      dismissible={!busy}
      width="max-w-xl"
      footer={
        <>
          <Button onClick={onClose} disabled={busy}>
            取消
          </Button>
          <Button variant="primary" busy={busy} onClick={submit}>
            {busy ? "正在生成加密文件，请稍候…" : submitLabel}
          </Button>
        </>
      }
    >
      <form
        className="space-y-3.5"
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        {intro}
        {error && <ErrorNotice error={error} />}
        <Field label="项目名称" error={nameErr}>
          {(p) => <input {...p} className={inputCls} value={name} placeholder="例如：2026年某并购尽调项目" data-autofocus onChange={(e) => setName(e.target.value)} />}
        </Field>
        <Field label="项目文件夹名称" hint="数据目录里的文件夹名，不可重名" error={dirErr}>
          {(p) => (
            <input
              {...p}
              className={inputCls}
              value={dirName}
              onChange={(e) => {
                setDirTouched(true);
                setDir(e.target.value);
              }}
            />
          )}
        </Field>
        <Field label="设置主口令" error={passErr}>
          {(p) => <PasswordInput fieldProps={p} value={pass} onChange={setPass} placeholder="请输入主口令（建议 10 位以上）" />}
        </Field>
        <Field label="确认主口令">{(p) => <PasswordInput fieldProps={p} value={pass2} onChange={setPass2} placeholder="请再次输入主口令" />}</Field>
        {boot.rememberSupported && (
          <div className="rounded-lg border border-ink-200 bg-ink-50 px-3 py-1">
            <Checkbox checked={remember} onChange={setRemember}>
              在本机记住口令
            </Checkbox>
            <p className="pb-1.5 pl-6 text-[12px] leading-relaxed text-ink-500">在公司公用电脑或借用电脑上，请保持不勾选。勾选后仅保存于本机系统凭据库，不同步到云端。</p>
          </div>
        )}
        <Checkbox checked={applyRules} onChange={setApplyRules}>
          同时应用全局词表
        </Checkbox>
        {extra}
        <button type="submit" hidden />
      </form>
    </Dialog>
  );
}

export function RecoveryDialog({ code, onDone }: { code: string; onDone: () => void }) {
  const toast = useToast();
  const [saved, setSaved] = useState(false);
  const [understood, setUnderstood] = useState(false);
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const t = window.setTimeout(() => toast("warn", "恢复码复制已超过 30 秒，请记得清空剪贴板（复制任意一段普通文字即可覆盖）。"), 30000);
    return () => window.clearTimeout(t);
  }, [copied, toast]);
  return (
    <Dialog
      title="请立即抄写并妥善保存恢复码（仅显示这一次）"
      dismissible={false}
      tone="danger"
      width="max-w-2xl"
      footer={
        <Button variant="primary" size="lg" disabled={!saved || !understood} onClick={onDone}>
          已保存，进入
        </Button>
      }
    >
      <div className="space-y-5">
        <Notice tone="block" title="这是找回对照表的唯一办法">
          如果您忘记了主口令，这串恢复码是找回脱敏对照表的唯一办法。软件不保存恢复码，关闭此窗口后永远无法再次查看。
        </Notice>
        <div className="rounded-xl border-2 border-dashed border-ink-300 bg-ink-50 p-4">
          <p className="mb-2 text-[13px] text-ink-500">恢复码（应急解密也需要完整文本，含开头的 AGE-SECRET-KEY-）</p>
          <p className="select-all break-all font-mono text-[17px] leading-relaxed tracking-wide text-ink-900" aria-label="恢复码">
            {groupRecoveryCode(code).map((g, i) => (
              <span key={i} className={i ? "ml-2" : ""}>
                {g}
              </span>
            ))}
          </p>
          <div className="mt-3 flex flex-wrap items-center gap-3">
            <Button
              icon="copy"
              data-autofocus
              onClick={async () => {
                try {
                  await api.writeClipboard(code, false);
                  setCopied(true);
                  toast("ok", "已复制到剪贴板，请粘贴到安全位置后尽快清空剪贴板。");
                } catch (e) {
                  toast("block", (e as CommandError).message);
                }
              }}
            >
              复制恢复码
            </Button>
            {copied && <Badge tone="warn">已复制到剪贴板，请粘贴到安全位置后尽快清空剪贴板</Badge>}
          </div>
        </div>
        <ol className="list-decimal space-y-1 pl-5 text-[15px] leading-relaxed text-ink-700">
          <li>建议手抄在纸上锁进抽屉，或存进您独立的密码管理器。</li>
          <li>不要和脱敏后的外发文件放在一起，也不要发到微信、邮箱或网盘。</li>
          <li>使用纸面恢复码可随时重新打开项目，不受主口令影响。</li>
        </ol>
        <div className="space-y-1 rounded-xl border border-ink-200 px-4 py-2">
          <Checkbox checked={saved} onChange={setSaved}>
            我已抄好恢复码
          </Checkbox>
          <Checkbox checked={understood} onChange={setUnderstood}>
            我知道它不会再显示
          </Checkbox>
        </div>
      </div>
    </Dialog>
  );
}

export function UnlockPanel({ item, onChanged, embedded, note }: { item: ProjectListItemDto; onChanged: () => void; /** 嵌在弹窗里（并入项目）：去掉外框与标题。 */ embedded?: boolean; note?: React.ReactNode }) {
  const { boot, setSnapshot, setProjectTab } = useApp();
  const toast = useToast();
  const [tab, setTab] = useState<"Password" | "RecoveryCode">("Password");
  const [manual, setManual] = useState(!item.hasRememberedPassword);
  const [pass, setPass] = useState("");
  const [code, setCode] = useState("");
  const [remember, setRemember] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<CommandError | null>(null);

  const unlock = async (method: "Password" | "RecoveryCode" | "Remembered") => {
    setBusy(true);
    setError(null);
    try {
      const r = await api.unlockVault(
        method === "Password"
          ? { dirName: item.dirName, method, password: pass, rememberOnPersonalDevice: remember }
          : method === "RecoveryCode"
            ? { dirName: item.dirName, method, recoveryCode: code }
            : { dirName: item.dirName, method },
      );
      setSnapshot(r.snapshot);
      if (r.rememberWarning) toast("warn", "项目已解锁，但本机记住口令失败；下次请手动输入主口令。");
      onChanged();
      setProjectTab("work");
    } catch (e) {
      const err = e as CommandError;
      setError(err);
      if (method === "Remembered") setManual(true);
    } finally {
      setPass("");
      setCode("");
      setBusy(false);
    }
  };

  return (
    <section className={embedded ? "w-full" : "w-full max-w-[460px] rounded-xl border border-ink-200 bg-white p-5"} aria-label={`解锁项目 ${item.dirName}`}>
      {!embedded && (
        <>
          <p className="flex items-center gap-2 font-serif text-[17px] font-bold tracking-[0.04em] text-ink-900">
            <Icon name="lock" className="h-4 w-4 text-ink-500" />
            <span className="truncate">解锁项目：{item.dirName}</span>
          </p>
          <p className="mt-1 text-[13px] text-ink-500">解锁前不显示项目内的实体与客户名称。</p>
        </>
      )}
      <div className={embedded ? "space-y-3" : "mt-3 space-y-3"}>
        <Tabs
          label="解锁方式"
          value={tab}
          onChange={(k) => {
            setTab(k);
            setError(null);
          }}
          items={[
            { key: "Password", label: "主口令解锁" },
            { key: "RecoveryCode", label: "纸面恢复码解锁" },
          ]}
        />
        {error && (
          <ErrorNotice
            error={error}
            actions={
              error.code === "ERR_IO_FAILED" ? (
                <Button size="sm" variant="quiet" onClick={() => toast("ok", "请点击项目子栏的「历史备份」查看恢复指南。")}>
                  恢复指南
                </Button>
              ) : undefined
            }
          />
        )}
        {busy && (
          <p className="flex items-center gap-2 text-ink-600" role="status">
            <Spinner /> 正在校验并解密项目…
          </p>
        )}
        {tab === "Password" ? (
          !manual ? (
            <div className="rounded-xl border border-sky-200 bg-sky-50/60 p-4">
              <p className="flex items-center gap-2 font-medium text-ink-900">
                <Icon name="key" className="h-5 w-5 text-sky-700" />
                已在此个人电脑记住该项目口令
              </p>
              <div className="mt-4 flex flex-wrap gap-2">
                <Button variant="primary" data-autofocus busy={busy} onClick={() => unlock("Remembered")}>
                  一键解锁
                </Button>
                <Button onClick={() => setManual(true)}>改用手动输入</Button>
                <Button
                  variant="ghost"
                  onClick={async () => {
                    try {
                      await api.forgetRemembered(item.dirName);
                      toast("ok", "已清除本机记住的口令。");
                      setManual(true);
                      onChanged();
                    } catch (e) {
                      setError(e as CommandError);
                    }
                  }}
                >
                  清除口令
                </Button>
              </div>
            </div>
          ) : (
            <form
              className="space-y-4"
              onSubmit={(e) => {
                e.preventDefault();
                if (pass) void unlock("Password");
              }}
            >
              <Field label="主口令">{(p) => <PasswordInput fieldProps={p} value={pass} onChange={setPass} placeholder="请输入主口令" autoFocus />}</Field>
              {boot.rememberSupported && !item.hasRememberedPassword && (
                <Checkbox checked={remember} onChange={setRemember}>
                  在本机记住口令
                </Checkbox>
              )}
              <button type="submit" hidden />
            </form>
          )
        ) : (
          <div className="space-y-3">
            <p className="text-[14px] leading-relaxed text-ink-600">
              忘记主口令时，请输入建库时抄录的完整恢复码（以 AGE-SECRET-KEY- 开头）。恢复码仅用于本次打开，不会被本机记住。
            </p>
            <Field label="恢复码">
              {(p) => (
                <textarea
                  {...p}
                  data-autofocus
                  className={`${inputCls} min-h-24 font-mono`}
                  value={code}
                  spellCheck={false}
                  autoComplete="off"
                  placeholder="请粘贴或输入完整恢复码"
                  onChange={(e) => setCode(e.target.value)}
                />
              )}
            </Field>
          </div>
        )}
        {note}
        <div className="flex justify-end gap-2">
          {(manual || tab === "RecoveryCode") && (
            <Button
              variant="primary"
              busy={busy}
              disabled={tab === "Password" ? !pass : !code.trim()}
              onClick={() => unlock(tab)}
            >
              {busy ? "正在校验并解密项目…" : "解锁打开"}
            </Button>
          )}
        </div>
      </div>
    </section>
  );
}

export function HistoryDialog({ dirName, onClose }: { dirName: string; onClose: () => void }) {
  const [data, setData] = useState<VaultHistoryResponse | null>(null);
  const [error, setError] = useState<CommandError | null>(null);
  const { snapshot } = useApp();
  useEffect(() => {
    api.listHistory(dirName).then(setData, (e) => setError(e as CommandError));
  }, [dirName]);
  return (
    <Dialog
      title="历史版本说明（保留最近 10 版）"
      onClose={onClose}
      width="max-w-2xl"
      footer={
        <>
          {snapshot?.dirName === dirName && (
            <Button icon="folder" onClick={() => api.openInFileManager("ActiveProjectDir").catch(() => undefined)}>
              打开文件夹
            </Button>
          )}
          <Button variant="primary" data-autofocus onClick={onClose}>
            关闭
          </Button>
        </>
      }
    >
      <p className="text-[15px] leading-relaxed text-ink-700">
        每次保存改动前，软件都会自动备份上一版加密文件，最多保留最近 10 份（文件名以 history- 开头）。如需回退到某个旧版本，请先锁定项目，把对应的历史备份复制到新文件夹并改名为 project.age，再用纸面恢复码打开；若用主口令打开，请一并复制 master.age。
      </p>
      <div className="mt-5">
        {error ? (
          <ErrorNotice error={error} />
        ) : !data ? (
          <p className="flex items-center gap-2 text-ink-600">
            <Spinner /> 正在读取历史备份…
          </p>
        ) : data.backups.length === 0 ? (
          <p className="text-ink-500">该项目还没有历史备份。</p>
        ) : (
          <table className="w-full text-left text-[14px]">
            <thead className="text-ink-500">
              <tr>
                <th className="py-2 font-medium">备份文件</th>
                <th className="py-2 font-medium">版本</th>
                <th className="py-2 font-medium">大小</th>
                <th className="py-2 font-medium">保存时间</th>
              </tr>
            </thead>
            <tbody>
              {data.backups.map((b) => (
                <tr key={b.fileName} className="border-t border-ink-100">
                  <td className="py-2 font-mono text-[13px]">{b.fileName}</td>
                  <td className="py-2">第 {b.revision} 版</td>
                  <td className="py-2">{formatSize(b.sizeBytes)}</td>
                  <td className="py-2">{formatTime(b.modifiedAt)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </div>
    </Dialog>
  );
}
