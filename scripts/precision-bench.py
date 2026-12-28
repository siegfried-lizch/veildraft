#!/usr/bin/env python3
"""在隔离副本中比较本地两个版本。默认每格式四对进程，各做一次冷启动和一次热复跑。"""
import argparse
from hashlib import sha256
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

ROOT = Path(__file__).resolve().parents[1]
LAB = ROOT / "target" / "precision"
HARNESS = ROOT / "scripts" / "precision"
FORMATS = ("txt", "docx", "xlsx", "pptx", "pdf")
BASE = "4500d76e0207"
COMPARE = ("source", "recognition", "masked", "tp", "fp", "fn", "windows", "fragments", "chars")
SIDES = ("before", "after")


def run(*args, **kwargs):
    return subprocess.check_output(args, cwd=ROOT, **kwargs)


def build(rev, side):
    # 不切换检出，不共享两侧的 Cargo 产物，临时源码退出时清理。
    tree = run("git", "rev-parse", "--verify", "--end-of-options", rev+"^{commit}").strip().decode()
    dest = LAB / side
    dest.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=dest) as tmp:
        snapshot = Path(tmp)
        archive = run("git", "archive", tree)
        subprocess.run(["tar", "-xf", "-", "-C", tmp], input=archive, check=True)
        package = snapshot / "crates/veildraft-ner"
        measure = (HARNESS / "measure.rs").read_text(encoding="utf8")
        # 旧版逐片段预测。新接口仅延长完整窗口缓存的借用期，和应用保持一致。
        if "fn batch_predictor(" not in (snapshot / "crates/veildraft-core/src/ner.rs").read_text(encoding="utf8"):
            measure = measure.replace("let mut predict_batch = model.batch_predictor();", "")
            measure = measure.replace("predict_batch(text,", "model.predict(text,").replace("drop(predict_batch);", "")
        (package / "examples/precision_bench.rs").write_text(measure, encoding="utf8")
        source = package / "src/lib.rs"
        code = source.read_text(encoding="utf8")
        # 仅在两侧的 ORT 调用外侧加同一对计时点。包含输入张量封装。
        before = "        let output = session\n"
        after = "        let (_, scores) = output[0]"
        if code.count(before) != 1 or code.count(after) != 1:
            raise RuntimeError("推理入口变化，请复核测量位置")
        code = code.replace(before, "        let tick = std::time::Instant::now();\n" + before)
        code = code.replace(after, """
        ORT_NS.fetch_add(tick.elapsed().as_nanos() as u64, Ordering::Relaxed);
        CALLS.fetch_add(1, Ordering::Relaxed);
""" + after)
        source.write_text(code + "\n" + (HARNESS / "profile.rs").read_text(encoding="utf8"), encoding="utf8")
        subprocess.run(["cargo", "build", "--offline", "--locked", "--release", "-q",
                        "-p", "veildraft-ner", "--features", "veildraft-core/pdf",
                        "--example", "precision_bench"], cwd=tmp,
                       env={**os.environ, "CARGO_TARGET_DIR": str(dest)}, check=True)
    binary = dest / "release/examples" / ("precision_bench.exe" if os.name == "nt" else "precision_bench")
    return tree, binary


def clause(i):
    topics = (
        "办公室汇总年度预算执行情况，按规定公开办理进展。",
        "主承销商核验本次发行条件，逐笔说明资金用途。",
        "原告提供买卖合同及送达回证，双方交换书面证据。",
        "审计组核对账面余额及纳税凭证，查明差异原因。",
        "债券持有人会议审议本期兑付方案及风险处置措施。")
    start = f"第{i:03d}条。甲方：星涧制造有限公司。经办人：林若弦。按照中国人民银行的相关规定，"
    tail = "复核附件及决议原件，保存核对记录，后续进度按月汇总并报送，相关资料应当完整归档，履行内部审批程序。"
    result = (start + topics[i % len(topics)] + tail)[:99] + "。"
    if len(result) != 100:
        raise RuntimeError("条款长度异常")
    return result


def synthetic_pdf(rows):
    # 每页二十五条，每条两行。显式 ToUnicode，逐个映射本次使用的字符。
    def stream(data):
        return f"<< /Length {len(data)} >>\nstream\n{data}\nendstream"

    mapping = [f"<{ord(c):04X}> <{ord(c):04X}>" for c in sorted(set("".join(rows)))]
    cmap = ["/CIDInit /ProcSet findresource begin 12 dict begin begincmap",
            "/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def",
            "/CMapName /Synthetic def /CMapType 2 def",
            "1 begincodespacerange <0000> <FFFF> endcodespacerange"]
    for i in range(0, len(mapping), 80):
        part = mapping[i:i+80]
        cmap.extend([f"{len(part)} beginbfchar", *part, "endbfchar"])
    cmap.append("endcmap CMapName currentdict /CMap defineresource pop end end")
    objects = ["<< /Type /Catalog /Pages 2 0 R >>", "",
               "<< /Type /Font /Subtype /Type0 /BaseFont /STSong-Light /Encoding /UniGB-UCS2-H "
               "/DescendantFonts [4 0 R] /ToUnicode 5 0 R >>",
               "<< /Type /Font /Subtype /CIDFontType0 /BaseFont /STSong-Light /DW 1000 "
               "/CIDSystemInfo << /Registry (Adobe) /Ordering (GB1) /Supplement 4 >> >>",
               stream("\n".join(cmap))]
    kids = []
    for i in range(0, len(rows), 25):
        index = 1 + len(objects)
        kids.append(f"{index} 0 R")
        lines = ["BT /F1 10 Tf 14 TL 36 790 Td"]
        for row in rows[i:i+25]:
            for line in (row[:50], row[50:]):
                lines.append("<" + line.encode("utf-16be").hex() + "> Tj T*")
        objects.extend(["<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] "
                        "/Resources << /Font << /F1 3 0 R >> >> "
                        f"/Contents {index+1} 0 R >>", stream("\n".join(lines + ["ET"]))])
    objects[1] = f"<< /Type /Pages /Count {len(kids)} /Kids [{' '.join(kids)}] >>"
    data = bytearray(b"%PDF-1.5\n")
    offsets = []
    for i, obj in enumerate(objects, 1):
        offsets.append(f"{len(data):010d} 00000 n \n")
        data.extend(f"{i} 0 obj\n{obj}\nendobj\n".encode("ascii"))
    end = len(data)
    size = len(objects) + 1
    data.extend((f"xref\n0 {size}\n0000000000 65535 f \n" + "".join(offsets) +
                 f"trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{end}\n%%EOF\n").encode("ascii"))
    return data


def generate(kind, rows):
    path = LAB / f"synthetic.{kind}"
    if kind == "txt":
        path.write_bytes("".join(rows).encode())
    elif kind == "pdf":
        path.write_bytes(synthetic_pdf(rows))
    else:
        blocks = ["".join(rows[i:i+5]) for i in range(0, len(rows), 5)]
        if kind == "docx":
            target, marker = "word/document.xml", "<w:sectPr>"
            body = "".join(f"<w:tr><w:tc><w:tcPr><w:gridSpan w:val=\"2\"/></w:tcPr><w:p>"
                           f"<w:r><w:t>{s[:11]}</w:t></w:r><w:r><w:t>{s[11:]}</w:t></w:r>"
                           "</w:p></w:tc></w:tr>" for s in blocks)
            body = "<w:tbl><w:tblGrid><w:gridCol/><w:gridCol/></w:tblGrid>"+body+"</w:tbl>"
        if kind == "xlsx":
            target, marker = "xl/worksheets/sheet1.xml", "</sheetData>"
            body = "".join(f'<row r="{i}"><c r="AA{i}" t="inlineStr"><is><r><t>{s[:11]}</t></r>'
                           f"<r><t>{s[11:]}</t></r></is></c></row>" for i, s in enumerate(blocks, 5))
        if kind == "pptx":
            target, marker = "ppt/slides/slide1.xml", "</p:spTree>"
            body = "".join("<p:sp><p:txBody><a:bodyPr/><a:p>"
                           f"<a:r><a:t>{s[:11]}</a:t></a:r><a:r><a:t>{s[11:]}</a:t></a:r>"
                           "</a:p></p:txBody></p:sp>" for s in blocks)
            body = "<p:grpSp><p:grpSpPr/>"+body+"</p:grpSp>"
        with ZipFile(ROOT / "fixtures/ooxml" / path.name) as src, ZipFile(path, "w") as dst:
            for name in src.namelist():
                data = src.read(name)
                if name == target:
                    if marker.encode() not in data:
                        raise ValueError("载体结构变化")
                    data = data.replace(marker.encode(), (body + marker).encode(), 1)
                dst.writestr(ZipInfo(name), data, compress_type=ZIP_DEFLATED)
    return path


def benchmark(args):
    LAB.mkdir(parents=True, exist_ok=True)
    os.environ.setdefault("VEILDRAFT_TEST_NER", str(ROOT / "target/ner"))
    pdf = Path(os.environ.get("VEILDRAFT_TEST_PDFIUM", ROOT / "target/pdfium" /
                             ("pdfium.dll" if os.name == "nt" else "libpdfium.dylib")))
    if "pdf" in args.formats:
        expected = ("42d87f68957d745ce9377dfb1d8d63691e19082a7ec29ff421d22779d3142b29" if os.name == "nt"
                    else "5574cd4164a1317bc6b2f3168a4f433ca84561aa1b33f570422ce20f199d3765")
        if not pdf.is_absolute() or pdf.is_symlink() or sha256(pdf.read_bytes()).hexdigest() != expected:
            raise RuntimeError("缺少匹配的本地 PDFium")
        os.environ["VEILDRAFT_TEST_PDFIUM"] = str(pdf)

    def row(i):
        # 每组首尾条款带独立编号，中间可选择重复的标准条款。整段始终不同。
        return clause(i % 5 if args.mixed and i % 5 in (1, 2, 3) else i)

    rows = [row(i) for i in range(10 if args.smoke else 500)]
    paths = {k: generate(k, rows) for k in args.formats}
    builds = {s: build(r, s) for s, r in (("before", args.base), ("after", args.candidate))}
    controls = {}
    name = "smoke" if args.smoke else "runs"
    log = LAB / (name + ("-mixed" if args.mixed else "") + ".jsonl")
    with log.open("w", encoding="utf8") as out:
        for rep in range(1 if args.smoke else args.rounds):
            for j, (kind, path) in enumerate(paths.items()):
                order = list(builds)
                if (rep+j) % 2:
                    order.reverse()
                for side in order:
                    tree, binary = builds[side]
                    load = os.getloadavg()[0] if hasattr(os, "getloadavg") else None
                    result = run(str(binary), str(path), str(len(rows)), timeout=1800)
                    pair = [json.loads(line) for line in result.splitlines()]
                    if [r["cold"] for r in pair] != [True, False]:
                        raise RuntimeError("冷热测量缺失")
                    for r in pair:
                        key = tuple(r[k] for k in COMPARE)
                        if controls.setdefault(kind, key) != key:
                            raise RuntimeError(f"{kind} 输入、窗口、预测、命中、提示或替换不一致")
                        r.update(side=side, rev=tree, kind=kind, rep=rep, load=load, mixed=args.mixed)
                        print(json.dumps(r), file=out, flush=True)
                    print(kind, rep+1, side, *(round(r["ms"], 1) for r in pair), flush=True)
    print("逐轮识别、替换与还原一致", log.relative_to(ROOT))
    summarize(args, [log])


def summarize(args, logs):
    # 独立复测可合并原始耗时。任何缺轮、重复文件、输入或版本偏离都拒绝。
    samples, controls, seen = [], {}, set()
    for log in logs:
        data = log.read_bytes()
        stamp = sha256(data).digest()
        if stamp in seen:
            raise ValueError("同一份基准记录不能重复计入")
        seen.add(stamp)
        rows = [json.loads(line) for line in data.splitlines()]
        rounds, extra = divmod(len(rows), 4 * len(args.formats))
        valid_rounds = rounds == 1 if args.smoke else rounds >= 3
        if extra or not valid_rounds:
            raise ValueError("记录不完整或轮次不足")
        expected = {(i, k, s, c) for i in range(rounds) for k in args.formats
                    for s in SIDES for c in (True, False)}
        if expected != {(r["rep"], r["kind"], r["side"], r["cold"]) for r in rows}:
            raise ValueError("记录中的格式、轮次或冷热配对不完整")
        for r in rows:
            for k, value in [(r["kind"], tuple(r[key] for key in COMPARE)), (r["side"], r["rev"])]:
                if controls.setdefault(k, value) != value:
                    raise ValueError("两组测量的输入、结果或版本不一致")
            if ((r["tp"], r["fp"], r["fn"]) != (30 if args.smoke else 1500, 0, 0)
                    or r["mixed"] != args.mixed or not 0 < r["ort_calls"] <= r["windows"]
                    or (not args.mixed and r["ort_calls"] != r["windows"])
                    or not math.isfinite(r["ms"]) or not 0 < r["ort_ms"] <= r["ms"]):
                raise ValueError("记录的样本类型、标注、耗时或模型调用数异常")
        samples.extend(rows)
    ok = True
    print(f"合计每格式 {len(samples)//(4*len(args.formats))} 轮")
    for kind in args.formats:
        for cold in (True, False):
            left, right = [statistics.median(r["ms"] for r in samples
                            if (r["kind"], r["cold"], r["side"]) == (kind, cold, side))
                           for side in SIDES]
            print(kind, "冷" if cold else "热", f"{left:.1f} → {right:.1f} ms，缩短 {100*(1-right/left):.1f}%")
            ok &= right < left
    if not args.smoke and not ok:
        sys.exit("有格式的耗时中位数未改善，请检查原始记录")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", default=BASE)
    parser.add_argument("--candidate", default="HEAD", help="已提交的待测版本")
    parser.add_argument("--smoke", action="store_true", help="用短样本验证环境，不作性能判断")
    parser.add_argument("--formats", nargs="+", choices=FORMATS, default=FORMATS)
    parser.add_argument("--rounds", type=int, default=4)
    parser.add_argument("--summarize", type=Path, nargs="+", help="另行核对并汇总同版本同输入的完整记录")
    parser.add_argument("--mixed", action="store_true", help="另测含相同标准条款、不同片段的正文")
    opts = parser.parse_args()
    if opts.rounds < 3:
        parser.error("正式测量至少需要三轮")
    if len(set(opts.formats)) != len(opts.formats):
        parser.error("格式不可重复")
    if opts.summarize:
        summarize(opts, opts.summarize)
    else:
        benchmark(opts)
