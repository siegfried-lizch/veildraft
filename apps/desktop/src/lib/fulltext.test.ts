import { test } from "node:test";
import assert from "node:assert/strict";
import type { ScanTextHighlightDto } from "../api/types.ts";
import { SELECTION_HINT, checkSelection, guessKind, segments } from "./fulltext.ts";

const hl = (start: number, end: number, extra: Partial<ScanTextHighlightDto> = {}): ScanTextHighlightDto => ({ start, end, original: "", tag: "[公司A]", state: "WillMask", ...extra });

test("高亮与搜索命中交叠时按全部边界切段，拼回原文不变", () => {
  const text = "甲方华星科技有限公司与启明签约";
  const segs = segments(text, [hl(2, 10)], [{ start: 4, end: 6 }, { start: 11, end: 13 }]);
  assert.equal(segs.map((s) => s.text).join(""), text);
  assert.deepEqual(segs.map((s) => [s.start, s.end, !!s.hl, s.match ?? -1]), [
    [0, 2, false, -1],
    [2, 4, true, -1],
    [4, 6, true, 0],
    [6, 10, true, -1],
    [10, 11, false, -1],
    [11, 13, false, 1],
    [13, 15, false, -1],
  ]);
  assert.deepEqual(segs.filter((s) => s.hlEnd).map((s) => s.end), [10], "代号小标签只挂在高亮最后一截");
});

test("UTF-16 区间：含代理对的正文按 JS 下标切段，越界区间被忽略", () => {
  const text = "𠀀公司A签约";
  const segs = segments(text, [hl(2, 5)], [{ start: 3, end: 99 }]);
  assert.equal(segs.map((s) => s.text).join(""), text);
  assert.equal(segs.find((s) => s.hl)?.text, "公司A");
});

test("划词合法性：去首尾空白校正偏移，跨行、超长、代号与纯标点被拒或忽略", () => {
  assert.deepEqual(checkSelection("  启明新能源 ", 10), { word: "启明新能源", start: 12, end: 17 });
  assert.deepEqual(checkSelection("第一段\n第二段", 0), { problem: SELECTION_HINT });
  assert.deepEqual(checkSelection("字".repeat(121), 0), { problem: SELECTION_HINT });
  assert.ok("problem" in (checkSelection("[公司A]", 0) ?? {}));
  assert.equal(checkSelection("，。", 0), null);
  assert.equal(checkSelection("   ", 0), null);
});

test("类别预选按常见后缀，猜不到沿用上次选择", () => {
  assert.equal(guessKind("启明新能源科技有限公司", "Person"), "Company");
  assert.equal(guessKind("合成市金融监管局", "Company"), "Organization");
  assert.equal(guessKind("合成市示例路1号", "Company"), "Address");
  assert.equal(guessKind("HT-2026-0018", "Company"), "Identifier");
  assert.equal(guessKind("幻星舟", "Person"), "Person");
  assert.equal(guessKind("星棠市", "Company"), "Region");
  assert.equal(guessKind("云岫经开区", "Company"), "Region");
  assert.equal(guessKind("合成市财政局", "Company"), "Organization");
});
