// 三类数值界面：底栏左侧「金额 · 比率 · 其他定量数据」三个同款控件「名称 + 总处数 + 紧凑下拉」，
// 其后「表格明细 ⌃」开关；表格明细抽屉里三类表格列都可逐列勾选。某类开着且取消了部分列时，下拉实时回显「部分遮罩 / 部分缩放」。
import { useCallback, useId, useState } from "react";
import type { AmountMode, FileMaskPolicyDto, InspectedFileDto, NumericColumnDto, NumericMode, QuickSettingsDto } from "../api/types.ts";
import { selectWidth } from "../lib/logic.ts";
import { columnCounts, kindDetail, selectKind, selectedColumns, stateLabel, withColumns, KIND_NAME, type ColumnTable, type Kind, type KindStat, type NumericModes, type NumericPlan } from "../lib/numeric.ts";
import { defaultPolicies, withPolicy } from "../lib/risks.ts";
import { Icon } from "../ui/kit.tsx";
import { useColumnsDrawer } from "./ActionBar.tsx";

type Mode = AmountMode | NumericMode;

/**
 * 每批的文件策略与三类数值开关（双模式共用）。比率、其他定量数据初值取设置里的偏好，只对本批生效；表格列默认全选。
 * 选「随机等比缩放」先过风险确认（ensureScale 返回 false 即维持原状）；restore 把某类全表列重新勾上。
 */
export function useNumeric(files: InspectedFileDto[], settings: QuickSettingsDto, ensureScale: () => Promise<boolean>) {
  const [policies, setPolicies] = useState(() => defaultPolicies(files));
  const [modes, setModes] = useState<NumericModes>(() => ({ amount: "Mask", ratio: settings.ratioMode ?? "Pass", quantity: settings.quantityMode ?? "Pass" }));
  const setPolicy = useCallback((fileId: string, p: Partial<FileMaskPolicyDto>) => setPolicies((x) => ({ ...x, [fileId]: withPolicy(x[fileId] ?? { fileId }, p) })), []);
  const onMode = async (kind: Kind, v: Mode) => {
    if (kind === "amount" && v === "Scale" && !(await ensureScale())) return false;
    setModes((m) => ({ ...m, [kind]: v }));
    return true;
  };
  const restore = (tables: ColumnTable[]) => (kind: Kind) => setPolicies((p) => selectKind(tables, p, kind));
  return { policies, setPolicy, modes, onMode, restore };
}
const OPTIONS: Record<Kind, Array<{ value: Mode; label: string }>> = {
  amount: [
    { value: "Mask", label: "遮罩" },
    { value: "Scale", label: "随机等比缩放" },
    { value: "Pass", label: "保留" },
  ],
  ratio: [
    { value: "Pass", label: "保留" },
    { value: "Mask", label: "遮罩" },
  ],
  quantity: [
    { value: "Pass", label: "保留" },
    { value: "Mask", label: "遮罩" },
  ],
};
const HELP: Record<Kind, string> = {
  amount: "遮罩为 [金额1]；随机等比缩放用本批同一随机倍数放大，可还原；保留时公开基准仍遮罩。",
  ratio: "百分比、利率、基点等。默认保留；遮罩为 [比率1]，不参与金额缩放。",
  quantity: "带面积、股数、吨、户等量词的数字。默认保留；遮罩为 [数值1]。期限、条款序号不算。",
};
/** 部分态在下拉里的占位值（只用于显示，不会发给后端）。 */
const SHOWN = "Shown";

/** 「名称 N 处 [下拉]」：三类数值完全同款。部分态时下拉显示「部分遮罩 / 部分缩放」等，重选「遮罩 / 随机等比缩放」即恢复该类全表列。 */
function NumericSelect({ kind, stat, mode, onPick, disabled }: { kind: Kind; stat: KindStat; mode: Mode; onPick: (v: Mode) => void; disabled?: boolean }) {
  const id = useId();
  const partial = mode !== "Pass" && stat.state !== "full" && stat.state !== "off";
  const shown = stateLabel(stat, mode);
  const on = mode !== "Pass";
  return (
    <span
      title={`${kindDetail(kind, stat)}\n${HELP[kind]}${partial ? "\n重选「遮罩」恢复全部表格列。" : ""}`}
      className="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap text-[13px] text-ink-600"
      data-numeric={kind}
      data-state={partial ? "partial" : on ? "on" : "off"}
    >
      <label htmlFor={id}>{KIND_NAME[kind]}</label>
      <b className="font-serif text-[15px] font-bold tabular-nums leading-none text-ink-900">{stat.total}</b>
      <span className="-ml-0.5" data-squeeze>
        处
      </span>
      {/* 自绘箭头：原生箭头在 WebView2 与 WKWebView 上占宽不同，按选中项收窄后会把字挤成「…」。 */}
      <span className="relative inline-flex">
        <select
          id={id}
          value={partial ? SHOWN : mode}
          disabled={disabled}
          aria-label={`${KIND_NAME[kind]} ${stat.total} 处，当前${shown}`}
          onChange={(e) => onPick(e.target.value as Mode)}
          style={{ width: selectWidth(shown) }}
          className={`h-8 max-w-[190px] appearance-none truncate rounded-sm border bg-white pl-2 pr-6 text-[13px] hover:border-ink-600 disabled:bg-ink-50 disabled:text-ink-400 ${
            on ? `border-seal-300 text-seal-800 ${partial ? "border-dashed" : ""}` : "border-ink-300 text-ink-900"
          }`}
        >
          {partial && (
            <option value={SHOWN} disabled>
              {shown}
            </option>
          )}
          {OPTIONS[kind].map((o) => (
            <option key={o.value} value={o.value}>
              {o.label}
            </option>
          ))}
        </select>
        <Icon name="chevronDown" className="pointer-events-none absolute right-1.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-ink-500" />
      </span>
    </span>
  );
}

/**
 * 底栏左侧数值整体区（双模式一致）：金额 · 比率 · 其他定量数据，零命中的那一类不渲染；有表格数值列时末尾是「表格明细 ⌃」。
 * onMode 返回 false 表示用户取消（如随机等比缩放的风险确认），此时不动列勾选。
 * 部分态下重选「遮罩 / 随机等比缩放」恢复该类全表列（onRestore）；从「保留」重开则复用原勾选。
 */
export function NumericControls({
  plan,
  modes,
  onMode,
  onRestore,
  disabled,
}: {
  plan: NumericPlan;
  modes: NumericModes;
  onMode: (kind: Kind, v: Mode) => boolean | void | Promise<boolean | void>;
  onRestore: (kind: Kind) => void;
  disabled?: boolean;
}) {
  const drawer = useColumnsDrawer();
  const kinds = (["amount", "ratio", "quantity"] as const).filter((k) => plan[k].total > 0);
  if (!kinds.length && !drawer) return null;
  const pick = async (kind: Kind, v: Mode) => {
    const st = plan[kind];
    const restore = v !== "Pass" && modes[kind] !== "Pass" && st.state !== "full";
    if ((await onMode(kind, v)) === false) return;
    if (restore) onRestore(kind);
  };
  return (
    <span className="contents" data-numeric-controls>
      {kinds.map((k) => (
        <NumericSelect key={k} kind={k} stat={plan[k]} mode={modes[k]} onPick={(v) => void pick(k, v)} disabled={disabled} />
      ))}
      {drawer && (
        <button
          type="button"
          onClick={drawer.toggle}
          disabled={disabled}
          aria-expanded={drawer.open}
          aria-controls={drawer.open ? drawer.id : undefined}
          title={drawer.open ? "收起表格明细" : "按表格明细勾选"}
          className={`inline-flex h-8 shrink-0 items-center gap-1 whitespace-nowrap rounded-sm border px-2 text-[13px] font-medium disabled:cursor-not-allowed disabled:opacity-60 ${
            drawer.open ? "border-ink-800 bg-white text-ink-900" : "border-ink-300 bg-ink-50 text-ink-800 hover:border-ink-600 hover:bg-white"
          }`}
          aria-label="表格明细"
          data-numeric-columns-open
        >
          {/* 底栏最紧时（data-fit~="4"）只留表格图标与箭头，名称在悬停与读屏里。 */}
          <span className="hidden" data-squeeze-icon>
            <Icon name="table" className="h-4 w-4 text-ink-700" />
          </span>
          <span data-squeeze-text>表格明细</span>
          <Icon name={drawer.open ? "chevronDown" : "chevronUp"} className="h-3.5 w-3.5 text-ink-500" />
        </button>
      )}
    </span>
  );
}

const KIND = {
  amount: { label: "金额", cls: "border-ink-300 text-ink-700" },
  ratio: { label: "比率", cls: "border-amber-300 bg-amber-50 text-amber-800" },
  quantity: { label: "其他定量数据", cls: "border-sky-200 bg-sky-50 text-sky-800" },
} as const;
const MODE_WORD: Record<Mode, string> = { Mask: "遮罩", Scale: "随机等比缩放", Pass: "保留" };

function Col({ c, checked, off, onChange, title }: { c: NumericColumnDto; checked: boolean; off: boolean; onChange: (v: boolean) => void; title: string }) {
  const ref = c.columnRef.split(":")[0];
  const head = c.headerText || "无表头";
  const anchors = c.publicAnchorCount ? `，其中公开基准 ${c.publicAnchorCount} 个始终遮罩` : "";
  return (
    <label title={`${ref} 列 · ${head}（${c.sampleCount} 个数值${anchors}）\n${title}`} className={`flex h-6 cursor-pointer items-center gap-1 whitespace-nowrap ${off ? "text-ink-500" : "text-ink-800"}`}>
      <input type="checkbox" className="h-3.5 w-3.5 accent-ink-800" checked={checked} onChange={(e) => onChange(e.target.checked)} />
      <span className="font-mono text-[12px] text-ink-500">{ref}</span>
      <span className="max-w-[7em] truncate">{head}</span>
    </label>
  );
}

/**
 * 「表格明细」专属抽屉：顶部一行汇总与「收起」，其下直接列出每张表的金额 / 比率 / 其他定量数据勾选框（不默认折叠）。
 * 三类列都可逐列勾选；某类在底栏为「保留」时勾选保留不丢，重开时复用（勾选框照常可改，悬停说明暂不生效）。
 */
export function NumericColumns({
  tables,
  policies,
  setPolicy,
  modes,
}: {
  tables: ColumnTable[];
  policies: Record<string, FileMaskPolicyDto>;
  setPolicy: (fileId: string, p: Partial<FileMaskPolicyDto>) => void;
  modes: NumericModes;
}) {
  const drawer = useColumnsDrawer();
  const files = [...new Map(tables.map((t) => [t.fileId, t.fileName])).entries()];
  // 多文件时每个文件可单独收起；默认全部展开，点开即见勾选框。
  const [closed, setClosed] = useState<Record<string, boolean>>({});
  if (!tables.length) return null;
  const all = columnCounts(tables, policies);
  const multi = files.length > 1;
  const part = (c: ReturnType<typeof columnCounts>) =>
    (["amount", "ratio", "quantity"] as const)
      .filter((k) => c[k] > 0)
      .map((k) => `${KIND[k].label} ${c[`${k}On`]}/${c[k]} 列`)
      .join(" · ");
  return (
    <section aria-label="表格明细" data-numeric-columns>
      <div className="sticky top-0 z-[1] -mx-3 flex h-9 items-center gap-3 border-b border-dotted border-ink-300 bg-ink-50 px-3 text-[13px]">
        <span className="shrink-0 font-serif text-[15px] font-bold text-ink-900">表格明细</span>
        <span
          className="min-w-0 flex-1 truncate text-[12px] tabular-nums text-ink-600"
          data-numeric-columns-summary
          title={`勾选的列按底栏处理：金额${MODE_WORD[modes.amount]}、比率${MODE_WORD[modes.ratio]}、其他定量数据${MODE_WORD[modes.quantity]}。取消的列保留原文，公开基准仍遮罩。`}
        >
          {tables.length} 张表 · {part(all)}
        </span>
        {drawer && (
          <button type="button" onClick={drawer.toggle} title="收起表格明细" className="inline-flex h-7 shrink-0 items-center gap-0.5 rounded-sm px-1 text-[12px] font-medium text-ink-700 underline decoration-ink-300 underline-offset-4 hover:text-ink-900 hover:decoration-ink-800" data-numeric-columns-close>
            收起
            <Icon name="chevronDown" className="h-3.5 w-3.5" />
          </button>
        )}
      </div>
      {files.map(([fileId, fileName]) => {
        const own = tables.filter((t) => t.fileId === fileId);
        const shown = !closed[fileId];
        return (
          <div key={fileId} className="border-b border-dotted border-ink-300 py-1 last:border-b-0" data-file={fileId}>
            {multi && (
              <button type="button" aria-expanded={shown} onClick={() => setClosed((o) => ({ ...o, [fileId]: shown }))} className="flex h-7 w-full items-center gap-2 text-left text-[12px] text-ink-600 hover:text-ink-900">
                <span className="min-w-0 flex-1 truncate">
                  <span className="text-ink-800">{fileName}</span> · {own.length} 张表 · {part(columnCounts(own, policies))}
                </span>
                <span className="shrink-0 underline decoration-ink-300 underline-offset-4">{shown ? "收起" : "展开"}</span>
              </button>
            )}
            {shown &&
              own.map((t) => {
                const p = policies[fileId];
                const sel = selectedColumns(t, p);
                const set = (ref: string, on: boolean) => setPolicy(fileId, withColumns(t, tables, p, on ? [...sel, ref] : sel.filter((x) => x !== ref)));
                const group = (kind: Kind, cols: NumericColumnDto[]) => {
                  const off = modes[kind] === "Pass";
                  return (
                    cols.length > 0 && (
                      <span className="flex flex-wrap items-center gap-x-3 gap-y-0.5" data-kind={kind}>
                        <span className={`rounded-sm border px-1 text-[12px] leading-[18px] ${KIND[kind].cls}`} title={off ? `底栏「${KIND_NAME[kind]}」为保留，勾选在改为遮罩后生效` : undefined}>
                          {KIND[kind].label}
                        </span>
                        {cols.map((col) => (
                          <Col
                            key={col.columnRef}
                            c={col}
                            checked={sel.includes(col.columnRef)}
                            off={off}
                            onChange={(v) => set(col.columnRef, v)}
                            title={off ? `底栏「${KIND_NAME[kind]}」为保留，勾选在改为遮罩后生效` : `勾选后按底栏「${KIND_NAME[kind]}」${MODE_WORD[modes[kind]]}`}
                          />
                        ))}
                      </span>
                    )
                  );
                };
                return (
                  <div key={`${t.source}:${t.key}`} className="flex min-h-7 flex-wrap items-center gap-x-4 gap-y-0.5 py-0.5 text-[13px]" data-table={t.key}>
                    <span className="w-16 shrink-0 truncate text-[12px] text-ink-500" title={t.source === "word" ? `Word ${t.label}` : t.label}>
                      {t.label}
                      {t.hidden && "（隐藏）"}
                    </span>
                    {group("amount", t.amount)}
                    {group("ratio", t.ratio)}
                    {group("quantity", t.quantity)}
                  </div>
                );
              })}
          </div>
        );
      })}
    </section>
  );
}
