// 三档识别模式口径，与「本地识别模式说明与实测对比」弹窗逐格比对公开基准。
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { NerEngineStatusDto } from "../api/types.ts";
import { COMPARE_FOOTNOTE, COMPARE_HEAD, COMPARE_ROWS, INDUSTRIES, LOW_MEMORY_HINT, MODE_CARDS, MODE_INTROS, PRIVACY_PROMISE, cardState, engineStatus, industryRow, installed, lowMemory, richLines, selectedMode } from "./recognition.ts";

const DOC = readFileSync(fileURLToPath(new URL("../../../../docs/MODEL_BENCHMARKS.md", import.meta.url)), "utf8");
const cells = (line: string) => line.trim().replace(/^\||\|$/g, "").split("|").map((c) => c.trim());
const table = DOC.split("\n").filter((l) => l.startsWith("| **") || l.startsWith("| 对比维度"));
const ready = (extra: Partial<NerEngineStatusDto> = {}): NerEngineStatusDto => ({ state: "Ready", engineLabel: "规则 + 精细识别模型", requestedMode: "localLarge", activeMode: "localLarge", availableModes: ["ruleOnly", "localLite", "localLarge"], recommendedMode: "localLarge", systemMemoryGb: 24, ...extra });

test("对比表逐格等于公开基准", () => {
  assert.deepEqual(cells(table[0]), COMPARE_HEAD);
  const frozen = table.slice(1).filter((l) => !l.includes("|---"));
  const rows = COMPARE_ROWS();
  assert.equal(rows.length, frozen.length);
  rows.forEach((row, i) => {
    assert.deepEqual(row, cells(frozen[i]), `第 ${i + 1} 行`);
  });
  assert.deepEqual(rows[1].slice(2), ["**约 6 秒**（千字 ~0.65 秒）", "**约 13 秒**（千字 ~1.28 秒）"]);
  assert.deepEqual(rows[2].slice(2), ["**约 32 秒**", "**约 1 分钟**"]);
  assert.deepEqual(rows[3].slice(2), ["约 0.4 秒", "约 0.9 秒"]);
  assert.ok(MODE_INTROS[2].includes("扫描耗时约为均衡识别的 2 倍，额外占内存约 0.9 GB"));
  assert.ok(COMPARE_FOOTNOTE.includes("以实测 Windows 办公本（四线程 CPU）为参考"));
  assert.equal(INDUSTRIES.length, 5);
  assert.equal(industryRow(INDUSTRIES[0])[2], "协同覆盖 **71%**<br>漏网人名找回 **97%**（准确率 96%）");
  for (const r of rows.slice(6)) {
    for (const c of r.slice(1)) {
      assert.ok(!/\+\d+%|纯负|（精 /.test(c), `场景单元格不得出现增长比例、纯负或缩写精：${c}`);
    }
  }
});

test("隐私承诺、三档介绍、脚注与设置卡片文案逐字取自公开基准", () => {
  for (const s of [...PRIVACY_PROMISE, ...MODE_INTROS, COMPARE_FOOTNOTE, LOW_MEMORY_HINT]) assert.ok(DOC.includes(s), `公开基准里找不到：${s.slice(0, 30)}`);
  for (const { label, line } of Object.values(MODE_CARDS)) assert.ok(DOC.includes(`**\`${label}\`** — ${line}`), `卡片 ${label}`);
  // 公开说明不得包含内部备注。
  assert.ok(!/项 ?\d|内部备注|#\d{4,5}/.test(COMPARE_FOOTNOTE));
  assert.deepEqual(richLines("额外约 0.4 GB<br>最低 4–8 GB，**8 GB 多开流畅**"), [[["额外约 0.4 GB", false]], [["最低 4–8 GB，", false], ["8 GB 多开流畅", true]]]);
});

test("所选档：新字段优先，旧 personHints 开 = 本机推荐；加载期间实际档为规则也不改回仅用规则", () => {
  const loading = ready({ state: "Loading", engineLabel: "正在加载精细识别模型", activeMode: "ruleOnly" });
  assert.equal(selectedMode({ recognitionMode: "localLarge", personHints: true }, loading), "localLarge");
  assert.equal(selectedMode({ personHints: false }, loading), "ruleOnly");
  assert.equal(selectedMode({ personHints: true }, { state: "Ready", engineLabel: "规则识别 + 本地识别模型" }), "localLite");
  assert.equal(selectedMode({ personHints: true }, ready({ requestedMode: undefined, recommendedMode: "localLite" })), "localLite");
  assert.equal(cardState("localLarge", "localLarge", loading), "loading");
  assert.equal(cardState("localLite", "localLarge", loading), null);
});

test("缺模型置灰、低内存轻提示与降级标记", () => {
  const liteOnly = ready({ availableModes: ["ruleOnly", "localLite"], activeMode: "localLite", engineLabel: "规则 + 均衡识别模型", degradedReason: "所选本地模型缺失或校验失败，已自动回退到均衡识别模型。" });
  assert.equal(installed("localLarge", liteOnly), false);
  assert.equal(installed("localLite", liteOnly), true);
  assert.equal(installed("localLarge", { state: "Ready", engineLabel: "旧后端" }), true);
  assert.equal(cardState("localLarge", "localLarge", liteOnly), "fallback");
  assert.equal(lowMemory("localLarge", ready({ systemMemoryGb: 11 })), true);
  assert.equal(lowMemory("localLarge", ready({ systemMemoryGb: 12 })), false);
  assert.equal(lowMemory("localLarge", ready({ systemMemoryGb: null })), false);
  assert.equal(lowMemory("localLite", ready({ systemMemoryGb: 8 })), false);
});

test("顶栏状态点：激活档位、加载中与降级", () => {
  assert.deepEqual([engineStatus(ready()).short, engineStatus(ready()).dot], ["精细识别", "bg-emerald-500"]);
  const loading = engineStatus(ready({ state: "Loading", engineLabel: "正在加载均衡识别模型", activeMode: "ruleOnly" }));
  assert.equal(loading.short, "加载中…");
  assert.match(loading.tip, /正在加载均衡识别模型/);
  const fallback = engineStatus(ready({ activeMode: "localLite", engineLabel: "规则 + 均衡识别模型", degradedReason: "所选本地模型缺失或校验失败，已自动回退到均衡识别模型。" }));
  assert.deepEqual([fallback.short, fallback.dot], ["均衡识别", "bg-amber-500"]);
  assert.match(fallback.tip, /回退到均衡识别模型/);
  const chosen = engineStatus({ state: "RuleOnlyDegraded", engineLabel: "纯规则", requestedMode: "ruleOnly", activeMode: "ruleOnly" });
  assert.deepEqual([chosen.short, chosen.ruleOnly, chosen.dot], ["纯规则", true, "bg-ink-400"]);
});
