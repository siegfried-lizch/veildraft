// 机械守卫：
// ① 前端不得改写后端错误标题；② 报错与提示里用「」点名的界面入口必须真实存在；
// ③ 后端全部错误码与阻断原因都有前端动作；④ 按钮 ≤6 字、选项与菜单 ≤10 字、常驻说明 ≤22 字。
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import ts from "typescript";
import { ERROR_ACTION, REASON_ACTION } from "./errors.ts";
import { riskSummary } from "./risks.ts";

const SRC = fileURLToPath(new URL("../", import.meta.url));
const REPO = fileURLToPath(new URL("../../../../", import.meta.url));
const read = (p: string) => readFileSync(p, "utf8");
const len = (s: string) => Array.from(s.replace(/\s+/g, "")).length;

/** 生产界面源码（不含测试与浏览器预览用的模拟后端）。 */
const files: string[] = [];
(function walk(dir: string) {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) {
      if (name !== "dev") walk(p);
    } else if (/\.tsx?$/.test(name) && !/\.test\.ts$/.test(name)) files.push(p);
  }
})(SRC);
const sourceKey = (path: string) => path.replaceAll("\\", "/");
test("源码守卫在 Windows 和 macOS 上使用相同的相对路径", () => {
  assert.equal(sourceKey("work\\BatchSummary.tsx"), "work/BatchSummary.tsx", "请在比较前统一源码路径分隔符");
  assert.equal(sourceKey("project/ProjectWork.tsx"), "project/ProjectWork.tsx");
});
const parsed = files.map((f) => ({ f: sourceKey(f.slice(SRC.length)), sf: ts.createSourceFile(f, read(f), ts.ScriptTarget.Latest, true, f.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS) }));
function each(fn: (n: ts.Node, f: string, sf: ts.SourceFile) => void) {
  for (const { f, sf } of parsed) {
    const visit = (n: ts.Node) => {
      fn(n, f, sf);
      ts.forEachChild(n, visit);
    };
    visit(sf);
  }
}
const at = (f: string, sf: ts.SourceFile, n: ts.Node) => `${f}:${sf.getLineAndCharacterOfPosition(n.getStart()).line + 1}`;
/** 字面文本：字符串、无插值模板与模板的固定片段。 */
function literal(n: ts.Node): string | null {
  if (ts.isStringLiteral(n) || ts.isNoSubstitutionTemplateLiteral(n)) return n.text;
  if (ts.isTemplateExpression(n)) return [n.head.text, ...n.templateSpans.map((s) => s.literal.text)].join("\u0000");
  return null;
}
const jsxText = (n: ts.JsxElement) =>
  n.children
    .filter(ts.isJsxText)
    .map((c) => c.text)
    .join("")
    .trim();

test("前端不改写后端错误标题", () => {
  const bad: string[] = [];
  each((n, f, sf) => {
    // { ...e, title: … } 这类展开后覆写标题的写法一律禁止。
    if (ts.isObjectLiteralExpression(n) && n.properties.some(ts.isSpreadAssignment) && n.properties.some((p) => ts.isPropertyAssignment(p) && p.name.getText() === "title")) bad.push(at(f, sf, n));
  });
  assert.deepEqual(bad, [], `这些位置覆写了后端错误标题，请原样显示 error.title，补充信息放进 message：\n${bad.join("\n")}`);
});

test("报错与提示里点名的界面入口真实存在", () => {
  // 界面上看得见的文字：JSX 文本、按钮/选项等的字符串属性值。
  const visible = new Set<string>();
  each((n) => {
    if (ts.isJsxText(n) && n.text.trim()) visible.add(n.text.trim());
    if (ts.isJsxElement(n)) {
      const t = jsxText(n);
      if (t) visible.add(t);
    }
    const s = literal(n);
    if (s !== null && !s.includes("「")) for (const part of s.split("\u0000")) if (part.trim()) visible.add(part.trim());
  });
  const named: Array<[string, string]> = [];
  const take = (text: string, where: string) => {
    for (const m of text.matchAll(/「([^」]+)」/g)) if (!/[${}\u0000]/.test(m[1])) named.push([m[1], where]);
  };
  each((n, f, sf) => {
    const s = literal(n);
    if (s !== null) take(s, at(f, sf, n));
    if (ts.isJsxText(n)) take(n.text, at(f, sf, n));
  });
  // 后端错误文案里点名的入口（桌面命令层与核心阻断原因的处理建议）。
  const rust: string[] = ["crates/veildraft-core/src/fault.rs"];
  (function walk(dir: string) {
    for (const name of readdirSync(join(REPO, dir))) {
      const p = join(dir, name);
      if (statSync(join(REPO, p)).isDirectory()) walk(p);
      else if (name.endsWith(".rs") && !/tests?\.rs$/.test(name)) rust.push(p);
    }
  })("apps/desktop/src-tauri/src");
  for (const p of rust) {
    for (const m of read(join(REPO, p)).matchAll(/"((?:[^"\\]|\\.)*)"/g)) take(m[1], p);
  }
  // 不是界面入口的引用：文件命名样式、输出文件夹名、导入表头样式与复制附带的提醒原文。
  // 「另存为」是 Word / Excel / WPS 自己的菜单。
  // 「内置规则 + 本地模型协同」是对比弹窗脚注里对评测口径的称呼（公开基准原文）。
  const NOT_ENTRY = new Set(["另存为", "原名_还原", "文档/素稿输出", "原文,类别,简称", "请保留方括号代号", "王总", "李律师", "内置规则 + 本地模型协同"]);
  // 交接包导入是 入口：界面从不调用该命令，它的提示也不会出现。一旦接入就必须补上同名入口。
  const client = read(join(SRC, "api/client.ts"));
  if (!client.includes("vault_import_pack")) NOT_ENTRY.add("另存为新项目");
  const missing = named.filter(([name]) => !NOT_ENTRY.has(name) && ![...visible].some((v) => v === name || v === `${name}…` || v.startsWith(`${name}（`)));
  assert.deepEqual(missing.map(([name, where]) => `「${name}」 ${where}`), [], "文案点名的入口在界面上找不到，请改成界面上的真实名称");
});

test("后端全部错误码与阻断原因都有前端动作", () => {
  const codes = [...read(join(REPO, "apps/desktop/src-tauri/src/error.rs")).matchAll(/#\[serde\(rename = "(ERR_[A-Z_]+)"\)\]/g)].map((m) => m[1]);
  assert.ok(codes.length > 30);
  assert.deepEqual(codes.filter((c) => !(c in ERROR_ACTION)), [], "新增后端错误码，请在 lib/errors.ts 的 ERROR_ACTION 里给出前端动作");
  const fault = read(join(REPO, "crates/veildraft-core/src/fault.rs"));
  const variants = (name: string) => {
    const body = fault.slice(fault.indexOf(`pub enum ${name}`), fault.indexOf("\n}", fault.indexOf(`pub enum ${name}`)));
    return [...body.matchAll(/^\s+([A-Z]\w+),?$/gm)].map((m) => m[1]);
  };
  const reasons = [...variants("RiskKind"), ...variants("ConflictKind")];
  assert.ok(reasons.length > 40);
  assert.deepEqual(reasons.filter((r) => !(r in REASON_ACTION)), [], "新增阻断原因，请在 lib/errors.ts 的 REASON_ACTION 里给出前端动作");
});

test("按钮 ≤6 字、选项与菜单 ≤10 字", () => {
  const bad: string[] = [];
  const BUTTONS = new Set(["Button", "button", "RowButton"]);
  const OPTIONS = new Set(["Choice", "Checkbox", "label", "option"]);
  each((n, f, sf) => {
    if (ts.isJsxElement(n)) {
      const tag = n.openingElement.tagName.getText();
      const text = jsxText(n);
      if (BUTTONS.has(tag) && text && len(text) > 6) bad.push(`${at(f, sf, n)} 按钮 ${text}`);
      // 单选、勾选与下拉项：只量开关自身的标签，不量包着整段说明的 label。
      if (OPTIONS.has(tag) && text && len(text) > 10 && (tag !== "label" || n.openingElement.getText().includes("cursor-pointer"))) bad.push(`${at(f, sf, n)} 选项 ${text}`);
    }
    // 下拉选项与菜单项（数组里的 { label }）、底栏主按钮（primary={{ label }}）。
    if (ts.isPropertyAssignment(n) && n.name.getText() === "label" && ts.isObjectLiteralExpression(n.parent)) {
      const holder = n.parent.parent;
      const isPrimary = !!holder && ts.isJsxExpression(holder) && ts.isJsxAttribute(holder.parent) && holder.parent.name.getText() === "primary";
      if (isPrimary || (holder && ts.isArrayLiteralExpression(holder))) {
        const limit = isPrimary ? 6 : 10;
        const values = ts.isConditionalExpression(n.initializer) ? [n.initializer.whenTrue, n.initializer.whenFalse].flatMap((x) => (ts.isConditionalExpression(x) ? [x.whenTrue, x.whenFalse] : [x])) : [n.initializer];
        for (const v of values) {
          const s = literal(v);
          if (s !== null && len(s.replace(/\u0000/g, "")) > limit) bad.push(`${at(f, sf, n)} ${isPrimary ? "按钮" : "选项"} ${s}`);
        }
      }
    }
    // 弹窗确认按钮等以属性传入的按钮文字。
    if (ts.isJsxAttribute(n) && ["submitLabel", "confirm", "cancelLabel"].includes(n.name.getText()) && n.initializer && ts.isStringLiteral(n.initializer) && len(n.initializer.text) > 6) bad.push(`${at(f, sf, n)} 按钮 ${n.initializer.text}`);
  });
  assert.deepEqual(bad, [], "界面文字超长，请砍到门槛以内");
});

test("常驻说明单行 ≤22 字", () => {
  const bad: string[] = [];
  each((n, f, sf) => {
    // 拖放入口的一句话说明、风险条与摘要顶栏都是常驻文字。
    if (ts.isJsxAttribute(n) && n.name.getText() === "hint" && n.initializer) {
      const e = ts.isJsxExpression(n.initializer) ? n.initializer.expression : n.initializer;
      const s = e ? literal(e) : null;
      if (s !== null && len(s.replace(/\u0000/g, "")) > 22) bad.push(`${at(f, sf, n)} ${s}`);
    }
  });
  const file = (risks: Array<{ category: string; severity: string }>) => ({ fileId: "f", fileName: "合成.docx", path: "", format: "docx", sha256: "", sizeBytes: 1, recommendedAmountMode: "Mask", risks: risks.map((r) => ({ riskId: r.category, count: 12, locations: [], availableActions: [], ...r })) });
  const cases = [
    [file([{ category: "EmbeddedOle", severity: "Block" }])],
    [file([{ category: "ImagesPresent", severity: "ActionRequired" }, { category: "WordRevisionsAndComments", severity: "ActionRequired" }])],
    [file([{ category: "HiddenContentCleaned", severity: "Info" }])],
    [file([])],
    [],
  ];
  for (const c of cases) {
    const t = riskSummary(c as never, {}).text;
    if (len(t) > 22) bad.push(`风险条 ${t}`);
  }
  assert.deepEqual(bad, [], "常驻说明超过 22 字，请砍短或放进悬停提示");
});

test("底栏风险条只讲文件级风险，不被短简称覆盖", () => {
  const bad: string[] = [];
  each((n, f, sf) => {
    // 两种模式的 riskText 只能由文件风险与「没有可导出文件」决定；待确认短简称走摘要顶部待办条。
    if (ts.isVariableDeclaration(n) && n.name.getText() === "riskText" && n.initializer && /pending|短简称/i.test(n.initializer.getText())) bad.push(at(f, sf, n));
  });
  assert.deepEqual(bad, [], "底栏 riskText 混入了短简称，请改由 BatchSummary 顶部待办条（data-short-bar）提示，并用主按钮 hint 说明禁用原因");
});

test("三类数值同款控件只放在底栏 controls，两种模式一致（，取代 「金额：」下拉 + 两段开关）", () => {
  const found: string[] = [];
  const bad: string[] = [];
  each((n, f, sf) => {
    const tag = ts.isJsxSelfClosingElement(n) || ts.isJsxOpeningElement(n) ? n.tagName.getText() : null;
    if (!tag) return;
    if (tag === "NumericStrip") bad.push(`${at(f, sf, n)} 摘要顶部数值条已撤掉`);
    if (tag === "InlineSelect" && labelOf(n) === "金额：") bad.push(`${at(f, sf, n)} 金额请用 NumericControls 里的同款控件，不再单独放「金额：」下拉`);
    if (tag !== "NumericControls") return;
    found.push(f);
    if (barSlot(n) !== "controls") bad.push(`${at(f, sf, n)} 不在 ActionBar 的 controls 里`);
  });
  assert.deepEqual(found.sort(), ["project/ProjectWork.tsx", "quick/QuickMode.tsx"], "极速与项目模式都要在底栏放数值控制");
  assert.deepEqual(bad, [], "金额 · 比率 · 其他定量数据请统一用 NumericControls（名称 + 总处数 + 紧凑下拉），放在底栏 ActionBar 的 controls 里");
  const src = read(join(SRC, "work/numeric.tsx"));
  assert.ok(!/function Segmented/.test(src), "比率 / 其他定量数据不再用两段开关，与金额同款下拉");
  for (const word of ["定量全选", "取消定量", "表格选列"]) assert.ok(!src.includes(word), `表格明细抽屉与底栏不得再出现「${word}」`);
  assert.match(src, /"随机等比缩放"/);
  assert.match(src, /按表格明细勾选/, "「表格明细」开关悬停提示「按表格明细勾选」");
});

/** 生产界面源码里的全部字面文本（字符串、模板固定片段与 JSX 文本）。 */
function literals(): Array<[string, string]> {
  const out: Array<[string, string]> = [];
  each((n, f, sf) => {
    const s = ts.isJsxText(n) ? n.text : literal(n);
    if (s && s.trim()) out.push([s, at(f, sf, n)]);
  });
  return out;
}

test("界面统一称「随机等比缩放」「其他定量数据」，不再出现「（弱）」与单独的「定量」", () => {
  const bad = literals()
    .filter(([s]) => /（弱）|\(弱\)/.test(s) || /(?<!其他)定量(?!数据)/.test(s) || /等比例?缩放/.test(s.replace(/随机等比缩放/g, "")))
    .map(([s, where]) => `${where} ${s.slice(0, 40)}`);
  assert.deepEqual(bad, [], "请统一改称「随机等比缩放」「其他定量数据」，去掉「（弱）」");
});

test("设置页与状态点去工程化：无「便携模式 / 标准模式」常驻字，识别方式为三档单选卡片", () => {
  const bad = literals()
    .filter(([, where]) => where.startsWith("app/Settings.tsx") || where.startsWith("app/App.tsx") || where.startsWith("app/Recognition.tsx"))
    .filter(([s, where]) => (/便携模式|标准模式/.test(s) && !/已停止启动|便携标记/.test(s)) || /AI 人名|纯规则模式|本地模型辅助/.test(s) || (where.startsWith("app/Settings.tsx") && /临时记录不能跨电脑/.test(s)))
    .map(([s, where]) => `${where} ${s.slice(0, 40)}`);
  assert.deepEqual(bad, [], "改成人话：程序同级目录 / 本机应用目录 / 纯规则 / 均衡识别 / 精细识别");
  const settings = read(join(SRC, "app/Settings.tsx"));
  assert.match(settings, /<RecognitionCards /, "识别方式用三档卡片");
  assert.match(settings, /recognitionMode: m/, "切档写 recognitionMode（后端同步 personHints）");
  assert.match(settings, /临时记录仅限本机还原，换电脑请先转为项目/);
  assert.ok(!/name="personHints"|personHints:/.test(settings), "识别方式不再用开关或旧字段");
  const cards = read(join(SRC, "lib/recognition.ts"));
  for (const label of ["纯规则", "均衡识别", "精细识别", "纯本地运行，不联网不上传", "查看识别模式说明与对比 →"]) assert.ok(cards.includes(`"${label}"`), `缺少冻结文案：${label}`);
  const app = read(join(SRC, "app/App.tsx"));
  assert.match(app, /engineStatus\(ner\)/, "顶栏状态点按当前驻留档显示");
  assert.match(app, /settings\.recognitionMode/, "切档后重新轮询引擎状态");
});

test("全界面零「隐匿」：统一改称「替换」", () => {
  // 连注释、模拟后端与门禁脚本一起查：界面、提示与截图门禁里都不得再出现这个有歧义的词。
  const hits: string[] = [];
  const scan = (dir: string) => {
    for (const name of readdirSync(dir)) {
      const p = join(dir, name);
      if (statSync(p).isDirectory()) scan(p);
      else if (/\.(tsx?|mjs|css|html)$/.test(name)) read(p).split("\n").forEach((line, i) => line.includes("隐匿") && hits.push(`${p.slice(REPO.length)}:${i + 1}`));
    }
  };
  scan(SRC);
  scan(join(SRC, "../scripts"));
  // 本守卫自身的说明与断言不计。
  assert.deepEqual(hits.filter((h) => !h.includes("guards.test.ts")), [], "请把「隐匿」改称「替换」（地区名分组头用「全选 / 取消全选」）");
});

test("摘要每个分组头（含复查新发现、地区名、低置信）统一「全选 / 取消全选」+「展开 / 收起」", () => {
  const src = read(join(SRC, "work/BatchSummary.tsx"));
  assert.ok(!/data-region-switch|全部保留"|全部替换"\s*:/.test(src.replace(/"全部替换"\)/g, "")), "地区名不再单独放「全部替换 / 全部保留」切换");
  assert.equal((src.match(/\{selectButton\(/g) ?? []).length, 2, "普通分组与低置信都要挂同一个「全选」按钮");
  assert.match(src, /\{all \? "取消全选" : "全选"\}/);
  assert.match(src, /selectTargets\(list, isOn, on\)/, "全选只动可勾选项，必替项保留");
});

test("摘要顶栏「将替换 X 处敏感词 · Y 处数据」；全部分组（含低置信）同款吸顶头可收起，仅低置信默认收起", () => {
  const src = read(join(SRC, "work/BatchSummary.tsx"));
  assert.match(src, /处敏感词/);
  assert.match(src, /处数据/);
  assert.ok(!/个词\b|处金额/.test(src), "顶栏不再用「个词」「处金额」");
  const sf = parsed.find((x) => x.f === "work/BatchSummary.tsx")!.sf;
  let heads = 0;
  const sticky: string[] = [];
  const visit = (n: ts.Node) => {
    if (jsxTag(n) === "GroupHead") heads++;
    if ((ts.isJsxOpeningElement(n) || ts.isJsxSelfClosingElement(n)) && /className="[^"]*\bsticky\b/.test(n.getText()) && !/data-group-head/.test(n.getText())) sticky.push(at("work/BatchSummary.tsx", sf, n));
    ts.forEachChild(n, visit);
  };
  visit(sf);
  assert.equal(heads, 2, "普通分组与低置信都要用同一个 GroupHead");
  assert.deepEqual(sticky, [], "分组头只能用 GroupHead（吸顶粗底线宋体）");
  assert.match(src, /useState<.*>\(\{ low: true \}\)/, "只有「低置信」默认收起");
});

test("替换区间重叠（Overlap）不再引去风险面板「去处理」", () => {
  // 开比率后报「替换区间不一致」，「去处理」只展开图片 / 表格列面板，怎么勾都过不去。
  assert.equal(REASON_ACTION.Overlap, "dismiss");
});

// ---------- 底栏两个互斥抽屉与左右分区 ----------
/** 找到 JSX 节点所属的 ActionBar 属性名（controls / output / panel / columns…），不在 ActionBar 属性里返回 null。 */
function barSlot(n: ts.Node): string | null {
  let p: ts.Node | undefined = n;
  while (p) {
    if (ts.isJsxAttribute(p)) {
      const owner = p.parent?.parent;
      if (owner && (ts.isJsxOpeningElement(owner) || ts.isJsxSelfClosingElement(owner)) && owner.tagName.getText() === "ActionBar") return p.name.getText();
    }
    // 变量里先拼好再交给 ActionBar 的（如项目模式的 const panel = …）：按变量名算。
    if (ts.isVariableDeclaration(p) && ["panel", "columns", "controls", "output"].includes(p.name.getText())) return p.name.getText();
    p = p.parent;
  }
  return null;
}
const jsxTag = (n: ts.Node) => (ts.isJsxSelfClosingElement(n) || ts.isJsxOpeningElement(n) ? n.tagName.getText() : null);
const labelOf = (n: ts.Node) => {
  if (!ts.isJsxSelfClosingElement(n) && !ts.isJsxOpeningElement(n)) return null;
  const a = n.attributes.properties.find((x) => ts.isJsxAttribute(x) && x.name.getText() === "label");
  return a && ts.isJsxAttribute(a) && a.initializer && ts.isStringLiteral(a.initializer) ? a.initializer.text : null;
};

test("风险面板不得混入表格数值列：NumericColumns 只放在 ActionBar 的 columns 抽屉，RiskPanel 只放在 panel（）", () => {
  const bad: string[] = [];
  const found: string[] = [];
  each((n, f, sf) => {
    const tag = jsxTag(n);
    if (tag === "NumericColumns") {
      found.push(f);
      if (barSlot(n) !== "columns") bad.push(`${at(f, sf, n)} NumericColumns 在 ${barSlot(n) ?? "ActionBar 外"}`);
    }
    if (tag === "RiskPanel" && barSlot(n) !== "panel") bad.push(`${at(f, sf, n)} RiskPanel 在 ${barSlot(n) ?? "ActionBar 外"}`);
  });
  assert.deepEqual(found.sort(), ["project/ProjectWork.tsx", "quick/QuickMode.tsx"], "极速与项目模式都要有「表格选列」专属抽屉");
  assert.deepEqual(bad, [], "表格数值列请交给 ActionBar 的 columns（由「表格选列」切换），风险条 panel 只放文件级安全风险");
});

test("底栏左侧数值区、右侧输出到紧邻一键导出（，双模式与还原页一致）", () => {
  const bad: string[] = [];
  let outputs = 0;
  each((n, f, sf) => {
    const tag = jsxTag(n);
    if (!tag) return;
    const label = labelOf(n);
    const slot = barSlot(n);
    if (tag === "NumericControls" && slot !== "controls") bad.push(`${at(f, sf, n)} 数值开关应在左侧 controls`);
    if (tag === "InlineSelect" && label === "金额：" && slot !== "controls") bad.push(`${at(f, sf, n)} 金额应在左侧 controls`);
    if (tag === "InlineSelect" && (label === "输出到：" || label === "PDF：") && slot && slot !== "output") bad.push(`${at(f, sf, n)} ${label} 应在右侧 output`);
    if (tag === "OutputSelect" && slot !== "output") bad.push(`${at(f, sf, n)} 输出到应在右侧 output`);
    if ((tag === "OutputSelect" || (tag === "InlineSelect" && label === "输出到：")) && slot === "output") {
      outputs++;
      // 输出到之后不能再有别的下拉：它是紧挨主按钮的最后一个控件。
      let attr: ts.Node = n;
      while (!ts.isJsxAttribute(attr)) attr = attr.parent;
      const after = sf.text.slice(n.getEnd(), attr.getEnd());
      if (/<InlineSelect|<OutputSelect|<NumericControls/.test(after)) bad.push(`${at(f, sf, n)} 输出到右侧还有其他控件`);
    }
  });
  assert.ok(outputs >= 4, `脱敏与还原底栏（双模式）都要把「输出到」放在右侧输出区，现有 ${outputs} 处`);
  assert.deepEqual(bad, [], "底栏左侧放「金额 · 比率 · 定量 · 表格选列」，右侧放「PDF · 输出到」并紧挨主按钮");
});

test("「表格明细」是切换专属抽屉的开关，抽屉默认直接列出勾选框（）", () => {
  const sf = parsed.find((x) => x.f === "work/numeric.tsx")!.sf;
  const bad: string[] = [];
  let toggles = 0;
  const visit = (n: ts.Node) => {
    if ((ts.isJsxOpeningElement(n) || ts.isJsxSelfClosingElement(n)) && n.attributes.properties.some((a) => ts.isJsxAttribute(a) && a.name.getText() === "data-numeric-columns-open")) {
      toggles++;
      const attr = (name: string) => n.attributes.properties.find((a) => ts.isJsxAttribute(a) && a.name.getText() === name) as ts.JsxAttribute | undefined;
      if (attr("onClick")?.initializer?.getText() !== "{drawer.toggle}") bad.push("表格明细 onClick 必须是 drawer.toggle（切换专属抽屉），不能借风险面板展开");
      if (!attr("aria-expanded")) bad.push("表格明细缺少 aria-expanded");
    }
    // 抽屉里的文件分组不得按表数默认折叠（上百张表时点开只看到一行「展开」）。
    if (ts.isCallExpression(n) && n.expression.getText() === "useState" && /length|<=|>=/.test(n.arguments.map((a) => a.getText()).join())) bad.push(`work/numeric.tsx:${sf.getLineAndCharacterOfPosition(n.getStart()).line + 1} 按表数决定默认折叠`);
    ts.forEachChild(n, visit);
  };
  visit(sf);
  assert.equal(toggles, 1, "底栏应有且只有一个「表格明细」开关");
  assert.deepEqual(bad, []);
  const bar = read(join(SRC, "work/ActionBar.tsx"));
  assert.match(bar, /useState<BarDrawer>/, "ActionBar 用单一抽屉状态保证风险面板与表格数值列互斥");
});
