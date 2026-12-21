// 仅用于浏览器冒烟测试与多 DPI 截图门禁的本地模拟后端（scripts/preview.mjs 单独打包，不进入 dist）。
// 全部数据为人工合成，模拟命令的成功、拦截与报错分支。地址栏 ?project=1 模拟已解锁项目。
import type * as T from "../api/types.ts";

const SAMPLE = "甲方星屿零号示例公司（以下简称“星屿”）与虚拟人甲签订本合成协议，合同金额人民币1,250,000.00元，每股面值1.00元。";

type Mock = {
  projects: Array<{ dirName: string; name: string; password: string; code: string; updatedAt: number; remembered: boolean }>;
  active: string | null;
  entities: T.EntityDto[];
  batches: T.BatchSummaryDto[];
  events: T.EventDto[];
  rules: T.GlobalRulesDto;
  globalRules: T.GlobalRulesDto;
  clipboard: string;
  scaleAck: boolean;
  revision: number;
  exportCount: number;
  quick: T.QuickBatchListItemDto[];
  settings: T.QuickSettingsDto;
};

const previewCode = (body: string) => "AGE-SECRET-KEY-1" + body;

const s: Mock = {
  projects: [{ dirName: "合成尽调项目", name: "合成尽调项目", password: "合成口令-123456", code: previewCode("QQQQQQQQQQSYNTHETICQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQQ"), updatedAt: 1765800000, remembered: false }],
  active: null,
  entities: [],
  batches: [],
  events: [{ at: 1765800000, action: { type: "Created" } }],
  rules: { allow: [], block: [] },
  globalRules: { allow: ["公开示例"], block: [] },
  clipboard: "",
  scaleAck: false,
  revision: 1,
  exportCount: 0,
  quick: [],
  settings: { ratioMode: "Pass", quantityMode: "Pass", personHints: true, maskRegionsByDefault: false, retention: "Days7", memoryOnlyMode: false, defaultOutputMode: "SourceDir", customOutputDir: null, scaleWarningAcknowledged: false },
};
const params = new URLSearchParams(location.search);
if (params.has("project")) s.active = "合成尽调项目";
// regions=1：模拟已在设置里开启「默认替换地区名」。
if (params.has("regions")) s.settings.maskRegionsByDefault = true;
// num=1：文档命中比率与正文定量，Word 带表格数值列（多表）、Excel 与 CSV 带金额 / 定量 / 比率列；many=1 再加 40 张表演示大文档。
const NUM = params.has("num");
const MANY = params.has("many");
// 三类业务列默认全选；列带 publicAnchorCount；逐文件与顶层 numericSummary（A 含锚点 H，总数含表格）。
const col = (columnRef: string, headerText: string, numericKind: T.NumericKind, defaultSelected = true, sampleCount = 6, publicAnchorCount = 0): T.NumericColumnDto => ({ columnRef, headerText, sampleCount, defaultSelected, numericKind, publicAnchorCount });
/** 按文件的表格列与正文值算逐文件计数，写回 files[i].numericSummary，返回参与文件之和。正文：比率 6、其他定量 3（仅 num=1 的 Word / 文本）。 */
function withNumbers(files: T.InspectedFileDto[], amounts: T.DetectedAmountDto[]): T.NumericSummary {
  const sum = { amountCount: 0, tableAmountCount: 0, publicAnchorCount: 0, ratioCount: 0, quantityCount: 0, tableRatioCount: 0, tableQuantityCount: 0 };
  for (const f of files) {
    if (f.blockingError) continue;
    const cols = [...(f.wordTables ?? []), ...(f.excelSheets ?? [])].flatMap((t) => t.candidateAmountColumns).concat(f.csvInfo?.candidateAmountColumns ?? []);
    const of = (k: T.NumericKind) => cols.filter((c) => (c.numericKind ?? "Amount") === k);
    const tot = (cs: T.NumericColumnDto[]) => cs.reduce((n, c) => n + c.sampleCount, 0);
    const body = amounts.filter((a) => a.fileId === f.fileId);
    const prose = NUM && (f.format === "docx" || f.format === "txt") ? 1 : 0;
    const n = {
      amountCount: body.length + tot(of("Amount")),
      tableAmountCount: tot(of("Amount")),
      publicAnchorCount: body.filter((a) => a.publicAnchor).length + of("Amount").reduce((x, c) => x + (c.publicAnchorCount ?? 0), 0),
      ratioCount: 6 * prose + tot(of("Ratio")),
      quantityCount: 3 * prose + tot(of("Quantity")),
      tableRatioCount: tot(of("Ratio")),
      tableQuantityCount: tot(of("Quantity")),
    };
    f.numericSummary = n;
    for (const k of Object.keys(sum) as Array<keyof typeof sum>) sum[k] += n[k];
  }
  return sum;
}
function wordTables(): T.TableColumnsDto[] {
  const base: T.TableColumnsDto[] = [
    { sheetName: "word/document.xml#1", hidden: false, candidateAmountColumns: [col("B", "营业收入", "Amount"), col("C", "占比", "Ratio"), col("D", "建筑面积", "Quantity")] },
    { sheetName: "word/document.xml#2", hidden: false, candidateAmountColumns: [col("B", "2024年末余额", "Amount"), col("B:Quantity", "员工人数", "Quantity"), col("C", "2023年末余额", "Amount"), col("E", "持股数量", "Quantity")] },
    { sheetName: "word/header1.xml#1", hidden: false, candidateAmountColumns: [col("B", "注册资本", "Amount", true, 2, 2)] },
  ];
  if (!MANY) return base;
  return [...base, ...Array.from({ length: 40 }, (_, i) => ({ sheetName: `word/document.xml#${i + 3}`, hidden: false, candidateAmountColumns: [col("B", `科目${i + 1}期末`, "Amount" as const), col("D", "产能", "Quantity" as const)] }))];
}
/** 「定量列选择」是否在导出请求里如实传入（门禁与流程测试读取）。 */
(window as any).__lastExportRequest = null;
const DAY = 86400;
const t0 = Math.floor(Date.now() / 1000);
const qb = (code: string, title: string, extra: Partial<T.QuickBatchListItemDto> = {}): T.QuickBatchListItemDto => ({
  batchId: code.toLowerCase().padStart(32, "0"),
  shortCode: code,
  createdAt: t0 - 3600,
  expiresAt: t0 + 6 * DAY,
  retentionAtCreation: "Days7",
  memoryOnly: false,
  decryptableOnThisHost: true,
  inputKind: "Files",
  fileCount: 1,
  displayTitle: title,
  exportedPaths: [`/Users/demo/Desktop/${title.replace(/\.docx$/, "")}_脱敏_${code}.docx`],
  exportedKeyFile: false,
  amountMode: "Mask",
  ...extra,
});
if (!params.has("empty")) {
  s.quick = [
    qb("K7Q2", "合成股权转让协议.docx", { fileCount: 2, createdAt: t0 - 1800 }),
    qb("M4TP", "粘贴文字（约 860 字）", { inputKind: "Text", exportedPaths: [], createdAt: t0 - 7200, expiresAt: t0 + 2 * DAY }),
    qb("R8WD", "合成估值表.xlsx", { createdAt: t0 - DAY - 300, expiresAt: null, retentionAtCreation: "Manual" }),
    qb("H3NC", "其他电脑生成的记录", { decryptableOnThisHost: false, exportedPaths: [], createdAt: t0 - 3 * DAY }),
  ];
}
// 三档本地识别：ai=1 所选档立即就绪；不带 ai 时模拟本机未装模型，加载 1.2 秒后回退仅用规则。
// mem=8：本机 8 GB（推荐轻量，选增强时出低内存提示）；lite=1：只装了轻量（增强置灰「未安装」）；
// mode=ruleOnly|localLite|localLarge：初始所选档；slow=1：切换后长时间停在「加载中」（截图用）。
const MEM = params.has("mem") ? Number(params.get("mem")) : 16;
const AVAILABLE: T.RecognitionModeDto[] = params.has("lite") ? ["ruleOnly", "localLite"] : ["ruleOnly", "localLite", "localLarge"];
const RECOMMENDED: "localLite" | "localLarge" = MEM >= 12 && AVAILABLE.includes("localLarge") ? "localLarge" : "localLite";
const MODEL_NAME = { localLite: "均衡识别模型", localLarge: "精细识别模型" } as const;
const resolveMode = (m: T.RecognitionModeDto): T.RecognitionModeDto =>
  m === "ruleOnly" || AVAILABLE.includes(m) ? m : AVAILABLE.includes("localLite") ? "localLite" : AVAILABLE.includes("localLarge") ? "localLarge" : "ruleOnly";
function nerFor(mode: T.RecognitionModeDto, phase: "Loading" | "Ready" | "Failed"): T.NerEngineStatusDto {
  const base = { requestedMode: mode, availableModes: AVAILABLE, recommendedMode: RECOMMENDED, systemMemoryGb: MEM, supportedBadges: ["SuspectedPerson", "SuspectedOrg", "SuspectedAlias", "SuspectedAddress", "SuspectedSecurityName", "SuspectedPublic"] as T.ReviewBadgeKind[] };
  const target = resolveMode(mode);
  if (mode === "ruleOnly") return { ...base, state: "RuleOnlyDegraded", activeMode: "ruleOnly", engineLabel: "纯规则" };
  if (target === "ruleOnly" || phase === "Failed") return { ...base, state: "RuleOnlyDegraded", activeMode: "ruleOnly", engineLabel: "纯规则", degradedReason: "所选本地模型缺失、校验失败、加载超时或运行异常，已自动回退到纯规则。" };
  const name = MODEL_NAME[target as "localLite" | "localLarge"];
  if (phase === "Loading") return { ...base, state: "Loading", activeMode: "ruleOnly", engineLabel: `正在加载${name}` };
  return { ...base, state: "Ready", activeMode: target, engineLabel: `规则 + ${name}`, ...(target !== mode ? { degradedReason: `所选本地模型缺失或校验失败，已自动回退到${name}。` } : {}) };
}
const startMode = (params.get("mode") as T.RecognitionModeDto | null) ?? RECOMMENDED;
s.settings.recognitionMode = startMode;
s.settings.personHints = startMode !== "ruleOnly";
let ner: T.NerEngineStatusDto = nerFor(startMode, params.has("ai") ? "Ready" : "Loading");
let nerTimer = 0;
/** 切档：先卸后载，加载中实际档为规则；ai=1 加载成功，否则模拟模型缺失回退。 */
function loadMode(mode: T.RecognitionModeDto, ms: number) {
  clearTimeout(nerTimer);
  ner = nerFor(mode, "Loading");
  if (ner.state !== "Loading") return;
  nerTimer = setTimeout(() => (ner = nerFor(mode, params.has("ai") ? "Ready" : "Failed")), params.has("slow") ? 600000 : ms) as unknown as number;
}
if (!params.has("ai")) loadMode(startMode, 1200);

const cand = (id: string, original: string, kind: T.EntityKind, tag: string, extra: Partial<T.DetectedCandidateDto> = {}): T.DetectedCandidateDto => ({
  candidateId: id,
  source: "OrgOrPersonRule",
  suggestedKind: kind,
  suggestedForm: "Full",
  original,
  occurrenceCount: 2,
  samples: [{ fileId: "f0", location: "第1段", snippet: `……${original}……` }],
  needsReview: false,
  confidence: "High",
  reason: "符合机构名称特征",
  isPublicInstitution: false,
  defaultSelected: true,
  previewTag: tag,
  ...extra,
});
const QUICK_CANDIDATES: T.DetectedCandidateDto[] = [
  cand("q0", "星屿零号示例公司", "Company", "[公司A]", { occurrenceCount: 4 }),
  cand("q1", "星屿", "Company", "[公司A简称]", { suggestedForm: "Short", confidence: "Medium", needsReview: true, reason: "定义句里的简称，仅语义判断，建议确认边界", occurrenceCount: 6 }),
  cand("q2", "云杉零号合成科技有限公司", "Company", "[公司B]", { occurrenceCount: 3 }),
  cand("q3", "虚拟人甲", "Person", "[人员A]", { occurrenceCount: 2 }),
  cand("q4", "王总", "Person", "[人员B]", { isSurnameTitle: true, reason: "含姓氏称谓，默认隐藏以防推断身份", occurrenceCount: 5 }),
  cand("q5", "19900000000", "Identifier", "[标识A]", { source: "StructuredRule", reason: "手机号格式", occurrenceCount: 1 }),
  cand("q6", "合成市示例路 1 号", "Address", "[地址A]", { reason: "地址格式", occurrenceCount: 1 }),
  cand("q7", "合成市金融监管局", "Organization", "[机构A]", { isPublicInstitution: true, defaultSelected: false, source: "PublicInstitutionList", reason: "监管机构", occurrenceCount: 2 }),
  cand("q8", "合成市中级人民法院", "Organization", "[机构B]", { isPublicInstitution: true, defaultSelected: false, source: "PublicInstitutionList", reason: "法院", occurrenceCount: 1 }),
  // merge=1：规则把介词一起抓进全称，改成已有全称即自动合并。
  ...(params.has("merge") ? [cand("q9", "范围以云杉零号合成科技有限公司", "Company", "[公司E]", { occurrenceCount: 1 })] : []),
];
/** 独立地区名（合成地名）：初始勾选按设置「默认替换地区名」。「合成市」同时含在两个公共机构名里，用于演示残留拦截。 */
const regionCands = (): T.DetectedCandidateDto[] => {
  const on = s.settings.maskRegionsByDefault;
  const r = (id: string, original: string, tag: string, occurrenceCount: number) =>
    cand(id, original, "Region", tag, { isRegion: true, defaultSelected: on, source: "StructuredRule", reason: on ? "地区名已勾选" : "地区名默认保留", occurrenceCount });
  return [r("r0", "星棠市", "[地区A]", 3), r("r1", "云岫区", "[地区B]", 2), r("r2", "合成市", "[地区C]", 1)];
};
const REGION_LINE = "标的资产位于星棠市云岫区，募集资金投向星棠市、云岫区及合成市辖内基础设施，由星棠市统筹，青梧县配套。";
/** 本地模型提示（模型就绪才有）：默认不勾选，进「低置信」核对区。sixHints=1 再给齐六类提示 + 冲突备选 + 规则简称提示。 */
const MODEL_HINT = "本地模型提示，勾选后才替换";
const hint = (id: string, original: string, kind: T.EntityKind, reviewBadge: T.ReviewBadgeKind, extra: Partial<T.DetectedCandidateDto> = {}) =>
  cand(id, original, kind, "", { source: "ModelFusion", confidence: "Low", defaultSelected: false, reviewBadge, reason: MODEL_HINT, occurrenceCount: 1, samples: [{ fileId: "f0", location: "第133段", snippet: `……${original}……` }], ...extra });
const SIX_HINTS = params.has("sixHints");
const SIX_HINTS_LINE = "经办人林岫川确认，墨川城投与启明新能源科技的办公地址观澜路 88 号不变，合成转债资金由合成市财政局监管，云杉科技另行出具说明。";
const modelHints = (): T.DetectedCandidateDto[] => {
  if (ner.state !== "Ready") return [];
  const person = hint("ai", "幻星舟", "Person", "SuspectedPerson", { samples: [{ fileId: "f0", location: "第3段", snippet: "联系人幻星舟，电话19900000000" }] });
  if (!SIX_HINTS) return [person];
  return [
    person,
    hint("ai1", "林岫川", "Person", "SuspectedPerson", { reason: "可能是人名，勾选后按此范围替换" }),
    hint("ai2", "启明新能源科技", "Organization", "SuspectedOrg", { occurrenceCount: 2 }),
    hint("ai3", "墨川城投", "Organization", "SuspectedAlias"),
    hint("ai4", "观澜路 88 号", "Address", "SuspectedAddress"),
    hint("ai5", "合成转债", "Identifier", "SuspectedSecurityName"),
    hint("ai6", "合成市财政局", "Organization", "SuspectedPublic"),
    cand("ah0", "云杉科技", "Organization", "", { source: "RuleAliasHint", confidence: "Low", defaultSelected: false, reviewBadge: "SuspectedAlias", suggestedForm: "Short", linkedEntityOriginal: "云杉零号合成科技有限公司", reason: "篇内重复出现的疑似简称，勾选后才与全称关联", occurrenceCount: 1 }),
  ];
};
const QUICK_LOW: T.DetectedCandidateDto[] = [
  cand("l0", "零号", "Company", "[公司C]", { confidence: "Low", defaultSelected: false, reviewBadge: "SuspectedAlias", reason: "仅两字，可能是普通词", occurrenceCount: 3 }),
  cand("l1", "云杉", "Company", "[公司D]", { confidence: "Low", defaultSelected: false, reviewBadge: "SuspectedAlias", reason: "仅两字，可能是普通词", occurrenceCount: 1 }),
];
const RESTORED = "星屿零号示例公司与虚拟人甲签订协议，金额1,250,000.00元。\n星屿负责付款。\n另：公司A应在月底前确认，Company A 的回复见附件。\n经协商，公司A、B就标的资产转让达成一致。\n第九条 [公司Z]另行通知。调整后价款为1,312,500.00元。";
const sus = (id: string, kind: T.SuspectKind, matchedText: string, location: string, snippet: string, extra: Partial<T.RestoreSuspectItemDto>): T.RestoreSuspectItemDto => {
  const at = snippet.indexOf(matchedText);
  return { suspectId: id, fileId: "f0", kind, matchedText, location, hint: "", contextSnippet: snippet, highlightStart: at, highlightEnd: at + matchedText.length, suggestedTag: null, suggestedReplacement: null, confirmable: false, unconfirmableReason: null, ambiguousCandidates: [], ...extra };
};
/** 合成还原报告：可确认 2 处（漏写方括号、合并简写）+ 不可确认 3 处（中英歧义、未登记代号、推算金额）。 */
function report(fileName: string): T.RestoreVerificationReportDto {
  const suspectItems = [
    sus("f0-s0", "BareLabel", "公司A", "第4段", "另：公司A应在月底前确认，Company A 的回复见附件。", { suggestedTag: "[公司A]", suggestedReplacement: "星屿零号示例公司", confirmable: true }),
    sus("f0-s1", "TranslatedLabel", "Company A", "第4段", "另：公司A应在月底前确认，Company A 的回复见附件。", { suggestedTag: "[公司A]", unconfirmableReason: "该实体同时登记了中文与英文名称，请导出后人工选择", ambiguousCandidates: ["星屿零号示例公司", "Xingyu Sample Co., Ltd."] }),
    sus("f0-s2", "MergedLabels", "公司A、B", "第5段", "经协商，公司A、B就标的资产转让达成一致。", { suggestedTag: "[公司A]、[公司B]", suggestedReplacement: "星屿零号示例公司、云杉零号合成科技有限公司", confirmable: true }),
    sus("f0-s3", "UnknownBracketTag", "[公司Z]", "第9段", "第九条 [公司Z]另行通知。", { unconfirmableReason: "当前项目/记录中未登记该代号" }),
    sus("f0-s4", "ScaledAmountInferred", "1,312,500.00", "第9段", "调整后价款为1,312,500.00元。", { inferredValue: "1,250,000.00" }),
  ].map((x) => ({ ...x, fileName }));
  return {
    totalExactCount: 3,
    totalVariantCount: 1,
    totalSuspectCount: suspectItems.length,
    wordRevisionsPreserved: fileName !== "粘贴的文字",
    exactItems: [
      { location: "第1段", tag: "[公司A]", restoredTo: "星屿零号示例公司", isAmount: false },
      { location: "第1段", tag: "[人员A]", restoredTo: "虚拟人甲", isAmount: false },
      { location: "第2段", tag: "[金额1]", restoredTo: "1,250,000.00", isAmount: true },
    ],
    variantItems: [{ location: "第3段", rawVariant: "【公司A简称】", canonicalTag: "[公司A简称]", restoredTo: "星屿" }],
    suspectItems,
    totalConfirmedSuspectCount: 0,
    confirmedSuspectItems: [],
  };
}
/** 模拟按勾选写回：非法或不可确认的 ID 拒绝且不消费会话。 */
function confirmRestore(r: T.RestoreVerificationReportDto, ids: string[] = [], text?: string) {
  const byId = new Map(r.suspectItems.map((x) => [x.suspectId!, x]));
  if (ids.some((id) => !byId.get(id)?.confirmable)) throw err("ERR_SUSPECT_CONFIRM_MISMATCH", "待确认项位置核对未通过，未改动文件", "待确认项与预览记录不一致或发生区间冲突，为防写错位置已中止操作。请返回重新预览还原后再勾选。", { count: ids.length });
  const picked = ids.map((id) => byId.get(id)!);
  let out = text;
  for (const x of picked) out = out?.replace(x.matchedText, x.suggestedReplacement!);
  return {
    restoredText: out,
    report: {
      ...r,
      suspectItems: r.suspectItems.filter((x) => !ids.includes(x.suspectId!)),
      totalSuspectCount: r.suspectItems.length - picked.length,
      totalConfirmedSuspectCount: picked.length,
      confirmedSuspectItems: picked.map((x) => ({ suspectId: x.suspectId!, fileId: x.fileId, fileName: x.fileName, location: x.location, kind: x.kind, matchedText: x.matchedText, restoredTo: x.suggestedReplacement! })),
    } satisfies T.RestoreVerificationReportDto,
  };
}
const restores = new Map<string, { report: T.RestoreVerificationReportDto; text?: string; file: boolean }>();
let lastRestorePaths: string[] | null = null;
/** 批量还原结果：按原相对目录写到「原文件夹名_还原」。 */
function folderSaved(paths: string[], r: { preserveDirectoryStructure?: boolean; outputDir?: string }) {
  let root: string | undefined;
  const savedFiles: T.SavedRestoredFileDto[] = paths.map((p, i) => {
    const name = outName(p.split("/").pop()!, "还原");
    const at = placed(p, name, r.preserveDirectoryStructure, r.outputDir, "/Users/demo/Desktop", "还原");
    root = at.root;
    return { sourceFileName: p.split("/").pop()!, relativePath: at.relativePath, outputPath: at.outputPath, outputFileName: name, exactCount: 3 + i, confirmedSuspectCount: 0, remainingSuspectCount: i === 0 ? 5 : 0 };
  });
  return { outputPath: savedFiles[0].outputPath, outputFileName: savedFiles[0].outputFileName, outputRootDir: root, savedFiles };
}
let restoreSeq = 0;
function openRestore(prefix: string, text: boolean, fileName: string) {
  const id = `${prefix}-${++restoreSeq}`;
  const r = report(text ? "粘贴的文字" : fileName);
  restores.set(id, { report: r, text: text ? RESTORED : undefined, file: !text });
  return { id, report: r, restoredText: text ? RESTORED : undefined };
}
function takeRestore(id: string) {
  const job = restores.get(id);
  if (!job) throw err("ERR_SESSION_EXPIRED", "本次预览会话已失效", "项目已锁定、切换或上次处理已完成，请返回重新选择文件或粘贴文字后再试。");
  return job;
}
let closeChannel: unknown = null;
const isBack = (p: string) => /_脱敏_|改稿|回传/.test(p);

const err = (code: T.ErrorCode, title: string, message: string, detail?: Record<string, unknown>): T.CommandError => ({ code, title, message, retryable: false, detail });
const now = () => Math.floor(Date.now() / 1000);
let ids = 0;
const hexId = () => (++ids).toString(16).padStart(32, "0");
const letters = (n: number) => String.fromCharCode(64 + n);
const LABEL: Record<T.EntityKind, string> = { Company: "公司", Organization: "机构", Person: "人员", Identifier: "标识", Address: "地址", Region: "地区", Sensitive: "敏感词" };
const FORM: Record<string, string> = { Full: "", Short: "简称", English: "英文名", EnglishShort: "英文简称", Former: "曾用名" };

function snap(): T.ProjectSnapshotDto {
  const p = s.projects.find((x) => x.dirName === s.active)!;
  return {
    dirName: p.dirName,
    id: "f".repeat(32),
    name: p.name,
    revision: s.revision,
    // 与真实命令一致：每次返回新的快照对象，界面按引用变化刷新。
    entities: structuredClone(s.entities),
    rules: structuredClone(s.rules),
    batches: [...s.batches],
    events: [...s.events],
    builtinRoles: ["甲方", "乙方", "丙方", "丁方", "发行人", "公司", "本公司", "标的公司", "目标公司", "保荐机构", "主承销商", "管理人", "托管人"],
    scaleWarningAcknowledged: s.scaleAck,
  };
}
const mut = () => {
  s.revision += 1;
  return { snapshot: snap() };
};
const need = () => {
  if (!s.active) throw err("ERR_PROJECT_LOCKED", "请先打开并解锁项目", "当前没有已解锁的项目，请先选择一个项目并输入口令。");
};

function addEntity(kind: T.EntityKind, full: string, aliases: T.AliasInput[]): string {
  if (s.entities.some((e) => e.active && e.aliases.some((a) => a.original === full))) throw err("ERR_CONFLICT", "名称、词条或代号发生冲突", "该词条已在项目中登记。");
  const serial = s.entities.filter((e) => e.kind === kind).length + 1;
  const id = hexId();
  const tag = (f: string, n = "") => `[${LABEL[kind]}${letters(serial)}${FORM[f]}${n}]`;
  s.entities.push({
    id,
    kind,
    serial,
    active: true,
    fromBlocklist: false,
    aliases: [
      { form: "Full", original: full, tag: tag("Full"), confirmed: true },
      ...aliases.map((a) => ({ form: a.form, original: a.original, tag: tag(a.form), confirmed: !(a.form === "Short" && Array.from(a.original).length <= 2) })),
    ],
  });
  s.events.push({ at: now(), action: { type: "Added", entityId: id } });
  return id;
}

const unconfirmed = () => s.entities.some((e) => e.active && e.aliases.some((a) => !a.confirmed && a.tag && !s.rules.allow.includes(a.original)));

function maskText(text: string, mode: T.AmountMode, excluded: string[] = []): string {
  let out = text;
  const pairs = s.entities
    .filter((e) => e.active)
    .flatMap((e) => e.aliases.filter((a) => a.tag && !s.rules.allow.includes(a.original) && !excluded.includes(a.original)).map((a) => [a.original, a.tag!] as const))
    .sort((a, b) => b[0].length - a[0].length);
  for (const [o, t] of pairs) out = out.split(o).join(t);
  if (mode !== "Pass") out = out.replace("1,250,000.00", mode === "Mask" ? "[金额1]" : "1,587,500.00").replace("1.00元", "[金额2]元");
  return out;
}

const fileFor = (path: string, i: number): T.InspectedFileDto => {
  const name = path.split("/").pop()!;
  const ext = name.split(".").pop()!.toLowerCase();
  const base: T.InspectedFileDto = { fileId: `f${i}`, fileName: name, path, format: null, sha256: "a".repeat(64), sizeBytes: 20480, recommendedAmountMode: "Mask", risks: [] };
  if (["doc", "xls"].includes(ext)) return { ...base, blockingError: err("ERR_UNSUPPORTED_FORMAT", "不支持旧版 Office 文件", "旧版 .doc 和 .xls 格式容易隐藏底稿痕迹且无法精确保留版式。请先在 Word、Excel 或 WPS 中将其「另存为」.docx 或 .xlsx，再拖入处理。") };
  if (ext === "xlsm") return { ...base, blockingError: err("ERR_UNSUPPORTED_FORMAT", "暂不支持带宏的表格文件", "含宏代码的文件可能隐藏敏感信息，无法可靠清理。请先另存为不含宏的 .xlsx 格式后再处理。") };
  if (isBack(name)) return { ...base, format: ext as T.SupportedFormat, risks: [{ riskId: `f${i}-col`, category: "ExistingTokenCollision", severity: "Block", count: 3, locations: ["第1段", "第4段"], availableActions: ["ExcludeFile"] }] };
  if (name.includes("扫描")) return { ...base, format: "pdf", blockingError: err("ERR_SCANNED_PDF_BLOCKED", "疑似扫描版 PDF，已停止处理", "", { pages: [2, 5] }) };
  const format = ext as T.SupportedFormat;
  const f: T.InspectedFileDto = { ...base, format };
  if (format === "docx")
    f.risks = [
      { riskId: `f${i}-rev`, category: "WordRevisionsAndComments", severity: "ActionRequired", count: 3, locations: [], availableActions: ["MaskRevisionsKeepTrack", "StripRevisionsAndAuthors"], metadata: { revisions: 2, comments: 1 } },
      { riskId: `f${i}-img`, category: "ImagesPresent", severity: "ActionRequired", count: 2, locations: ["第1页图片1", "第3页图片2"], availableActions: ["RemoveAllImages", "KeepImagesConfirmed"] },
      { riskId: `f${i}-hid`, category: "HiddenContentCleaned", severity: "Info", count: 2, locations: ["文档属性", "隐藏文字"], availableActions: [] },
      { riskId: `f${i}-anc`, category: "PublicAnchorForcedMask", severity: "Info", count: 1, locations: [], availableActions: [] },
    ];
  // 文件名含「内嵌表」= Word 内嵌 Excel 表格（默认联动脱敏）；再含「附件」= 同时有普通内嵌附件。
  if (format === "docx" && name.includes("内嵌表")) f.risks.push({ riskId: `f${i}-wb`, category: "WordEmbeddedWorkbooks", severity: "Info", count: 2, locations: ["word/embeddings/Microsoft_Excel_Worksheet1.xlsx", "word/embeddings/Microsoft_Excel_Worksheet2.xlsx"], availableActions: ["MaskEmbeddedWorkbooks", "StripEmbeddedOle", "ExcludeFile"] });
  if (format === "docx" && name.includes("附件")) f.risks.push({ riskId: `f${i}-ole`, category: "EmbeddedOle", severity: "Block", count: 1, locations: ["word/embeddings/oleObject1.bin"], availableActions: ["StripEmbeddedOle", "ExcludeFile"] });
  if (format === "docx" && NUM) f.wordTables = wordTables();
  if (format === "csv" && NUM) f.csvInfo = { candidateAmountColumns: [col("C", "合同金额", "Amount"), col("D", "户数", "Quantity"), col("E", "增速(%)", "Ratio")] };
  if (format === "xlsx") {
    f.recommendedAmountMode = "Scale";
    f.excelSheets = [{ sheetName: "利润表", hidden: false, candidateAmountColumns: [{ columnRef: "C", headerText: "营业收入（万元）", sampleCount: 12, defaultSelected: true }, { columnRef: "D", headerText: "净利润（万元）", sampleCount: 12, defaultSelected: true }] }];
    if (NUM) f.excelSheets[0].candidateAmountColumns.push(col("E", "毛利率", "Ratio"), col("F", "员工人数", "Quantity"));
    f.risks = [{ riskId: `f${i}-s1`, category: "ExcelFormulaCacheS1", severity: "Info", count: 8, locations: [], availableActions: [] }];
  }
  if (format === "pdf") f.pdfInfo = { pageCount: 4, suspectedScanPages: [], defaultExportMode: "ExtractText" };
  // 演示文稿（演讲者备注、批注、图表缓存与内嵌工作簿）与 CSV（编码、金额列与公式安全校验）。
  if (format === "pptx")
    f.risks = [
      { riskId: `f${i}-notes`, category: "PptNotesAndComments", severity: "Info", count: 6, locations: [], availableActions: [], metadata: { notesCount: 4, commentsCount: 2 } },
      { riskId: `f${i}-chart`, category: "PptChartCacheCleaned", severity: "Info", count: 2, locations: [], availableActions: [] },
      { riskId: `f${i}-books`, category: "PptEmbeddedWorkbooks", severity: "ActionRequired", count: 1, locations: ["ppt/embeddings/工作表1.xlsx"], availableActions: ["MaskEmbeddedWorkbooks", "StripEmbeddedOle", "ExcludeFile"] },
    ];
  if (format === "csv") {
    f.csvInfo = { detectedEncoding: "GB18030", delimiter: ",", rowCount: 48, columnCount: 5, hasHeaderRow: true, candidateAmountColumns: f.csvInfo?.candidateAmountColumns ?? [{ columnRef: "C", headerText: "交易金额(万元)", sampleCount: 48, defaultSelected: true }, { columnRef: "D", headerText: "年份", sampleCount: 48, defaultSelected: false }] };
    if (name.includes("公式")) f.risks = [{ riskId: `f${i}-csvf`, category: "CsvFormulaInjectionGuard", severity: "Block", count: 3, locations: [], availableActions: ["ExcludeFile"] }];
  }
  if (folderRoot && path.startsWith(`${folderRoot}/`)) f.relativePath = path.slice(folderRoot.length + 1);
  return f;
};
/** 本次扫描所选文件夹（后端据此计算相对路径并按原目录导出）。 */
let folderRoot: string | undefined;
const rel = (path: string) => (folderRoot && path.startsWith(`${folderRoot}/`) ? path.slice(folderRoot.length + 1) : undefined);
const outName = (name: string, suffix: string) => `${name.replace(/\.[^.]+$/, "")}_${suffix}.${name.split(".").pop()}`;
/** 按原目录导出：输出到「原文件夹名_脱敏」下的同一相对路径。 */
function placed(path: string, name: string, preserve: boolean | undefined, outputDir: string | undefined, fallback: string, suffix = "脱敏") {
  const r = rel(path);
  const root = preserve && folderRoot ? (outputDir ?? `${folderRoot}_${suffix}`) : undefined;
  const dir = root ? [root, ...(r?.split("/").slice(0, -1) ?? [])].join("/") : (outputDir ?? fallback);
  return { outputPath: `${dir}/${name}`, relativePath: root && r ? [...r.split("/").slice(0, -1), name].join("/") : undefined, root };
}

// ---------- 文件夹扫描（合成目录树） ----------
const TREE = (root: string, quick: boolean): T.ScanFolderResponse => {
  const back = root.endsWith("_脱敏");
  const files: Array<[string, T.SupportedFormat, number]> = back
    ? [["01-主协议/合成股权转让协议_脱敏_K7Q2_AI改稿.docx", "docx", 41000], ["02-财务/合成估值表_脱敏_K7Q2.xlsx", "xlsx", 22000], ["02-财务/合成交易流水_脱敏_K7Q2.csv", "csv", 9000]]
    : [
        ["01-主协议/合成股权转让协议.docx", "docx", 48000],
        ["01-主协议/补充协议.docx", "docx", 31000],
        ["02-财务/合成估值表.xlsx", "xlsx", 26000],
        ["02-财务/合成交易流水.csv", "csv", 9000],
        ["03-汇报/合成路演材料.pptx", "pptx", 820000],
        ["说明.txt", "txt", 2000],
        ["备忘.md", "md", 1500],
        ["04-附件/合成审计报告.pdf", "pdf", 390000],
      ];
  const fmt = (x: [string, T.SupportedFormat, number]) => ({ path: `${root}/${x[0]}`, fileName: x[0].split("/").pop()!, relativePath: x[0], format: x[1], sizeBytes: x[2] });
  const ok = files.filter((x) => !(quick && x[1] === "pdf")).map(fmt);
  const skip = (r: string, reason: T.FolderSkipReason) => ({ path: `${root}/${r}`, fileName: r.split("/").pop()!, relativePath: r, reason, extension: r.split(".").pop() });
  const skippedFiles = back
    ? []
    : [
        ...(quick ? [skip("04-附件/合成审计报告.pdf", "QuickModePdfSkipped")] : []),
        skip("01-历史底稿/旧合同.doc", "LegacyFormat"),
        skip("03-汇报/旧版路演.ppt", "LegacyFormat"),
        skip("05-扫描件/营业执照.png", "UnsupportedFormat"),
        skip("06-引用/外部链接.docx", "SymbolicLink"),
      ];
  const formatCounts: Partial<Record<T.SupportedFormat, number>> = {};
  for (const f of ok) formatCounts[f.format] = (formatCounts[f.format] ?? 0) + 1;
  return { folderRoot: root, displayRootName: root.split("/").pop()!, maxDepthReached: 2, limits: { maxFiles: 200, maxTotalBytes: 512 << 20, maxFileBytes: 128 << 20, maxDepth: 16 }, files: ok, formatCounts, totalSizeBytes: ok.reduce((n, f) => n + f.sizeBytes, 0), skippedFiles, skippedTruncated: false, ignoredSystemFileCount: back ? 0 : 3, exceedsBatchLimit: false };
};

// ---------- 交接包与核对单 ----------
const PACK_PASS = "合成交接口令";
let packSession: { id: string; path: string; conflict: string | null; password: string } | null = null;

let lastScan: { id: string; files: T.InspectedFileDto[]; text?: string } | null = null;
let lastQuick: string[] | null = null;
let quickText: string | undefined;
let quickSession: string | null = null;

function maskPayload(paths: string[]): T.QuickMaskInspectPayload {
  lastQuick = paths;
  const files = paths.map(fileFor);
  quickSession = `${paths.length ? "quick" : "text"}-${Date.now()}`;
  const candidates = [...QUICK_CANDIDATES, ...regionCands()];
  const low = [...QUICK_LOW, ...modelHints()];
  const plan = buildPlan(quickSession, candidates, low, paths.length ? [...F0, ...F1] : (quickText ?? SAMPLE).split(/\r?\n/), paths.length ? (paths[0].split("/").pop() ?? "") : "粘贴文字");
  const amounts: T.DetectedAmountDto[] = [
    { amountId: "a0", fileId: "f0", location: "第2段", original: "人民币1,250,000.00元", numericValue: "1250000.00", currencyOrUnit: "人民币/元", publicAnchor: false },
    { amountId: "a1", fileId: "f0", location: "第5段", original: "每股面值1.00元", numericValue: "1.00", publicAnchor: true, anchorReason: "每股面值属于公开基准数字" },
  ];
  const numbers = files.length ? withNumbers(files, amounts) : { amountCount: 2, tableAmountCount: 0, publicAnchorCount: 1, ratioCount: NUM ? 6 : 0, quantityCount: NUM ? 3 : 0, tableRatioCount: 0, tableQuantityCount: 0 };
  return {
    quickSessionId: quickSession,
    planVersion: plan.planVersion,
    plan,
    files,
    pdfRedirects: [],
    skippedDuplicates: [],
    candidates,
    lowConfidenceCandidates: low,
    amounts,
    recommendedAmountMode: "Mask",
    numericSummary: numbers,
    summary: { ...numbers, totalFiles: files.length, validFiles: files.length, blockedFiles: 0, pdfRedirectCount: 0, publicInstitutionCount: 2, regionCount: regionCands().length, lowConfidenceCount: QUICK_LOW.length + modelHints().length, publicAnchorCount: numbers.publicAnchorCount ?? 0 },
  };
}

function matchCandidates(): T.QuickBatchMatchCandidateDto[] {
  return s.quick
    .filter((b) => b.decryptableOnThisHost)
    .slice(0, 3)
    .map((batch, i) => ({ batch, basis: i ? "ContentSimilarity" : "ShortCodeAndContent", scoreBand: i ? "Medium" : "High", similarityPercent: [86, 58, 41][i], basisLabel: i ? "内容相似" : "文件名短码与内容吻合" }));
}

function quickPreview(batch: T.QuickBatchListItemDto, label: string, text: boolean): T.QuickPreviewRestoreResponse {
  const r = openRestore("qr", text, batch.displayTitle);
  return { quickRestoreSessionId: r.id, matchedBatch: batch, matchBasisLabel: label, restoredText: r.restoredText, report: r.report };
}
// ---------- 全文补漏（合成原文，分页与关键词检索） ----------
const F0 = [
  "甲方星屿零号示例公司（以下简称“星屿”）与虚拟人甲签订本合成协议，合同金额人民币1,250,000.00元，每股面值1.00元。",
  "乙方云杉零号合成科技有限公司注册地址位于合成市示例路 1 号。",
  "本次拟收购启明新能源科技全部股权，联系人幻星舟，电话19900000000。",
  "合成市金融监管局与合成市中级人民法院为本协议所涉监管与管辖机构。",
  "",
  REGION_LINE,
  ...Array.from({ length: 126 }, (_, i) => `第${i + 5}条 星屿应按约定履行第${i + 5}项义务，并由虚拟人甲出具合成确认函。`),
  ...(SIX_HINTS ? [SIX_HINTS_LINE] : []),
];
const F1 = ["利润表 C3：营业收入（万元）", "利润表 C4：云杉零号合成科技有限公司 关联交易", "利润表 D7：王总审批的预算调整"];
function docLines(fileId: string | undefined, inline?: string): string[] {
  if (inline !== undefined) return inline.split(/\r?\n/);
  return fileId === "f1" ? F1 : F0;
}
type ViewTerm = { original: string; tag: string | null; state: T.ScanHighlightState };
function viewTerms(session: string | undefined): ViewTerm[] {
  const p = session ? plans.get(session) : undefined;
  if (!p) return [];
  const out: ViewTerm[] = [];
  for (const e of p.entities)
    for (const t of e.terms) out.push({ original: t.original, tag: t.previewTag, state: t.selected ? "WillMask" : !t.confirmed && !t.chosen ? "NeedsReview" : t.isPublic ? "PublicKept" : "Excluded" });
  for (const c of p.hints) if (!findTerm(p, c.original)) out.push({ original: c.original, tag: c.previewTag || null, state: "NeedsReview" });
  return out.sort((a, b) => b.original.length - a.original.length);
}
function highlights(text: string, terms: ViewTerm[]): T.ScanTextHighlightDto[] {
  const taken: T.ScanTextHighlightDto[] = [];
  for (const t of terms) {
    for (let at = text.indexOf(t.original); at >= 0 && t.original; at = text.indexOf(t.original, at + t.original.length)) {
      const end = at + t.original.length;
      if (taken.some((h) => at < h.end && h.start < end)) continue;
      taken.push({ start: at, end, original: t.original, tag: t.tag, state: t.state });
    }
  }
  return taken.sort((a, b) => a.start - b.start);
}
function scanDocument(r: any, project: boolean): T.ScanDocumentResponse {
  const files: T.ScanDocumentFileTabDto[] = project
    ? lastScan!.files.map((f) => ({ fileId: f.fileId, fileName: lastScan!.text !== undefined ? "粘贴文字" : f.fileName, format: f.format ?? "txt", blockCount: docLines(f.fileId, lastScan!.text).length, excluded: !!f.blockingError }))
    : quickText !== undefined
      ? [{ fileId: "f0", fileName: "粘贴文字", format: "txt", blockCount: docLines("f0", quickText).length, excluded: false }]
      : (lastQuick ?? []).map((p, i) => ({ fileId: `f${i}`, fileName: p.split("/").pop()!, format: (p.split(".").pop() ?? "txt") as T.SupportedFormat, blockCount: docLines(`f${i}`).length, excluded: false }));
  const file = files.find((f) => (r.fileId ? f.fileId === r.fileId : !f.excluded));
  if (!file) throw err("ERR_INVALID_INPUT", "输入无效", "请重新选择文件。");
  const lines = docLines(file.fileId, project ? lastScan!.text : quickText);
  if (r.selection) {
    const sel = r.selection;
    const line = lines[sel.blockIndex];
    if (line === undefined || line.slice(sel.start, sel.end) !== sel.original || !sel.original.trim() || sel.original.length > 120) throw err("ERR_INVALID_INPUT", "输入无效", "选区与原文不一致。");
  }
  const q = String(r.query ?? "").trim();
  if (q.length > 120) throw err("ERR_INVALID_INPUT", "输入无效", "关键词过长。");
  const terms = viewTerms(r.scanSessionId ?? r.quickSessionId);
  const all = lines.map((text, i) => {
    const searchMatches: T.ScanRangeDto[] = [];
    if (q) for (let at = text.indexOf(q); at >= 0; at = text.indexOf(q, at + q.length)) searchMatches.push({ start: at, end: at + q.length });
    return { blockIndex: i, location: file.fileId === "f1" ? `利润表 第${i + 1}行` : `第${i + 1}段`, text, highlights: highlights(text, terms), searchMatches };
  });
  const pool = q ? all.filter((b) => b.searchMatches.length) : all;
  const limit = Math.min(Math.max(r.limit ?? 80, 1), 200);
  const offset = r.offset ?? 0;
  return { fileId: file.fileId, fileName: file.fileName, files, totalBlocks: lines.length, query: q || null, totalMatches: pool.reduce((n, b) => n + b.searchMatches.length, 0), matchedBlockCount: q ? pool.length : lines.length, offset, limit, hasMore: offset + limit < pool.length, blocks: pool.slice(offset, offset + limit) };
}

function projectCandidates(text?: string): T.DetectedCandidateDto[] {
  const list: T.DetectedCandidateDto[] = [
    ...modelHints(),
    ...QUICK_CANDIDATES.filter((c) => c.isPublicInstitution),
    ...regionCands(),
    { candidateId: "c0", source: "OrgOrPersonRule", suggestedKind: "Company", suggestedForm: "Full", original: "星屿零号示例公司", occurrenceCount: 4, needsReview: false, samples: [{ fileId: "f0", location: "第1段", snippet: "甲方星屿零号示例公司（以下简称“星屿”）与虚拟人甲" }] },
    { candidateId: "c1", source: "DefinitionOrGlossary", suggestedKind: "Company", suggestedForm: "Short", original: "星屿", occurrenceCount: 6, needsReview: true, samples: [{ fileId: "f0", location: "第1段", snippet: "（以下简称“星屿”）与虚拟人甲签订" }, { fileId: "f0", location: "第4段", snippet: "星屿应于十日内付款" }] },
    { candidateId: "c2", source: "OrgOrPersonRule", suggestedKind: "Person", suggestedForm: "Full", original: "虚拟人甲", occurrenceCount: 2, needsReview: false, samples: [{ fileId: "f0", location: "第1段", snippet: "与虚拟人甲签订本合成协议" }] },
    ...(params.has("merge") ? [{ candidateId: "c3", source: "OrgOrPersonRule" as const, suggestedKind: "Company" as const, suggestedForm: "Full" as const, original: "范围以星屿零号示例公司", occurrenceCount: 1, needsReview: false, samples: [{ fileId: "f0", location: "第3段", snippet: "范围以星屿零号示例公司为准" }] }] : []),
  ];
  return text === undefined ? list : list.filter((c) => text.includes(c.original));
}

// ---------- 词表批量导入 ----------
const BULK_CSV = "原文,类别,简称\n启明投资管理有限公司,公司,启明投资;启明\n星屿零号示例公司,公司,星屿示例\n虚拟人甲,人员\n合成市示例路 8 号,地址\n[公司A],公司\n未知类目词,杂项";
const KIND_OF: Record<string, T.EntityKind> = { 公司: "Company", 企业: "Company", company: "Company", 机构: "Organization", 组织: "Organization", 人员: "Person", 人名: "Person", 姓名: "Person", person: "Person", 标识: "Identifier", 编号: "Identifier", 证件: "Identifier", 地址: "Address", 住所: "Address", 敏感词: "Sensitive", 其他: "Sensitive" };
let bulk: { id: string; revision: number; rows: T.BulkImportPreviewRowDto[] } | null = null;
function previewBulk(text: string, defaultKind: T.EntityKind): T.BulkImportPreviewResponse {
  const lines = text.split(/\r?\n/).map((t, i) => ({ t: t.trim(), n: i + 1 })).filter((l) => l.t && !l.t.startsWith("#"));
  if (lines.length > 5000) throw err("ERR_BULK_IMPORT_LIMIT", "导入内容超出单次上限", "单次批量导入最多支持 5,000 行且文件不超过 4 MB，请拆分成多份后分批导入。", { maxRows: 5000 });
  const headerSkipped = /^(原文|全称|名称|词条)/.test(lines[0]?.t ?? "") && /(类别|类型|简称)/.test(lines[0]?.t ?? "");
  if (headerSkipped) lines.shift();
  const seen = new Map<string, number>();
  const active = s.entities.filter((e) => e.active);
  const rows = lines.map(({ t, n }): T.BulkImportPreviewRowDto => {
    const [full = "", k = "", al = ""] = t.split(/\t|,/).map((x) => x.trim());
    const aliases = al.split(/[;；、|]/).map((x) => x.trim()).filter(Boolean);
    const kind = k ? (KIND_OF[k.toLowerCase()] ?? null) : defaultKind;
    const row = { lineNumber: n, kind, full, aliases, existingTag: null as string | null, hasShortAliasNeedingConfirm: aliases.some((x) => Array.from(x).length <= 2) };
    const bad = (reason: string): T.BulkImportPreviewRowDto => ({ ...row, status: "ConflictOrInvalid", reason });
    if (!full) return bad("主词为空");
    if (/^\[.+\]$/.test(full)) return bad("与脱敏代号格式冲突，不能登记为原文");
    if (!kind) return bad("类别无法识别（支持：公司、机构、人员、标识、地址、敏感词）");
    if (s.rules.allow.includes(full)) return bad("属于系统内置角色词或已设为总是放行");
    const owner = active.find((e) => e.aliases[0].original !== full && aliases.some((x) => e.aliases.some((y) => y.original === x)));
    if (owner) return bad(`简称“${aliases.find((x) => owner.aliases.some((y) => y.original === x))}”已属于项目中的另一实体（${owner.aliases[0].tag}）`);
    if (seen.has(full)) return { ...row, status: "SkippedDuplicate", reason: `与第 ${seen.get(full)} 行重复，已跳过` };
    seen.set(full, n);
    const hit = active.find((e) => e.aliases[0].original === full);
    if (hit) {
      const extra = aliases.filter((x) => !hit.aliases.some((y) => y.original === x));
      return extra.length
        ? { ...row, aliases: extra, existingTag: hit.aliases[0].tag, status: "WillAppendAliases", reason: `将追加简称：${extra.join("、")}` }
        : { ...row, existingTag: hit.aliases[0].tag, status: "SkippedDuplicate", reason: "项目中已有该词条，已跳过" };
    }
    return { ...row, status: "WillAdd", reason: aliases.length ? `新词条，含简称：${aliases.join("、")}` : "新词条" };
  });
  const count = (st: T.BulkImportRowStatus) => rows.filter((x) => x.status === st).length;
  bulk = { id: `bulk-${Date.now()}`, revision: s.revision, rows };
  return {
    importSessionId: bulk.id,
    projectRevision: s.revision,
    headerSkipped,
    summary: {
      totalLines: lines.length,
      willAddCount: count("WillAdd"),
      willAppendAliasCount: count("WillAppendAliases"),
      skippedDuplicateCount: count("SkippedDuplicate"),
      conflictCount: count("ConflictOrInvalid"),
      shortAliasReviewCount: rows.filter((x) => (x.status === "WillAdd" || x.status === "WillAppendAliases") && x.hasShortAliasNeedingConfirm).length,
    },
    rows: rows.slice(0, 2000),
    truncated: rows.length > 2000,
  };
}

// ---------- 极速批次并入已有项目 ----------
const merged = new Set<string>();
let mergeSession: { id: string; batchId: string; revision: number; conflicts: T.QuickMergeConflictDto[]; added: T.QuickMergeEntityDiffDto[] } | null = null;
function previewMerge(batchId: string): T.QuickMergePreviewResponse {
  need();
  const batch = s.quick.find((b) => b.batchId === batchId);
  if (!batch) throw err("ERR_QUICK_BATCH_NOT_FOUND", "这条极速记录已销毁", "无法读取该临时记录。");
  if (!batch.decryptableOnThisHost) throw err("ERR_QUICK_BATCH_UNDECRYPTABLE_FOREIGN_HOST", "本机无法解密", "该临时记录由其他电脑生成。");
  if (merged.has(batchId)) throw err("ERR_CONFLICT", "这条极速记录已并入过该项目", "目标项目中已经保存了这批外发记录，无需重复并入。");
  const active = s.entities.filter((e) => e.active);
  const reused: T.QuickMergeEntityDiffDto[] = [];
  const added: T.QuickMergeEntityDiffDto[] = [];
  for (const c of QUICK_CANDIDATES.filter((x) => !x.isPublicInstitution && x.suggestedForm === "Full")) {
    const hit = active.find((e) => e.aliases[0].original === c.original);
    const serial = active.filter((e) => e.kind === c.suggestedKind).length + added.filter((x) => x.kind === c.suggestedKind).length + 1;
    (hit ? reused : added).push({ original: c.original, kind: c.suggestedKind, aliases: [], targetTag: hit?.aliases[0].tag ?? `[${LABEL[c.suggestedKind]}${letters(serial)}]`, quickTag: c.previewTag ?? null });
  }
  const conflicts: T.QuickMergeConflictDto[] = [];
  const owner = active.find((e) => e.aliases.some((x) => x.original === "星屿"));
  if (owner)
    conflicts.push({ conflictId: "mc-0", kind: "AliasTargetConflict", conflictTerm: "星屿", incomingFull: "星屿零号合成新设有限公司", incomingKind: "Company", incomingAliases: ["星屿"], targetEntityId: owner.id, targetFull: owner.aliases[0].original, targetTag: owner.aliases[0].tag ?? undefined, allowedActions: ["KeepTargetMapping", "RetireTargetAndUseIncoming", "SkipIncomingEntity"], recommendedAction: "KeepTargetMapping", reason: "简称已归属项目内另一实体" });
  if (s.rules.allow.includes("合成市示例路 1 号"))
    conflicts.push({ conflictId: "mc-1", kind: "AllowlistConflict", conflictTerm: "合成市示例路 1 号", incomingFull: "合成市示例路 1 号", incomingKind: "Address", incomingAliases: [], allowedActions: ["KeepTargetAllowlist", "RemoveFromProjectAllowlist"], recommendedAction: "KeepTargetAllowlist", reason: "在目标项目放行名单中" });
  mergeSession = { id: `merge-${Date.now()}`, batchId, revision: s.revision, conflicts, added };
  return {
    mergePreviewId: mergeSession.id,
    batch,
    targetProjectDirName: s.active!,
    targetProjectName: s.active!,
    targetProjectRevision: s.revision,
    defaultRecipientNote: `并自极速 #${batch.shortCode} · ${batch.displayTitle}`,
    summary: { reusedEntityCount: reused.length, addedEntityCount: added.length, addedAliasCount: 0, conflictCount: conflicts.length, shortAliasReviewCount: 0 },
    reusedItems: reused,
    addedItems: added,
    conflicts,
  };
}

// ---------- 单一脱敏计划 MaskPlan（与后端一致：本批命中词条、串行版本、勾选即导出口径） ----------
// 地址参数：review=1 首次导出时复查发现未登记疑似词并退回摘要；residue=1 首次导出命中已登记词残留（含金额）；
// block=1 把「星屿零号示例公司」设为全局黑名单（必须替换）。
type MTerm = T.PlanTermDto & { chosen?: boolean; isPublic?: boolean };
type MPlan = { session: string; version: number; entities: Array<Omit<T.PlanEntityDto, "terms"> & { terms: MTerm[]; retired?: boolean }>; allowed: Set<string>; reviewed: boolean; residueShown: boolean; lines: string[]; hints: T.DetectedCandidateDto[] };
const plans = new Map<string, MPlan>();
if (params.has("block")) s.globalRules.block.push("星屿零号示例公司");
const mandatory = (w: string) => s.globalRules.block.includes(w) || s.rules.block.includes(w);
function samplesOf(lines: string[], word: string, source: string, tag: string | null, fileName: string): T.PlanSampleDto[] {
  const out: T.PlanSampleDto[] = [];
  lines.forEach((t, i) => {
    for (let at = t.indexOf(word); at >= 0 && word; at = t.indexOf(word, at + word.length)) out.push({ fileId: "f0", fileName, location: `第${i + 1}段`, snippet: t.slice(Math.max(0, at - 12), at + word.length + 12), source, original: word, previewTag: tag });
  });
  return out;
}
function nextTag(p: MPlan, kind: T.EntityKind): string {
  const used = new Set(p.entities.flatMap((e) => e.terms.map((t) => t.previewTag)));
  for (let n = 1; ; n++) {
    const t = `[${LABEL[kind]}${letters(n)}]`;
    if (!used.has(t)) return t;
  }
}
function buildPlan(session: string, candidates: T.DetectedCandidateDto[], hints: T.DetectedCandidateDto[], lines: string[], fileName: string): T.MaskPlanDto {
  const p: MPlan = { session, version: 1, entities: [], allowed: new Set(), reviewed: false, residueShown: false, lines, hints };
  const mainCands = candidates.filter((c) => c.confidence !== "Low");
  for (const c of mainCands.filter((x) => x.suggestedForm === "Full" || !mainCands.some((y) => y.suggestedForm === "Full" && y.original.includes(x.original) && y !== x))) {
    const tag = c.previewTag || nextTag(p, c.suggestedKind);
    const unconfirmed = c.needsReview && c.suggestedForm === "Short";
    p.entities.push({
      entityId: hexId(),
      kind: c.suggestedKind,
      full: c.original,
      terms: [{ original: c.original, form: c.suggestedForm === "Short" ? "Short" : "Full", previewTag: tag, selected: mandatory(c.original) || (!unconfirmed && (c.defaultSelected ?? (!c.isPublicInstitution && !c.isRegion))), confirmed: !unconfirmed, mandatory: mandatory(c.original), isPublic: !!c.isPublicInstitution, samples: Array.from({ length: Math.max(1, c.occurrenceCount) }, (_, i) => ({ fileId: c.samples[0]?.fileId ?? "f0", fileName, location: c.samples[i]?.location ?? `第${i + 1}处`, snippet: c.samples[i]?.snippet ?? `……${c.original}……`, source: c.source === "ModelFusion" ? "model" : "rule", original: c.original, previewTag: tag })) }],
    });
  }
  // 定义句简称挂到全称实体下，代号随全称。
  for (const c of mainCands.filter((x) => x.suggestedForm === "Short")) {
    const owner = p.entities.find((e) => e.full !== c.original && e.full.includes(c.original));
    if (!owner) continue;
    p.entities = p.entities.filter((e) => e.full !== c.original);
    const tag = `${owner.terms[0].previewTag!.slice(0, -1)}简称]`;
    owner.terms.push({ original: c.original, form: "Short", previewTag: tag, selected: false, confirmed: !c.needsReview, mandatory: mandatory(c.original), samples: Array.from({ length: c.occurrenceCount }, (_, i) => ({ fileId: "f0", fileName, location: `第${i + 1}处`, snippet: `……${c.original}……`, source: "rule", original: c.original, previewTag: tag })) });
  }
  plans.set(session, p);
  return planDto(p);
}
const planDto = (p: MPlan): T.MaskPlanDto => ({
  planVersion: p.version,
  // 每个写法只回前 3 个样例，命中总数放在 occurrenceCount；停用的误抓词卡不再出现在摘要。
  entities: p.entities.filter((e) => !e.retired).map((e) => ({ entityId: e.entityId, kind: e.kind, full: e.full, terms: e.terms.filter((t) => t.samples.length).map(({ chosen: _c, isPublic: _p, ...t }) => ({ ...t, occurrenceCount: t.samples.length, samples: t.samples.slice(0, 3) })) })).filter((e) => e.terms.length),
});
const findTerm = (p: MPlan, w: string) => {
  for (const e of p.entities) if (!e.retired) for (const t of e.terms) if (t.original === w) return { e, t };
  return null;
};
function planUpdate(r: any): T.MaskPlanDto {
  const p = plans.get(r.scanSessionId);
  if (!p) throw err("ERR_SESSION_EXPIRED", "本次预览会话已失效", "请返回重新选择文件或粘贴文字后再试。");
  if (r.planVersion !== p.version) throw err("ERR_PLAN_STALE", "摘要已更新", "请刷新摘要后重试。", { planVersion: p.version });
  const fileName = p.entities[0]?.terms[0]?.samples[0]?.fileName ?? "合成文件";
  const visible = (w: string) => p.lines.some((l) => l.includes(w));
  switch (r.action) {
    case "toggle": {
      const hit = findTerm(p, r.original);
      if (!hit) {
        const h = p.hints.find((c) => c.original === r.original);
        if (!h || !r.selected) throw err("ERR_INVALID_INPUT", "输入信息或规则格式有误", "请检查填写的名称、词条或参数是否为空，或包含异常字符后重试。");
        const tag = nextTag(p, h.suggestedKind);
        p.entities.push({ entityId: hexId(), kind: h.suggestedKind, full: h.original, terms: [{ original: h.original, form: "Full", previewTag: tag, selected: true, confirmed: true, mandatory: false, chosen: true, samples: samplesOf(p.lines, h.original, "model", tag, fileName).concat(visible(h.original) ? [] : [{ fileId: "f0", fileName, location: "第1处", snippet: h.original, source: "model", original: h.original, previewTag: tag }]) }] });
        break;
      }
      if (hit.t.mandatory && !r.selected) throw err("ERR_BLOCKLIST_REQUIRED", "全局黑名单词必须替换", "移除排除项，或在全局词表中调整", { reason: "Mandatory", action: "移除排除项，或在全局词表中调整" });
      hit.t.selected = r.selected;
      hit.t.chosen = true;
      if (r.selected) hit.t.confirmed = true;
      break;
    }
    case "toggle_regions":
      for (const e of p.entities.filter((x) => x.kind === "Region")) for (const t of e.terms) if (!t.mandatory) Object.assign(t, { selected: r.selected, chosen: true });
      break;
    case "add_term": {
      if (s.globalRules.allow.includes(r.original)) throw err("ERR_CONFLICT", "黑白名单重复或相互矛盾", "核对全局词表", { reason: "Rules", action: "核对全局词表" });
      const hit = findTerm(p, r.original);
      if (hit) Object.assign(hit.t, { selected: true, confirmed: true, chosen: true });
      else {
        if (!visible(r.original)) throw err("ERR_INVALID_INPUT", "输入信息或规则格式有误", "请检查填写的名称、词条或参数是否为空，或包含异常字符后重试。");
        const tag = nextTag(p, r.kind);
        p.entities.push({ entityId: hexId(), kind: r.kind, full: r.original, terms: [{ original: r.original, form: "Full", previewTag: tag, selected: true, confirmed: true, mandatory: mandatory(r.original), chosen: true, samples: samplesOf(p.lines, r.original, "manual", tag, fileName) }] });
      }
      break;
    }
    case "rename_full": {
      const e = p.entities.find((x) => x.entityId === r.entityId);
      if (!e) throw err("ERR_INVALID_INPUT", "输入信息或规则格式有误", "请检查填写的名称、词条或参数是否为空，或包含异常字符后重试。");
      const full = e.terms.find((t) => t.form === "Full") ?? e.terms[0];
      if (r.kind && r.kind !== e.kind) {
        e.kind = r.kind;
        const tag = nextTag(p, r.kind);
        for (const t of e.terms) t.previewTag = t === full ? tag : `${tag.slice(0, -1)}${FORM[t.form] ?? ""}]`;
      }
      // 改成本批已有的另一张全称卡 → 停用误抓卡、迁移简称、目标本批选中替换，响应附 mergedInto。
      const norm = (w: string) => w.normalize("NFKC").replace(/\s+/g, "");
      const target = !r.original ? undefined : p.entities.find((x) => x !== e && !x.retired && x.terms.some((t) => t.form === "Full" && norm(t.original) === norm(r.original)));
      if (target) {
        if (e.terms.some((t) => t.mandatory)) throw err("ERR_BLOCKLIST_REQUIRED", "全局黑名单词必须替换", "移除排除项，或在全局词表中调整", { reason: "Mandatory", action: "移除排除项，或在全局词表中调整" });
        const dstFull = target.terms.find((t) => t.form === "Full")!;
        Object.assign(dstFull, { selected: true, confirmed: true, chosen: true });
        const base = dstFull.previewTag!.slice(0, -1);
        for (const t of e.terms.filter((x) => x !== full && !target.terms.some((y) => y.original === x.original))) {
          t.previewTag = `${base}${FORM[t.form] ?? ""}]`;
          for (const x of t.samples) x.previewTag = t.previewTag;
          target.terms.push(t);
        }
        e.retired = true;
        p.version += 1;
        p.allowed.clear();
        return { ...planDto(p), mergedInto: { entityId: target.entityId, original: dstFull.original } };
      }
      if (r.original && r.original !== full.original) {
        if (!visible(r.original)) throw err("ERR_INVALID_INPUT", "输入信息或规则格式有误", "请检查填写的名称、词条或参数是否为空，或包含异常字符后重试。");
        full.original = r.original;
        e.full = r.original;
        full.samples = samplesOf(p.lines, r.original, "manual", full.previewTag, fileName);
        Object.assign(full, { selected: true, confirmed: true, chosen: true });
      }
      for (const t of e.terms) for (const x of t.samples) x.previewTag = t.previewTag;
      break;
    }
    case "merge_entities": {
      const src = p.entities.find((x) => x.entityId === r.sourceEntityId);
      const dst = p.entities.find((x) => x.entityId === r.targetEntityId);
      if (!src || !dst || src === dst) throw err("ERR_INVALID_INPUT", "输入信息或规则格式有误", "请检查填写的名称、词条或参数是否为空，或包含异常字符后重试。");
      const base = dst.terms[0].previewTag!.slice(0, -1);
      for (const t of src.terms) {
        t.form = t.form === "Full" ? r.targetForm : t.form;
        t.previewTag = `${base}${FORM[t.form] ?? ""}]`;
        for (const x of t.samples) x.previewTag = t.previewTag;
        dst.terms.push(t);
      }
      p.entities = p.entities.filter((x) => x !== src);
      break;
    }
    default:
      throw err("ERR_INVALID_INPUT", "输入信息或规则格式有误", "请检查填写的名称、词条或参数是否为空，或包含异常字符后重试。");
  }
  p.version += 1;
  p.allowed.clear();
  return planDto(p);
}
/** 与后端一致的导出前检查：版本、未确认短简称、复查新词、已登记词残留（放行在同一计划内累积）。 */
function planGate(r: any, sessionKey: string, files: T.InspectedFileDto[]) {
  const p = plans.get(r[sessionKey]);
  if (!p) throw err("ERR_SESSION_EXPIRED", "本次预览会话已失效", "请返回重新选择文件或粘贴文字后再试。");
  if (r.planVersion !== p.version) throw err("ERR_PLAN_STALE", "摘要已更新", "请刷新摘要后重试。", { planVersion: p.version });
  const policies: T.FileMaskPolicyDto[] = r.filePolicies ?? [];
  const live = files.filter((f) => !f.blockingError && !policies.some((x) => x.fileId === f.fileId && (x.olePolicy === "ExcludeFile" || x.embeddedWorkbookPolicy === "ExcludeFile")));
  if (files.length && !live.length) throw err("ERR_INVALID_INPUT", "当前没有可导出文件", "全部文件已排除或无法处理，请重新选择文件。");
  for (const f of live) {
    const x = policies.find((y) => y.fileId === f.fileId);
    if (x?.olePolicy === "StripEmbeddedOle" && x.embeddedWorkbookPolicy === "MaskEmbeddedWorkbooks") throw err("ERR_INVALID_INPUT", "输入信息或规则格式有误", "剥离附件时不能同时保留内嵌表格。");
    if (f.risks.some((k) => k.category === "EmbeddedOle") && !x?.olePolicy) throw err("ERR_EMBEDDED_OLE_BLOCKED", "内嵌附件", "移除内嵌附件或排除此文件", { reason: "Embedded", part: "word/embeddings/oleObject1.bin", action: "移除内嵌附件或排除此文件" });
  }
  (window as any).__lastExportRequest = r;
  // overlap=1：复现「开比率即报替换区间不一致」，验证前端不再给出误导的「去处理」。
  if (params.has("overlap") && r.ratioMode === "Mask") throw err("ERR_CONFLICT", "替换区间不一致", "核对原件并另存，或排除此文件", { reason: "Overlap", conflict: null, action: "核对原件并另存，或排除此文件" });
  const pending = p.entities.filter((e) => !e.retired).flatMap((e) => e.terms).filter((t) => !t.confirmed && !t.chosen && t.samples.length);
  if (pending.length) throw err("ERR_SHORT_ALIAS_UNCONFIRMED", "有两字以内短简称未确认，已禁止导出", "短简称容易误伤正文普通词，请先返回核对并逐条选择「确认替换」或「不替换」。");
  for (const k of r.confirmedPublicResidueAllow ?? []) p.allowed.add(k);
  // 复查：未登记疑似词退回摘要，默认勾选替换。
  if (params.has("review") && !p.reviewed) {
    p.reviewed = true;
    const word = "启明新能源科技";
    const tag = nextTag(p, "Company");
    const fileName = files[0]?.fileName ?? "粘贴文字";
    const found = samplesOf(p.lines, word, "review", tag, fileName);
    p.entities.unshift({ entityId: hexId(), kind: "Company", full: word, terms: [{ original: word, form: "Full", previewTag: tag, selected: true, confirmed: true, mandatory: false, chosen: true, samples: found.length ? found : [{ fileId: "f0", fileName, location: "批注", snippet: `请与${word}核对`, source: "review", original: word, previewTag: tag }] }] });
    p.version += 1;
    p.allowed.clear();
    throw err("ERR_REVIEW_CANDIDATES", "复查发现新候选", "请回到摘要核对新候选，再导出。", { planVersion: p.version, plan: planDto(p) });
  }
  // 已登记词残留：勾选替换的地区名仍含在保留原文的公共机构里。
  const terms = p.entities.flatMap((e) => e.terms.map((t) => ({ e, t })));
  const kept = terms.filter(({ t }) => t.isPublic && !t.selected);
  const hits: T.ResidueHit[] = [];
  for (const { e, t } of terms.filter(({ e, t }) => e.kind === "Region" && t.selected && !p.allowed.has(t.previewTag!))) {
    for (const k of kept.filter(({ t: x }) => x.original.includes(t.original))) hits.push({ fileId: "f0", fileName: files[0]?.fileName ?? "粘贴文字", partLabel: "正文", location: "word/document.xml", matchedTag: t.previewTag!, entityId: e.entityId, original: t.original, snippet: k.t.original, hitCount: k.t.samples.length, fromBlocklist: false, isAmount: false, allowKey: t.previewTag });
  }
  // 地区残留优先单独拦下；处理后才轮到其余已登记残留，用来复现「放行一个又冒一个」的乒乓。
  if (params.has("residue") && !p.residueShown && !hits.length) {
    p.residueShown = true;
    const first = terms.find(({ e, t }) => e.kind === "Company" && t.selected)!;
    hits.push(
      { fileId: "f0", fileName: files[0]?.fileName ?? "粘贴文字", partLabel: "页眉", location: "word/header1.xml", matchedTag: first.t.previewTag!, entityId: first.e.entityId, original: first.t.original, snippet: `${first.t.original}（盖章页）`, hitCount: 1, fromBlocklist: false, isAmount: false, allowKey: first.t.previewTag },
      { fileId: "f0", fileName: files[0]?.fileName ?? "粘贴文字", partLabel: "图表缓存", location: "word/charts/chart1.xml", matchedTag: "[金额1]", entityId: null, original: "1,250,000.00", snippet: "合同金额 1,250,000.00 元", hitCount: 2, fromBlocklist: false, isAmount: true, allowKey: null },
    );
  }
  if (hits.length) {
    const groups: Record<string, number[]> = {};
    hits.forEach((h, i) => (groups[h.matchedTag] ??= []).push(i));
    throw err("ERR_RESIDUE_DETECTED", "导出已中止：仍发现未替换的敏感原文", "在即将导出的文件内部仍搜到了本项目的敏感词，为防泄密已禁止写出文件。", { planVersion: p.version, groups, hits });
  }
  return p;
}
/** 按计划脱敏文字（预览模拟）。 */
function maskWith(p: MPlan, text: string, mode: T.AmountMode): string {
  let out = text;
  const pairs = p.entities.flatMap((e) => e.terms.filter((t) => t.selected && t.previewTag).map((t) => [t.original, t.previewTag!] as const)).sort((a, b) => b[0].length - a[0].length);
  for (const [o, t] of pairs) out = out.split(o).join(t);
  if (mode !== "Pass") out = out.replace("1,250,000.00", mode === "Mask" ? "[金额1]" : "1,587,500.00").replace("1.00元", "[金额2]元");
  return out;
}
/** 项目导出成功后才把本批计划写进项目词表。 */
function commitPlan(p: MPlan) {
  for (const e of p.entities) {
    if (!e.terms.some((t) => t.selected) || s.entities.some((x) => x.active && x.aliases[0].original === e.full)) continue;
    const full = e.terms.find((t) => t.form === "Full");
    addEntity(e.kind, e.full, e.terms.filter((t) => t !== full && t.form !== "Full" && t.form !== "Role").map((t) => ({ form: t.form as Exclude<T.AliasForm, "Full">, original: t.original })));
  }
}

const send = (ch: unknown, p: unknown) => (ch as { onmessage?: (x: unknown) => void } | undefined)?.onmessage?.(p);
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

async function handle(cmd: string, a: Record<string, any>): Promise<unknown> {
  const r = a.request;
  switch (cmd) {
    case "app_get_bootstrap":
      return {
        appVersion: "1.0.0",
        selfCheckPassed: true,
        storageMode: "Standard",
        dataDirDisplay: "/Users/demo/Library/Application Support/org.veildraft.desktop",
        portableError: null,
        rememberSupported: true,
        activeProject: s.active ? { dirName: s.active, name: s.active } : null,
        offlineOnly: true,
        brandName: "素稿 · VeilDraft",
        appIdentifier: "org.veildraft.desktop",
        nerEngine: ner,
        quickSettings: s.settings,
        windowBounds: null,
        globalRulesEncrypted: true,
      } satisfies T.BootstrapDto;
    case "app_get_ner_status":
      return ner;
    case "app_get_settings":
      return { settings: s.settings, memoryBatchCount: s.quick.filter((b) => b.memoryOnly).length, diskBatchCount: s.quick.filter((b) => !b.memoryOnly).length };
    case "app_update_settings": {
      const { windowBounds: _w, ...rest } = r;
      const before = s.settings.recognitionMode;
      s.settings = { ...s.settings, ...rest };
      // 新字段优先；仅传旧开关时，关 = 仅用规则，开 = 保留已有模型档或本机推荐。
      if (!rest.recognitionMode && rest.personHints !== undefined) s.settings.recognitionMode = !rest.personHints ? "ruleOnly" : before && before !== "ruleOnly" ? before : RECOMMENDED;
      s.settings.personHints = s.settings.recognitionMode !== "ruleOnly";
      if (s.settings.recognitionMode !== before) loadMode(s.settings.recognitionMode!, 600);
      return { settings: s.settings, expiredPurgedCount: 0 };
    }
    case "app_watch_close_blocked":
      closeChannel = a.onBlocked;
      (window as any).__mockCloseBlocked = () => send(closeChannel, err("ERR_QUICK_MEMORY_MODE_KEY_REQUIRED", "当前为内存模式，请导出还原钥匙或转为项目", "关闭后未保存的记录将丢失。", { memoryOnly: true }));
      return null;
    case "rules_quick_upsert": {
      s.globalRules.allow = s.globalRules.allow.filter((t) => t !== r.term);
      s.globalRules.block = s.globalRules.block.filter((t) => t !== r.term);
      if (r.action === "Allow") s.globalRules.allow.push(r.term);
      if (r.action === "Block") s.globalRules.block.push(r.term);
      return { rules: s.globalRules, encryptedAtRest: !s.settings.memoryOnlyMode, persisted: !s.settings.memoryOnlyMode };
    }
    case "quick_list_batches":
      return { batches: s.quick, purgedExpiredCount: 0, diskBatchCount: s.quick.filter((b) => !b.memoryOnly).length, memoryBatchCount: s.quick.filter((b) => b.memoryOnly).length } satisfies T.QuickListBatchesResponse;
    case "quick_inspect_input": {
      const src = r.source as T.QuickInputSource;
      send(a.onProgress, { taskId: r.taskId, phase: "Reading", current: 0, total: 1, label: "", cancellable: true });
      await wait(350);
      send(a.onProgress, { taskId: r.taskId, phase: "DetectingEntities", current: 0, total: 1, label: "", cancellable: true });
      await wait(350);
      const base = { nerEngine: ner };
      quickText = src.kind === "Text" ? src.text : undefined;
      folderRoot = src.kind === "Files" ? src.folderRoot : undefined;
      if (src.kind === "Text") {
        if (/\[(公司|人员|金额)/.test(src.text)) return { ...base, detectedFlow: "Restore", restore: { resolution: "UniqueHighConfidence", candidates: [], restorePreview: quickPreview(s.quick[1] ?? qb("M4TP", "粘贴文字"), "最近粘贴批次", true) } };
        return { ...base, detectedFlow: "Mask", mask: maskPayload([]) };
      }
      const pdf = src.paths.filter((p) => p.toLowerCase().endsWith(".pdf"));
      const rest = src.paths.filter((p) => !pdf.includes(p));
      const redirects = pdf.map((p, i) => ({ fileId: `pdf${i}`, fileName: p.split("/").pop()!, path: p, error: err("ERR_QUICK_PDF_REQUIRES_PROJECT", "极速模式暂不支持 PDF 文件", "请切到项目模式进行文字提取脱敏或单向涂黑。") }));
      if (!rest.length) return { ...base, detectedFlow: "UnsupportedOnly", mask: { ...maskPayload([]), pdfRedirects: redirects } };
      const back = rest.filter(isBack);
      const fresh = rest.filter((p) => !isBack(p));
      if (r.forceFlow !== "Restore" && r.forceFlow !== "Mask" && back.length && fresh.length) return { ...base, detectedFlow: "Mixed", mixed: { maskPaths: fresh, restorePaths: back } };
      if (r.forceFlow === "Restore" || (back.length && r.forceFlow !== "Mask")) {
        lastQuick = back;
        send(a.onProgress, { taskId: r.taskId, phase: "MatchingBatch", current: 0, total: 1, label: "", cancellable: true });
        await wait(300);
        if (back.some((p) => p.includes("无记录"))) return { ...base, detectedFlow: "Restore", restore: { resolution: "NoMatch", candidates: [] } };
        if (back.some((p) => p.includes("多批"))) return { ...base, detectedFlow: "Restore", restore: { resolution: "AmbiguousNeedPick", candidates: matchCandidates() } };
        return { ...base, detectedFlow: "Restore", restore: { resolution: "UniqueHighConfidence", candidates: matchCandidates().slice(0, 1), restorePreview: quickPreview(s.quick[0] ?? qb("K7Q2", "合成股权转让协议.docx"), "文件名短码与内容吻合", false) } };
      }
      // 只生成一次：重复调用会换掉会话号，偶发导致全文补漏读到「会话已失效」。
      const mask = maskPayload(fresh);
      return { ...base, detectedFlow: "Mask", mask: { ...mask, pdfRedirects: redirects, summary: { ...mask.summary, pdfRedirectCount: redirects.length } } };
    }
    case "doc_get_context_samples":
    case "quick_get_context_samples": {
      const project = !!r.scanSessionId;
      if (project) {
        need();
        if (r.scanSessionId !== lastScan?.id) throw err("ERR_INVALID_INPUT", "扫描已失效", "请重新扫描。");
      }
      const o: string = r.original;
      if (!o.trim()) throw err("ERR_INVALID_INPUT", "原文为空", "请输入原文。");
      const candidates = [...QUICK_CANDIDATES, ...QUICK_LOW, ...modelHints(), ...regionCands()];
      const inline = project ? lastScan?.text : quickText;
      const base = inline !== undefined ? inline.split(/\r?\n/) : [
        "甲方星屿零号示例公司（以下简称“星屿”）与虚拟人甲签订本合成协议。",
        "第四条 星屿应于十日内向乙方付款。",
        "附件：虚拟人甲出具的合成承诺函。",
        REGION_LINE,
        ...candidates.filter((c) => !["星屿","虚拟人甲","零号","云杉"].includes(c.original) && !c.isRegion)
          .flatMap((c) => Array<string>(c.occurrenceCount - Number(c.candidateId === "q0")).fill(`经核对，${c.original}已签收。`)),
      ];
      // many=1：大文档，同一词命中上百处，用于分页续取。
      const lines = MANY ? Array.from({ length: 40 }, () => base).flat() : base;
      const offset = Number(r.offset ?? 0);
      const cp = plans.get(project ? r.scanSessionId : r.quickSessionId);
      const tag = (cp ? (findTerm(cp, o)?.t.selected ? findTerm(cp, o)!.t.previewTag : null) : candidates.find((c) => c.original === o)?.previewTag) || null;
      const replacement = tag ?? "自动分配代号";
      const samples: T.QuickContextSampleDto[] = [];
      let totalOccurrences = 0;
      lines.forEach((t, i) => {
        for (let at = t.indexOf(o); at >= 0; at = t.indexOf(o, at + o.length)) {
          totalOccurrences++;
          if (totalOccurrences <= offset || samples.length >= Math.min(r.limit ?? 50, 200)) continue;
          samples.push({ fileId: "f0", fileName: "合成股权转让协议.docx", location: `第 ${i + 1} 段`, beforeSnippet: t,
            afterSnippet: t.slice(0, at) + replacement + t.slice(at + o.length), highlightStart: at, highlightEnd: at + o.length,
            afterHighlightStart: at, afterHighlightEnd: at + replacement.length });
        }
      });
      return { original: o, previewTag: tag, totalOccurrences, samples } satisfies T.QuickContextSamplesResponse;
    }
    case "quick_export_masked": {
      if (r.amountMode === "Scale" && !r.scaleRiskConfirmed) throw err("ERR_INVALID_INPUT", "请先确认等比例缩放的保密边界", "选择等比例缩放前需要在确认弹窗中勾选已了解风险。");
      send(a.onProgress, { taskId: r.taskId, phase: "ScanningResidue", current: 0, total: 1, label: "", cancellable: true });
      await wait(400);
      const qp = planGate(r, "quickSessionId", quickText !== undefined ? [] : (lastQuick ?? []).map(fileFor));
      const code = ["P2QX", "T9MV", "W6KD"][s.exportCount++ % 3];
      const text = String(r.quickSessionId).startsWith("text");
      let outputRootDir: string | undefined;
      const excludedIds = new Set((r.filePolicies as T.FileMaskPolicyDto[]).filter((p) => p.olePolicy === "ExcludeFile" || p.pptEmbeddedWorkbookPolicy === "ExcludeFile").map((p) => p.fileId));
      const files = text ? [] : (lastQuick ?? []).flatMap((p, i) => {
        if (excludedIds.has(`f${i}`)) return [];
        const name = p.split("/").pop()!;
        const out = outName(name, `脱敏_${code}`);
        const at = placed(p, out, r.preserveDirectoryStructure, r.outputDir, "/Users/demo/Desktop");
        outputRootDir = at.root;
        const format = name.split(".").pop() as T.SupportedFormat;
        return [{ fileId: `f${i}`, sourceFileName: name, outputPath: at.outputPath, outputFileName: out, relativePath: at.relativePath, format, replacementCount: 14 - (i % 4) * 3, amountProcessedCount: 3, publicAnchorMaskedCount: 1, residueScanPassed: true as const, excelRecalcNotice: name.endsWith(".xlsx"), encodingPreserved: ["csv", "txt", "md"].includes(format) || undefined }];
      });
      const batch = qb(code, text ? "粘贴文字（约 120 字）" : (lastQuick?.[0] ?? "合成协议.docx").split("/").pop()!, { createdAt: now(), fileCount: Math.max(files.length, 1), inputKind: text ? "Text" : "Files", exportedPaths: files.map((f) => f.outputPath), memoryOnly: s.settings.memoryOnlyMode, expiresAt: s.settings.memoryOnlyMode ? null : now() + 7 * DAY, retentionAtCreation: s.settings.memoryOnlyMode ? "OnExit" : s.settings.retention });
      s.quick.unshift(batch);
      return { batch, outputRootDir, exportedFiles: files, maskedText: text ? maskWith(qp, quickText ?? SAMPLE, r.amountMode) : undefined, usedFallbackOutputDir: false, memoryOnly: s.settings.memoryOnlyMode, retention: batch.retentionAtCreation } satisfies T.QuickExportMaskedResponse;
    }
    case "quick_match_batches":
      return { resolution: "AmbiguousNeedPick", candidates: matchCandidates() } satisfies T.QuickMatchBatchesResponse;
    case "quick_preview_restore": {
      await wait(300);
      if (r.source.kind === "Files") {
        lastQuick = r.source.paths;
        folderRoot = r.source.folderRoot;
      }
      const b = s.quick.find((x) => x.batchId === r.batchId) ?? s.quick[0];
      return quickPreview(b, "手动选择的批次", r.source.kind === "Text");
    }
    case "quick_save_restored": {
      await wait(300);
      const job = takeRestore(r.quickRestoreSessionId);
      const done = confirmRestore(job.report, r.confirmedSuspectIds, job.text);
      restores.delete(r.quickRestoreSessionId);
      if (job.text !== undefined) return { outputPath: "", outputFileName: "", matchedBatchShortCode: "M4TP", restoredText: done.restoredText, report: done.report } satisfies T.QuickSaveRestoredResponse;
      if (folderRoot && lastQuick && lastQuick.length > 1) return { ...folderSaved(lastQuick, r), matchedBatchShortCode: "K7Q2", report: done.report } satisfies T.QuickSaveRestoredResponse;
      return { outputPath: "/Users/demo/Desktop/合成股权转让协议_脱敏_K7Q2_还原.docx", outputFileName: "合成股权转让协议_脱敏_K7Q2_还原.docx", matchedBatchShortCode: "K7Q2", report: done.report } satisfies T.QuickSaveRestoredResponse;
    }
    case "quick_delete_batch":
      s.quick = s.quick.filter((b) => b.batchId !== a.batchId);
      return { deleted: true, batchId: a.batchId };
    case "quick_clear_all_batches": {
      const scope = r?.scope ?? "All";
      const before = s.quick.length;
      s.quick = s.quick.filter((b) => (scope === "All" ? false : scope === "MemoryOnly" ? !b.memoryOnly : b.memoryOnly));
      return { deletedCount: before - s.quick.length, failedCount: 0 };
    }
    case "quick_export_key_file": {
      const b = s.quick.find((x) => x.batchId === r.batchId)!;
      b.exportedKeyFile = true;
      return { batchId: b.batchId, outputPath: `${r.outputDir}/素稿还原钥匙_${b.shortCode}.vdkey`, fileName: `素稿还原钥匙_${b.shortCode}.vdkey` };
    }
    case "quick_import_key_file": {
      if (r.password !== "合成钥匙口令") throw err("ERR_CRYPTO_UNLOCK_FAILED", "口令不正确或加密文件损坏", "请检查大小写与输入法后重新输入。");
      const b = qb("J5ZE", "合成股权转让协议.docx", { memoryOnly: true, expiresAt: null, retentionAtCreation: "OnExit", createdAt: now() });
      s.quick.unshift(b);
      return { batch: b };
    }
    case "quick_convert_to_project": {
      await wait(500);
      const code = previewCode("SYNTHETICPREVIEWCODE0123456789ABCDEFGHJKLMNPQRSTUVWXYZ0123");
      s.projects.push({ dirName: r.dirName, name: r.name, password: r.password, code, updatedAt: now(), remembered: false });
      s.active = r.dirName;
      s.entities = [];
      addEntity("Company", "星屿零号示例公司", [{ form: "Short", original: "星屿" }]);
      if (r.deleteQuickBatchAfterConvert !== false) s.quick = s.quick.filter((b) => b.batchId !== r.batchId);
      return { snapshot: snap(), recoveryCode: code, rememberSaved: false, convertedFromBatchId: r.batchId, quickBatchDeleted: r.deleteQuickBatchAfterConvert !== false };
    }
    case "app_read_notices":
      return { licenseText: "Apache License 2.0（合成预览）", thirdPartyNoticesText: "PDFium 等第三方声明（合成预览）" };
    case "app_open_in_file_manager":
      return { opened: true };
    case "app_pick_files":
      if (a.purpose === "GlossaryImport") return ["/Users/demo/Desktop/合成词表.csv"];
      if (a.purpose === "ProjectPackImport") return [(window as any).__mockPackPath ?? "/Users/demo/Desktop/合成尽调项目_交接.veildraft-pack"];
      return a.purpose === "Mask" ? ["/Users/demo/Desktop/合成协议.docx", "/Users/demo/Desktop/合成财报.xlsx", "/Users/demo/Desktop/旧表.xls"] : ["/Users/demo/Desktop/合成协议_脱敏_AI改稿.docx"];
    case "app_pick_folder":
      // 可用 window.__mockFolder 指定下一次选择框返回的文件夹（文件夹批量与输出位置共用系统选择框）。
      return (window as any).__mockFolder ?? "/Users/demo/Desktop/2026尽调底稿";
    case "app_watch_file_drops":
      (window as any).__mockDrop = (paths: string[]) => send(a.onDrop, { kind: "Drop", paths });
      return null;
    case "vault_list_projects":
      return { projects: s.projects.map((p) => ({ dirName: p.dirName, updatedAt: p.updatedAt, hasMasterKey: true, hasProjectFile: true, hasRememberedPassword: p.remembered, isActive: p.dirName === s.active })) };
    case "vault_create": {
      if (s.projects.some((p) => p.dirName === r.dirName)) throw err("ERR_CONFLICT", "项目文件夹名称已被占用", "数据目录里已有同名文件夹，请换一个项目文件夹名称后再创建。");
      await wait(600);
      const code = previewCode("SYNTHETICPREVIEWCODE0123456789ABCDEFGHJKLMNPQRSTUVWXYZ0123");
      s.projects.push({ dirName: r.dirName, name: r.name, password: r.password, code, updatedAt: now(), remembered: r.rememberMode === "PersonalDevice" });
      s.active = r.dirName;
      s.entities = [];
      if (r.applyGlobalRules) s.rules = { ...s.globalRules };
      return { snapshot: snap(), recoveryCode: code, rememberSaved: r.rememberMode === "PersonalDevice" };
    }
    case "vault_unlock": {
      await wait(500);
      const p = s.projects.find((x) => x.dirName === r.dirName)!;
      const ok = r.method === "Password" ? r.password === p.password : r.method === "RecoveryCode" ? r.recoveryCode.trim() === p.code : p.remembered;
      if (!ok) throw err("ERR_CRYPTO_UNLOCK_FAILED", "口令不正确或加密文件损坏", "口令不正确，或该项目加密文件已损坏。请核对大小写与输入法后重试；若忘记主口令，可切换到「纸面恢复码解锁」。");
      if (r.rememberOnPersonalDevice) p.remembered = true;
      s.active = p.dirName;
      return { snapshot: snap(), unlockedBy: r.method };
    }
    case "vault_lock":
      s.active = null;
      lastScan = null;
      bulk = null;
      mergeSession = null;
      for (const id of [...restores.keys()]) if (!id.startsWith("qr-")) restores.delete(id);
      return { locked: true };
    case "vault_get_snapshot":
      need();
      return snap();
    case "vault_forget_remembered":
      s.projects.find((x) => x.dirName === a.dirName)!.remembered = false;
      return { forgotten: true };
    case "vault_list_history":
      return { dirName: a.dirName, currentRevision: s.revision, maxKeep: 10, backups: [{ fileName: "history-00000000000000000002.age", revision: 2, sizeBytes: 3120, modifiedAt: now() - 600 }, { fileName: "history-00000000000000000001.age", revision: 1, sizeBytes: 2048, modifiedAt: now() - 3600 }] };
    case "vault_acknowledge_scale_warning":
      s.scaleAck = true;
      return { acknowledged: true };
    case "entity_add":
      need();
      return { ...mut(), entityId: addEntity(r.kind, r.full, r.aliases), snapshot: snap() };
    case "entity_add_aliases": {
      const e = s.entities.find((x) => x.id === r.entityId)!;
      for (const al of r.aliases) e.aliases.push({ form: al.form, original: al.original, tag: `${e.aliases[0].tag!.slice(0, -1)}${FORM[al.form]}]`, confirmed: !(al.form === "Short" && Array.from(al.original as string).length <= 2) });
      return mut();
    }
    case "entity_confirm_alias": {
      const e = s.entities.find((x) => x.id === r.entityId)!;
      e.aliases.find((x) => x.original === r.original)!.confirmed = true;
      s.events.push({ at: now(), action: { type: "Confirmed", entityId: e.id } });
      return mut();
    }
    case "entity_retire": {
      const e = s.entities.find((x) => x.id === a.entityId)!;
      if (e.fromBlocklist) throw err("ERR_CONFLICT", "黑名单词条不能在单个项目里停用", "该词条来自全局黑名单。");
      e.active = false;
      return mut();
    }
    case "entity_merge": {
      const src = s.entities.find((x) => x.id === r.sourceEntityId)!;
      const dst = s.entities.find((x) => x.id === r.targetEntityId)!;
      src.active = false;
      dst.aliases.push({ form: r.targetForm, original: src.aliases[0].original, tag: `${dst.aliases[0].tag!.slice(0, -1)}${FORM[r.targetForm]}]`, confirmed: true });
      return mut();
    }
    case "mask_plan_update":
      // 门禁脚本用 __planBusy 等编辑落定，模拟真实命令的往返延迟。
      (window as any).__planBusy = ((window as any).__planBusy ?? 0) + 1;
      try {
        await wait(80);
        return planUpdate(r);
      } finally {
        (window as any).__planBusy -= 1;
      }
    case "rules_get_global":
      return s.globalRules;
    case "rules_save_and_apply":
      if (!r.projectOnly) s.globalRules = r.rules;
      if (r.applyToActiveProject && s.active) {
        s.rules = r.rules;
        return { rules: r.rules, ...mut() };
      }
      return { rules: r.rules };
    case "doc_inspect_files": {
      need();
      folderRoot = r.folderRoot;
      const total = r.paths.length;
      for (let i = 0; i < total; i++) {
        send(a.onProgress, { taskId: r.taskId, phase: "Reading", current: i, total, label: "", cancellable: true });
        await wait(250);
        send(a.onProgress, { taskId: r.taskId, phase: "DetectingEntities", current: i, total, label: "", cancellable: true });
        await wait(250);
      }
      const files = r.paths.map(fileFor);
      lastScan = { id: `scan-${Date.now()}`, files };
      const usable = files.filter((f: T.InspectedFileDto) => !f.blockingError);
      const candidates = usable.length ? projectCandidates() : [];
      const plan = buildPlan(lastScan.id, candidates, candidates.filter((c) => c.confidence === "Low"), usable.length ? [...F0, ...F1] : [], usable[0]?.fileName ?? "");
      const amounts: T.DetectedAmountDto[] = usable.length
        ? [
            { amountId: "a0", fileId: usable[0].fileId, location: "第2段", original: "人民币1,250,000.00元", numericValue: "1250000.00", currencyOrUnit: "人民币/元", pairedGroupId: "g1", publicAnchor: false },
            { amountId: "a1", fileId: usable[0].fileId, location: "第2段", original: "壹佰贰拾伍万元整", numericValue: "1250000", currencyOrUnit: "人民币/元", pairedGroupId: "g1", publicAnchor: false },
            { amountId: "a2", fileId: usable[0].fileId, location: "第5段", original: "每股面值1.00元", numericValue: "1.00", publicAnchor: true, anchorReason: "每股面值属于公开基准数字" },
          ]
        : [];
      const numbers = withNumbers(files, amounts);
      return {
        scanSessionId: lastScan.id,
        planVersion: plan.planVersion,
        plan,
        files,
        candidates,
        amounts,
        numericSummary: numbers,
        summary: { ...numbers, totalFiles: files.length, blockedFiles: files.length - usable.length, unconfirmedShortAliases: 1, publicAnchorCount: numbers.publicAnchorCount ?? 0, regionCount: usable.length ? regionCands().length : 0 },
        skippedDuplicates: [],
      } satisfies T.DocInspectResponse;
    }
    case "doc_preview_mask": {
      await wait(300);
      const f = lastScan!.files.find((x) => x.fileId === r.targetFileId)!;
      const p = (r.filePolicies as T.FileMaskPolicyDto[]).find((x) => x.fileId === f.fileId) ?? { fileId: f.fileId };
      const blockers: T.CommandError[] = [];
      if (unconfirmed()) blockers.push(err("ERR_SHORT_ALIAS_UNCONFIRMED", "有两字以内短简称未确认，已禁止导出", "短简称容易误伤正文普通词。"));
      else if (f.format === "docx" && (!p.revisionPolicy || !p.imagePolicy)) blockers.push(err("ERR_INVALID_INPUT", "还有风险项未处置，已暂停导出", "请确认保留或移除全部图片。请在「对比与风险检查」里选择处理方式后再试。"));
      const segs = [SAMPLE, "第二条 星屿应于十日内付款。", "第三条 本协议一式两份。"].map((t, i) => ({ location: `第${i + 1}段`, before: t, after: maskText(t, r.amountMode), replacementCount: maskText(t, r.amountMode) === t ? 0 : 3 - i }));
      const shown = r.changedOnly ? segs.filter((x) => x.replacementCount) : segs;
      return { fileId: f.fileId, totalReplacements: blockers.length ? 0 : 5, segments: blockers.length ? [] : shown, pendingBlockers: blockers };
    }
    case "doc_export_masked": {
      if (r.amountMode === "Scale" && !r.scaleRiskConfirmed) throw err("ERR_INVALID_INPUT", "请先确认等比例缩放的保密边界", "选择等比例缩放前需要在确认弹窗中勾选已了解风险。");
      send(a.onProgress, { taskId: r.taskId, phase: "SavingVault", current: 1, total: 2, label: "", cancellable: false });
      await wait(500);
      send(a.onProgress, { taskId: r.taskId, phase: "WritingOutput", current: 2, total: 2, label: "", cancellable: false });
      await wait(400);
      const dp = planGate(r, "scanSessionId", lastScan!.files);
      s.exportCount += 1;
      if (s.exportCount === 1) throw err("ERR_OUTPUT_EXISTS", "目标位置已有同名文件，为防覆盖已暂停", "软件从不覆盖已有文件。", { fileName: "合成协议_脱敏.docx" });
      const files = lastScan!.files.filter((f) => !f.blockingError && !(r.filePolicies as T.FileMaskPolicyDto[]).some((x) => x.fileId === f.fileId && (x.olePolicy === "ExcludeFile" || x.embeddedWorkbookPolicy === "ExcludeFile")));
      commitPlan(dp);
      const batch: T.BatchSummaryDto = { id: hexId(), fileCount: files.length, files: [], mode: r.amountMode, hasFactor: r.amountMode === "Scale", amountCount: 3, exportedAt: now(), recipientNote: r.recipientNote };
      s.batches.push(batch);
      s.events.push({ at: now(), action: { type: "Exported", batchId: batch.id } });
      let outputRootDir: string | undefined;
      const excludedIds = new Set((r.filePolicies as T.FileMaskPolicyDto[]).filter((p) => p.olePolicy === "ExcludeFile" || p.pptEmbeddedWorkbookPolicy === "ExcludeFile").map((p) => p.fileId));
      return {
        batch,
        ...mut(),
        exportedFiles: files.filter((f) => !excludedIds.has(f.fileId)).map((f) => {
          const ext = f.format === "pdf" ? "txt" : f.format!;
          const name = `${f.fileName.replace(/\.[^.]+$/, "")}_脱敏${r.autoSuffixOnExists ? "_2" : ""}.${ext}`;
          const at = placed(f.path, name, r.preserveDirectoryStructure, r.outputDir, "/Users/demo/Desktop");
          outputRootDir = at.root;
          return { fileId: f.fileId, sourceFileName: f.fileName, outputPath: at.outputPath, relativePath: at.relativePath, encodingPreserved: ["csv","txt","md"].includes(ext), outputFileName: name, format: f.format!, replacementCount: 5, amountProcessedCount: 3, publicAnchorMaskedCount: 1, residueScanPassed: true, excelRecalcNotice: f.format === "xlsx", maskedText: ext === "txt" ? maskWith(dp, SAMPLE, r.amountMode) : undefined };
        }),
        outputRootDir,
      };
    }
    case "doc_preview_restore": {
      need();
      await wait(500);
      if (s.batches.filter((b) => b.hasFactor).length > 1 && !r.batchId) {
        return { restoreSessionId: "pick", report: { totalExactCount: 0, totalVariantCount: 0, totalSuspectCount: 0, requiresBatchSelection: true, candidateBatchIds: s.batches.filter((b) => b.hasFactor).map((b) => b.id), exactItems: [], variantItems: [], suspectItems: [] } };
      }
      const text = r.source.kind === "Text";
      if (r.source.kind === "Files") {
        folderRoot = r.source.folderRoot;
        lastRestorePaths = r.source.paths;
      } else lastRestorePaths = null;
      const o = openRestore("restore", text, text ? "" : String(r.source.path ?? r.source.paths[0]).split("/").pop()!);
      return { restoreSessionId: o.id, report: o.report, restoredText: o.restoredText } satisfies T.DocPreviewRestoreResponse;
    }
    case "doc_save_restored": {
      need();
      await wait(400);
      const job = takeRestore(r.restoreSessionId);
      if (!job.file) throw err("ERR_INVALID_INPUT", "输入无效", "粘贴文字的还原请改用复制。");
      const done = confirmRestore(job.report, r.confirmedSuspectIds);
      restores.delete(r.restoreSessionId);
      s.events.push({ at: now(), action: { type: "Restored" } });
      if (lastRestorePaths && lastRestorePaths.length > 1) return { ...folderSaved(lastRestorePaths, r), report: done.report, ...mut() } satisfies T.DocSaveRestoredResponse;
      return { outputPath: "/Users/demo/Desktop/合成协议_脱敏_AI改稿_还原.docx", outputFileName: "合成协议_脱敏_AI改稿_还原.docx", report: done.report, ...mut() } satisfies T.DocSaveRestoredResponse;
    }
    case "doc_commit_restored_text": {
      need();
      const job = takeRestore(r.restoreSessionId);
      if (job.file) throw err("ERR_INVALID_INPUT", "输入无效", "文件还原请改用导出。");
      const done = confirmRestore(job.report, r.confirmedSuspectIds, job.text);
      restores.delete(r.restoreSessionId);
      s.events.push({ at: now(), action: { type: "Restored" } });
      return { restoredText: done.restoredText!, report: done.report, ...mut(), cleanupWarning: null } satisfies T.DocCommitRestoredTextResponse;
    }
    case "doc_inspect_text": {
      need();
      if (!String(r.text ?? "").trim() || r.text.length > 200000) throw err("ERR_INVALID_INPUT", "输入无效", "粘贴内容为空或超出上限。");
      send(a.onProgress, { taskId: r.taskId, phase: "DetectingEntities", current: 0, total: 1, label: "", cancellable: true });
      await wait(400);
      const file: T.InspectedFileDto = { fileId: "f0", fileName: "粘贴文字", path: "", format: "txt", sha256: "b".repeat(64), sizeBytes: r.text.length * 3, recommendedAmountMode: "Mask", risks: [] };
      lastScan = { id: `scan-text-${Date.now()}`, files: [file], text: r.text };
      const textCands = projectCandidates(r.text);
      const plan = buildPlan(lastScan.id, textCands, textCands.filter((c) => c.confidence === "Low"), r.text.split(/\r?\n/), "粘贴文字");
      const amounts: T.DetectedAmountDto[] = r.text.includes("1,250,000.00") ? [{ amountId: "a0", fileId: "f0", location: "第1段", original: "人民币1,250,000.00元", numericValue: "1250000.00", currencyOrUnit: "人民币/元", publicAnchor: false }] : [];
      const numbers = withNumbers([file], amounts);
      return { scanSessionId: lastScan.id, planVersion: plan.planVersion, plan, inputKind: "Text", files: [file], candidates: textCands, amounts, numericSummary: numbers, summary: { ...numbers, totalFiles: 1, blockedFiles: 0, unconfirmedShortAliases: 0, publicAnchorCount: numbers.publicAnchorCount ?? 0, regionCount: projectCandidates(r.text).filter((c) => c.isRegion).length }, skippedDuplicates: [] } satisfies T.DocInspectResponse;
    }
    case "doc_export_masked_text": {
      need();
      if (!lastScan || r.scanSessionId !== lastScan.id) throw err("ERR_SESSION_EXPIRED", "本次预览会话已失效", "项目已锁定、切换或上次处理已完成，请返回重新选择文件或粘贴文字后再试。");
      if (lastScan.text === undefined) throw err("ERR_INVALID_INPUT", "输入无效", "文件请改用导出。");
      if (r.amountMode === "Scale" && !r.scaleRiskConfirmed) throw err("ERR_INVALID_INPUT", "请先确认等比例缩放的保密边界", "选择等比例缩放前需要在确认弹窗中勾选已了解风险。");
      if (r.previewRevision !== undefined && r.previewRevision !== s.revision) throw err("ERR_VAULT_STALE", "项目刚刚有更新", "请重新导出。");
      const tp = planGate(r, "scanSessionId", []);
      send(a.onProgress, { taskId: r.taskId, phase: "SavingVault", current: 1, total: 2, label: "", cancellable: false });
      await wait(400);
      const masked = maskWith(tp, lastScan.text, r.amountMode);
      commitPlan(tp);
      const batch: T.BatchSummaryDto = { id: hexId(), fileCount: 1, files: [], mode: r.amountMode, hasFactor: r.amountMode === "Scale", amountCount: 1, exportedAt: now(), recipientNote: r.recipientNote };
      s.batches.push(batch);
      s.events.push({ at: now(), action: { type: "Exported", batchId: batch.id } });
      lastScan = null;
      return { batch, ...mut(), maskedText: masked, replacementCount: 4, amountProcessedCount: 1, publicAnchorMaskedCount: 0, residueScanPassed: true, cleanupWarning: null } satisfies T.DocExportMaskedTextResponse;
    }
    case "doc_get_scan_document":
      need();
      if (!lastScan || r.scanSessionId !== lastScan.id) throw err("ERR_SESSION_EXPIRED", "本次预览会话已失效", "项目已锁定、切换或上次处理已完成，请返回重新选择文件或粘贴文字后再试。");
      await wait(120);
      return scanDocument(r, true);
    case "quick_get_scan_document":
      if (!quickSession || r.quickSessionId !== quickSession) throw err("ERR_SESSION_EXPIRED", "本次预览会话已失效", "请返回重新选择文件或粘贴文字后再试。");
      await wait(120);
      return scanDocument(r, false);
    case "entity_preview_bulk_import": {
      need();
      await wait(300);
      if (r.source.kind === "File") {
        const path = String(r.source.path);
        if (path.includes("超限")) throw err("ERR_BULK_IMPORT_LIMIT", "导入内容超出单次上限", "单次批量导入最多支持 5,000 行且文件不超过 4 MB，请拆分成多份后分批导入。", { maxBytes: 4194304 });
        if (path.includes("损坏")) throw err("ERR_IO_FAILED", "无法读取文件", "读取失败。");
        return previewBulk(BULK_CSV, r.defaultKind);
      }
      return previewBulk(r.source.text, r.defaultKind);
    }
    case "entity_commit_bulk_import": {
      need();
      if (!bulk || bulk.id !== r.importSessionId) throw err("ERR_SESSION_EXPIRED", "本次预览会话已失效", "请重新检查。");
      if (r.expectedRevision !== s.revision || bulk.revision !== s.revision) throw err("ERR_VAULT_STALE", "项目刚刚有更新", "请重新检查。");
      await wait(400);
      let added = 0;
      let appended = 0;
      for (const row of bulk.rows) {
        if (row.status === "WillAdd") {
          addEntity(row.kind!, row.full, row.aliases.map((o) => ({ form: "Short" as const, original: o })));
          added++;
        } else if (row.status === "WillAppendAliases") {
          const e = s.entities.find((x) => x.active && x.aliases[0].original === row.full)!;
          for (const o of row.aliases) e.aliases.push({ form: "Short", original: o, tag: `${e.aliases[0].tag!.slice(0, -1)}简称]`, confirmed: Array.from(o).length > 2 });
          appended += row.aliases.length;
        }
      }
      const dup = bulk.rows.filter((x) => x.status === "SkippedDuplicate").length;
      const bad = bulk.rows.filter((x) => x.status === "ConflictOrInvalid").length;
      const short = bulk.rows.filter((x) => x.hasShortAliasNeedingConfirm && (x.status === "WillAdd" || x.status === "WillAppendAliases")).length;
      bulk = null;
      return { ...mut(), addedEntityCount: added, appendedAliasCount: appended, skippedDuplicateCount: dup, skippedConflictCount: bad, shortAliasReviewCount: short } satisfies T.BulkImportCommitResponse;
    }
    case "quick_preview_merge_to_project":
      await wait(300);
      return previewMerge(r.batchId);
    case "quick_merge_to_project": {
      need();
      const m = mergeSession;
      if (!m || m.id !== r.mergePreviewId || m.batchId !== r.batchId) throw err("ERR_SESSION_EXPIRED", "本次预览会话已失效", "请重新比对。");
      if (r.expectedRevision !== s.revision || m.revision !== s.revision) throw err("ERR_VAULT_STALE", "项目刚刚有更新", "请重新比对。");
      const res: Array<{ conflictId: string; action: T.QuickMergeConflictAction }> = r.conflictResolutions ?? [];
      if (m.conflicts.some((c) => !res.some((x) => x.conflictId === c.conflictId && c.allowedActions.includes(x.action))))
        throw err("ERR_MERGE_CONFLICT_UNRESOLVED", "还有冲突词条未选择处理方式", "请先为每一条冲突词条选择处理方式，再点击确认并入项目。", { conflictIds: m.conflicts.map((c) => c.conflictId) });
      await wait(400);
      const batch = s.quick.find((b) => b.batchId === r.batchId)!;
      for (const x of m.added) if (!s.entities.some((e) => e.active && e.aliases[0].original === x.original)) addEntity(x.kind, x.original, []);
      const mergedBatch: T.BatchSummaryDto = { id: hexId(), fileCount: batch.fileCount, files: [], mode: "Mask", hasFactor: false, amountCount: 1, exportedAt: now(), recipientNote: r.recipientNote ?? `并自极速 #${batch.shortCode}` };
      s.batches.push(mergedBatch);
      s.events.push({ at: now(), action: { type: "Exported", batchId: mergedBatch.id } });
      merged.add(r.batchId);
      mergeSession = null;
      const del = r.deleteQuickBatchAfterMerge !== false;
      if (del) s.quick = s.quick.filter((b) => b.batchId !== r.batchId);
      return { ...mut(), mergedBatch, mergedFromBatchId: r.batchId, mergedFromShortCode: batch.shortCode, reusedEntityCount: 0, addedEntityCount: m.added.length, addedAliasCount: 0, resolvedConflictCount: m.conflicts.length, quickBatchDeleted: del } satisfies T.QuickMergeToProjectResponse;
    }
    case "clipboard_read_text":
      return { text: s.clipboard, isEmpty: !s.clipboard.trim() };
    case "clipboard_write_text":
      s.clipboard = r.prependAiNotice ? `【脱敏代号说明】……\n\n${r.text}` : r.text;
      return { written: true, aiNoticeIncluded: r.prependAiNotice };
    case "app_scan_folder": {
      const root: string = r.paths[0];
      send(a.onProgress, { taskId: r.taskId, phase: "ScanningFolder", current: 3, total: 501, label: "", cancellable: true });
      await wait(350);
      if (root.includes("空文件夹"))
        throw err("ERR_FOLDER_NO_SUPPORTED_FILES", "所选文件夹中没有可处理的文档", "文件夹内没有支持的文档格式，或全部文件因旧版格式、权限或安全规则被跳过。请查看跳过原因清单，或更换文件夹重试。", {
          skippedCount: 3,
          skippedFiles: [
            { path: `${root}/旧合同.doc`, fileName: "旧合同.doc", relativePath: "旧合同.doc", reason: "LegacyFormat", extension: "doc" },
            { path: `${root}/营业执照.png`, fileName: "营业执照.png", relativePath: "营业执照.png", reason: "UnsupportedFormat", extension: "png" },
          ],
        });
      const tree = TREE(root, r.mode === "Quick");
      if (root.includes("超限")) {
        const many = Array.from({ length: 230 }, (_, i) => ({ path: `${root}/合同${i + 1}.docx`, fileName: `合同${i + 1}.docx`, relativePath: `合同${i + 1}.docx`, format: "docx" as const, sizeBytes: 2_400_000 }));
        return { ...tree, files: many, formatCounts: { docx: 230 }, totalSizeBytes: 230 * 2_400_000, skippedFiles: [], ignoredSystemFileCount: 0, exceedsBatchLimit: true };
      }
      return tree;
    }
    case "vault_export_pack": {
      need();
      const p = s.projects.find((x) => x.dirName === s.active)!;
      if (!String(r.password).trim() || String(r.password).toUpperCase().startsWith("AGE-SECRET-KEY-")) throw err("ERR_INVALID_INPUT", "输入无效", "口令为空。");
      if (r.passwordMode === "ReuseMasterPassword" && r.password !== p.password) throw err("ERR_CRYPTO_UNLOCK_FAILED", "口令不正确", "请重新输入。");
      send(a.onProgress, { taskId: r.taskId, phase: "PackingProject", current: 0, total: 1, label: "", cancellable: true });
      await wait(400);
      const fileName = `${p.dirName}_交接.veildraft-pack`;
      return { outputPath: `${r.outputDir}/${fileName}`, fileName, sizeBytes: 18432, sha256: "c".repeat(64), exportedAt: now(), entityCount: s.entities.length, batchCount: s.batches.length } satisfies T.VaultExportPackResponse;
    }
    case "vault_inspect_pack": {
      send(a.onProgress, { taskId: r.taskId, phase: "UnpackingProject", current: 0, total: 1, label: "", cancellable: true });
      await wait(400);
      if (String(r.path).includes("损坏")) throw err("ERR_PACK_INVALID_OR_UNSUPPORTED", "无法识别这份交接包", "");
      if (r.password !== PACK_PASS) throw err("ERR_CRYPTO_UNLOCK_FAILED", "口令不正确", "");
      const dirName = String(r.path).includes("新同事") ? "华星并购尽调" : "合成尽调项目";
      const conflict = s.projects.some((x) => x.dirName === dirName) ? dirName : null;
      packSession = { id: `pack-${Date.now()}`, path: r.path, conflict, password: r.password };
      const active = !!conflict && s.active === conflict;
      return {
        packSessionId: packSession.id,
        projectId: "e".repeat(32),
        projectName: dirName,
        sourceDirName: dirName,
        suggestedNewDirName: conflict ? `${dirName}_导入` : dirName,
        sourceRevision: 12,
        exportedAt: t0 - 5400,
        exportedByAppVersion: "1.0.0",
        entityCount: 46,
        activeEntityCount: 42,
        retiredEntityCount: 4,
        batchCount: 5,
        conflictKind: active ? "SameActiveProject" : conflict ? "DirNameExists" : "None",
        conflictingDirName: conflict,
        conflictingProjectIsActive: active,
      } satisfies T.VaultInspectPackResponse;
    }
    case "vault_import_pack": {
      if (!packSession || packSession.id !== r.packSessionId) throw err("ERR_SESSION_EXPIRED", "本次预览会话已失效", "");
      await wait(400);
      if (r.conflictStrategy === "OverwriteExisting") {
        const target = s.projects.find((x) => x.dirName === r.targetDirName);
        if (!r.confirmOverwrite || packSession.conflict !== r.targetDirName || !target) throw err("ERR_PACK_OVERWRITE_REQUIRES_AUTH", "覆盖已有项目前需要先验证身份", "");
        if (s.active !== target.dirName && r.existingProjectPassword !== target.password) throw err("ERR_CRYPTO_UNLOCK_FAILED", "口令不正确", "");
        s.active = target.dirName;
        packSession = null;
        s.events.push({ at: now(), action: { type: "RulesUpdated" } });
        return { ...mut(), appliedStrategy: "OverwriteExisting", rememberSaved: false } satisfies T.VaultImportPackResponse;
      }
      if (s.projects.some((x) => x.dirName === r.targetDirName)) throw err("ERR_CONFLICT", "名称冲突", "");
      const code = previewCode("SYNTHETICPACKIMPORT0123456789ABCDEFGHJKLMNPQRSTUVWXYZ012345");
      s.projects.push({ dirName: r.targetDirName, name: r.targetDirName, password: r.localPasswordMode === "SetNewPassword" ? r.localPassword : packSession.password, code, updatedAt: now(), remembered: r.rememberMode === "PersonalDevice" });
      s.active = r.targetDirName;
      s.entities = [];
      addEntity("Company", "星屿零号示例公司", [{ form: "Short", original: "星屿示例" }]);
      packSession = null;
      return { ...mut(), appliedStrategy: "CreateNew", recoveryCode: code, rememberSaved: r.rememberMode === "PersonalDevice" } satisfies T.VaultImportPackResponse;
    }
    case "doc_export_audit_report":
    case "quick_export_audit_report": {
      if (cmd === "doc_export_audit_report") need();
      await wait(350);
      if (cmd === "quick_export_audit_report" && !s.quick.some((b) => b.batchId === r.batchId && b.decryptableOnThisHost)) throw err("ERR_QUICK_BATCH_NOT_FOUND", "找不到记录", "");
      if (params.has("leak")) throw err("ERR_REPORT_CONTAINS_SENSITIVE_ORIGINALS", "核对单自检发现疑似原文残留，已阻止写出", "生成的核对单内容未能通过零原文自检，为防敏感信息外泄已中止导出。请检查项目名或外发备注后重试。", { hitCount: 1 });
      const fileName = `脱敏处理核对单_${String(r.batchId).slice(0, 8)}.${r.format === "Markdown" ? "md" : "txt"}`;
      return { batchId: r.batchId, format: r.format, outputPath: `${r.outputDir}/${fileName}`, fileName, sha256: "d".repeat(64), generatedAt: now(), zeroSensitiveOriginalVerified: true, isLegacyBatchSummary: cmd === "doc_export_audit_report" && params.has("legacy") } satisfies T.ExportAuditReportResponse;
    }
    case "task_cancel":
      return { cancelled: true };
    case "app_quit":
      return null;
  }
  throw err("ERR_INTERNAL", "处理过程中遇到意外问题", `模拟后端未实现 ${cmd}`);
}

let cb = 0;
const calls: Array<{ cmd: string; request: unknown }> = [];
(window as any).__mockCalls = calls;
(window as any).__TAURI_INTERNALS__ = {
  transformCallback: () => ++cb,
  unregisterCallback: () => undefined,
  invoke: (cmd: string, args: Record<string, unknown>) => {
    calls.push({ cmd, request: (args as Record<string, unknown> | undefined)?.request });
    return handle(cmd, args ?? {});
  },
};
(window as any).__mock = s;
(window as any).__mockPlans = plans;
(window as any).__mockSample = SAMPLE;
// ?seed=1：已解锁项目预置合成词条与放行词，供批量导入与并入冲突截图态使用。
if (params.has("seed") && s.active) {
  addEntity("Company", "星屿零号示例公司", [{ form: "Short", original: "星屿" }]);
  s.entities[0].aliases[1].confirmed = true;
  addEntity("Person", "虚拟人甲", []);
  s.rules.allow.push("合成市示例路 1 号");
}
