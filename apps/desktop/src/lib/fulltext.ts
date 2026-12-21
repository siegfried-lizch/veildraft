// 「查看全文补漏」的纯界面逻辑：高亮与搜索区间切段、划词合法性、类别预选。
// 区间一律是 UTF-16 半开区间，与 JS 字符串下标一致；不在这里判断是否敏感。
import type { EntityKind, ScanRangeDto, ScanTextHighlightDto } from "../api/types.ts";

export interface Segment {
  start: number;
  end: number;
  text: string;
  hl?: ScanTextHighlightDto;
  /** 该段属于第几个搜索命中（本段内序号）。 */
  match?: number;
  /** 是高亮区间的最后一截（行内代号小标签挂在这里）。 */
  hlEnd?: boolean;
}

/** 把一段正文按高亮与搜索命中的全部边界切开；越界或倒置的区间直接忽略。 */
export function segments(text: string, highlights: ScanTextHighlightDto[], matches: ScanRangeDto[]): Segment[] {
  const n = text.length;
  const ok = (r: ScanRangeDto) => Number.isInteger(r.start) && Number.isInteger(r.end) && r.start >= 0 && r.end <= n && r.start < r.end;
  const hls = highlights.filter(ok);
  const ms = matches.filter(ok);
  const cuts = new Set([0, n]);
  for (const r of [...hls, ...ms]) {
    cuts.add(r.start);
    cuts.add(r.end);
  }
  const points = [...cuts].sort((a, b) => a - b);
  const out: Segment[] = [];
  for (let i = 0; i + 1 < points.length; i++) {
    const [start, end] = [points[i], points[i + 1]];
    if (start === end) continue;
    const hl = hls.find((h) => h.start <= start && end <= h.end);
    const m = ms.findIndex((r) => r.start <= start && end <= r.end);
    out.push({ start, end, text: text.slice(start, end), hl, match: m < 0 ? undefined : m, hlEnd: hl ? hl.end === end : undefined });
  }
  return out;
}

export const SELECTION_HINT = "请只选中单个词条（同一段内、不超过 120 字）。";

/** 选区去掉首尾空白后的词与偏移；不合法时给出人话原因，纯标点或空白直接忽略（返回 null）。 */
export function checkSelection(raw: string, start: number): { word: string; start: number; end: number } | { problem: string } | null {
  const lead = raw.length - raw.trimStart().length;
  const word = raw.trim();
  if (!word) return null;
  if (/[\r\n]/.test(word) || Array.from(word).length > 120) return { problem: SELECTION_HINT };
  if (/\p{Cc}/u.test(word)) return { problem: "选中的文字里有无法处理的特殊字符，请重新选择。" };
  if (!/[\p{L}\p{N}]/u.test(word)) return null;
  if (/^[[【〔［][^\]】〕］]{1,24}[\]】〕］]$/.test(word)) return { problem: "选中的是已有的脱敏代号，无需补录。" };
  return { word, start: start + lead, end: start + lead + word.length };
}

/** 类别预选：按常见后缀猜，猜不到沿用上次选择。 */
export function guessKind(word: string, last: EntityKind): EntityKind {
  const w = word.trim();
  if (/(有限公司|有限责任公司|股份公司|集团|公司|合伙企业|（有限合伙）|\(有限合伙\)|事务所|银行|基金|信托)$/.test(w)) return "Company";
  if (/(局|委员会|委|院|厅|署|部|办|中心|协会|学会|法院|检察院|仲裁委员会|交易所)$/.test(w)) return "Organization";
  if (/(路|街|道|巷|号|室|层|栋|楼|座|弄|村|镇|园区|大厦|广场)$/.test(w) && /(省|市|区|县|路|街)/.test(w)) return "Address";
  if (Array.from(w).length <= 12 && /^[\p{Script=Han}]{2,}(省|市|区|县|旗|州|开发区|高新区|经开区|新区)$/u.test(w)) return "Region";
  if (/^[A-Za-z0-9\-_/]{5,}$/.test(w) && /\d/.test(w)) return "Identifier";
  return last;
}
