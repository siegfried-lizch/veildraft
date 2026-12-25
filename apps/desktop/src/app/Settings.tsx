// 设置与帮助抽屉：右侧滑出 420px、内部滚动；替代已删除的底部快捷键页脚。
import { useEffect, useRef, useState } from "react";
import { api, toCommandError } from "../api/client.ts";
import type { GlobalRulesDto, QuickRetentionPolicy } from "../api/types.ts";
import { NoticesButton, RememberedProjects, Rules } from "../pages/Records.tsx";
import { ConfirmDialog } from "../quick/dialogs.tsx";
import { Button, Dialog, Icon, dialogOpen, useToast } from "../ui/kit.tsx";
import { useApp } from "./context.tsx";
import { RecognitionCards } from "./Recognition.tsx";
import { RECOGNITION_TAGLINE } from "../lib/recognition.ts";

const RETENTIONS: Array<{ value: QuickRetentionPolicy; label: string }> = [
  { value: "OnExit", label: "关闭即销毁" },
  { value: "Days7", label: "7 天（默认）" },
  { value: "Days30", label: "30 天" },
  { value: "Manual", label: "仅手动删除" },
];

export const SHORTCUTS: Array<[string, string]> = [
  ["Ctrl/Cmd + 1 / 2", "切换到「极速」/「项目」模式"],
  ["Ctrl/Cmd + O", "打开文件选择框"],
  ["Ctrl/Cmd + Shift + O", "打开文件夹选择框（批量扫描）"],
  ["Ctrl/Cmd + V", "粘贴文字并自动判流（焦点不在输入框时）"],
  ["Ctrl/Cmd + Enter", "触发底部主按钮（一键导出 / 一键还原 / 一键复制）"],
  ["Ctrl/Cmd + L", "立即锁定当前项目并清空内存解密态"],
  ["Ctrl/Cmd + ,", "打开或关闭「设置与帮助」"],
  ["Ctrl/Cmd + F", "聚焦摘要里的「筛选词条」"],
  ["↑ / ↓", "在实体、最近处理、项目列表中移动"],
  ["空格", "勾选或取消勾选实体行"],
  ["Enter", "打开右侧上下文抽屉"],
  ["F7 / Shift + F7", "跳到下一处 / 上一处高亮"],
  ["Esc", "关闭抽屉或返回（恢复码、缩放确认、关闭提醒不可跳过）"],
];

export function SettingsDrawer({ onClose }: { onClose: () => void }) {
  const { boot, settings, setSettings, bumpQuick } = useApp();
  /** 本地 AI 支持多类别徽标时（）文案自动切换，纯由后端能力字段驱动。 */
  const toast = useToast();
  const [counts, setCounts] = useState<{ disk: number; memory: number } | null>(null);
  const [rules, setRules] = useState<GlobalRulesDto | null>(null);
  const [managing, setManaging] = useState(false);
  const [clearing, setClearing] = useState(false);
  const panel = useRef<HTMLElement>(null);

  const load = () => {
    api.getSettings().then((r) => {
      setSettings(r.settings);
      setCounts({ disk: r.diskBatchCount, memory: r.memoryBatchCount });
    }, () => undefined);
    api.globalRules().then(setRules, () => undefined);
  };
  useEffect(load, []); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    panel.current?.focus();
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !dialogOpen()) {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  const patch = async (p: Parameters<typeof api.updateSettings>[0], ok?: string) => {
    try {
      const r = await api.updateSettings(p);
      setSettings(r.settings);
      if (r.expiredPurgedCount) toast("ok", `已按新的保留期限销毁 ${r.expiredPurgedCount} 条过期记录。`);
      else if (ok) toast("ok", ok);
      bumpQuick();
      load();
    } catch (e) {
      toast("block", toCommandError(e).message);
    }
  };
  const total = (counts?.disk ?? 0) + (counts?.memory ?? 0);
  const portable = boot.storageMode === "Portable";

  return (
    <>
      <div className="absolute inset-0 z-40 bg-ink-900/10" onMouseDown={onClose} aria-hidden="true" data-gate-overlay />
      <aside
        ref={panel}
        tabIndex={-1}
        aria-label="设置与帮助"
        data-gate-overlay
        className="absolute inset-y-0 right-0 z-50 flex w-[420px] max-w-full flex-col border-l border-ink-200 bg-white shadow-[-12px_0_32px_-16px_rgb(29_27_24/0.35)] outline-none"
      >
        <div className="flex h-11 shrink-0 items-center justify-between border-b border-ink-200 px-4">
          <h2 className="font-serif text-[17px] font-bold tracking-[0.04em] text-ink-900">设置与帮助</h2>
          <button type="button" onClick={onClose} aria-label="关闭（Esc）" className="flex h-8 w-8 items-center justify-center rounded-md text-ink-500 hover:bg-ink-100">
            <Icon name="cross" className="h-4 w-4" />
          </button>
        </div>
        <div className="min-h-0 flex-1 space-y-5 overflow-y-auto px-4 py-4">
          <Group title="常用">
            <Row label="临时记录保留" help="极速模式的对照表用本机账号加密保存；到期先销毁密钥再删文件，不可恢复。临时记录仅限本机还原，换电脑请先转为项目。">
              <span className="text-[12px] text-ink-500">{settings.memoryOnlyMode ? "内存模式中" : ""}</span>
            </Row>
            <fieldset className="grid grid-cols-2 gap-1.5">
              <legend className="sr-only">临时记录保留期限</legend>
              {RETENTIONS.map((r) => (
                <label key={r.value} className={`flex h-8 cursor-pointer items-center gap-2 rounded-sm border px-2.5 text-[13px] ${settings.retention === r.value ? "border-seal-600 bg-seal-50/60 text-seal-900" : "border-ink-200 text-ink-700"}`}>
                  <input type="radio" name="retention" className="h-3.5 w-3.5 accent-ink-800" checked={settings.retention === r.value} onChange={() => void patch({ retention: r.value }, "保留期限已更新。")} />
                  {r.label}
                </label>
              ))}
            </fieldset>
            <Switch
              name="maskRegionsByDefault"
              label="默认替换地区名"
              help="开启后，扫描到省、市、区县及开发区名称时默认替换（适合城投债、区域融资等材料）；关闭时默认保留，摘要「地区名」分组头点「全选」即可全部替换。"
              checked={!!settings.maskRegionsByDefault}
              onChange={(v) => void patch({ maskRegionsByDefault: v }, v ? "已开启默认替换地区名，下次识别时生效。" : "已改为默认保留地区名，下次识别时生效。")}
            />
            <Switch
              name="ratioMode"
              label="默认遮罩比率"
              help="百分比、利率、基点等比率指标默认保留原文；开启后每批开始即遮罩为 [比率1]，底栏「比率」仍可逐批切换，「表格明细」里可逐列取消。比率不参与金额缩放。"
              checked={settings.ratioMode === "Mask"}
              onChange={(v) => void patch({ ratioMode: v ? "Mask" : "Pass" }, "下次识别时生效。")}
            />
            <Switch
              name="quantityMode"
              label="默认遮罩其他定量数据"
              help="带面积、股数、吨、户等量词的数字默认保留原文；开启后每批开始即遮罩为 [数值1]，底栏「其他定量数据」仍可逐批切换，「表格明细」里可逐列取消。"
              checked={settings.quantityMode === "Mask"}
              onChange={(v) => void patch({ quantityMode: v ? "Mask" : "Pass" }, "下次识别时生效。")}
            />
            <div className="flex h-7 items-center justify-between gap-2 text-[14px] text-ink-800">
              <span>识别方式</span>
              <span className="text-[12px] text-ink-500" data-recognition-tagline>
                {RECOGNITION_TAGLINE}
              </span>
            </div>
            <RecognitionCards settings={settings} ner={boot.nerEngine} onPick={(m) => void patch({ recognitionMode: m }, "下次识别时生效。")} />
          </Group>

          <details className="group space-y-2" data-advanced>
            <summary className="flex cursor-pointer list-none items-center justify-between border-b border-ink-900 pb-1 font-serif text-[15px] font-bold tracking-[0.04em] text-ink-900">
              高级与安全
              <Icon name="chevronDown" className="h-4 w-4 text-ink-500 transition-transform group-open:rotate-180" />
            </summary>
            <div className="space-y-4 pt-2">
              <div className="space-y-2">
                <Switch
                  name="memoryOnlyMode"
                  label="公用电脑内存模式"
                  help="借用或共用电脑上建议开启：极速记录只留在内存里，关闭软件即清空。"
                  checked={settings.memoryOnlyMode}
                  onChange={(v) => void patch({ memoryOnlyMode: v }, v ? "已开启公用电脑内存模式。" : "已关闭公用电脑内存模式。")}
                />
                {settings.memoryOnlyMode && (counts?.disk ?? 0) > 0 && (
                  <p className="flex items-center gap-2 text-[13px] text-ink-700">
                    <span className="flex-1">磁盘中还有 {counts!.disk} 条旧记录</span>
                    <Button
                      size="sm"
                      onClick={async () => {
                        try {
                          const r = await api.quickClearAll("DiskOnly");
                          toast(r.failedCount ? "warn" : "ok", r.failedCount ? `已清空 ${r.deletedCount} 条，另有 ${r.failedCount} 条未能删除。` : `已清空磁盘中的 ${r.deletedCount} 条临时记录。`);
                        } catch (e) {
                          toast("block", toCommandError(e).message);
                        }
                        bumpQuick();
                        load();
                      }}
                    >
                      一并清空
                    </Button>
                  </p>
                )}
                <Button size="sm" variant="dangerOutline" disabled={!total} onClick={() => setClearing(true)}>
                  清空记录{total ? `（${total} 条）` : ""}
                </Button>
              </div>

              <div className="space-y-1.5">
                <Row label="全局词表" help={settings.memoryOnlyMode ? "内存模式下，本轮修改只在关闭前生效，不写入磁盘。" : "同时生效于极速模式与新建项目，用本机账号加密保存。"}>
                  <Button size="sm" onClick={() => setManaging(true)}>
                    管理词表
                  </Button>
                </Row>
                <p className="text-[12px] text-ink-500">{rules ? `总是放行 ${rules.allow.length} 条 · 总是替换 ${rules.block.length} 条` : "正在读取…"}</p>
              </div>

              <div className="space-y-1.5">
                <Row label="数据目录" help={portable ? "程序同级目录：数据在程序旁的 data 文件夹，带走整个文件夹即可迁移。" : "本机应用目录：数据只存在这台电脑，不会同步到云端。"}>
                  <Button size="sm" icon="folder" onClick={() => api.openInFileManager("DataDir").catch((e) => toast("block", toCommandError(e).message))}>
                    打开目录
                  </Button>
                </Row>
                <p className="break-all bg-ink-50 px-2.5 py-1.5 font-mono text-[12px] text-ink-600" data-selectable="true">
                  {boot.dataDirDisplay}
                </p>
                <p className="pt-1 text-[13px] font-medium text-ink-800">记住口令的项目</p>
                <RememberedProjects />
              </div>

              <div className="space-y-1">
                <p className="text-[13px] font-medium text-ink-800">快捷键</p>
                <table className="w-full text-[12px]">
                  <tbody>
                    {SHORTCUTS.map(([k, v]) => (
                      <tr key={k} className="border-b border-ink-100 last:border-0">
                        <td className="whitespace-nowrap py-1 pr-3 font-mono text-ink-800">{k}</td>
                        <td className="py-1 text-ink-600">{v}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          </details>

          <Group title="关于">
            <p className="text-[13px] text-ink-700" title="纯离线桌面软件，不连接任何网络，不检查更新、不上传数据。采用 Apache-2.0 开源协议。">
              版本 {boot.appVersion} · 纯离线 · Apache-2.0
            </p>
            <NoticesButton />
          </Group>
        </div>
      </aside>
      {clearing && (
        <ConfirmDialog
          title="清空全部临时记录"
          confirm="立即销毁全部"
          onClose={() => setClearing(false)}
          onConfirm={async () => {
            try {
              const r = await api.quickClearAll("All");
              toast(r.failedCount ? "warn" : "ok", r.failedCount ? `已销毁 ${r.deletedCount} 条，另有 ${r.failedCount} 条未能删除，请稍后重试。` : `已销毁全部 ${r.deletedCount} 条极速临时记录。`);
            } catch (e) {
              toast("block", toCommandError(e).message);
            }
            setClearing(false);
            bumpQuick();
            load();
          }}
        >
          确定立即销毁全部 {total} 条极速临时记录？销毁后已外发但未转为项目的文件将无法再自动还原。
        </ConfirmDialog>
      )}
      {managing && (
        <Dialog
          title="管理全局词表"
          width="max-w-3xl"
          onClose={() => {
            setManaging(false);
            load();
          }}
        >
          <Rules />
        </Dialog>
      )}
    </>
  );
}

function Group({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="space-y-2">
      <h3 className="border-b border-ink-900 pb-1 font-serif text-[15px] font-bold tracking-[0.04em] text-ink-900">{title}</h3>
      {children}
    </section>
  );
}

/** 设置项一行：标签 + 「?」悬停说明（说明书段落一律收进气泡，不常驻）。 */
function Row({ label, help, children }: { label: string; help?: string; children?: React.ReactNode }) {
  return (
    <div className="relative flex min-h-8 items-center gap-2 text-[14px] text-ink-800">
      <span className="shrink-0">{label}</span>
      {help && <Help text={help} />}
      <span className="flex-1" />
      {children}
    </div>
  );
}

/** 「ⓘ」：悬停或点击展开说明（说明书段落不常驻）；失焦即收起。说明浮在所在设置行下方，不挤动布局。 */
function Help({ text }: { text: string }) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <button
        type="button"
        aria-label={text}
        aria-expanded={open}
        title={open ? undefined : text}
        onClick={() => setOpen((v) => !v)}
        onBlur={() => setOpen(false)}
        className={`flex h-6 w-6 shrink-0 cursor-help items-center justify-center rounded-sm hover:text-ink-800 focus-visible:text-ink-800 ${open ? "text-ink-800" : "text-ink-500"}`}
      >
        <Icon name="info" className="h-3.5 w-3.5" />
      </button>
      {open && (
        <span role="note" className="absolute left-0 right-0 top-full z-10 mt-1 block whitespace-normal border border-ink-300 bg-white px-3 py-2 text-[12px] leading-relaxed text-ink-700 shadow-[0_6px_16px_-8px_rgba(29,27,24,0.35)]">
          {text}
        </span>
      )}
    </>
  );
}

function Switch({ name, label, help, checked, onChange }: { name: string; label: string; help?: string; checked: boolean; onChange: (v: boolean) => void }) {
  return (
    <div className="relative flex min-h-8 items-center gap-2 text-[14px] text-ink-800">
      <label htmlFor={`setting-${name}`} className="shrink-0 cursor-pointer">
        {label}
      </label>
      {help && <Help text={help} />}
      <span className="flex-1" />
      <input id={`setting-${name}`} type="checkbox" role="switch" name={name} className="h-4 w-4 accent-ink-800" checked={checked} onChange={(e) => onChange(e.target.checked)} />
    </div>
  );
}
