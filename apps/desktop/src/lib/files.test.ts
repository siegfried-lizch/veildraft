import { test } from "node:test";
import assert from "node:assert/strict";
import type { ScanFolderResponse } from "../api/types.ts";
import { batchLimitText, formatGroups, mayBeFolder, pickedFiles, relDir, siblingName, unsupportedError } from "./files.ts";

const f = (relativePath: string, format: ScanFolderResponse["files"][number]["format"], sizeBytes = 1024) => ({ path: `/r/${relativePath}`, fileName: relativePath.split("/").pop()!, relativePath, format, sizeBytes });

test("拖入路径：无扩展名或未知扩展名的交给文件夹扫描，常见文件直接处理", () => {
  assert.equal(mayBeFolder(["/a/2026尽调底稿"]), true);
  assert.equal(mayBeFolder(["/a/v1.0 底稿"]), true);
  assert.equal(mayBeFolder(["/a/合同.docx", "/a/表.CSV", "/a/旧.ppt", "/a/图.png"]), false);
});

test("旧版或带宏演示文稿单独说明，其余格式给出统一支持清单", () => {
  assert.equal(unsupportedError(["/a/b.ppt", "/a/c.pptm"]).title, "不支持旧版或带宏的演示文稿");
  const e = unsupportedError(["/a/b.ppt", "/a/c.zip"]);
  assert.equal(e.title, "这些文件格式暂不支持");
  assert.ok(e.message.includes(".pptx、.csv"));
});

test("格式筛选：txt 与 md 合为纯文本一组，按勾选组取文件并按相对路径排序", () => {
  const scan = { files: [f("b/合同.docx", "docx"), f("a/表.csv", "csv"), f("说明.md", "md"), f("备注.txt", "txt"), f("a/汇报.pptx", "pptx", 2048)] };
  assert.deepEqual(formatGroups(scan).map((g) => `${g.label}${g.n}`), ["Word1", "PPT (.pptx)1", "表格 (.csv)1", "纯文本2"]);
  assert.deepEqual(pickedFiles(scan, new Set(["docx", "csv", "pptx"])).map((x) => x.relativePath), ["a/表.csv", "a/汇报.pptx", "b/合同.docx"]);
  assert.deepEqual(pickedFiles(scan, new Set()), []);
});

test("相对目录与默认输出根目录名", () => {
  assert.equal(relDir("01-主协议/附件/合同.docx"), "01-主协议/附件/");
  assert.equal(relDir("合同.docx"), "");
  assert.equal(relDir(undefined), "");
  assert.equal(siblingName("/Users/demo/2026尽调底稿/", "脱敏"), "2026尽调底稿_脱敏");
  assert.equal(siblingName("C:\\work\\底稿", "还原"), "底稿_还原");
});

test("超出单批上限说明带当前数量与体积", () => {
  const files = Array.from({ length: 230 }, (_, i) => f(`${i}.docx`, "docx", 3 * 1024 * 1024));
  assert.ok(batchLimitText(files, { maxFiles: 200, maxTotalBytes: 512 << 20, maxFileBytes: 128 << 20, maxDepth: 16 }).includes("单批最多处理 200 份文件且总大小不超过 512 MB（当前选中 230 份，约 690 MB）"));
});
