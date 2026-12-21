import { useEffect, useRef, useState } from "react";
import { api, toCommandError } from "../api/client.ts";
import type { SummaryRow } from "../lib/quick.ts";
import { useToast } from "../ui/kit.tsx";
import type { DrawerSample } from "./ContextDrawer.tsx";

type Count = number | "loading" | "error";
type Drawer = { samples: DrawerSample[]; total?: number; loading?: boolean; error?: string; more?: boolean };
type Sample = Awaited<ReturnType<typeof api.quickContext>>["samples"][number];
const PAGE = 50;
const toDrawer = (s: Sample): DrawerSample => ({
  fileName: s.fileName, location: s.location, before: s.beforeSnippet,
  beforeRange: [s.highlightStart, s.highlightEnd], after: s.afterSnippet,
  afterRange: [s.afterHighlightStart, s.afterHighlightEnd],
});

/** 每个扫描视图独立持有计数。仅当前抽屉保留片段，关闭或换词后丢弃过期响应。 */
export function useTermContext(mode: "project" | "quick", session: string) {
  const toast = useToast();
  const lookup = mode === "project" ? api.projectContext : api.quickContext;
  const [counts, setCounts] = useState(new Map<string, Count>());
  const [openKey, setOpenKey] = useState<string | null>(null);
  const [drawer, setDrawer] = useState<Drawer>({ samples: [] });
  const active = useRef<string | null>(null);
  const requests = useRef(new Map<string, symbol>());
  useEffect(() => () => requests.current.clear(), []);

  const close = () => {
    active.current = null;
    setOpenKey(null);
    setDrawer({ samples: [] });
  };
  /** 返回最新命中次数；被更新的请求覆盖或核对失败时返回 null。 */
  const check = async (original: string, key?: string): Promise<number | null> => {
    const token = Symbol();
    requests.current.set(original, token);
    const save = (value: Count) => setCounts((prev) => new Map(prev).set(original, value));
    save("loading");
    if (key) {
      active.current = key;
      setOpenKey(key);
      setDrawer({ samples: [], loading: true });
    }
    try {
      const res = await lookup(session, original, key ? PAGE : 0);
      if (requests.current.get(original) !== token) return null;
      save(res.totalOccurrences);
      if (!res.totalOccurrences) toast("warn", `未在本文中找到“${original}”，请核对是否敲错字。`);
      if (key && active.current === key) setDrawer({ total: res.totalOccurrences, samples: res.samples.map(toDrawer) });
      return res.totalOccurrences;
    } catch (e) {
      if (requests.current.get(original) !== token) return null;
      save("error");
      const error = toCommandError(e).message;
      if (key && active.current === key) setDrawer({ samples: [], error });
      else toast("block", error);
      return null;
    }
  };
  const counted = (r: SummaryRow): SummaryRow => {
    const n = counts.get(r.original);
    if (n === undefined) return r;
    return typeof n === "number" ? { ...r, count: n } : { ...r, checking: n };
  };
  /** 已打开同一词（且没报错）时不重新拉取，避免闪出「正在读取上下文…」。 */
  const open = (r: SummaryRow) => {
    if (active.current === r.key && !drawer.error) return;
    void check(r.original, r.key);
  };
  /** 抽屉提示行轻闪信号：递增值，1.6 秒后归零，下次打开抽屉不再重放。 */
  const [hint, setHint] = useState(0);
  useEffect(() => {
    if (!hint) return;
    const t = setTimeout(() => setHint(0), 1600);
    return () => clearTimeout(t);
  }, [hint]);
  /** 「改词」弹窗里的「去原文拖选」：打开（或保持）该词的原文抽屉，并轻闪拖选提示。 */
  const drag = (r: SummaryRow) => {
    open(r);
    setHint((n) => n + 1);
  };
  /** 抽屉里「再看 N 处」：按 offset 续取下一页上下文，追加到当前列表。 */
  const more = async (original: string) => {
    const key = active.current;
    const offset = drawer.samples.length;
    if (!key || drawer.more) return;
    setDrawer((d) => ({ ...d, more: true }));
    try {
      const res = await lookup(session, original, PAGE, offset);
      if (active.current !== key) return;
      setDrawer((d) => ({ ...d, more: false, total: res.totalOccurrences, samples: [...d.samples.slice(0, offset), ...res.samples.map(toDrawer)] }));
    } catch (e) {
      if (active.current !== key) return;
      setDrawer((d) => ({ ...d, more: false }));
      toast("block", toCommandError(e).message);
    }
  };
  return { check, counts, counted, openKey, open, close, drawer, more, hint, drag };
}
