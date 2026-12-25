import { test } from "node:test";
import assert from "node:assert/strict";
import { TaskSlot } from "./task.ts";

test("连续取消后，两个旧任务都不能覆盖新任务", () => {
  const slot = new TaskSlot();
  for (const id of ["inspect", "restore"]) {
    slot.begin(id);
    assert.equal(slot.cancelled(id), false);
    slot.cancel(id);
    assert.equal(slot.cancelled(id), true);
  }
  slot.begin("scan");
  slot.cancel("inspect");
  assert.equal(slot.cancelled("inspect"), true);
  assert.equal(slot.cancelled("restore"), true);
  assert.equal(slot.cancelled("scan"), false);
});

test("从识别转入还原后，只有还原能更新界面", () => {
  const slot = new TaskSlot();
  slot.begin("inspect");
  slot.begin("restore");
  assert.equal(slot.cancelled("inspect"), true);
  assert.equal(slot.cancelled("restore"), false);
});
