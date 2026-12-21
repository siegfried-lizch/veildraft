import { test } from "node:test";
import assert from "node:assert/strict";
import { applyFilter, dirNameProblem, groupRecoveryCode, isLegalDocument, passwordProblem, rulesProblem, suggestDirName } from "./logic.ts";
import type { EntityDto, InspectedFileDto } from "../api/types.ts";

const ROLES = ["甲方", "乙方", "发行人"];

test("项目文件夹名只保留单层安全字符", () => {
  assert.equal(suggestDirName(" 2026/并购:尽调*项目. "), "2026并购尽调项目");
  assert.equal(dirNameProblem("a/b", []), "文件夹名称不能包含 \\ / : * ? \" < > | 等字符，也不能以点结尾。");
  assert.equal(dirNameProblem("合成项目", ["合成项目"]), "已有同名项目文件夹，请换一个名称。");
  assert.equal(dirNameProblem("合成项目", []), null);
  assert.ok(dirNameProblem(".隐藏", []));
  assert.ok(dirNameProblem("甲".repeat(81), []));
});

test("主口令校验提示", () => {
  assert.equal(passwordProblem("   ", "   "), "请设置主口令，不能只输入空格。");
  assert.equal(passwordProblem("age-secret-key-1xyz", "age-secret-key-1xyz"), "这里请设置日常使用的主口令，不要把恢复码填作主口令。");
  assert.equal(passwordProblem("合成口令一", "合成口令二"), "两次输入的主口令不一致，请重新核对。");
  assert.equal(passwordProblem("合成口令一", "合成口令一"), null);
});

test("恢复码分组展示保留前缀", () => {
  const g = groupRecoveryCode("AGE-SECRET-KEY-1ABCDEFGHIJKLMNOP");
  assert.deepEqual(g, ["AGE-SECRET-KEY-", "1ABCDEFG", "HIJKLMNO", "P"]);
  assert.equal(g.join(""), "AGE-SECRET-KEY-1ABCDEFGHIJKLMNOP");
});

test("全局规则冲突给出带词条的人话提示", () => {
  assert.match(rulesProblem({ allow: ["合成密词"], block: ["合成密词"] }, ROLES)!, /同时出现在白名单和黑名单/);
  assert.match(rulesProblem({ allow: [], block: ["甲方"] }, ROLES)!, /合同通用角色词/);
  assert.match(rulesProblem({ allow: ["ＡＢ"], block: ["AB"] }, ROLES)!, /同时出现/);
  assert.equal(rulesProblem({ allow: ["公开示例"], block: ["合成密词"] }, ROLES), null);
});

const entity = (kind: EntityDto["kind"], full: string, short?: { original: string; confirmed: boolean }): EntityDto => ({
  id: full,
  kind,
  serial: 1,
  active: true,
  fromBlocklist: false,
  aliases: [
    { form: "Full", original: full, tag: `[${full}]`, confirmed: true },
    ...(short ? [{ form: "Short" as const, original: short.original, tag: "[简称]", confirmed: short.confirmed }] : []),
  ],
});

test("实体筛选与待确认分组", () => {
  const list = [entity("Company", "星屿零号示例公司", { original: "星屿", confirmed: false }), entity("Person", "虚拟人甲")];
  assert.equal(applyFilter(list, "Review").length, 1);
  assert.equal(applyFilter(list, "All", "人甲").length, 1);
  list[0].aliases[1].allowed = true;
  assert.equal(applyFilter(list, "Review").length, 0);
});

const file = (risks: InspectedFileDto["risks"], extra: Partial<InspectedFileDto> = {}): InspectedFileDto => ({
  fileId: "f0",
  fileName: "合成.docx",
  path: "/tmp/合成.docx",
  format: "docx",
  sha256: "",
  sizeBytes: 1,
  recommendedAmountMode: "Mask",
  risks,
  ...extra,
});

test("合同类文件识别为法律文书", () => {
  assert.equal(isLegalDocument([file([])]), true);
  assert.equal(isLegalDocument([file([], { format: "xlsx", recommendedAmountMode: "Scale" })]), false);
});
