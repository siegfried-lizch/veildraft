// 低置信核对区六类提示、冲突备选与分组头「全选 / 取消全选」口径。
import { test } from "node:test";
import assert from "node:assert/strict";
import type { DetectedCandidateDto, MaskPlanDto, PlanTermDto, ReviewBadgeKind } from "../api/types.ts";
import { BADGE_LABEL, CONFLICT_REASON, allSelected, groupRows, selectTargets, summaryRows, type SummaryRow } from "./quick.ts";

const term = (original: string, extra: Partial<PlanTermDto> = {}): PlanTermDto => ({ original, form: "Full", previewTag: "[公司A]", selected: true, confirmed: true, mandatory: false, samples: [{ fileId: "f0", fileName: "合成.docx", location: "正文", snippet: original, source: "rule", original, previewTag: "[公司A]" }], ...extra });
const plan = (entities: MaskPlanDto["entities"]): MaskPlanDto => ({ planVersion: 2, entities });
const hint = (id: string, original: string, badge: ReviewBadgeKind, extra: Partial<DetectedCandidateDto> = {}): DetectedCandidateDto => ({
  candidateId: id, source: "ModelFusion", suggestedKind: "Organization", suggestedForm: "Full", original, occurrenceCount: 1, samples: [], needsReview: false,
  confidence: "Low", defaultSelected: false, reviewBadge: badge, reason: "本地模型提示，勾选后全文替换", ...extra,
});
const region = (original: string, selected = false) => ({ entityId: `r-${original}`, kind: "Region" as const, full: original, terms: [term(original, { selected, previewTag: "[地区A]" })] });

test("六类提示全部进「低置信」，按 reviewBadge 显示类别；冲突备选与关联全称有说明", () => {
  const hints = [
    hint("a", "幻星舟", "SuspectedPerson", { suggestedKind: "Person" }),
    hint("b", "启明新能源科技", "SuspectedOrg"),
    hint("c", "墨川城投", "SuspectedAlias"),
    hint("d", "观澜路 88 号", "SuspectedAddress", { suggestedKind: "Address" }),
    hint("e", "合成转债", "SuspectedSecurityName", { suggestedKind: "Identifier" }),
    hint("f", "合成市财政局", "SuspectedPublic"),
    hint("g", "林岫川", "SuspectedPerson", { suggestedKind: "Person", reason: CONFLICT_REASON }),
    hint("h", "云杉科技", "SuspectedAlias", { source: "RuleAliasHint", linkedEntityOriginal: "云杉零号合成科技有限公司" }),
  ];
  const { rows, lowRows } = summaryRows(plan([]), [], hints, new Set());
  assert.equal(rows.length, 0);
  assert.deepEqual(lowRows.map((r) => BADGE_LABEL[r.badge!]), ["疑似人名", "疑似机构", "疑似简称", "疑似地址", "疑似证券简称", "疑似公共机构", "疑似人名", "疑似简称"]);
  assert.ok(lowRows.every((r) => !r.selected && r.checkable !== false && !r.isPublic && !r.isRegion));
  assert.equal(lowRows[6].conflict, true);
  assert.equal(lowRows[7].linked, "云杉零号合成科技有限公司");
});

test("勾选后的模型提示留在低置信区（可取消），不并入人员、公共机构或地区名分组", () => {
  const hints = [hint("a", "幻星舟", "SuspectedPerson", { suggestedKind: "Person" }), hint("f", "合成市财政局", "SuspectedPublic")];
  const p = plan([
    { entityId: "e1", kind: "Person", full: "幻星舟", terms: [term("幻星舟", { previewTag: "[人员C]", samples: [{ fileId: "f0", fileName: "合成.docx", location: "第3段", snippet: "幻星舟", source: "ModelFusion", original: "幻星舟", previewTag: "[人员C]" }] })] },
    region("合成市"),
  ]);
  const { rows, lowRows } = summaryRows(p, [], hints, new Set());
  assert.deepEqual(rows.map((r) => r.original), ["合成市"]);
  assert.deepEqual(lowRows.map((r) => [r.original, r.selected, r.tag, r.entityId ?? null]), [["幻星舟", true, "[人员C]", "e1"], ["合成市财政局", false, null, null]]);
  assert.equal(lowRows[0].badge, "SuspectedPerson");
});

test("地区名「全选」只动地区名分组：疑似公共机构不在其中，也不随之勾选", () => {
  const hints = [hint("f", "合成市财政局", "SuspectedPublic")];
  const { rows, lowRows } = summaryRows(plan([region("合成市"), region("星棠市")]), [], hints, new Set());
  const regions = groupRows(rows).find((g) => g.key === "region")!.rows;
  const isOn = (r: SummaryRow) => r.selected;
  assert.deepEqual(selectTargets(regions, isOn, true).map((r) => r.original), ["合成市", "星棠市"]);
  assert.ok(!regions.some((r) => lowRows.includes(r)));
  assert.equal(allSelected(lowRows, isOn), false);
});

test("「取消全选」只取消可勾选项、保留黑名单必替项；全为必替项时不显示按钮", () => {
  const p = plan([{ entityId: "e1", kind: "Company", full: "甲公司", terms: [term("甲公司"), term("合成强制替换", { mandatory: true }), term("乙公司", { selected: false })] }]);
  const { rows } = summaryRows(p, [], [], new Set());
  const isOn = (r: SummaryRow) => r.selected;
  assert.equal(allSelected(rows, isOn), false);
  assert.deepEqual(selectTargets(rows, isOn, true).map((r) => r.original), ["乙公司"]);
  const on = (r: SummaryRow) => true;
  assert.equal(allSelected(rows, on), true);
  assert.deepEqual(selectTargets(rows, on, false).map((r) => r.original), ["甲公司", "乙公司"]);
  assert.equal(allSelected(rows.filter((r) => r.checkable === false), isOn), null);
});

test("复筛后的弱规则人名仅在低置信区显示，初始不勾选，手动切换后仍可核对", () => {
  const weak = hint("w", "余项", "SuspectedPerson", {
    source: "OrgOrPersonRule", suggestedKind: "Person", reason: "规则命中，本地模型未确认为人名",
  });
  for (const selected of [false, true]) {
    const p = plan([{ entityId: "person", kind: "Person", full: "余项", terms: [term("余项", { selected, previewTag: "[人员A]" })] }]);
    const { rows, lowRows } = summaryRows(p, [], [weak], new Set());
    assert.equal(rows.length, 0, "请把未获模型支持的弱规则人名留在低置信核对区");
    assert.deepEqual(lowRows.map(r => [r.original, r.selected, r.reason]), [["余项", selected, weak.reason]]);
  }
});
