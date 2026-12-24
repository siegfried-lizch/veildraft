// 同屏摘要（极速与项目模式共用）：顶栏只有「总替换数 + 筛选 + 补漏」；每行「勾选 + 原文 → 代号 + 频次 + 1 个状态」，
// 「改词」「看原文」是行内常驻轻按钮。所有勾选都由 MaskPlan 决定。
// 每个分组头（含复查新发现、地区名与低置信）右侧统一「全选 / 取消全选」+「展开 / 收起」；低置信区按六类提示显示类别与原因。
// 未确认短简称在顶部独立待办条点名（定位 / 全替换 / 全保留），与底栏文件风险彻底分开。
import { useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { ReviewBadgeKind } from "../api/types.ts";
import { RegionLinkDialog } from "./RegionLinkDialog.tsx";
import { useApp } from "../app/context.tsx";
import { FIND_EVENT } from "../lib/shell.ts";
import { BADGE_LABEL, badgeCounts, allSelected, groupRows, pendingLine, pendingShort, regionConflicts, type RegionConflict, regionInKeptPublic, selectTargets, type SummaryGroup, type SummaryRow, type SummaryTotal } from "../lib/quick.ts";
import { Icon, useToast, MenuButton, type MenuItem } from "../ui/kit.tsx";

export function BatchSummary({
  rows,
  lowRows = [],
  isOn,
  onToggle: applyToggle,
  onRegions,
  onOpen,
  onEdit,
  onDecide,
  activeKey,
  menu,
  total,
  onBack,
  headerRight,
  banner,
  empty,
  footer,
  busy,
  reveal,
}: {
  rows: SummaryRow[];
  lowRows?: SummaryRow[];
  isOn: (r: SummaryRow) => boolean;
  onToggle: (r: SummaryRow, on: boolean) => void;
  /** 地区名分组头「全选 / 取消全选」（未筛选时）：true 全部替换，false 全部保留，落成一次 toggle_regions。 */
  onRegions?: (on: boolean) => void;
  /** 改词：修正抓偏的词或改类别。 */
  onEdit: (r: SummaryRow) => void;
  /** 看原文：打开上下文抽屉。 */
  onOpen: (r: SummaryRow) => void;
  /** 未确认短简称：确认替换或不替换。 */
  onDecide?: (r: SummaryRow, replace: boolean) => void;
  activeKey?: string | null;
  menu?: (r: SummaryRow) => MenuItem[];
  total: SummaryTotal;
  onBack?: () => void;
  headerRight?: ReactNode;
  banner?: ReactNode;
  empty?: ReactNode;
  footer?: ReactNode;
  busy?: boolean;
  /** 外部要求定位到某行（改词合并后切到目标词条）：清筛选、平滑滚到该行、聚焦并短暂高亮。 */
  reveal?: { key: string; n: number } | null;
}) {
  const [query, setQuery] = useState("");
  /** 收起的分组：只有「低置信」默认收起，其余全部默认展开；筛选、定位与改词合并定位时自动展开命中分组。 */
  const [closed, setClosed] = useState<Partial<Record<SummaryGroup, boolean>>>({ low: true });
  const filter = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const groups = useMemo(() => groupRows(rows, query), [rows, query]);
  const low = useMemo(() => {
    const q = query.trim().toLowerCase();
    return lowRows.filter((r) => !q || r.original.toLowerCase().includes(q));
  }, [lowRows, query]);

  const [badge, setBadge] = useState<ReviewBadgeKind | "all">("all");
  const counts = badgeCounts(low);
  const activeBadge = !query.trim() && counts.length > 1 && counts.some((c) => c.badge === badge) ? badge : "all";
  const lowList = activeBadge === "all" ? low : low.filter((r) => r.badge === activeBadge);
  /** 待定位的行与刚定位、正在高亮的行。 */
  const [seek, setSeek] = useState<string | null>(null);
  const [flash, setFlash] = useState<string | null>(null);
  const pending = pendingShort(rows).filter((r) => !isOn(r));

  const locate = (key: string) => {
    setQuery("");
    const g = rows.find((r) => r.key === key)?.group ?? (lowRows.some((r) => r.key === key) ? "low" : null);
    if (g === "low" && lowRows.find((r) => r.key === key)?.badge !== badge) setBadge("all");
    if (g) setClosed((c) => ({ ...c, [g]: false }));
    setSeek(key);
  };
  useEffect(() => {
    if (!seek) return;
    const el = list.current?.querySelector<HTMLElement>(`[data-key="${CSS.escape(seek)}"]`);
    if (!el) {
      // 目标行这一版还没渲染出来：等下一次渲染，1 秒后仍找不到就放弃。
      const t = setTimeout(() => setSeek(null), 1000);
      return () => clearTimeout(t);
    }
    const smooth = !window.matchMedia?.("(prefers-reduced-motion: reduce)").matches;
    el.scrollIntoView({ block: "center", behavior: smooth ? "smooth" : "auto" });
    el.focus({ preventScroll: true });
    setFlash(seek);
    setSeek(null);
  });
  useEffect(() => {
    if (!flash) return;
    const t = setTimeout(() => setFlash(null), 1600);
    return () => clearTimeout(t);
  }, [flash]);
  useEffect(() => {
    if (reveal) locate(reveal.key);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [reveal?.n]);

  const shownGroup = (k: SummaryGroup) => !!query.trim() || !closed[k];

  /**
   * 分组头「全选 / 取消全选」：只作用于本组当前列出的可勾选项（筛选时即命中项），黑名单必替项原样保留。
   * 地区名未筛选时落成一次 toggle_regions——合流（）在 selectRegions 里接入含地名公共机构的联动轻确认；
   * 低置信区的「疑似公共机构」不在地区名或公共机构分组里，绝不随地区名一起勾选。
   */
  const { settings } = useApp();
  const toast = useToast();
  const regions = rows.filter((r) => r.isRegion);
  const [confirm, setConfirm] = useState<RegionConflict[] | null>(null);
  const [linked, setLinked] = useState<Set<string>>(new Set());
  const onToggle = (r: SummaryRow, on: boolean) => {
    if (!on && linked.has(r.key)) setLinked((s) => new Set([...s].filter((k) => k !== r.key)));
    applyToggle(r, on);
  };
  const linkedOn = rows.filter((r) => linked.has(r.key) && isOn(r));
  const [byDefault] = useState(() => settings.maskRegionsByDefault && regions.some(isOn));
  const bannerConflicts = byDefault ? regionConflicts(rows, isOn, regions.filter(isOn)) : [];
  const link = (list: RegionConflict[]) => {
    for (const c of list) onToggle(c.row, true);
    setLinked((s) => new Set([...s, ...list.map((c) => c.row.key)]));
  };
  const selectRegions = (on: boolean) => {
    if (on) {
      const conflicts = regionConflicts(rows, isOn);
      if (conflicts.length) return setConfirm(conflicts);
    } else {
      for (const r of linkedOn) onToggle(r, false);
      setLinked(new Set());
    }
    onRegions?.(on);
  };
  const selectAll = (k: SummaryGroup, list: SummaryRow[], on: boolean) => {
    setClosed((c) => ({ ...c, [k]: false }));
    if (k === "region" && onRegions && !query.trim()) return selectRegions(on);
    for (const r of selectTargets(list, isOn, on)) onToggle(r, on);
  };
  const selectButton = (k: SummaryGroup, label: string, list: SummaryRow[]) => {
    const all = allSelected(list, isOn);
    if (all === null) return null;
    return (
      <button
        type="button"
        disabled={busy}
        onClick={() => selectAll(k, list, !all)}
        title={all ? `「${label}」改为全部保留原文${list.some((r) => r.checkable === false) ? "（必须替换的词不变）" : ""}` : `「${label}」全部勾选替换`}
        className="flex h-6 items-center rounded-sm px-1 text-[12px] font-medium text-seal-800 underline decoration-seal-200 underline-offset-4 hover:decoration-seal-700 disabled:opacity-50"
        data-select-all={k}
        aria-pressed={all}
      >
        {all ? "取消全选" : "全选"}
      </button>
    );
  };

  useEffect(() => {
    const onFind = () => filter.current?.focus();
    window.addEventListener(FIND_EVENT, onFind);
    return () => window.removeEventListener(FIND_EVENT, onFind);
  }, []);

  // ↑/↓ 在行间移动焦点，Space 勾选，Enter 看原文，E 改词。
  const onKey = (e: React.KeyboardEvent<HTMLDivElement>, r: SummaryRow) => {
    if (e.target !== e.currentTarget) return;
    if (e.key === " ") {
      e.preventDefault();
      if (r.checkable !== false) onToggle(r, !isOn(r));
    } else if (e.key === "Enter") {
      e.preventDefault();
      onOpen(r);
    } else if (e.key.toLowerCase() === "e" && r.checkable !== false) {
      e.preventDefault();
      onEdit(r);
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const all = Array.from(list.current?.querySelectorAll<HTMLElement>("[data-row]") ?? []);
      const i = all.indexOf(e.currentTarget);
      all[Math.max(0, Math.min(all.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))]?.focus();
    }
  };

  const row = (r: SummaryRow, first: boolean) => {
    const on = isOn(r);
    const frequency = r.checking === "loading" ? "核对中" : r.checking === "error" ? "核对失败" : `×${r.count}`;
    const missing = !r.checking && r.count === 0;
    const waiting = !!r.unconfirmed && !r.decided && !on;
    const holders = regionInKeptPublic(r, rows, isOn);
    // 每行只给一个最要紧的状态。
    const status: { text: string; tone: "amber" | "slate"; title?: string } | null =
      r.checkable === false
        ? { text: "必须替换", tone: "slate", title: r.reason }
        : waiting
          ? { text: "待确认", tone: "amber", title: "两字以内短简称，请选择确认替换或不替换" }
          : r.fromReview
            ? { text: "复查新增", tone: "amber", title: r.where ? `位置：${r.where}` : undefined }
            : holders.length
              ? { text: "机构名里仍有", tone: "amber", title: `“${holders[0].original}”保留了原文，其中仍含“${r.original}”，导出时会被拦下。请同时替换该机构，或保留这个地区名。` }
              : missing
                ? { text: "文中未找到", tone: "amber" }
                : r.badge
                  ? { text: BADGE_LABEL[r.badge], tone: "amber", title: r.reason }
                  : r.confidence === "Medium" || (r.isShort && !r.isPublic)
                    ? { text: "建议核对", tone: "amber", title: r.reason }
                    : r.isSurnameTitle
                      ? { text: "姓氏称谓", tone: "slate", title: "含姓氏称谓，默认隐藏以防推断身份" }
                      : null;
    return (
      <div
        key={r.key}
        data-row
        data-key={r.key}
        data-pending={waiting || undefined}
        role="listitem"
        tabIndex={first ? 0 : -1}
        aria-current={activeKey === r.key ? "true" : undefined}
        aria-label={`${r.original}，${on ? `替换为 ${r.tag ?? "自动分配代号"}` : "保留原文"}，${frequency}${status ? `，${status.text}` : ""}`}
        onKeyDown={(e) => onKey(e, r)}
        // 点行内词条、代号或空白处直接开原文；勾选框、按钮、菜单与状态标签各管各的。
        onClick={(e) => {
          if (!(e.target as Element).closest("input, button, label, [role=menu], [data-tag]")) onOpen(r);
        }}
        className={`group mx-3 flex h-9 cursor-pointer shrink-0 items-center gap-2 border-b border-dotted border-ink-300 px-1.5 text-[14px] ${
          activeKey === r.key ? "bg-seal-50" : waiting || (r.fromReview && on) ? "bg-amber-50" : "hover:bg-ink-50"
        } ${flash === r.key ? "vd-flash" : ""}`}
      >
        <input
          type="checkbox"
          tabIndex={-1}
          className="h-4 w-4 shrink-0 accent-ink-800 disabled:cursor-not-allowed"
          checked={on}
          disabled={r.checkable === false || busy}
          title={r.checkable === false ? r.reason : undefined}
          aria-label={`${on ? "取消替换" : "替换"} ${r.original}`}
          onChange={(e) => onToggle(r, e.target.checked)}
        />
        <span title={r.reason ? `${r.original}\n${r.reason}` : r.original} className={`min-w-0 max-w-[34%] truncate font-semibold ${on ? "text-ink-900" : "text-ink-500 line-through decoration-ink-400"}`}>
          {r.original}
        </span>
        <span className="shrink-0 text-ink-300" aria-hidden="true">
          →
        </span>
        <span className={`min-w-0 shrink truncate rounded-sm border px-1.5 font-mono text-[13px] leading-[20px] ${on ? "border-seal-200 bg-white text-seal-700" : "border-ink-200 text-ink-500"}`}>{on ? (r.tag ?? "自动分配代号") : "保留原文"}</span>
        <span className="shrink-0 text-[12px] tabular-nums text-ink-500">{frequency}</span>
        {linked.has(r.key) && on ? <Tag tone="slate">因替换地区联动</Tag> : status && <Tag tone={status.tone} title={status.title}>{status.text}</Tag>}
        {r.conflict || r.linked ? (
          <span className="min-w-0 flex-1 truncate text-[12px] text-ink-500" title={r.conflict ? r.reason : `关联全称：${r.linked}`} data-hint-note>
            {r.conflict ? r.reason : `关联：${r.linked}`}
          </span>
        ) : (
          <span className="flex-1" />
        )}
        {waiting && onDecide ? (
          <>
            <button type="button" tabIndex={-1} disabled={busy} onClick={() => onDecide(r, true)} className="h-6 shrink-0 whitespace-nowrap rounded-sm bg-amber-700 px-2 text-[12px] font-medium text-white hover:bg-amber-800 disabled:opacity-50">
              确认替换
            </button>
            <button type="button" tabIndex={-1} disabled={busy} onClick={() => onDecide(r, false)} className="h-6 shrink-0 whitespace-nowrap rounded-sm border border-ink-300 px-2 text-[12px] text-ink-700 hover:border-ink-600 disabled:opacity-50">
              不替换
            </button>
          </>
        ) : (
          <RowButton disabled={r.checkable === false || busy} onClick={() => onEdit(r)} label={`改词 ${r.original}`}>
            改词
          </RowButton>
        )}
        <RowButton onClick={() => onOpen(r)} label={`看原文 ${r.original}`} title="查看原文，可拖选修正">
          看原文
        </RowButton>
        {menu && <MenuButton label={`${r.original} 的更多操作`} items={menu(r)} className="opacity-0 group-hover:opacity-100 group-focus-within:opacity-100 focus:opacity-100" />}
      </div>
    );
  };

  let first = true;
  const take = () => {
    const f = first;
    first = false;
    return f;
  };

  return (
    <section className="flex min-h-0 min-w-0 flex-1 flex-col bg-white" aria-label="脱敏摘要">
      <div className="flex h-11 shrink-0 flex-nowrap items-center gap-2 border-b border-ink-200 px-2">
        {onBack && (
          <button type="button" onClick={onBack} title="返回重新选择" aria-label="返回重新选择" className="flex h-8 w-8 shrink-0 items-center justify-center rounded-md text-ink-600 hover:bg-ink-100">
            <Icon name="arrowLeft" className="h-4 w-4" />
          </button>
        )}
        <p className="flex min-w-0 shrink items-baseline gap-1 overflow-hidden whitespace-nowrap text-[12px] text-ink-600" aria-label={total.line} title={total.detail} aria-live="polite" data-total>
          将替换
          <b className="mx-0.5 font-serif text-[19px] font-bold tabular-nums leading-none text-ink-900" data-total-terms>{total.terms}</b>处敏感词
          {total.data !== null && (
            <>
              <span className="mx-1 text-ink-300">·</span>
              <b className="mx-0.5 font-serif text-[19px] font-bold tabular-nums leading-none text-ink-900" data-total-data>{total.data}</b>处数据
            </>
          )}
        </p>
        <span className="flex-1" aria-hidden="true" />
        <span className="relative shrink-0">
          <Icon name="search" className="pointer-events-none absolute left-2 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-ink-400" />
          <input
            ref={filter}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Escape" && query) {
                e.stopPropagation();
                setQuery("");
              }
            }}
            placeholder="筛选词条"
            aria-label="筛选词条"
            className="h-7 w-32 rounded-sm border border-ink-300 bg-ink-50 pl-7 pr-2 text-[13px] placeholder:text-ink-500 hover:border-ink-600 focus:bg-white"
          />
        </span>
        {headerRight}
      </div>
      {bannerConflicts.length > 0 && (
        <p className="flex h-8 shrink-0 items-center gap-2 border-b border-amber-300 bg-amber-50 px-3 text-[12px] text-amber-900" role="status" data-region-banner>
          <Icon name="alert" className="h-4 w-4 shrink-0 text-amber-700" />
          <span className="min-w-0 flex-1 truncate" title={bannerConflicts.map((c) => c.row.original).join("、")}>
            已按设置默认替换地区名，但有 {bannerConflicts.length} 个默认保留的公共机构含对应地名，直接导出会被残留复查拦下。
          </span>
          <button type="button" onClick={() => link(bannerConflicts)} className="flex h-6 shrink-0 items-center rounded-sm px-1 text-[12px] font-medium text-seal-800 underline decoration-seal-200 underline-offset-4 hover:decoration-seal-700">
            一并联动替换
          </button>
        </p>
      )}
      {onDecide && pending.length > 0 && (
        <div className="flex h-10 shrink-0 items-center gap-2 border-b border-amber-400 bg-amber-100 px-3 text-[13px] text-amber-900" role="status" data-short-bar>
          <Icon name="alert" className="h-4 w-4 shrink-0" />
          <span className="min-w-0 flex-1 truncate" title={`两字以内的简称容易误伤普通词，导出前要逐个确认：${pending.map((r) => r.original).join("、")}`}>
            待确认短简称：<b className="font-semibold">{pendingLine(pending)}</b>
          </span>
          <button type="button" onClick={() => locate(pending[0].key)} title="清空筛选，滚到第一个待确认词" className="h-7 shrink-0 whitespace-nowrap rounded-sm px-1.5 font-medium underline decoration-amber-500 underline-offset-4 hover:decoration-amber-900">
            定位
          </button>
          <button type="button" disabled={busy} onClick={() => pending.forEach((r) => onDecide(r, true))} title="全部确认替换为代号" className="h-7 shrink-0 whitespace-nowrap rounded-sm bg-amber-700 px-2.5 font-medium text-white hover:bg-amber-800 disabled:opacity-50">
            全替换
          </button>
          <button type="button" disabled={busy} onClick={() => pending.forEach((r) => onDecide(r, false))} title="全部保留原文，不替换" className="h-7 shrink-0 whitespace-nowrap rounded-sm border border-amber-700/50 bg-white px-2.5 text-amber-900 hover:border-amber-800 disabled:opacity-50">
            全保留
          </button>
        </div>
      )}
      {banner}
      <div ref={list} role="list" aria-label="脱敏词条（↑↓ 移动，空格勾选，Enter 看原文，E 改词）" className="min-h-0 flex-1 overflow-y-auto" style={{ scrollbarGutter: "stable" }}>
        {groups.length === 0 && low.length === 0 ? (
          empty ?? <p className="p-6 text-center text-[13px] text-ink-500">{query ? "没有匹配的词条" : "没有可显示的词条"}</p>
        ) : (
          <>
            {groups.map((g) => {
              const region = g.key === "region";
              const shown = shownGroup(g.key);
              const kept = region ? g.rows.filter((r) => !isOn(r)).length : 0;
              return (
                <div key={g.key} role="group" aria-label={g.label} data-group={g.key}>
                  <GroupHead
                    label={g.label}
                    note={region ? (kept === g.rows.length ? "默认保留" : kept ? `保留 ${kept} 个` : "全部替换") : g.note}
                    count={g.rows.length}
                    shown={shown}
                    onToggle={() => setClosed((c) => ({ ...c, [g.key]: shown }))}
                  >
                    {selectButton(g.key, g.label, g.rows)}
                  </GroupHead>
                  {shown && g.rows.map((r) => row(r, take()))}
                </div>
              );
            })}
            {low.length > 0 && (
              <div role="group" aria-label="低置信" data-group="low">
                <GroupHead label="低置信" note="默认不替换" count={low.length} shown={shownGroup("low")} onToggle={() => setClosed((c) => ({ ...c, low: shownGroup("low") }))}>
                  {selectButton("low", "低置信", lowList)}
                </GroupHead>
                  {shownGroup("low") && !query.trim() && counts.length > 1 && (
                    <div className="mt-1 flex flex-wrap items-center gap-1.5 pl-6" role="toolbar" aria-label="按类别筛选可疑词">
                      <span className="text-[12px] text-ink-500">筛选：</span>
                      {[{ badge: "all" as const, label: "全部", n: low.length }, ...counts].map((c) => {
                        const active = activeBadge === c.badge;
                        return (
                          <button
                            key={c.badge}
                            type="button"
                            aria-pressed={active}
                            onClick={() => setBadge(c.badge)}
                            className={`h-6 whitespace-nowrap rounded-sm border px-2 text-[12px] tabular-nums ${active ? "border-ink-900 bg-ink-900 text-ink-50" : "border-ink-300 text-ink-700 hover:border-ink-700"}`}
                          >
                            {c.label} {c.n}
                          </button>
                        );
                      })}
                    </div>
                  )}
                {shownGroup("low") && lowList.map((r) => row(r, take()))}
              </div>
            )}
          </>
        )}
        {footer}
      </div>
      {confirm && (
        <RegionLinkDialog
          conflicts={confirm}
          regionCount={regions.length}
          onClose={() => setConfirm(null)}
          onConfirm={(withPublic) => {
            onRegions?.(true);
            if (withPublic) link(confirm);
            setConfirm(null);
            toast("ok", withPublic ? `已将本批 ${regions.length} 个地区名及 ${confirm.length} 个含地名的公共机构改为替换。` : `已将本批 ${regions.length} 个地区名改为替换；${confirm.length} 个公共机构仍保留原文，导出前请再核对。`);
          }}
        />
      )}
    </section>
  );
}

/** 统一分组头（含低置信）：吸顶、1.5px 墨线粗底线、宋体名称，数量紧跟名称，右侧「全选 / 取消全选」+ 最右「收起 / 展开」。 */
function GroupHead({ label, note, count, shown, onToggle, children }: { label: string; note?: string; count: number; shown: boolean; onToggle: () => void; children?: ReactNode }) {
  return (
    <div className="sticky top-0 z-10 mx-3 flex h-8 items-end justify-between gap-2 border-b-[1.5px] border-ink-900 bg-white" data-group-head>
      <span className="min-w-0 truncate whitespace-nowrap leading-6">
        <span className="font-serif text-[14px] font-bold tracking-[0.06em] text-ink-900">{label}</span>
        {note && <span className="ml-1.5 text-[12px] text-ink-500">{note}</span>}
        <span className="text-[12px] tabular-nums text-ink-500">（{count} 项）</span>
      </span>
      <span className="flex shrink-0 items-center gap-1.5 whitespace-nowrap">
        {children}
        <button type="button" aria-expanded={shown} onClick={onToggle} title={shown ? `收起「${label}」` : `展开「${label}」`} className="flex h-6 items-center rounded-sm px-1 text-[12px] font-medium text-ink-700 underline decoration-ink-300 underline-offset-4 hover:decoration-ink-700" data-group-toggle>
          {shown ? "收起" : "展开"}
        </button>
      </span>
    </div>
  );
}

function RowButton({ children, onClick, label, disabled, title }: { children: ReactNode; onClick: () => void; label: string; disabled?: boolean; title?: string }) {
  return (
    <button
      type="button"
      tabIndex={-1}
      aria-label={label}
      title={title}
      disabled={disabled}
      onClick={onClick}
      className="h-6 shrink-0 whitespace-nowrap rounded-sm px-1.5 text-[12px] text-ink-600 underline decoration-ink-300 underline-offset-4 hover:bg-ink-100 hover:text-ink-900 hover:decoration-ink-700 disabled:cursor-not-allowed disabled:text-ink-300 disabled:no-underline"
    >
      {children}
    </button>
  );
}

function Tag({ tone, children, title }: { tone: "amber" | "slate"; children: ReactNode; title?: string }) {
  return (
    <span
      title={title}
      data-tag
      className={`shrink-0 whitespace-nowrap rounded-sm border px-1.5 text-[12px] leading-[18px] ${tone === "amber" ? "border-amber-300 bg-amber-50 text-amber-800" : "border-ink-200 text-ink-600"}`}
    >
      {children}
    </span>
  );
}

/** 摘要顶栏右侧次按钮：切到全文补漏（Ctrl+Shift+F）。 */
export function FullTextButton({ onClick }: { onClick: () => void }) {
  return (
    <button type="button" onClick={onClick} title="查看全文补漏（Ctrl+Shift+F）" className="flex h-7 shrink-0 items-center gap-1 whitespace-nowrap rounded-sm border border-ink-300 px-2 text-[13px] text-ink-700 hover:border-ink-600 hover:text-ink-900">
      <Icon name="search" className="h-3.5 w-3.5" />
      全文补漏
    </button>
  );
}

/** 导出复查新发现的疑似词已退回摘要并默认替换；一键可全部改为保留。 */
export function ReviewBanner({ count, onKeepAll, busy }: { count: number; onKeepAll: () => void; busy?: boolean }) {
  return (
    <div className="flex h-9 shrink-0 items-center gap-2 border-b border-amber-300 bg-amber-50 px-3 text-[13px] text-amber-900" role="status" data-review-banner>
      <Icon name="alert" className="h-4 w-4 shrink-0" />
      <span className="min-w-0 flex-1 truncate">复查新发现 {count} 个疑似词，已默认替换</span>
      <button type="button" disabled={busy} onClick={onKeepAll} className="flex h-6 shrink-0 items-center rounded-sm px-1.5 font-medium underline decoration-amber-400 underline-offset-4 hover:decoration-amber-800 disabled:opacity-50">
        全改保留
      </button>
    </div>
  );
}
