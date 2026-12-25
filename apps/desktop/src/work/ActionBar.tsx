// 固定底部风险条与操作栏：贴底不随列表滚走。
// 两个互斥抽屉——风险条只展开文件级安全风险；「表格选列」只展开表格数值列（贴在操作行上方）。
// 操作行左右分区：左侧「数值整体区」（金额 · 比率 · 定量 · 表格选列），右侧「输出操作区」（PDF · 输出到）紧挨主按钮（Ctrl+Enter）。
import { createContext, useContext, useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { RiskTone } from "../lib/risks.ts";
import { keyHint } from "../lib/shell.ts";
import { Button, Icon, dialogOpen, type IconName } from "../ui/kit.tsx";

const TONE: Record<RiskTone, { icon: IconName; cls: string }> = {
  ok: { icon: "check", cls: "text-emerald-800" },
  info: { icon: "info", cls: "text-ink-700" },
  warn: { icon: "alert", cls: "text-amber-900 bg-amber-50" },
  block: { icon: "cross", cls: "text-rose-800 bg-rose-50" },
};

export type BarDrawer = "risk" | "columns" | null;

/** 底栏抽屉状态：给左侧「表格选列」按钮切换专属面板用（只在有表格数值列面板时可用）。 */
const DrawerCtx = createContext<{ open: boolean; toggle: () => void; id: string } | null>(null);
export const useColumnsDrawer = () => useContext(DrawerCtx);

/** 控件区最多让位几档（app.css 里 data-fit~="1"…"5"）。 */
const FIT_MAX = 5;

export function ActionBar({
  tone,
  risk,
  panel,
  columns,
  controls,
  output,
  primary,
  secondary,
  autoOpen,
  openSignal,
}: {
  /** 递增即展开风险面板（报错「去处理」）。 */
  openSignal?: number;
  /** 有阻断风险需要在面板里逐项处置时自动展开。 */
  autoOpen?: boolean;
  tone: RiskTone;
  risk: string;
  /** 风险条展开后的逐项处置面板：只放文件级安全风险与文件处理选项，不放表格数值列。 */
  panel?: ReactNode;
  /** 「表格选列」专属面板（表格数值列），与风险面板互斥展开。 */
  columns?: ReactNode;
  /** 左侧数值整体区：金额 · 比率 · 定量 · 表格选列。 */
  controls?: ReactNode;
  /** 右侧输出操作区，紧挨主按钮：PDF · 输出到（粘贴文字时为复制选项）。 */
  output?: ReactNode;
  /** hint：禁用时悬停说明原因（如先处理顶部待确认短简称）。 */
  primary: { label: string; onClick: () => void; disabled?: boolean; busy?: boolean; icon?: IconName; hint?: string };
  secondary?: ReactNode;
}) {
  const [drawer, setDrawer] = useState<BarDrawer>(null);
  const columnsId = useId();
  const run = useRef(primary);
  const bar = useRef<HTMLElement>(null);
  run.current = primary;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      // 另一模式隐藏着的操作栏不响应。
      if (!(e.metaKey || e.ctrlKey) || e.key !== "Enter" || dialogOpen() || !bar.current?.offsetParent) return;
      e.preventDefault();
      const p = run.current;
      if (!p.disabled && !p.busy) p.onClick();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);
  useEffect(() => {
    if (autoOpen || openSignal) setDrawer("risk");
  }, [autoOpen, openSignal]);
  // 控件区自适应让位（规则见 app.css [data-bar-row]）：每次渲染后实测，装不下就加一档；窗口变宽变窄都从 0 档重新量。
  const box = useRef<HTMLDivElement>(null);
  const [fit, setFit] = useState(0);
  useLayoutEffect(() => {
    const el = box.current;
    if (el && fit < FIT_MAX && el.scrollWidth > el.clientWidth + 1) setFit(fit + 1);
  });
  // 量整行宽度而不是左侧控件区：右侧输出区收起「输出到：」会让左侧变宽，量左侧会来回重置、反复跳档。
  const row = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = row.current;
    if (!el) return;
    let width = el.clientWidth;
    const ro = new ResizeObserver(() => {
      if (el.clientWidth === width) return;
      width = el.clientWidth;
      setFit(0);
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);
  const t = TONE[tone];
  const riskOpen = drawer === "risk" && !!panel;
  const columnsOpen = drawer === "columns" && !!columns;
  const fitAttr = Array.from({ length: fit }, (_, i) => i + 1).join(" ") || undefined;
  const ctx = columns ? { open: columnsOpen, toggle: () => setDrawer((d) => (d === "columns" ? null : "columns")), id: columnsId } : null;
  return (
    <DrawerCtx.Provider value={ctx}>
    <footer ref={bar} className="shrink-0 border-t-[1.5px] border-ink-900 bg-ink-50" data-gate="actionbar">
      {riskOpen && (
        <div className="max-h-[38vh] overflow-y-auto border-b border-ink-200 px-3 py-2.5" data-drawer="risk">
          {panel}
        </div>
      )}
      <button
        type="button"
        disabled={!panel}
        aria-expanded={panel ? riskOpen : undefined}
        onClick={() => setDrawer((d) => (d === "risk" ? null : "risk"))}
        className={`flex h-8 w-full items-center gap-2 border-b border-dotted border-ink-300 px-3 text-left text-[13px] ${t.cls} ${panel ? "hover:brightness-[0.98]" : "cursor-default"}`}
      >
        <Icon name={t.icon} className="h-4 w-4 shrink-0" />
        <span className="min-w-0 flex-1 truncate" aria-live="polite">
          {risk}
        </span>
        {panel && <Icon name={riskOpen ? "chevronDown" : "chevronUp"} className="h-4 w-4 shrink-0 opacity-70" />}
      </button>
      {/* 表格数值列面板贴在操作行上方，紧挨触发它的「表格选列」；表头随滚动吸顶，收起按钮始终可见。 */}
      {columnsOpen && (
        <div id={columnsId} className="max-h-[38vh] overflow-y-auto border-b border-ink-200 bg-ink-50 px-3 pb-2.5" data-drawer="columns">
          {columns}
        </div>
      )}
      <div ref={row} className="flex h-12 flex-nowrap items-center gap-3 px-3" data-bar-row data-fit={fitAttr}>
        {/* 控件区撑满整行高度，下拉与开关的焦点外环不被裁掉。 */}
        <div ref={box} className="flex min-w-0 flex-1 flex-nowrap items-center gap-3 self-stretch overflow-hidden" data-bar-controls data-fit={fitAttr}>
          {controls}
        </div>
        {secondary}
        {output && (
          <div className="flex shrink-0 flex-nowrap items-center gap-3 self-stretch" data-bar-output>
            <span aria-hidden className="h-6 w-0 border-l border-dotted border-ink-300" />
            {output}
          </div>
        )}
        {/* 禁用的按钮收不到悬停，说明挂在外层。 */}
        <span className="shrink-0" title={primary.disabled && primary.hint ? primary.hint : undefined} data-primary-hint={(primary.disabled && primary.hint) || undefined}>
          <Button variant="primary" size="lg" icon={primary.icon ?? "shield"} disabled={primary.disabled} busy={primary.busy} onClick={primary.onClick} title={primary.disabled && primary.hint ? primary.hint : keyHint("Ctrl+Enter")}>
            {primary.label}
          </Button>
        </span>
      </div>
    </footer>
    </DrawerCtx.Provider>
  );
}
