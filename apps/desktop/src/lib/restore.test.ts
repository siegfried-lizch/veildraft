import { test } from "node:test";
import assert from "node:assert/strict";
import type { RestoreSuspectItemDto, RestoreVerificationReportDto } from "../api/types.ts";
import { confirmable, doneStats, doneTitle, previewStats, restoreRisk, restoreRows, suspectAria, suspectExplain, validChecked } from "./restore.ts";

const sus = (id: string, extra: Partial<RestoreSuspectItemDto> = {}): RestoreSuspectItemDto => ({
  location: "第3段",
  kind: "BareLabel",
  matchedText: "公司A",
  hint: "",
  suspectId: id,
  contextSnippet: "经协商，公司A与对方达成一致。",
  highlightStart: 4,
  highlightEnd: 7,
  suggestedTag: "[公司A]",
  suggestedReplacement: "华星科技有限公司",
  confirmable: true,
  ...extra,
});
const report = (items: RestoreSuspectItemDto[], extra: Partial<RestoreVerificationReportDto> = {}): RestoreVerificationReportDto => ({
  totalExactCount: 3,
  totalVariantCount: 1,
  totalSuspectCount: items.length,
  exactItems: [],
  variantItems: [],
  suspectItems: items,
  ...extra,
});

test("只有后端判定唯一可推断且带建议原词的疑似项可勾选", () => {
  assert.equal(confirmable(sus("a")), true);
  assert.equal(confirmable(sus("b", { confirmable: false })), false);
  assert.equal(confirmable(sus("c", { suggestedReplacement: null })), false);
  assert.equal(confirmable(sus("d", { suspectId: undefined })), false);
  // 旧版后端不带扩展字段：一律不可勾选，保持只报警不改动。
  assert.equal(confirmable({ location: "x", kind: "BareLabel", matchedText: "公司A", hint: "" }), false);
});

test("重新预览后只提交仍可确认的勾选，不可确认与过期的 ID 一律丢弃", () => {
  const r = report([sus("f0-s0"), sus("f0-s1", { confirmable: false, kind: "UnknownBracketTag" }), sus("f1-s0")]);
  assert.deepEqual(validChecked(r, new Set(["f0-s0", "f0-s1", "old-id"])), ["f0-s0"]);
});

test("统计条与风险条按勾选数切换三态文案", () => {
  const r = report([sus("a"), sus("b")]);
  assert.equal(previewStats(r, 0), "精准还原 3 处 · 自动修正格式变体 1 处 · 疑似未还原需核对 2 处");
  assert.ok(previewStats(r, 1).endsWith("（已勾选确认 1 处）"));
  assert.deepEqual(restoreRisk(r, 0, false), { tone: "warn", text: "2 处疑似未还原，2 处可勾选确认" });
  assert.equal(restoreRisk(r, 1, false).text, "已确认 1 处，另 1 处保持原样");
  // 全部不可确认：不再提示去勾选不存在的复选框。
  assert.equal(restoreRisk(report([sus("x", { confirmable: false, kind: "UnknownBracketTag" })]), 0, false).text, "1 处需人工核对，软件不改动");
  assert.equal(restoreRisk(r, 2, false).tone, "ok");
  assert.equal(restoreRisk(report([]), 0, true).tone, "ok");
});

test("完成态单列人工确认还原，并按剩余疑似项切换标题", () => {
  const done = report([sus("b")], { totalConfirmedSuspectCount: 1 });
  assert.equal(doneStats(done), "精准还原 3 处 · 人工确认还原 1 处 · 格式变体 1 处 · 仍需核对 1 处");
  assert.equal(doneTitle(done, { text: false, copied: false, fileName: "合同_还原.docx" }), "已还原并保存，另有 1 处疑似项建议人工核对");
  assert.equal(doneTitle(report([]), { text: false, copied: false, fileName: "合同_还原.docx" }), "已还原并保存 合同_还原.docx");
  assert.equal(doneTitle(report([]), { text: true, copied: true }), "已还原并复制到剪贴板");
  assert.match(doneTitle(report([]), { text: true, copied: false }), /复制失败，请勿粘贴/);
});

test("不可确认的原因与读屏文本都是人话，不出现内部类别名", () => {
  const cases = [
    sus("a", { kind: "ScaledAmountInferred", confirmable: false, inferredValue: "1,250,000.00" }),
    sus("b", { kind: "UnknownBracketTag", confirmable: false }),
    sus("c", { kind: "TranslatedLabel", confirmable: false, ambiguousCandidates: ["华星科技有限公司", "Huaxing Tech"] }),
    sus("d", { confirmable: false, unconfirmableReason: "当前项目/记录中未登记该代号" }),
  ];
  for (const s of cases) {
    const t = suspectExplain(s) + suspectAria(s, false);
    assert.doesNotMatch(t, /BareLabel|MergedLabels|TranslatedLabel|UnknownBracketTag|ScaledAmountInferred|range|offset|UTF/);
  }
  assert.match(suspectExplain(cases[0]), /推算约 1,250,000\.00/);
  assert.equal(suspectAria(sus("e"), false), "疑似未还原，第3段，公司A，建议还原为华星科技有限公司，当前未勾选");
});

test("明细排序：疑似项在前，其次人工确认、格式变体、精准还原", () => {
  const r = report([sus("a")], {
    confirmedSuspectItems: [{ suspectId: "x", location: "第1段", kind: "BareLabel", matchedText: "公司B", restoredTo: "启明" }],
    variantItems: [{ location: "第2段", rawVariant: "【公司A】", canonicalTag: "[公司A]", restoredTo: "华星" }],
    exactItems: [{ location: "第1段", tag: "[公司A]", restoredTo: "华星", isAmount: false }],
  });
  assert.deepEqual(restoreRows(r).map((x) => x.group), ["suspect", "confirmed", "variant", "exact"]);
});
