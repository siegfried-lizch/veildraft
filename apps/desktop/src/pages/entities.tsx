// 词条操作弹窗：添加、补别称、合并、停用、加入总是放行。全部经核心校验。
import { useState } from "react";
import { api } from "../api/client.ts";
import type { AliasDto, AliasForm, CommandError, EntityDto, EntityKind } from "../api/types.ts";
import { useProject } from "../app/context.tsx";
import { FORM_LABEL, KIND_LABEL, VAULT_KINDS, primaryTag } from "../lib/logic.ts";
import { Button, Dialog, ErrorNotice, Field, Notice, inputCls, useToast } from "../ui/kit.tsx";

type AliasFormInput = Exclude<AliasForm, "Full" | "Role">;
const ALIAS_FORMS: AliasFormInput[] = ["Short", "English", "EnglishShort", "Former"];

export function useEntityActions() {
  const { applyMutation, handleError, snapshot } = useProject();
  const toast = useToast();
  const run = async <T,>(fn: () => Promise<T>, ok?: string): Promise<T | null> => {
    try {
      const r = await fn();
      if (r && typeof r === "object" && "snapshot" in r) applyMutation(r as never);
      if (ok) toast("ok", ok);
      return r;
    } catch (e) {
      const err = handleError(e as CommandError);
      toast("block", `${err.title}：${err.message}`);
      return null;
    }
  };
  return {
    confirm: (e: EntityDto, a: AliasDto) => run(() => api.confirmAlias(e.id, a.original), `已确认“${a.original}”全文替换。`),
    allow: (word: string) => run(
      () => api.saveRules({ ...snapshot.rules, allow: [...snapshot.rules.allow, word] }, true, true),
      "已加入当前项目白名单。其他项目不受影响。",
    ),
    retire: (e: EntityDto) => run(() => api.retireEntity(e.id), `已停用“${e.aliases[0]?.original}”，原代号仍保留用于还原。`),
    snapshot,
  };
}

export function AddEntityDialog({ initial, onClose }: { initial?: string; onClose: (id?: string, words?: string[]) => void }) {
  const { applyMutation, handleError, snapshot } = useProject();
  const [kind, setKind] = useState<EntityKind>("Company");
  const [full, setFull] = useState(initial ?? "");
  const [extra, setExtra] = useState<Array<{ form: AliasFormInput; original: string }>>([]);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const submit = async () => {
    if (!full.trim()) {
      setError("请输入需要脱敏的全称原文。");
      return;
    }
    const dup = snapshot.entities.filter((e) => e.active).flatMap((e) => e.aliases).find((a) => a.original === full.trim());
    if (dup) {
      setError(`“${full.trim()}”已在项目中登记为 ${dup.tag ?? "角色词"}，无需重复添加。`);
      return;
    }
    setBusy(true);
    try {
      const r = await api.addEntity({ kind, full: full.trim(), aliases: extra.filter((a) => a.original.trim()).map((a) => ({ ...a, original: a.original.trim() })) });
      applyMutation(r);
      onClose(r.entityId, r.snapshot.entities.find((e) => e.id === r.entityId)?.aliases.filter((a) => a.tag && !a.allowed).map((a) => a.original));
    } catch (e) {
      const err = handleError(e as CommandError);
      setError(err.code === "ERR_CONFLICT" ? `“${full.trim()}”或附加别称已在项目中登记，无需重复添加。` : err.message);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Dialog
      title="手动添加需要脱敏的内容"
      onClose={() => onClose()}
      footer={
        <>
          <Button onClick={() => onClose()}>取消</Button>
          <Button variant="primary" busy={busy} onClick={submit}>
            确认添加
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        {error && <Notice tone="block" live="assertive">{error}</Notice>}
        <Field label="类别">
          {(p) => (
            <select {...p} className={inputCls} value={kind} onChange={(e) => setKind(e.target.value as EntityKind)}>
              {VAULT_KINDS.map((k) => (
                <option key={k} value={k}>
                  {KIND_LABEL[k]}
                </option>
              ))}
            </select>
          )}
        </Field>
        <Field label="全称原文">{(p) => <input {...p} data-autofocus className={inputCls} value={full} onChange={(e) => setFull(e.target.value)} />}</Field>
        {extra.map((a, i) => (
          <div key={i} className="flex items-end gap-2">
            <div className="w-36">
              <Field label="附加类型">
                {(p) => (
                  <select {...p} className={inputCls} value={a.form} onChange={(e) => setExtra(extra.map((x, j) => (j === i ? { ...x, form: e.target.value as AliasFormInput } : x)))}>
                    {ALIAS_FORMS.map((f) => (
                      <option key={f} value={f}>
                        {FORM_LABEL[f]}
                      </option>
                    ))}
                  </select>
                )}
              </Field>
            </div>
            <div className="flex-1">
              <Field label="原文">
                {(p) => <input {...p} className={inputCls} value={a.original} onChange={(e) => setExtra(extra.map((x, j) => (j === i ? { ...x, original: e.target.value } : x)))} />}
              </Field>
            </div>
            <Button variant="ghost" aria-label="移除这一条" icon="cross" onClick={() => setExtra(extra.filter((_, j) => j !== i))} />
          </div>
        ))}
        <Button size="sm" icon="plus" onClick={() => setExtra([...extra, { form: "Short", original: "" }])}>
          加简称
        </Button>
      </div>
    </Dialog>
  );
}

export function AddAliasDialog({ entity, onClose, onAdded }: { entity: EntityDto; onClose: () => void; onAdded?: (word: string) => void }) {
  const { applyMutation, handleError } = useProject();
  const [form, setForm] = useState<AliasFormInput>("Short");
  const [value, setValue] = useState("");
  const [error, setError] = useState<CommandError | null>(null);
  const [busy, setBusy] = useState(false);
  return (
    <Dialog
      title={`为“${entity.aliases[0].original}”添加简称或别称`}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>取消</Button>
          <Button
            variant="primary"
            busy={busy}
            disabled={!value.trim()}
            onClick={async () => {
              setBusy(true);
              try {
                applyMutation(await api.addAliases(entity.id, [{ form, original: value.trim() }]));
                onAdded?.(value.trim());
                onClose();
              } catch (e) {
                setError(handleError(e as CommandError));
              } finally {
                setBusy(false);
              }
            }}
          >
            确认添加
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        {error && <ErrorNotice error={error} />}
        <Field label="别称类型">
          {(p) => (
            <select {...p} className={inputCls} value={form} onChange={(e) => setForm(e.target.value as AliasFormInput)}>
              {ALIAS_FORMS.map((f) => (
                <option key={f} value={f}>
                  {FORM_LABEL[f]}
                </option>
              ))}
            </select>
          )}
        </Field>
        <Field label="原文" hint="两字以内的简称需再确认一次">
          {(p) => <input {...p} data-autofocus className={inputCls} value={value} onChange={(e) => setValue(e.target.value)} />}
        </Field>
      </div>
    </Dialog>
  );
}

export function MergeDialog({ source, targetId, onClose }: { source: EntityDto; targetId?: string; onClose: () => void }) {
  const { snapshot, applyMutation, handleError } = useProject();
  const targets = snapshot.entities.filter((e) => e.active && e.id !== source.id && !e.fromBlocklist);
  const [target, setTarget] = useState(targetId ?? targets[0]?.id ?? "");
  const [form, setForm] = useState<AliasFormInput>("Short");
  const [error, setError] = useState<CommandError | null>(null);
  const [busy, setBusy] = useState(false);
  return (
    <Dialog
      title={`把“${source.aliases[0].original}”合并为哪家实体的别称？`}
      onClose={onClose}
      footer={
        <>
          <Button onClick={onClose}>取消</Button>
          <Button
            variant="primary"
            busy={busy}
            disabled={!target}
            onClick={async () => {
              setBusy(true);
              try {
                applyMutation(await api.mergeEntity(source.id, target, form));
                onClose();
              } catch (e) {
                setError(handleError(e as CommandError));
              } finally {
                setBusy(false);
              }
            }}
          >
            确认合并
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        {error && <ErrorNotice error={error} />}
        {targets.length === 0 ? (
          <Notice tone="info">项目里还没有可以合并的其他实体。</Notice>
        ) : (
          <>
            <Field label="选择目标实体">
              {(p) => (
                <select {...p} data-autofocus className={inputCls} value={target} onChange={(e) => setTarget(e.target.value)}>
                  {targets.map((e) => (
                    <option key={e.id} value={e.id}>
                      {primaryTag(e)} {e.aliases[0].original}
                    </option>
                  ))}
                </select>
              )}
            </Field>
            <Field label="选择别称类型">
              {(p) => (
                <select {...p} className={inputCls} value={form} onChange={(e) => setForm(e.target.value as AliasFormInput)}>
                  {ALIAS_FORMS.map((f) => (
                    <option key={f} value={f}>
                      {FORM_LABEL[f]}
                    </option>
                  ))}
                </select>
              )}
            </Field>
          </>
        )}
        <p className="text-[14px] leading-relaxed text-ink-600">合并后会共用同一主编号（如 [公司A简称]），原单独编号会被停用且不回收。</p>
      </div>
    </Dialog>
  );
}

export function RetireDialog({ entity, onClose, onBlocklist }: { entity: EntityDto; onClose: () => void; onBlocklist: () => void }) {
  const actions = useEntityActions();
  const full = entity.aliases[0];
  if (entity.fromBlocklist) {
    return (
      <Dialog
        title={`“${full.original}”来自全局黑名单`}
        onClose={onClose}
        footer={
          <>
            <Button onClick={onBlocklist}>去黑名单</Button>
            <Button variant="primary" data-autofocus onClick={onClose}>
              知道了
            </Button>
          </>
        }
      >
        <p className="text-[15px] leading-relaxed text-ink-700">
          “{full.original}”来自全局黑名单，不能在单个项目里停用。如需取消，请点「去黑名单」移出。
        </p>
      </Dialog>
    );
  }
  return (
    <Dialog
      title={`停用“${full.original}”？`}
      onClose={onClose}
      tone="warn"
      footer={
        <>
          <Button variant="primary" data-autofocus onClick={onClose}>
            取消
          </Button>
          <Button
            variant="danger"
            onClick={async () => {
              await actions.retire(entity);
              onClose();
            }}
          >
            确认停用
          </Button>
        </>
      }
    >
      <p className="text-[15px] leading-relaxed text-ink-700">
        停用后，本次及以后脱敏不再自动替换它；原代号 {full.tag} 仍会永久保留，用来还原以前发出去的文件，不会被分给其他公司或人员。
      </p>
    </Dialog>
  );
}

/** 只列出待确认短简称（剪贴板页用）。 */
