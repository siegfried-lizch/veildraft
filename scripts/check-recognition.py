"""Run the public fixtures against compiled evaluators. Send only text to each process."""
import json
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / "fixtures/eval"
EXT = ".exe" if os.name == "nt" else ""
RULE = ROOT / "target/release/examples" / ("ner_eval" + EXT)
MODEL = ROOT / "target/ner" / ("prompt_eval" + EXT)


def evaluate(rows, *args):
    data = "".join(json.dumps(row["text"], ensure_ascii=False) + "\n" for row in rows)
    proc = subprocess.run(args, input=data.encode(), stdout=subprocess.PIPE, check=True)
    output = [json.loads(line) for line in proc.stdout.splitlines()]
    if len(output) != len(rows):
        raise ValueError("评测结果缺行，请核查样本与推理程序")
    return output


def check(name, rows, total):
    result = evaluate(rows, RULE, "--mask")
    if sum(len(row["gold"]) for row in rows) != total:
        raise ValueError(f"{name} 标注总数变化，请恢复公开合成集")
    for i, (row, prediction) in enumerate(zip(rows, result)):
        spans = [s[:3] for s in prediction["spans"]]
        if sorted(row["gold"]) != sorted(spans):
            raise ValueError(f"{name} 第 {i + 1} 条识别区间或类别变化")
        if any(a < y and x < b for a, b, k in row["gold"] if k == "public"
               for x, y, _ in prediction["replaced"] or []):
            raise ValueError(f"{name} 第 {i + 1} 条公共机构误替")
    print(f"{name} {len(rows)} 条，规则 {total}/{total}，公共误替 0", flush=True)
    for mode in ("--lite", "--large"):
        screened = evaluate(rows, MODEL, "--rescreen", mode)
        hints = evaluate(rows, MODEL, "--six", mode)
        if screened != [p["spans"] for p in result] or any(hints):
            raise ValueError(f"{name} {mode} 复筛或六类提示偏离基准，请核查阈值和冲突处理")
        print(f"{mode} 复筛差异 0，新增及冲突提示 0", flush=True)


if __name__ == "__main__":
    for label, filename, n in [("E0", "synthetic.jsonl", 1277), ("E1", "e1.jsonl", 3880)]:
        check(label, [json.loads(line) for line in (FIXTURES / filename).read_bytes().splitlines()], n)
    sentences = (FIXTURES / "common.txt").read_text(encoding="utf8").splitlines()
    if len(sentences) != 186:
        raise ValueError("请恢复常用词压力集")
    check("常用词", [{"text": s, "gold": []} for s in sentences], 0)
