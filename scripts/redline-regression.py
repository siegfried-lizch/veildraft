"""逐类执行 导出安全检查。返回 1 表示有红灯，2 表示运行环境或用例清单不完整。"""
import os
from pathlib import Path
import re
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "target" / "office_cases"
GROUPS = (
    "s01", "s02", "s04", "s05", "s06", "s07", "s08", "s09",
    "s10", "s11", "s12", "s16", "fig1+fig2", "fig3", "fig4", "fig5",
    *(f"m{i:02}" for i in range(1, 11)),
)
CONTROLS = {"controls", "m07_sst_mask_control", "m08_block_control"}


def collect(label, args, expected, ui=False):
    path = OUT / (label + ".log")
    with path.open("w") as log:
        result = subprocess.run(args, cwd=ROOT, stdout=log, stderr=subprocess.STDOUT)
    data = path.read_text()
    if ui:
        rows = [(name, status == "ok") for status, name in
                re.findall(r"^(not ok|ok) \d+ - (.+)$", data, re.M)]
        if re.search("error: 等待超时|error: .*需唯一定位|name: '(?!AssertionError)", data):
            raise RuntimeError(f"界面测试运行异常，检查 {path}")
    else:
        rows = [(name, status == "ok") for name, status in
                re.findall(r"^test (\w+) \.\.\. (ok|FAILED)$", data, re.M)]
    if len(rows) != expected or result.returncode != (0 if all(ok for _, ok in rows) else (1 if ui else 101)):
        raise RuntimeError(f"期望 {expected} 项，实际 {len(rows)} 项，检查 {path}")
    return rows


def baseline():
    lib = Path(os.environ.get("VEILDRAFT_TEST_PDFIUM", ""))
    if not lib.is_absolute() or not lib.is_file():
        raise RuntimeError("请将 VEILDRAFT_TEST_PDFIUM 指向已核验的本机 PDFium 绝对路径")
    OUT.mkdir(parents=True, exist_ok=True)
    rows = []
    for package, target, size in [("veildraft-core", "office_cases_red", 39), ("veildraft", "office_cases_errors", 3)]:
        rows += collect(target, ["cargo", "test", "--offline", "-p", package, "--test", target, "--", "--include-ignored"], size)
    rows += collect("ui", ["node", "--test", "--test-reporter=tap", "apps/desktop/scripts/redline-regression.mjs"], 10, True)
    if {name for name, ok in rows if ok and name in CONTROLS} != CONTROLS:
        raise RuntimeError("对照用例未通过，请先检查输入与测试环境")
    groups = {group: [] for group in GROUPS}
    for name, ok in rows:
        if name.startswith("invariant_"):
            if not ok:
                raise RuntimeError(f"核心不变量失败 {name}")
            continue
        if name not in CONTROLS:
            group, = [g for g in groups if name.startswith(tuple(g.split("+")))]
            groups[group].append(ok)
    red = 0
    for group, states in groups.items():
        if not states:
            raise RuntimeError(f"缺少 {group}")
        red += not all(states)
        print(f"{group:10} {states.count(False)}/{len(states)} 红")
    print(f"{red}/26 类红灯，{sum(not ok for _, ok in rows)} 个失败断言，3 个对照通过。详情见 {OUT}")
    return int(red > 0)


if __name__ == "__main__":
    try:
        sys.exit(baseline())
    except (OSError, RuntimeError, ValueError) as err:
        print(err, file=sys.stderr)
        sys.exit(2)
