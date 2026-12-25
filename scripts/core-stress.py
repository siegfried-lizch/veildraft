"""离线运行共享核心压力测试。每个尺寸独立进程，支持 macOS / Linux。"""
import argparse
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
GROUPS = ("docx", "xlsx", "pptx", "pdf", "csv", "utf16", "unicode_a", "unicode_b")


def build(mobile):
    args = ["cargo", "test", "--offline", "--locked", "--release", "-p", "veildraft-core",
            "--test", "core_stress", "--no-run", "--message-format=json-render-diagnostics"]
    if mobile:
        args.append("--no-default-features")
    output = subprocess.check_output(args, cwd=ROOT, text=True)
    return next(obj["executable"] for obj in map(json.loads, output.splitlines())
                if obj.get("executable") and obj["target"]["name"] == "core_stress")


def run(binary, name, timeout, budget=0, **values):
    env = {**os.environ, **{f"QA_{key}": str(v) for key, v in values.items()}}
    args = [binary, "--ignored", "--exact", name, "--nocapture"]
    with tempfile.TemporaryFile() as log, subprocess.Popen(
            args, cwd=ROOT, env=env, stdout=log, stderr=log) as child:
        deadline = time.monotonic() + timeout
        exceeded = False
        while True:
            pid, status, stats = os.wait4(child.pid, os.WNOHANG)
            if pid:
                child.returncode = os.waitstatus_to_exitcode(status)
                break
            if time.monotonic() > deadline:
                child.kill()
                child.wait()
                break
            if budget and not exceeded:
                # 仅观察测试子进程。采样有间隔，退出后再核对系统记录的峰值。
                sample = subprocess.run(["ps", "-o", "rss=", "-p", str(child.pid)],
                                        capture_output=True, text=True, timeout=3)
                if sample.stdout.strip() and int(sample.stdout) > budget * 1024:
                    child.kill()
                    exceeded = True
            time.sleep(0.025)
        log.seek(0)
        output = log.read().decode(errors="replace")
        if exceeded and child.returncode == -9:
            return f"BUDGET_STOP {values}", budget
        if child.returncode:
            raise SystemExit(f"{name} {values} 退出码 {child.returncode}，"
                             f"超时={not pid}\n{output[-1800:]}")
        peak = stats.ru_maxrss / (1048576 if sys.platform == "darwin" else 1024)
        line = next(line for line in output.splitlines()
                    if line.startswith(("PROFILE ", "CASES ")))
        if budget and peak > budget:
            line += " OVER_BUDGET"
        return line, round(peak, 2)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--first", type=int, default=0)
    parser.add_argument("--count", type=int, default=10000, help="每个种子各一次正常往返与一次变异")
    parser.add_argument("--mobile", action="store_true", help="关闭核心 PDF 特性，在宿主机运行")
    parser.add_argument("--skip-profile", action="store_true")
    parser.add_argument("--timeout", type=int, default=120, help="单个进程最长秒数")
    parser.add_argument("--budget-mib", type=int, default=0,
                        help="仅对性能样本模拟 RSS 预算，超过即停止该子进程，0 表示不限")
    args = parser.parse_args()
    if (sys.platform not in ("darwin", "linux") or args.first < 0 or args.count < 0
            or args.first + args.count > 2**63 or args.timeout < 1 or args.budget_mib < 0):
        parser.error("请使用 macOS/Linux、非负的种子与数量、正超时")
    binary = build(args.mobile)
    subprocess.run([binary, "--test-threads=1"], cwd=ROOT, check=True, timeout=args.timeout)
    totals = [0] * len(GROUPS)
    for first in range(args.first, args.first + args.count, 5000):
        count = min(5000, args.first + args.count - first)
        line, rss = run(binary, "campaign", args.timeout, FIRST=first, COUNT=count)
        counts = json.loads(line.split(" ", 3)[3])
        totals = [a + b for a, b in zip(totals, counts)]
        print(line, rss, "MiB", flush=True)
    print("变异往返", dict(zip(GROUPS, totals)), "拒绝导出", args.count - sum(totals), flush=True)
    if not args.skip_profile:
        print("PROFILE 类型 正文KiB 输入字节 检查ms 导出ms 还原ms RSS峰值MiB")
        for kind, sizes in [("txt", [64, 1024, 4096, 16384]),
                            ("docx", [64, 1024, 4096, 16384]),
                            ("mixed", [64, 1024]), ("dense", [16, 64])]:
            for size in sizes:
                print(*run(binary, "profile", args.timeout, args.budget_mib, PROFILE=kind, KIB=size), flush=True)


if __name__ == "__main__":
    main()
