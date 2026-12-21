// 项目模式「词表」「记录」页签，以及设置抽屉复用的全局词表、记住口令与开源声明。
import { useEffect, useState } from "react";
import { api } from "../api/client.ts";
import type { BatchSummaryDto, CommandError, EntityDto, GlobalRulesDto, ProjectListItemDto } from "../api/types.ts";
import { useApp, useProject } from "../app/context.tsx";
import { FORM_LABEL, KIND_LABEL, MODE_LABEL, OPERATION_LABEL, applyFilter, formatTime, parseLines, primaryTag, rulesProblem } from "../lib/logic.ts";
import { Badge, Button, Card, Checkbox, Dialog, ErrorNotice, Field, Notice, Spinner, Tabs, inputCls, useToast } from "../ui/kit.tsx";
import { AddAliasDialog, AddEntityDialog, RetireDialog } from "./entities.tsx";
import { BulkImportDialog } from "./BulkImportDialog.tsx";
import { AuditReportDialog } from "../work/AuditReportDialog.tsx";

/** 项目模式「词表」页签：项目词表 + 全局词表。 */
export function TermsTab() {
  const [tab, setTab] = useState<"vocab" | "rules">("vocab");
  return (
    <div className="flex h-full min-h-0 flex-col gap-3 overflow-y-auto p-3" data-gate="main">
      <Tabs
        label="词表分组"
        value={tab}
        onChange={setTab}
        items={[
          { key: "vocab", label: "项目词表" },
          { key: "rules", label: "全局词表" },
        ]}
      />
      {tab === "vocab" ? <Vocabulary /> : <Rules />}
    </div>
  );
}

/** 项目模式「记录」页签：外发批次与操作记录（不显示明文缩放倍数）。 */
export function RecordsTab() {
  return (
    <div className="flex h-full min-h-0 flex-col gap-3 overflow-y-auto p-3" data-gate="main">
      <Log />
    </div>
  );
}

function Vocabulary() {
  const { snapshot } = useProject();
  const [group, setGroup] = useState<"active" | "retired">("active");
  const [query, setQuery] = useState("");
  const [adding, setAdding] = useState(false);
  const [importing, setImporting] = useState(false);
  const [aliasFor, setAliasFor] = useState<EntityDto | null>(null);
  const [retiring, setRetiring] = useState<EntityDto | null>(null);
  const active = snapshot.entities.filter((e) => e.active);
  const retired = snapshot.entities.filter((e) => !e.active);
  const list = applyFilter(group === "active" ? active : retired, "All", query);
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-3">
        <Tabs
          label="词条状态"
          size="sm"
          value={group}
          onChange={setGroup}
          items={[
            { key: "active", label: `使用中 (${active.length})` },
            { key: "retired", label: `已停用 (${retired.length})` },
          ]}
        />
        <input className={`${inputCls} max-w-xs`} aria-label="搜索词条" value={query} placeholder="按原文或代号搜索（例如：公司A）" onChange={(e) => setQuery(e.target.value)} />
        <span className="flex-1" />
        <Button icon="upload" onClick={() => setImporting(true)}>
          批量导入
        </Button>
        <Button variant="primary" icon="plus" onClick={() => setAdding(true)}>
          手动添加词条
        </Button>
      </div>
      <Card>
        {list.length === 0 ? (
          <p className="p-8 text-center text-[15px] text-ink-600">
            {query
              ? "没有找到匹配的词条，请换个关键词试试。"
              : group === "active"
                ? "当前项目还没有登记词条。脱敏文件时系统会自动识别并沉淀到这里，您也可以现在手动添加。"
                : "没有已停用的词条。"}
          </p>
        ) : (
          <table className="w-full text-left text-[14px]">
            <thead className="bg-ink-50 text-ink-500">
              <tr>
                <th className="px-4 py-2.5 font-medium">代号</th>
                <th className="px-4 py-2.5 font-medium">类别</th>
                <th className="px-4 py-2.5 font-medium">原文与别称</th>
                <th className="px-4 py-2.5 font-medium">操作</th>
              </tr>
            </thead>
            <tbody>
              {list.map((e) => (
                <tr key={e.id} className="border-t border-ink-100 align-top">
                  <td className="px-4 py-3 font-mono font-semibold text-ink-900">{primaryTag(e)}</td>
                  <td className="px-4 py-3">
                    {KIND_LABEL[e.kind]}
                    {e.fromBlocklist && (
                      <span className="ml-2">
                        <Badge tone="brand" icon="lock">黑名单</Badge>
                      </span>
                    )}
                  </td>
                  <td className="px-4 py-3">
                    <ul className="space-y-0.5">
                      {e.aliases.map((a) => (
                        <li key={`${a.form}-${a.original}`}>
                          <span className="text-ink-500">{FORM_LABEL[a.form]}：</span>
                          <span className="text-ink-900">{a.original}</span>
                          {a.tag && a.form !== "Full" && <span className="ml-2 font-mono text-ink-600">{a.tag}</span>}
                          {!a.confirmed && !a.allowed && a.tag && (
                            <span className="ml-2">
                              <Badge tone="warn">待确认</Badge>
                            </span>
                          )}
                        </li>
                      ))}
                    </ul>
                  </td>
                  <td className="px-4 py-3">
                    {e.active && (
                      <div className="flex flex-wrap gap-2">
                        <Button size="sm" disabled={e.fromBlocklist} onClick={() => setAliasFor(e)}>
                          添加别称
                        </Button>
                        <Button size="sm" variant="ghost" onClick={() => setRetiring(e)}>
                          停用
                        </Button>
                      </div>
                    )}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        )}
      </Card>
      {adding && <AddEntityDialog onClose={() => setAdding(false)} />}
      {importing && <BulkImportDialog onClose={() => setImporting(false)} />}
      {aliasFor && <AddAliasDialog entity={aliasFor} onClose={() => setAliasFor(null)} />}
      {retiring && <RetireDialog entity={retiring} onClose={() => setRetiring(null)} onBlocklist={() => setRetiring(null)} />}
    </div>
  );
}

const DEFAULT_ROLES = ["甲方", "乙方", "丙方", "丁方", "发行人", "公司", "本公司", "标的公司", "目标公司", "保荐机构", "主承销商", "管理人", "托管人"];

export function Rules() {
  const { snapshot, applyMutation, handleError } = useApp();
  const roles = snapshot?.builtinRoles ?? DEFAULT_ROLES;
  const toast = useToast();
  const [rules, setRules] = useState<GlobalRulesDto | null>(null);
  const [allow, setAllow] = useState("");
  const [block, setBlock] = useState("");
  const [apply, setApply] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    api.globalRules().then(
      (r) => {
        setRules(r);
        setAllow(r.allow.join("\n"));
        setBlock(r.block.join("\n"));
      },
      (e) => setError((e as CommandError).message),
    );
  }, []);
  const save = async () => {
    const next = { allow: parseLines(allow), block: parseLines(block) };
    const problem = rulesProblem(next, roles);
    if (problem) {
      setError(problem);
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const r = await api.saveRules(next, apply && !!snapshot);
      setRules(r.rules);
      if (r.snapshot) applyMutation({ snapshot: r.snapshot, cleanupWarning: r.cleanupWarning });
      toast("ok", apply && snapshot ? "全局词表已更新并同步到当前项目。" : "全局词表已更新。");
    } catch (e) {
      setError(handleError(e as CommandError).message);
    } finally {
      setBusy(false);
    }
  };
  if (!rules && error) return <Notice tone="block" live="assertive">{error}</Notice>;
  if (!rules) {
    return (
      <p className="flex items-center gap-2 text-ink-600">
        <Spinner /> 正在读取全局词表…
      </p>
    );
  }
  return (
    <div className="space-y-4">
      <Notice tone="info">全局词表同时生效于极速模式与新建项目，已使用当前系统账号加密保存，不以明文留在磁盘。同步会替换当前项目的规则，项目内的副本随项目加密保存。</Notice>
      {error && <Notice tone="block" live="assertive">{error}</Notice>}
      <div className="grid gap-3 min-[1000px]:grid-cols-2">
        <Card className="p-4">
          <Field
            label={<span className="font-serif text-[16px] font-bold tracking-[0.04em]">总是放行（永不替换）</span>}
            hint="公开通用词或无需脱敏的词，每行一个"
          >
            {(p) => <textarea {...p} className={`${inputCls} min-h-40`} value={allow} onChange={(e) => setAllow(e.target.value)} />}
          </Field>
        </Card>
        <Card className="p-4">
          <Field
            label={<span className="font-serif text-[16px] font-bold tracking-[0.04em]">总是替换（强制脱敏）</span>}
            hint="每次都要替换的词，每行一个"
          >
            {(p) => <textarea {...p} className={`${inputCls} min-h-40`} value={block} onChange={(e) => setBlock(e.target.value)} />}
          </Field>
        </Card>
      </div>
      <div className="flex flex-wrap items-center justify-between gap-3">
        {snapshot ? (
          <Checkbox checked={apply} onChange={setApply}>
            同步到当前项目
          </Checkbox>
        ) : (
          <span />
        )}
        <Button variant="primary" busy={busy} onClick={save}>
          保存全局词表
        </Button>
      </div>
    </div>
  );
}

function Log() {
  const { snapshot } = useProject();
  const [audit, setAudit] = useState<BatchSummaryDto | null>(null);
  const batches = new Map(snapshot.batches.map((b) => [b.id, b]));
  const events = [...snapshot.events].reverse();
  return (
    <div className="space-y-4">
      <Notice tone="info">以下记录仅表示本机完成过脱敏或还原操作，不代表文件已经发给外部人员。</Notice>
      <Card>
        {events.length <= 1 && snapshot.batches.length === 0 ? (
          <p className="p-8 text-center text-[15px] text-ink-600">当前项目还没有脱敏或还原记录。</p>
        ) : (
          <table className="w-full text-left text-[14px]">
            <thead className="bg-ink-50 text-ink-500">
              <tr>
                <th className="px-4 py-2.5 font-medium">时间</th>
                <th className="px-4 py-2.5 font-medium">操作类型</th>
                <th className="px-4 py-2.5 font-medium">金额模式</th>
                <th className="px-4 py-2.5 font-medium">涉及文件数</th>
                <th className="px-4 py-2.5 font-medium">外发备注</th>
                <th className="px-4 py-2.5 font-medium">
                  <span className="sr-only">核对单</span>
                </th>
              </tr>
            </thead>
            <tbody>
              {events.map((ev, i) => {
                const b = ev.action.type === "Exported" ? batches.get(ev.action.batchId) : undefined;
                return (
                  <tr key={i} className="border-t border-ink-100">
                    <td className="px-4 py-2.5 tabular-nums">{formatTime(ev.at)}</td>
                    <td className="px-4 py-2.5">{OPERATION_LABEL[ev.action.type]}</td>
                    <td className="px-4 py-2.5">{b ? MODE_LABEL[b.mode] : "—"}</td>
                    <td className="px-4 py-2.5">{b ? b.fileCount : "—"}</td>
                    <td className="px-4 py-2.5">{b?.recipientNote || "—"}</td>
                    <td className="whitespace-nowrap px-4 py-2.5 text-right">
                      {b && (
                        <button type="button" onClick={() => setAudit(b)} className="rounded-sm px-1 text-[13px] font-medium text-seal-800 underline decoration-seal-200 underline-offset-4 hover:decoration-seal-700">
                          导出核对单
                        </button>
                      )}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
      </Card>
      {audit && <AuditReportDialog batchId={audit.id} label={`${formatTime(audit.exportedAt)} 外发批次`} defaultDir={null} onClose={() => setAudit(null)} />}
    </div>
  );
}

/** 设置抽屉：在本机记住口令的项目。 */
export function RememberedProjects() {
  const toast = useToast();
  const [projects, setProjects] = useState<ProjectListItemDto[]>([]);
  const [error, setError] = useState<CommandError | null>(null);
  const load = () => api.listProjects().then((r) => setProjects(r.projects), (e) => setError(e as CommandError));
  useEffect(() => {
    void load();
  }, []);
  const remembered = projects.filter((p) => p.hasRememberedPassword);
  const forget = async (names: string[]) => {
    for (const n of names) {
      try {
        await api.forgetRemembered(n);
      } catch (e) {
        setError(e as CommandError);
        return;
      }
    }
    toast("ok", "已清除本机记住的口令。");
    void load();
  };
  return (
    <div className="space-y-1.5">
      {error && <ErrorNotice error={error} />}
      {remembered.length === 0 ? (
        <p className="text-[13px] text-ink-500">没有在本机记住口令的项目。</p>
      ) : (
        <ul className="divide-y divide-ink-100 rounded-lg border border-ink-200">
          {remembered.map((p) => (
            <li key={p.dirName} className="flex h-9 items-center justify-between gap-2 px-2.5 text-[13px]">
              <span className="min-w-0 truncate font-medium text-ink-900">{p.dirName}</span>
              <Button size="sm" variant="ghost" onClick={() => forget([p.dirName])}>
                清除
              </Button>
            </li>
          ))}
        </ul>
      )}
      {remembered.length > 1 && (
        <Button size="sm" variant="ghost" onClick={() => forget(remembered.map((p) => p.dirName))}>
          全部清除
        </Button>
      )}
    </div>
  );
}

/** 设置抽屉：查看 LICENSE 与 THIRD_PARTY_NOTICES。 */
export function NoticesButton() {
  const [notices, setNotices] = useState<{ licenseText: string; thirdPartyNoticesText: string } | null>(null);
  return (
    <>
      <Button size="sm" onClick={async () => setNotices(await api.readNotices())}>
        开源许可
      </Button>
      {notices && (
        <Dialog
          title="开源许可与第三方声明"
          width="max-w-3xl"
          onClose={() => setNotices(null)}
          footer={
            <Button variant="primary" data-autofocus onClick={() => setNotices(null)}>
              关闭
            </Button>
          }
        >
          <div data-selectable="true">
            <h3 className="font-serif text-[15px] font-bold text-ink-900">第三方声明（THIRD_PARTY_NOTICES）</h3>
            <pre className="mt-2 max-h-80 overflow-auto whitespace-pre-wrap rounded-lg bg-ink-50 p-3 text-[12px] text-ink-700">{notices.thirdPartyNoticesText}</pre>
            <h3 className="mt-4 font-serif text-[15px] font-bold text-ink-900">本软件许可（LICENSE）</h3>
            <pre className="mt-2 max-h-60 overflow-auto whitespace-pre-wrap rounded-lg bg-ink-50 p-3 text-[12px] text-ink-700">{notices.licenseText}</pre>
          </div>
        </Dialog>
      )}
    </>
  );
}
