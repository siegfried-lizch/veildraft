import { test } from "node:test";
import assert from "node:assert/strict";
import type { DetectedCandidateDto, MaskPlanDto, PlanTermDto } from "../api/types.ts";
import { editTerm, renamedNotice, termKey } from "../work/planEdits.ts";
import { barPlacement, correctionOf, correctionText, batchTitle, expiryLabel, groupRows, hasLabel, hintRows, keptRegions, regionConflicts, regionHint, planRows, regionInKeptPublic, rowFromCandidate, sliceHighlight, summaryTotal, whenLabel } from "./quick.ts";

const term = (original: string, extra: Partial<PlanTermDto> = {}): PlanTermDto => ({
  original,
  form: "Full",
  previewTag: "[公司A]",
  selected: true,
  confirmed: true,
  mandatory: false,
  samples: [{ fileId: "f0", fileName: "合成.docx", location: "正文", snippet: original, source: "rule", original, previewTag: "[公司A]" }],
  ...extra,
});
const ent = (entityId: string, kind: MaskPlanDto["entities"][number]["kind"], full: string, terms: PlanTermDto[]) => ({ entityId, kind, full, terms });
const plan = (entities: MaskPlanDto["entities"]): MaskPlanDto => ({ planVersion: 3, entities });

const cand = (id: string, original: string, extra: Partial<DetectedCandidateDto> = {}): DetectedCandidateDto => ({
  candidateId: id,
  source: "OrgOrPersonRule",
  suggestedKind: "Company",
  suggestedForm: "Full",
  original,
  occurrenceCount: 1,
  samples: [],
  needsReview: false,
  confidence: "High",
  defaultSelected: true,
  ...extra,
});

test("分组顺序固定，中置信排各组最前，公共机构置底", () => {
  const rows = [
    cand("a", "甲公司", { occurrenceCount: 9 }),
    cand("b", "乙公司", { confidence: "Medium", occurrenceCount: 1 }),
    cand("c", "某合成监管局", { isPublicInstitution: true }),
    cand("d", "王总", { suggestedKind: "Person" }),
  ].map(rowFromCandidate);
  const g = groupRows(rows);
  assert.deepEqual(g.map((x) => x.key), ["company", "person", "public"]);
  assert.deepEqual(g[0].rows.map((r) => r.original), ["乙公司", "甲公司"]);
  assert.deepEqual(groupRows(rows, "王").map((x) => x.key), ["person"]);
});

test("姓氏称谓不标短简称，两字公司简称标短简称", () => {
  assert.equal(rowFromCandidate(cand("a", "王总", { suggestedKind: "Person", isSurnameTitle: true })).isShort, false);
  assert.equal(rowFromCandidate(cand("b", "星屿")).isShort, true);
});

test("保留期、时间与标题文案", () => {
  const now = Math.floor(new Date(2026, 11, 17, 15, 0).getTime() / 1000);
  assert.equal(expiryLabel({ expiresAt: now + 6 * 86400 - 60, memoryOnly: false, retentionAtCreation: "Days7" }, now), "剩 6 天");
  assert.equal(expiryLabel({ expiresAt: null, memoryOnly: false, retentionAtCreation: "Manual" }, now), "手动保留");
  assert.equal(expiryLabel({ expiresAt: null, memoryOnly: true, retentionAtCreation: "OnExit" }, now), "关闭即毁");
  assert.equal(whenLabel(Math.floor(new Date(2026, 11, 17, 14, 20).getTime() / 1000), now), "今天 14:20");
  assert.equal(whenLabel(Math.floor(new Date(2026, 11, 16, 9, 5).getTime() / 1000), now), "昨天 09:05");
  assert.equal(whenLabel(Math.floor(new Date(2026, 11, 3, 9, 5).getTime() / 1000), now), "12月3日 09:05");
  assert.equal(batchTitle({ displayTitle: "股权转让协议.docx", fileCount: 2, inputKind: "Files", decryptableOnThisHost: true }), "股权转让协议.docx 等 2 份");
  assert.equal(batchTitle({ displayTitle: "其他电脑生成的记录", fileCount: 2, inputKind: "Files", decryptableOnThisHost: false }), "其他电脑生成的记录");
});

test("代号检测含全角与方头括号变体，按 UTF-16 下标切高亮", () => {
  assert.equal(hasLabel("请联系[公司A]处理"), true);
  assert.equal(hasLabel("【人员B】已签字"), true);
  assert.equal(hasLabel("［金额12］"), true);
  assert.equal(hasLabel("[公司]"), false);
  assert.equal(hasLabel("普通文字[注]"), false);
  assert.deepEqual(sliceHighlight("甲𠮷公司乙", 1, 5), ["甲", "𠮷公司", "乙"]);
});

test("AI 提示只由手动勾选加入本批，不进入规则放行名单", () => {
  const hint = cand("ai", "幻星舟", { source: "ModelFusion", suggestedKind: "Person", confidence: "Low", defaultSelected: false });
  assert.equal(rowFromCandidate(hint).badge, "SuspectedPerson");
  assert.equal(rowFromCandidate(hint).selected, false);
  // 已被计划登记的提示不再重复列为低置信行。
  assert.deepEqual(hintRows(plan([ent("e1", "Person", "幻星舟", [term("幻星舟")])]), [hint]), []);
  assert.equal(hintRows(plan([]), [hint]).length, 1);
});

test("划选仅接受单行有效原文，去首尾空格并保留内空格及扩展汉字", () => {
  for (const raw of ["", "  ", " 原词 ", "前\n后", "前\r后", "前\u2028后", "前\t后", "，。", "\u200b"]) {
    assert.equal(correctionText(raw, "原词"), "");
  }
  assert.equal(correctionText("  𠮷星 A-123  ", "原词"), "𠮷星 A-123");
});

test("空代号的人名提示回退到未分配状态", () => {
  assert.equal(rowFromCandidate(cand("ai", "幻星舟", { previewTag: "", suggestedKind: "Person", source: "ModelFusion" })).tag, null);
});

const region = (id: string, original: string, on = false) => cand(id, original, { suggestedKind: "Region", isRegion: true, defaultSelected: on, previewTag: `[地区${id.toUpperCase()}]` });

test("地区名独立成组，排在公共机构之后，不算短简称", () => {
  const rows = [region("a", "临川"), cand("b", "某合成监管局", { isPublicInstitution: true }), cand("c", "甲公司")].map(rowFromCandidate);
  assert.deepEqual(groupRows(rows).map((g) => g.key), ["company", "public", "region"]);
  assert.equal(rows[0].isRegion, true);
  assert.equal(rows[0].isShort, false);
});

test("顶栏只给总数：将替换 X 处敏感词（勾选词条出现次数之和）；本批无数值时不显示数据段", () => {
  const rows = [cand("a", "甲公司"), region("r1", "星棠市"), region("r2", "云岫区")].map(rowFromCandidate).map((r, i) => ({ ...r, count: [5, 2, 3][i] }));
  const on = new Set(["a", "r2"]);
  assert.equal(keptRegions(rows, (r) => on.has(r.key)), 1);
  const t = summaryTotal(rows, (r) => on.has(r.key), null);
  assert.deepEqual([t.terms, t.unique, t.data, t.line], [8, 2, null, "将替换 8 处敏感词"]);
  assert.match(t.detail, /敏感词 2 个（去重），文中共 8 处/);
  assert.equal(summaryTotal(rows, () => false, null).line, "将替换 0 处敏感词");
});

test("勾选的地区仍含在保留原文的公共机构里时给出提示", () => {
  const rows = [region("r1", "合成市"), region("r2", "星棠市"), cand("p", "合成市金融监管局", { isPublicInstitution: true })].map(rowFromCandidate);
  const on = new Set(["r1", "r2"]);
  assert.deepEqual(regionInKeptPublic(rows[0], rows, (r) => on.has(r.key)).map((r) => r.original), ["合成市金融监管局"]);
  assert.deepEqual(regionInKeptPublic(rows[1], rows, (r) => on.has(r.key)), []);
  on.add("p");
  assert.deepEqual(regionInKeptPublic(rows[0], rows, (r) => on.has(r.key)), []);
  assert.deepEqual(regionInKeptPublic(rows[0], rows, () => false), []);
});

test("地区代号参与粘贴文字判流", () => {
  assert.equal(hasLabel("项目位于[地区A]辖内"), true);
});

test("摘要行全部取自 MaskPlan：勾选、代号、确认与黑名单以计划为准", () => {
  const p = plan([
    ent("e1", "Company", "星屿零号示例公司", [term("星屿零号示例公司"), term("星屿", { form: "Short", previewTag: "[公司A简称]", selected: false, confirmed: false })]),
    ent("e2", "Identifier", "19900000000", [term("19900000000", { mandatory: true, selected: true, previewTag: "[标识A]" })]),
    ent("e3", "Organization", "合成市金融监管局", [term("合成市金融监管局", { selected: false, previewTag: "[机构A]" })]),
  ]);
  const rows = planRows(p, [cand("x", "合成市金融监管局", { isPublicInstitution: true, occurrenceCount: 4 })], new Set());
  assert.deepEqual(rows.map((r) => [r.original, r.tag, r.selected]), [
    ["星屿零号示例公司", "[公司A]", true],
    ["星屿", "[公司A简称]", false],
    ["19900000000", "[标识A]", true],
    ["合成市金融监管局", "[机构A]", false],
  ]);
  assert.equal(rows[1].unconfirmed, true);
  assert.equal(rows[2].checkable, false);
  assert.equal(rows[3].group, "public");
  assert.equal(rows[3].count, 4);
  assert.equal(rows[0].entityId, "e1");
  assert.equal(rows[0].form, "Full");
});

test("零命中的历史短简称不进摘要；选了不替换即视为已处理", () => {
  const p = plan([ent("e1", "Company", "星屿零号示例公司", [term("星屿零号示例公司"), term("星屿", { form: "Short", confirmed: false, selected: false, samples: [] })])]);
  assert.deepEqual(planRows(p, [], new Set()).map((r) => r.original), ["星屿零号示例公司"]);
  const live = plan([ent("e1", "Company", "星屿零号示例公司", [term("星屿", { form: "Short", confirmed: false, selected: false })])]);
  assert.equal(planRows(live, [], new Set())[0].decided, false);
  assert.equal(planRows(live, [], new Set(["星屿"]))[0].decided, true);
});

test("复查退回的词单独成组排最前，并带位置", () => {
  const p = plan([
    ent("e1", "Company", "甲公司", [term("甲公司")]),
    ent("e2", "Company", "启明新能源科技", [term("启明新能源科技", { samples: [{ fileId: "f0", fileName: "合成.docx", location: "批注", snippet: "", source: "review", original: "启明新能源科技", previewTag: "[公司B]" }] })]),
  ]);
  const rows = planRows(p, [], new Set());
  assert.equal(rows[1].fromReview, true);
  assert.equal(rows[1].where, "合成.docx · 批注");
  assert.deepEqual(groupRows(rows).map((g) => g.key), ["review", "company"]);
});

test("全局黑名单候选不可取消", () => {
  assert.equal(rowFromCandidate(cand("b", "合成强制替换", { source: "GlobalBlocklist" })).checkable, false);
  assert.equal(rowFromCandidate(cand("c", "甲公司")).checkable, true);
});

test("地区名全选：冲突按 NFKC 去空白匹配，已手动勾选的机构不计入", () => {
  const rows = [
    region("r1", "星棠省"),
    region("r2", "合成市"),
    cand("p1", "星 棠 省财政厅", { isPublicInstitution: true }),
    cand("p2", "合成市发展和改革委员会", { isPublicInstitution: true }),
    cand("p3", "ＥＸ合成市星棠省示例局", { isPublicInstitution: true }),
    cand("p4", "合成市中级人民法院", { isPublicInstitution: true }),
    cand("p5", "星棠示例局", { isPublicInstitution: true }),
  ].map(rowFromCandidate);
  const on = new Set(["p4"]);
  const hits = regionConflicts(rows, (r) => on.has(r.key));
  assert.deepEqual(hits.map((h) => [h.row.original, h.regions]), [
    ["星 棠 省财政厅", ["星棠省"]],
    ["合成市发展和改革委员会", ["合成市"]],
    ["ＥＸ合成市星棠省示例局", ["星棠省", "合成市"]],
  ]);
  assert.deepEqual(regionConflicts(rows.filter((r) => !r.isRegion), () => false), []);
  assert.equal(regionHint(["星棠省"]), "含「星棠省」");
  assert.equal(regionHint(["星棠省", "合成市", "云岫区"]), "含「星棠省」、「合成市」等");
});

test("拖选判定：同一条原文里的新词有效，跨片段或落在「脱敏后」行无效，没选到字或只选中原词不弹", () => {
  assert.deepEqual(correctionOf("某某科技有限公司", "某某科技", true), { word: "某某科技有限公司" });
  assert.deepEqual(correctionOf(" 某某 ", "某某科技", true), { word: "某某" });
  assert.deepEqual(correctionOf("某某科技有限公司\n乙方", "某某科技", false), { invalid: true });
  assert.deepEqual(correctionOf("[公司A]", "某某科技", false), { invalid: true });
  // 同一条原文里选到换行等控制字符：提示重新拖选，不静默。
  assert.deepEqual(correctionOf("某某\n科技", "某某科技", true), { invalid: true });
  assert.equal(correctionOf("某某科技", "某某科技", true), null);
  assert.equal(correctionOf("，。 ", "某某科技", true), null);
  assert.equal(correctionOf("", "某某科技", false), null);
});

const line = (left: number, top: number, right: number, bottom: number) => ({ left, top, right, bottom });
const BAR = { width: 200, height: 32 };

test("浮条默认贴在选区末行下方 6px，水平居中于末行", () => {
  const p = barPlacement(line(100, 40, 160, 60), line(40, 60, 120, 80), BAR, { width: 356, top: 0, bottom: 500 });
  assert.deepEqual(p, { left: 8, top: 86, above: false });
  const q = barPlacement(line(120, 40, 200, 60), line(120, 40, 200, 60), BAR, { width: 356, top: 0, bottom: 500 });
  assert.deepEqual(q, { left: 60, top: 66, above: false });
});

test("下方放不下时翻到选区首行上方；上方也放不下时仍放下方", () => {
  // 可视区 [200, 400]：末行底 380，下方 386+32 超出，首行顶 340 上方放得下。
  const up = barPlacement(line(100, 340, 180, 360), line(60, 360, 140, 380), BAR, { width: 356, top: 200, bottom: 400 });
  assert.deepEqual(up, { left: 40, top: 302, above: true });
  // 浮条底边恰好贴可视区底边仍算放得下。
  assert.equal(barPlacement(line(0, 300, 50, 320), line(0, 342, 50, 362), BAR, { width: 356, top: 0, bottom: 400 }).above, false);
  // 选区贴着可视区顶部且底部也放不下：不越过顶部，留在下方。
  const tight = barPlacement(line(100, 210, 180, 230), line(60, 350, 140, 380), BAR, { width: 356, top: 200, bottom: 400 });
  assert.equal(tight.above, false);
  assert.equal(tight.top, 386);
});

test("浮条左右夹紧在列表宽度内，不越出两侧", () => {
  const view = { width: 356, top: 0, bottom: 500 };
  assert.equal(barPlacement(line(0, 0, 10, 20), line(0, 0, 10, 20), BAR, view).left, 8);
  assert.equal(barPlacement(line(330, 0, 350, 20), line(330, 0, 350, 20), BAR, view).left, 356 - 8 - 200);
  // 浮条比列表还宽时贴左边留白，不出现负坐标。
  assert.equal(barPlacement(line(100, 0, 120, 20), line(100, 0, 120, 20), { width: 400, height: 32 }, view).left, 8);
});

test("改词后按新词定位摘要行；零命中的新词不给行键", () => {
  const next = plan([
    ent("e1", "Company", "某某科技", [term("某某科技", { selected: false })]),
    ent("e2", "Company", "某某科技有限公司", [term("某某科技有限公司")]),
    ent("e3", "Company", "空词", [term("空词", { occurrenceCount: 0, samples: [] })]),
  ]);
  assert.equal(termKey(next, "某某科技有限公司"), "e2:某某科技有限公司");
  assert.equal(termKey(next, "某某科技"), "e1:某某科技");
  assert.equal(termKey(next, "空词"), null);
  assert.equal(termKey(next, "不存在"), null);
  assert.equal(renamedNotice("某某科技有限公司"), "已改为“某某科技有限公司”");
});

test("改到已有等价写法时跟随计划原词，零命中、旧版样本和强制项与摘要一致", () => {
  const next = plan([
    ent("empty", "Company", "ABC", [term("ABC", { samples: [], occurrenceCount: 0 })]),
    ent("kept", "Company", "ABC", [term("ABC", { selected: false, occurrenceCount: 0 })]),
    ent("active", "Company", "ABC", [term("ABC", { selected: false, mandatory: true, samples: [], occurrenceCount: 2 })]),
  ]);
  const rows = planRows(next, [], new Set());
  assert.deepEqual(rows.map(r => r.key), ["kept:ABC", "active:ABC"]);
  assert.equal(termKey(next, "Ａ Ｂ\u200bＣ"), rows.find(r => r.selected)?.key);
});

test("勾选的简称改成同一规范词不能再取消自己，改成不同词才取消旧词", async () => {
  const next = plan([ent("e", "Company", "星屿公司", [term("星屿", { form: "Short" })])]);
  const [row] = planRows(next, [], new Set());
  const added = plan([...next.entities, ent("new", "Company", "星屿零号", [term("星屿零号")])]);
  for (const word of ["星 屿", "星屿零号", "零命中"]) {
    const sent: string[] = [];
    await editTerm(async (edit) => {
      sent.push(edit.action);
      return added;
    }, row, row.kind, word);
    assert.deepEqual(sent, word === "星屿零号" ? ["add_term", "toggle"] : ["add_term"]);
  }
});
