// 界面基础组件：大按钮、三要素徽标（颜色 + 图标 + 文字）、可访问弹窗与通知。
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ButtonHTMLAttributes,
  type ReactNode,
} from "react";
import type { CommandError } from "../api/types.ts";
import { selectWidth } from "../lib/logic.ts";

// ---------- 图标 ----------
const PATHS = {
  shield: "M12 3l7 3v5c0 4.5-3 8.3-7 10-4-1.7-7-5.5-7-10V6l7-3z",
  check: "M5 12.5l4.5 4.5L19 7.5",
  cross: "M6 6l12 12M18 6L6 18",
  alert: "M12 4l9 16H3l9-16zm0 6v4m0 3v.5",
  info: "M12 8v.5M12 11v5M12 3a9 9 0 110 18 9 9 0 010-18z",
  lock: "M7 11V8a5 5 0 0110 0v3M5 11h14v10H5z",
  unlock: "M7 11V8a5 5 0 019.6-2M5 11h14v10H5z",
  folder: "M3 7h6l2 2h10v10H3z",
  file: "M6 3h8l4 4v14H6zM14 3v4h4",
  upload: "M12 16V4m0 0l-4 4m4-4l4 4M4 16v4h16v-4",
  copy: "M9 9h11v11H9zM5 15H4V4h11v1",
  clipboard: "M9 4h6v3H9zM7 5H5v16h14V5h-2",
  plus: "M12 5v14M5 12h14",
  chevronDown: "M6 9l6 6 6-6",
  chevronUp: "M6 15l6-6 6 6",
  arrowRight: "M5 12h14m-5-5l5 5-5 5",
  arrowLeft: "M19 12H5m5-5l-5 5 5 5",
  eye: "M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12zm10-3a3 3 0 110 6 3 3 0 010-6z",
  eyeOff: "M3 3l18 18M10.6 6.1A10 10 0 0112 6c6.5 0 10 6 10 6a17 17 0 01-3.2 3.9M6.3 7.6C3.6 9.4 2 12 2 12s3.5 6 10 6c1.7 0 3.2-.4 4.5-1",
  wifiOff: "M3 3l18 18M8.5 16.5a5 5 0 017 0M5 12.5a10 10 0 014.2-2.4M12 20h.01M14.8 10.3A10 10 0 0119 12.5M1.5 8.5a15 15 0 015.3-3M10.5 5.1A15 15 0 0122.5 8.5",
  key: "M15.5 3.5a5 5 0 110 10 5 5 0 010-10zM12 12l-8.5 8.5M6 18l2.5 2.5M9 15l2 2",
  merge: "M7 4v6a4 4 0 004 4h6m0 0l-3-3m3 3l-3 3M7 20v-6",
  trash: "M4 7h16M10 11v6m4-6v6M6 7l1 13h10l1-13M9 7V4h6v3",
  grip: "M9 6h.01M15 6h.01M9 12h.01M15 12h.01M9 18h.01M15 18h.01",
  history: "M3 12a9 9 0 103-6.7L3 8m0-5v5h5m4-1v5l3 2",
  settings: "M12 9a3 3 0 110 6 3 3 0 010-6zM19 12l2-1-1-3-2 .3-1.4-1.4L17 5l-3-1-1 2h-2L10 4 7 5l.3 2L6 8.4 4 8 3 11l2 1-2 1 1 3 2-.3 1.4 1.4L7 19l3 1 1-2h2l1 2 3-1-.3-2 1.4-1.4 2 .4 1-3-2-1z",
  restore: "M4 4v6h6M20 20v-6h-6M5.5 15a7 7 0 0011.8 2.6M18.5 9A7 7 0 006.7 6.4",
  table: "M4 5h16v14H4zM4 10h16M4 14.5h16M10 5v14",
  list: "M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01",
  external: "M14 4h6v6m0-6L10 14M18 14v6H4V6h6",
  minimize: "M4 14h6v6m10-10h-6V4m0 6l7-7M3 21l7-7",
  maximize: "M14 4h6v6M10 20H4v-6m16-10l-7 7M4 20l7-7",
  more: "M5 12h.01M12 12h.01M19 12h.01",
  menu: "M4 6h16M4 12h16M4 18h16",
  search: "M11 4a7 7 0 110 14 7 7 0 010-14zm9 16l-4.5-4.5",
  zap: "M13 3L4 14h7l-1 7 9-11h-7l1-7z",
  text: "M5 5h14M12 5v14M8 19h8",
  bolt: "M13 3L4 14h7l-1 7 9-11h-7l1-7z",
  chevronRight: "M9 6l6 6-6 6",
  memory: "M7 4h10v16H7zM4 8h3M4 12h3M4 16h3M17 8h3M17 12h3M17 16h3",
} as const;

export type IconName = keyof typeof PATHS;
/** 只由圆点组成的图标：线宽加粗，否则 16px 下几乎看不见。 */
const DOTS: ReadonlySet<IconName> = new Set<IconName>(["more", "grip"]);

export function Icon({ name, className = "h-5 w-5" }: { name: IconName; className?: string }) {
  return (
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={DOTS.has(name) ? 3 : 1.8} strokeLinecap="round" strokeLinejoin="round" className={className} aria-hidden="true">
      <path d={PATHS[name]} />
    </svg>
  );
}

// ---------- 按钮 ----------
type Variant = "primary" | "secondary" | "ghost" | "danger" | "dangerOutline" | "quiet";
const VARIANT: Record<Variant, string> = {
  primary: "bg-seal-700 text-white tracking-[0.06em] hover:bg-seal-800 active:bg-seal-900 disabled:bg-ink-200 disabled:text-ink-600 shadow-sm",
  secondary: "bg-white text-ink-800 border border-ink-300 hover:border-ink-600 hover:text-ink-900 active:bg-ink-100 disabled:text-ink-500 disabled:bg-ink-50 disabled:border-ink-200",
  ghost: "bg-transparent text-ink-700 hover:bg-ink-100 hover:text-ink-900 active:bg-ink-200 disabled:text-ink-500",
  danger: "bg-rose-700 text-white hover:bg-rose-800 active:bg-rose-900 disabled:bg-ink-200 disabled:text-ink-600",
  // 弹窗里已有实心主按钮（如「返回摘要」「导出钥匙」）时，销毁类动作只描边，不并排两块红。
  dangerOutline: "bg-white text-rose-700 border border-rose-300 hover:border-rose-700 hover:bg-rose-50 active:bg-rose-50 disabled:text-ink-500 disabled:bg-ink-50 disabled:border-ink-200",
  quiet: "bg-transparent text-seal-800 underline decoration-seal-200 underline-offset-4 hover:decoration-seal-700 disabled:text-ink-500 px-1!",
};

export function Button({
  variant = "secondary",
  size = "md",
  icon,
  busy,
  children,
  className = "",
  ...rest
}: ButtonHTMLAttributes<HTMLButtonElement> & { variant?: Variant; size?: "md" | "lg" | "sm"; icon?: IconName; busy?: boolean }) {
  const sizing = size === "lg" ? "min-h-10 px-4 text-[15px]" : size === "sm" ? "min-h-8 px-2.5 text-[13px]" : "min-h-9 px-3 text-[14px]";
  return (
    <button
      type="button"
      {...rest}
      disabled={rest.disabled || busy}
      aria-busy={busy || undefined}
      className={`inline-flex shrink-0 items-center justify-center gap-1.5 whitespace-nowrap rounded-lg font-medium transition-colors disabled:cursor-not-allowed ${sizing} ${VARIANT[variant]} ${className}`}
    >
      {busy ? <Spinner /> : icon ? <Icon name={icon} className="h-4 w-4 shrink-0" /> : null}
      {children}
    </button>
  );
}

export function Spinner({ className = "h-4 w-4" }: { className?: string }) {
  return <span className={`inline-block animate-spin rounded-full border-2 border-current border-r-transparent ${className}`} aria-hidden="true" />;
}

// ---------- 状态徽标 ----------
type Tone = "ok" | "warn" | "block" | "info" | "neutral" | "brand";
const TONE: Record<Tone, { cls: string; icon: IconName }> = {
  ok: { cls: "bg-emerald-50 text-emerald-800 ring-emerald-600/30", icon: "check" },
  warn: { cls: "bg-amber-50 text-amber-900 ring-amber-600/40", icon: "alert" },
  block: { cls: "bg-rose-50 text-rose-800 ring-rose-600/30", icon: "cross" },
  info: { cls: "bg-sky-50 text-sky-800 ring-sky-600/30", icon: "info" },
  neutral: { cls: "bg-ink-100 text-ink-700 ring-ink-400/30", icon: "info" },
  brand: { cls: "bg-seal-50 text-seal-800 ring-seal-600/30", icon: "shield" },
};

export function Badge({ tone, children, icon }: { tone: Tone; children: ReactNode; icon?: IconName }) {
  const t = TONE[tone];
  return (
    <span className={`inline-flex items-center gap-1 whitespace-nowrap rounded-sm px-1.5 py-px text-[12px] font-medium ring-1 ring-inset ${t.cls}`}>
      <Icon name={icon ?? t.icon} className="h-3.5 w-3.5" />
      {children}
    </span>
  );
}

// ---------- 提示条 ----------
export function Notice({
  tone,
  title,
  children,
  actions,
  live,
}: {
  tone: Tone;
  title?: ReactNode;
  children?: ReactNode;
  actions?: ReactNode;
  live?: "polite" | "assertive";
}) {
  const border: Record<Tone, string> = {
    ok: "border-emerald-300 bg-emerald-50/70",
    warn: "border-amber-300 bg-amber-50/80",
    block: "border-rose-300 bg-rose-50/80",
    info: "border-sky-200 bg-sky-50/70",
    neutral: "border-ink-200 bg-ink-50",
    brand: "border-seal-200 bg-seal-50/60",
  };
  const iconColor: Record<Tone, string> = {
    ok: "text-emerald-700",
    warn: "text-amber-700",
    block: "text-rose-700",
    info: "text-sky-700",
    neutral: "text-ink-500",
    brand: "text-seal-700",
  };
  return (
    <div role={live === "assertive" ? "alert" : live ? "status" : undefined} aria-live={live} className={`flex gap-2.5 rounded-lg border px-3 py-2.5 ${border[tone]}`}>
      <Icon name={TONE[tone].icon} className={`mt-0.5 h-4 w-4 shrink-0 ${iconColor[tone]}`} />
      <div className="min-w-0 flex-1">
        {title && <p className="font-semibold text-ink-900">{title}</p>}
        {children && <div className={`text-[13px] leading-relaxed text-ink-700 ${title ? "mt-0.5" : ""}`}>{children}</div>}
        {actions && <div className="mt-2 flex flex-wrap gap-2">{actions}</div>}
      </div>
    </div>
  );
}

export function ErrorNotice({ error, actions }: { error: CommandError; actions?: ReactNode }) {
  const tone: Tone = error.code === "ERR_VAULT_CLEANUP_WARN" || error.code === "ERR_CANCELLED" ? "warn" : "block";
  return (
    <Notice tone={tone} title={error.title} actions={actions} live="assertive">
      {error.message}
    </Notice>
  );
}

// ---------- 表单 ----------
export function Field({
  label,
  hint,
  error,
  children,
  id,
}: {
  label: ReactNode;
  hint?: ReactNode;
  error?: string | null;
  children: (props: { id: string; "aria-describedby"?: string; "aria-invalid"?: boolean }) => ReactNode;
  id?: string;
}) {
  const auto = useId();
  const fid = id ?? auto;
  const hid = `${fid}-hint`;
  const eid = `${fid}-err`;
  const describedBy = [hint ? hid : "", error ? eid : ""].filter(Boolean).join(" ") || undefined;
  return (
    <div className="space-y-1.5">
      <label htmlFor={fid} className="block text-[13px] font-medium text-ink-800">
        {label}
      </label>
      {children({ id: fid, "aria-describedby": describedBy, "aria-invalid": error ? true : undefined })}
      {hint && (
        <p id={hid} className="text-[13px] leading-relaxed text-ink-500">
          {hint}
        </p>
      )}
      {error && (
        <p id={eid} className="flex items-center gap-1 text-[13px] text-rose-700" role="alert">
          <Icon name="alert" className="h-4 w-4" />
          {error}
        </p>
      )}
    </div>
  );
}

export const inputCls =
  "w-full rounded-sm border border-ink-300 bg-white px-2.5 py-1.5 text-[14px] text-ink-900 placeholder:text-ink-500 hover:border-ink-600 aria-[invalid=true]:border-rose-500";

export function Checkbox({ checked, onChange, children, disabled, describedBy }: { checked: boolean; onChange: (v: boolean) => void; children: ReactNode; disabled?: boolean; describedBy?: string }) {
  return (
    <label className={`flex min-h-8 cursor-pointer items-start gap-2.5 rounded-lg py-1 ${disabled ? "cursor-not-allowed opacity-60" : ""}`}>
      <input
        type="checkbox"
        className="mt-0.5 h-4 w-4 shrink-0 accent-ink-800"
        checked={checked}
        disabled={disabled}
        aria-describedby={describedBy}
        onChange={(e) => onChange(e.target.checked)}
      />
      <span className="text-[14px] leading-snug text-ink-800">{children}</span>
    </label>
  );
}

// ---------- 分组标签（← → 切换） ----------
export function Tabs<K extends string>({
  items,
  value,
  onChange,
  label,
  size = "md",
}: {
  items: Array<{ key: K; label: ReactNode }>;
  value: K;
  onChange: (k: K) => void;
  label: string;
  size?: "md" | "sm";
}) {
  const refs = useRef<Array<HTMLButtonElement | null>>([]);
  const onKey = (e: React.KeyboardEvent, i: number) => {
    let next = i;
    if (e.key === "ArrowRight") next = (i + 1) % items.length;
    else if (e.key === "ArrowLeft") next = (i - 1 + items.length) % items.length;
    else if (e.key === "Home") next = 0;
    else if (e.key === "End") next = items.length - 1;
    else return;
    e.preventDefault();
    onChange(items[next].key);
    refs.current[next]?.focus();
  };
  return (
    <div role="tablist" aria-label={label} className="flex w-fit flex-nowrap rounded-sm border border-ink-800 bg-white">
      {items.map((it, i) => {
        const active = it.key === value;
        return (
          <button
            key={it.key}
            ref={(el) => {
              refs.current[i] = el;
            }}
            role="tab"
            type="button"
            aria-selected={active}
            tabIndex={active ? 0 : -1}
            onKeyDown={(e) => onKey(e, i)}
            onClick={() => onChange(it.key)}
            className={`whitespace-nowrap px-3 font-medium tracking-[0.08em] transition-colors ${size === "sm" ? "min-h-[26px] text-[12px]" : "min-h-[30px] text-[13px]"} ${
              active ? "bg-ink-900 text-ink-50" : "text-ink-700 hover:bg-ink-100 hover:text-ink-900"
            }`}
          >
            {it.label}
          </button>
        );
      })}
    </div>
  );
}

// ---------- 弹窗 ----------
const FOCUSABLE = 'a[href],button:not([disabled]),input:not([disabled]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex="-1"])';

/**
 * 可访问弹窗：焦点锁定、关闭后归还焦点。
 * `dismissible=false` 时遮罩与 Esc 均无效（恢复码、缩放确认等高危弹窗）。
 * 初始焦点落在带 data-autofocus 的元素上，默认是安全选项。
 */
export function Dialog({
  title,
  children,
  footer,
  onClose,
  dismissible = true,
  width = "max-w-lg",
  tone,
}: {
  title: ReactNode;
  children: ReactNode;
  footer?: ReactNode;
  onClose?: () => void;
  dismissible?: boolean;
  width?: string;
  tone?: "danger" | "warn";
}) {
  const ref = useRef<HTMLDivElement>(null);
  const titleId = useId();
  useLayoutEffect(() => {
    const previous = document.activeElement as HTMLElement | null;
    const node = ref.current;
    const target = node?.querySelector<HTMLElement>("[data-autofocus]") ?? node?.querySelector<HTMLElement>("h2");
    target?.focus();
    return () => previous?.focus?.();
  }, []);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (Array.from(document.querySelectorAll('[role="dialog"]')).at(-1) !== ref.current) return;
      if (e.key === "Escape") {
        e.stopPropagation();
        if (dismissible) onClose?.();
        return;
      }
      if (e.key !== "Tab" || !ref.current) return;
      const items = Array.from(ref.current.querySelectorAll<HTMLElement>(FOCUSABLE)).filter((el) => el.offsetParent !== null);
      if (!items.length) { e.preventDefault(); return; }
      const first = items[0];
      const last = items[items.length - 1];
      if (e.shiftKey && (document.activeElement === first || !items.includes(document.activeElement as HTMLElement))) {
        e.preventDefault();
        last.focus();
      } else if (!e.shiftKey && document.activeElement === last) {
        e.preventDefault();
        first.focus();
      }
    };
    document.addEventListener("keydown", onKey, true);
    return () => document.removeEventListener("keydown", onKey, true);
  }, [dismissible, onClose]);
  const bar = tone === "danger" ? "border-t-4 border-t-rose-700" : tone === "warn" ? "border-t-4 border-t-amber-500" : "";
  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-ink-900/45 p-6"
      onMouseDown={(e) => {
        if (dismissible && e.target === e.currentTarget) onClose?.();
      }}
    >
      <div ref={ref} role="dialog" aria-modal="true" aria-labelledby={titleId} className={`flex max-h-[calc(100vh-48px)] w-full ${width} flex-col overflow-hidden rounded-xl border border-ink-300 bg-white shadow-2xl ${bar}`}>
        <div className="flex min-h-12 items-center justify-between gap-4 border-b border-ink-900 px-5 py-2">
          <h2 id={titleId} tabIndex={-1} className="font-serif text-[17px] font-bold leading-snug tracking-[0.02em] text-ink-900">
            {title}
          </h2>
          {dismissible && onClose && (
            <button type="button" onClick={onClose} className="-mr-2 flex h-8 w-8 shrink-0 items-center justify-center rounded-lg text-ink-500 hover:bg-ink-100 hover:text-ink-900" aria-label="关闭">
              <Icon name="cross" className="h-4 w-4" />
            </button>
          )}
        </div>
        <div className="min-h-0 flex-1 overflow-y-auto px-5 py-4">{children}</div>
        {footer && <div className="flex flex-wrap justify-end gap-2 border-t border-ink-100 bg-ink-50/60 px-5 py-3">{footer}</div>}
      </div>
    </div>
  );
}

// ---------- 通知（polite / assertive 两个读屏区域） ----------
interface Toast {
  id: number;
  tone: Tone;
  text: string;
}
const ToastCtx = createContext<(tone: Tone, text: string) => void>(() => {});
export const useToast = () => useContext(ToastCtx);

export function ToastHost({ children }: { children: ReactNode }) {
  const [toasts, setToasts] = useState<Toast[]>([]);
  const push = useCallback((tone: Tone, text: string) => {
    const id = Date.now() + Math.random();
    setToasts((t) => [...t.slice(-3), { id, tone, text }]);
    window.setTimeout(() => setToasts((t) => t.filter((x) => x.id !== id)), tone === "block" ? 9000 : 5000);
  }, []);
  const polite = toasts.filter((t) => t.tone !== "block");
  const loud = toasts.filter((t) => t.tone === "block");
  const render = (list: Toast[]) =>
    list.map((t) => (
      <div key={t.id} className="pointer-events-auto flex items-start gap-2 rounded-lg border border-ink-200 bg-white px-3 py-2.5 text-[13px] text-ink-800 shadow-lg">
        <span className={t.tone === "block" ? "text-rose-700" : t.tone === "warn" ? "text-amber-700" : "text-emerald-700"}>
          <Icon name={TONE[t.tone].icon} className="h-5 w-5" />
        </span>
        <span className="min-w-0 [overflow-wrap:anywhere]">{t.text}</span>
      </div>
    ));
  return (
    <ToastCtx.Provider value={push}>
      {children}
      <div className="pointer-events-none fixed bottom-16 right-4 z-[60] flex w-[360px] flex-col gap-2">
        <div aria-live="polite" className="flex flex-col gap-2">
          {render(polite)}
        </div>
        <div aria-live="assertive" className="flex flex-col gap-2">
          {render(loud)}
        </div>
      </div>
    </ToastCtx.Provider>
  );
}

// ---------- 其他 ----------
export function Card({ children, className = "" }: { children: ReactNode; className?: string }) {
  return <section className={`rounded-xl border border-ink-200 bg-white ${className}`}>{children}</section>;
}

export function Progress({ label, current, total, onCancel, cancelLabel = "取消" }: { label: string; current?: number; total?: number; onCancel?: () => void; cancelLabel?: string }) {
  const pct = total ? Math.min(100, Math.round(((current ?? 0) / total) * 100)) : undefined;
  return (
    <div role="status" aria-live="polite" >
      <div className="flex items-center gap-2.5">
        <Spinner className="h-4 w-4 text-seal-700" />
        <p className="min-w-0 flex-1 truncate text-[14px] font-medium text-ink-800">{label}</p>
        {onCancel && (
          <Button size="sm" onClick={onCancel}>
            {cancelLabel}
          </Button>
        )}
      </div>
      <div className="mt-3 h-[3px] overflow-hidden bg-seal-100" role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct}>
        <div className={`h-full bg-seal-700 ${pct === undefined ? "w-1/3 animate-pulse" : ""}`} style={pct === undefined ? undefined : { width: `${Math.max(pct, 6)}%` }} />
      </div>
    </div>
  );
}

// ---------- 紧凑下拉（底部操作栏「输出到」「金额」） ----------
export function InlineSelect<V extends string>({
  label,
  value,
  options,
  onChange,
  title,
  disabled,
  squeeze,
}: {
  label: string;
  value: V;
  options: Array<{ value: V; label: string; disabled?: boolean }>;
  onChange: (v: V) => void;
  title?: string;
  disabled?: boolean;
  /** 底栏变窄时可收起的标签：first 最先收（选项本身已能看懂，如「原文件夹」「提取文字」），late 最后收（如「金额：」）。 */
  squeeze?: "first" | "late";
}) {
  const id = useId();
  return (
    // 标签在窄底栏会被收起，悬停提示至少要说出这是哪个设置。
    <span className="inline-flex shrink-0 items-center gap-1.5 whitespace-nowrap text-[13px] text-ink-600" title={title ?? label.replace(/[：:]$/, "")}>
      <label htmlFor={id} data-squeeze={squeeze === "first" || undefined} data-squeeze-late={squeeze === "late" || undefined}>
        {label}
      </label>
      {/* 自绘箭头：原生箭头在 WebView2 与 WKWebView 上占宽不同，按选中项收窄后会把字挤成「…」。 */}
      <span className="relative inline-flex">
        <select
          id={id}
          value={value}
          disabled={disabled}
          onChange={(e) => onChange(e.target.value as V)}
          style={{ width: selectWidth(options.find((o) => o.value === value)?.label ?? "") }}
          className="h-8 max-w-[190px] appearance-none truncate rounded-sm border border-ink-300 bg-white pl-2 pr-6 text-[13px] text-ink-900 hover:border-ink-600 disabled:bg-ink-50 disabled:text-ink-400"
        >
          {options.map((o) => (
            <option key={o.value} value={o.value} disabled={o.disabled}>
              {o.label}
            </option>
          ))}
        </select>
        <Icon name="chevronDown" className="pointer-events-none absolute right-1.5 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-ink-500" />
      </span>
    </span>
  );
}

// ---------- 行尾「…」菜单 ----------
export interface MenuItem {
  label: string;
  onSelect: () => void;
  danger?: boolean;
  disabled?: boolean;
}

export function MenuButton({ items, label, text, className = "" }: { items: MenuItem[]; label: string; /** 有文字时渲染为带字次按钮（如完成页「更多」）。 */ text?: string; className?: string }) {
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState<{ x: number; y: number; up: number }>({ x: 0, y: 0, up: 0 });
  const btn = useRef<HTMLButtonElement>(null);
  const list = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    list.current?.querySelector<HTMLElement>("button:not([disabled])")?.focus();
    const close = (e: MouseEvent) => {
      if (!list.current?.contains(e.target as Node)) setOpen(false);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        setOpen(false);
        btn.current?.focus();
      }
    };
    window.addEventListener("mousedown", close);
    window.addEventListener("keydown", onKey, true);
    return () => {
      window.removeEventListener("mousedown", close);
      window.removeEventListener("keydown", onKey, true);
    };
  }, [open]);
  return (
    <>
      <button
        ref={btn}
        type="button"
        aria-label={label}
        title={label}
        aria-haspopup="menu"
        aria-expanded={open}
        onClick={(e) => {
          e.stopPropagation();
          const r = e.currentTarget.getBoundingClientRect();
          setPos({ x: Math.min(r.right, window.innerWidth - 8), y: r.bottom + 4, up: r.top - 4 });
          setOpen((v) => !v);
        }}
        className={
          text
            ? `flex h-9 shrink-0 items-center gap-1 rounded-sm border border-ink-300 bg-white px-3 text-[14px] font-medium text-ink-800 hover:border-ink-600 ${className}`
            : `flex h-7 w-7 shrink-0 items-center justify-center rounded-md text-ink-500 hover:bg-ink-200/70 hover:text-ink-800 ${className}`
        }
      >
        {text}
        <Icon name="more" className="h-4 w-4" />
      </button>
      {open && (
        <div
          ref={list}
          role="menu"
          className="fixed z-[70] min-w-48 -translate-x-full rounded-lg border border-ink-200 bg-white p-1 shadow-xl"
          // 下方放不下（如贴底的完成页「更多」）就向上展开，不盖住相邻按钮。
          style={{ left: pos.x, top: pos.y + 34 * items.length + 12 > window.innerHeight ? Math.max(8, pos.up - 34 * items.length - 10) : pos.y }}
          onKeyDown={(e) => {
            if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
            e.preventDefault();
            const all = Array.from(list.current?.querySelectorAll<HTMLElement>("button:not([disabled])") ?? []);
            const i = all.indexOf(document.activeElement as HTMLElement);
            all[(i + (e.key === "ArrowDown" ? 1 : all.length - 1)) % all.length]?.focus();
          }}
        >
          {items.map((it) => (
            <button
              key={it.label}
              role="menuitem"
              type="button"
              disabled={it.disabled}
              onClick={(e) => {
                e.stopPropagation();
                setOpen(false);
                it.onSelect();
              }}
              className={`flex w-full items-center whitespace-nowrap rounded-md px-2.5 py-1.5 text-left text-[13px] disabled:text-ink-400 ${it.danger ? "text-rose-700 hover:bg-rose-50" : "text-ink-800 hover:bg-seal-50"}`}
            >
              {it.label}
            </button>
          ))}
        </div>
      )}
    </>
  );
}

/** 有弹窗打开时，页面级快捷键一律让位。 */
export const dialogOpen = () => !!document.querySelector('[role="dialog"]');

export function useWindowWidth(): number {
  const [w, setW] = useState(() => window.innerWidth);
  useEffect(() => {
    const on = () => setW(window.innerWidth);
    window.addEventListener("resize", on);
    return () => window.removeEventListener("resize", on);
  }, []);
  return w;
}

/** 核对章：完成态的标志。朱红双线方章，略微倾斜，像盖在底稿上的「已核对」。 */
export function Stamp({ children, tone = "seal" }: { children: ReactNode; tone?: "seal" | "amber" }) {
  const c = tone === "seal" ? "border-seal-700 text-seal-700" : "border-amber-600 text-amber-700";
  return (
    <span
      aria-hidden="true"
      className={`inline-flex shrink-0 -rotate-[6deg] items-center rounded-[3px] border-2 px-2 py-0.5 font-serif text-[14px] font-bold tracking-[0.3em] ${c} shadow-[inset_0_0_0_2px_rgb(255_253_248),inset_0_0_0_3px_currentColor]`}
    >
      {children}
    </span>
  );
}
