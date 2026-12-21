// 三档本地识别模式：设置卡片、顶栏状态与「本地识别模式说明与实测对比」弹窗的纯数据与口径。
// 弹窗文案逐字取自公开基准；实测数字用结构化常量，已同步 Windows 实测值（lib/recognition.test.ts 逐格比对公开文档）。
import type { NerEngineStatusDto, QuickSettingsDto, RecognitionModeDto } from "../api/types.ts";

export const MODES: RecognitionModeDto[] = ["ruleOnly", "localLite", "localLarge"];

/** 设置「常用」区三张单选卡片：每档一句话。 */
export const MODE_CARDS: Record<RecognitionModeDto, { label: string; line: string }> = {
  ruleOnly: { label: "纯规则", line: "秒出省内存 · 仅靠规则，不加载模型" },
  localLite: { label: "均衡识别", line: "兼顾速度与准确度 · 153 MB 本地模型，8 GB 流畅" },
  localLarge: { label: "精细识别", line: "查漏更全面 · 394 MB 本地模型，12 GB+ 推荐" },
};
export const RECOGNITION_TAGLINE = "纯本地运行，不联网不上传";
export const LOW_MEMORY_HINT = "精细识别额外占约 0.9 GB 内存，建议关闭大型软件使用";
export const COMPARE_ENTRY = "查看识别模式说明与对比 →";
export const SCENARIO_GROUP_LABEL = "典型场景<br>测试";

/** 用户所选档：新字段优先；旧配置只有 personHints 时，开 = 本机推荐、关 = 仅用规则。加载期间绝不按实际驻留档改回规则。 */
export function selectedMode(settings: Pick<QuickSettingsDto, "recognitionMode" | "personHints">, ner: NerEngineStatusDto): RecognitionModeDto {
  if (settings.recognitionMode) return settings.recognitionMode;
  if (!settings.personHints) return "ruleOnly";
  return ner.requestedMode ?? ner.recommendedMode ?? "localLite";
}

/** 某档是否已安装（旧后端不报 availableModes 时视为都可选）。 */
export const installed = (mode: RecognitionModeDto, ner: NerEngineStatusDto) => mode === "ruleOnly" || !ner.availableModes || ner.availableModes.includes(mode);

/** 本机内存 < 12 GiB 且选了增强：卡片下方一行轻提示（不弹窗不阻断）。探测失败不提示。 */
export const lowMemory = (mode: RecognitionModeDto, ner: NerEngineStatusDto) => mode === "localLarge" && typeof ner.systemMemoryGb === "number" && ner.systemMemoryGb < 12;

/** 所选档当前的运行状态（只标在所选卡片上）：加载中 / 未生效（已降级，悬停看原因）。 */
export function cardState(mode: RecognitionModeDto, selected: RecognitionModeDto, ner: NerEngineStatusDto): "loading" | "fallback" | null {
  if (mode !== selected || mode === "ruleOnly") return null;
  if (ner.state === "Loading") return "loading";
  if (ner.degradedReason || (ner.activeMode && ner.activeMode !== mode) || ner.state === "RuleOnlyDegraded") return "fallback";
  return null;
}

/** 顶栏状态点：颜色、旁注短名与悬停全文。 */
export function engineStatus(ner: NerEngineStatusDto): { dot: string; short: string; tip: string; ruleOnly: boolean } {
  const fallback = !!ner.degradedReason;
  if (ner.state === "Loading") return { dot: "bg-sky-500", short: "加载中…", tip: `纯离线运行 · ${ner.engineLabel}，可直接拖入文件排队处理。`, ruleOnly: false };
  if (ner.state === "Ready") {
    const short = ner.activeMode === "localLarge" ? "精细识别" : ner.activeMode === "localLite" ? "均衡识别" : "本地模型";
    return { dot: fallback ? "bg-amber-500" : "bg-emerald-500", short, tip: `纯离线运行 · ${ner.engineLabel}${fallback ? `\n${ner.degradedReason}` : ""}`, ruleOnly: false };
  }
  return { dot: fallback ? "bg-amber-500" : "bg-ink-400", short: "纯规则", tip: `纯离线运行 · 纯规则${fallback ? `\n${ner.degradedReason}` : "，建议核对完整摘要后导出。"}`, ruleOnly: true };
}

// ---------- 「本地识别模式说明与实测对比」弹窗 ----------

export const COMPARE_TITLE = "本地识别模式说明与实测对比";
export const PRIVACY_PROMISE = ["**100% 本地离线运行，绝不联网，绝不上传任何文档内容。**", "所有本地模型均只负责在规则基础上查漏补缺，新增结果全部放在「低置信」核对区由你确认，绝不擅自自动替换。"];
export const MODE_INTROS = [
  "**纯规则（极速 · 纯本地）**：不加载任何 AI 模型，纯靠内置规则识别标准公司全称、证件、金额、证券代码/简称、公共机构与常见人名。软件仅占约 **0.2 GB** 内存，任何能正常运行的 Windows 10/11 或 macOS 电脑均可秒跑。",
  "**均衡识别 · 本地小模型（153 MB · 纯本地不联网）**：内置 12 层约 1.1 亿参数本地小模型，与规则协同查漏无后缀机构、自然简称与复杂人名；**速度快、省内存（额外约 0.4 GB）**，**最低 4–8 GB 内存可用，8 GB 电脑多开办公软件也流畅**。",
  "**精细识别 · 本地大模型（394 MB · 纯本地不联网）**：内置 24 层约 3.3 亿参数本地大模型，与规则协同在五大办公行业查漏最准、纯通用条款误报最低；**扫描耗时约为均衡识别的 2 倍，额外占内存约 0.9 GB**，**最低 8 GB 内存可用（多开大文件时略吃紧），推荐 12–16 GB 及以上内存**。",
];
export const COMPARE_HEAD = ["对比维度", "纯规则", "均衡识别 · 本地小模型", "精细识别 · 本地大模型"];

/** 速度与硬件配置（置顶）。按 Windows 四线程推理实测刷新耗时与内存。 */
export const SPEED_ROWS: Array<[string, string, string, string]> = [
  ["**联网与上传**", "纯本地，不联网不上传", "**纯本地模型，不联网不上传**", "**纯本地模型，不联网不上传**"],
  ["**扫描速度（1 万字合同）**", "**< 0.5 秒（秒出）**", "**约 6 秒**（千字 ~0.65 秒）", "**约 13 秒**（千字 ~1.28 秒）"],
  ["**扫描速度（5 万字长文）**", "**约 1–2 秒**", "**约 32 秒**", "**约 1 分钟**"],
  ["**首次加载模型耗时**", "0 秒", "约 0.4 秒", "约 0.9 秒"],
  ["**模型体量与参数**", "无模型", "153 MB（12 层，约 1.1 亿参数）", "394 MB（24 层，约 3.3 亿参数）"],
  ["**内存占用与配置要求**", "软件仅占 ~0.2 GB<br>现役 Win10/11/Mac 均可", "额外约 0.4 GB<br>最低 4–8 GB，**8 GB 多开流畅**", "额外约 0.9 GB<br>**最低 8 GB 可用，推荐 12–16 GB+**"],
];

/** 百分比；strong 标记需要加粗的准确率值。 */
type Pct = number | { v: number; strong: true };
interface Tier {
  /** 协同覆盖率。 */
  cover: number;
  /** 机构提示准确率。 */
  prec?: Pct;
  /** 漏网人名找回与准确率；null = 本批样本无人名对照。 */
  person: { recall: number; prec?: Pct } | null;
}
export interface Industry {
  name: string;
  /** 仅用规则的机构与简称覆盖。 */
  rule: number;
  lite: Tier;
  large: Tier;
}
const B = (v: number) => ({ v, strong: true as const });

/**
 * 典型场景测试（499 段真实公开文档离线评测）。
 */
export const INDUSTRIES: Industry[] = [
  { name: "债券/城投等", rule: 57, lite: { cover: 71, person: { recall: 97, prec: 96 } }, large: { cover: 78, person: { recall: 97, prec: B(100) } } },
  { name: "IPO/股权等", rule: 12, lite: { cover: 51, prec: 97, person: { recall: 86 } }, large: { cover: 58, prec: B(97), person: { recall: 76 } } },
  { name: "政府公文/招投标等", rule: 60, lite: { cover: 71, person: { recall: 92, prec: 97 } }, large: { cover: 72, person: { recall: 90, prec: B(100) } } },
  { name: "法律/行政处罚等", rule: 51, lite: { cover: 83, prec: B(100), person: { recall: 94, prec: B(100) } }, large: { cover: 83, prec: B(100), person: { recall: 94, prec: B(100) } } },
  { name: "会计/财务/资产评估等", rule: 72, lite: { cover: 94, prec: B(100), person: null }, large: { cover: 94, prec: B(100), person: null } },
];

const pct = (p: Pct) => (typeof p === "number" ? `${p}%` : `**${p.v}%**`);
function tierCell(t: Tier): string {
  const cover = `协同覆盖 **${t.cover}%**${t.prec !== undefined ? `（准确率 ${pct(t.prec)}）` : ""}`;
  if (!t.person) return `${cover}<br>（本批样本无人名对照）`;
  const person = `漏网人名找回 **${t.person.recall}%**${t.person.prec !== undefined ? `（准确率 ${pct(t.person.prec)}）` : ""}`;
  return `${cover}<br>${person}`;
}
/** 行业行：维度 | 仅用规则 | 轻量 | 增强（与 SPEED_ROWS 同一标记格式）。 */
export const industryRow = (x: Industry): [string, string, string, string] => [`**${x.name}**`, `机构与简称覆盖 **${x.rule}%**`, tierCell(x.lite), tierCell(x.large)];
export const COMPARE_ROWS = (): Array<[string, string, string, string]> => [...SPEED_ROWS, ...INDUSTRIES.map(industryRow)];

export const COMPARE_FOOTNOTE =
  "以上数据为「内置规则 + 本地模型协同」在 499 段真实公开五大行业文档上的离线评测结果（公共机构误替全为 0）；扫描速度与内存占用以实测 Windows 办公本（四线程 CPU）为参考，实际耗时随电脑配置与文档复杂度浮动，外发前请快速核对可疑词列表。";

/** 把 `**粗体**` 与 `<br>` 标记拆成片段：每行一组 [文字, 是否加粗]。 */
export function richLines(s: string): Array<Array<[string, boolean]>> {
  return s.split("<br>").map((line) => line.split("**").map((part, i): [string, boolean] => [part, i % 2 === 1]).filter(([t]) => t));
}
