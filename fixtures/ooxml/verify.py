"""独立验证合成对照文件。可传本地 XSD 目录，校验时禁止联网。"""
from decimal import Decimal as D, getcontext
from pathlib import Path
import posixpath
import subprocess
import sys
from xml.etree import ElementTree as ET
from zipfile import ZipFile

HERE = Path(__file__).resolve().parent
OUTPUT = HERE.parents[1] / "target" / "office"
SCHEMA = {
    "[Content_Types].xml": "opc-contentTypes",
    "docProps/core.xml": "opc-coreProperties",
    "docProps/custom.xml": "shared-documentPropertiesCustom",
    "docProps/app.xml": "shared-documentPropertiesExtended",
    "xl/charts/chart1.xml": "dml-chart",
    "xl/drawings/drawing1.xml": "dml-spreadsheetDrawing",
}


def validate(path, schema):
    with ZipFile(path) as z:
        names = set(z.namelist())
        if len(names) != len(z.infolist()) or z.testzip():
            raise ValueError(f"{path} 目录或 CRC 异常")
        for name in sorted(names):
            content = z.read(name)
            node = ET.fromstring(content)
            kind = SCHEMA.get(name, "wml" if name.startswith("word/") else "sml")
            if name.endswith(".rels"):
                kind = "opc-relationships"
                ids = set()
                for r in node:
                    folder = posixpath.dirname(posixpath.dirname(name))
                    target = posixpath.normpath(posixpath.join(folder, r.attrib["Target"]))
                    if r.attrib["Id"] in ids or target not in names or r.get("TargetMode") == "External":
                        raise ValueError(f"关系异常 {name} → {target}")
                    ids.add(r.attrib["Id"])
            if schema:
                subprocess.run(["xmllint", "--nonet", "--schema", schema / (kind + ".xsd"),
                                "--noout", "-"], input=content, check=True)
        print(path.name, len(names), "个部件")


def root(function):
    lo, hi = D(0), D(1)
    for _ in range(120):
        mid = (lo + hi) / 2
        if function(mid) > 0:
            lo = mid
        else:
            hi = mid
    return (lo + hi) / 2


def references():
    # 合成无量纲序列。用现值方程和二分法独立校验，日期差含闰日。
    getcontext().prec = 40
    q = D("1.05")
    factor = (1 - q ** -10) / (q - 1)
    payment = -100 / factor

    def npv(rate, period):
        return -100 + 60 / (1 + rate) + 60 / (1 + rate) ** period

    def annuity(rate):
        return 15 * (1 - (1 + rate) ** -10) / rate - 100

    days = D(731) / 365
    return [
        D(93220), npv(D("0.1"), 2), root(lambda r: npv(r, 2)),
        npv(D("0.1"), days), root(lambda r: npv(r, days)), payment,
        10 * factor, 10 * (q ** 10 - 1) / (q - 1), root(annuity),
        D("1.5").ln() / q.ln(), D("1.26").sqrt() - 1, D(-5), payment + 5,
    ]


def formulas(path):
    with ZipFile(path) as z:
        root_node = ET.fromstring(z.read("xl/worksheets/sheet2.xml"))
        return [(c.get("r"), c.findtext("{*}f"), c.findtext("{*}v"))
                for c in root_node.iterfind(".//{*}c") if c.find("{*}f") is not None]


if __name__ == "__main__":
    subprocess.run(["cargo", "test", "--offline", "--locked", "-p", "veildraft-core", "--test", "office_parts", "write_office_controls", "--", "--ignored"], cwd=HERE.parents[1], check=True)
    xsd = Path(sys.argv[1]) if len(sys.argv) > 1 else None
    original = HERE / "synthetic.xlsx"
    s1, s2 = OUTPUT / "cleared.xlsx", OUTPUT / "computed.xlsx"
    for path in [HERE / "synthetic.docx", OUTPUT / "masked.docx", original, s1, s2]:
        validate(path, xsd)
    baseline, empty, filled = map(formulas, (original, s1, s2))
    expected = references()
    if not len(baseline) == len(empty) == len(filled) == len(expected):
        raise ValueError("公式计数发生变化")
    for before, cleared, after, ref in zip(baseline, empty, filled, expected):
        if before[:2] != cleared[:2] or before[:2] != after[:2] or cleared[2] is not None:
            raise ValueError(f"公式或清缓存异常 {before[0]}")
        delta = abs(D(after[2]) - ref)
        print(after[0], after[1].split("(")[0], after[2], f"误差 {delta:.3E}")
        if not delta.is_finite() or delta > D("1e-8"):
            raise ValueError(f"超出误差 {after[0]}")
