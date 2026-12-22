"""Verify model files against repository pins and stage only distributable assets."""
import argparse
from hashlib import sha256
from pathlib import Path
import json
import re

ROOT = Path(__file__).resolve().parents[1]
NER = ROOT / "crates/veildraft-ner"
MAC = "libonnxruntime.1.23.2.dylib"
WIN = "onnxruntime.dll"
MODES = ("base-int8", "large-int8")
EXPECTED = {"LICENSE", "ThirdPartyNotices.txt", WIN, MAC} | {
    f"{mode}/{file}" for mode in MODES for file in ("int8.onnx", "tokenizer.json", "manifest.json")
}


def manifest():
    lines = (NER / "SHA256SUMS").read_text(encoding="utf8").splitlines()
    doc = (ROOT / "DATA_PROVENANCE.md").read_text(encoding="utf8").splitlines()
    if len(lines) != len(EXPECTED) or any(
        not re.fullmatch(r"[a-f0-9]{64}  [\w./-]+", line) or line not in doc for line in lines
    ):
        raise SystemExit("请同步组件指纹与 DATA_PROVENANCE.md")
    pins = {line[66:]: line[:64] for line in lines}
    if pins.keys() != EXPECTED:
        raise SystemExit("组件清单缺项或包含额外文件")
    notices = (ROOT / "THIRD_PARTY_NOTICES").read_text(encoding="utf8")
    for label in ("HFL chinese-roberta-wwm-ext ", "HFL chinese-roberta-wwm-ext-large ",
                  "tokenizers 0.21.4", "ort-sys 2.0.0-rc.10",
                  "Microsoft ONNX Runtime 1.23.2 CPU", "ThirdPartyNotices.txt",
                  "https://github.com/eigen-mirror/eigen/tree/1d8b82b07408"):
        if label not in notices:
            raise SystemExit("请补齐组件声明 " + label)
    for mode in MODES:
        filename = mode + "/manifest.json"
        data = (NER / filename).read_bytes()
        spec = json.loads(data)
        digests = {f: pins[mode + "/" + f] for f in ("int8.onnx", "tokenizer.json")}
        if (sha256(data).hexdigest() != pins[filename] or spec["sha256"] != digests
                or spec["name"] != "veildraft-ner-zh-" + mode or spec["window"] != 128):
            raise SystemExit("请核查模型名称、窗口和文件指纹 " + mode)
    return pins


def assets(source, runtime):
    if source.is_symlink() or runtime not in (WIN, MAC):
        raise SystemExit("请使用真实组件目录和受支持的平台")
    files = {}
    for name, digest in manifest().items():
        if name in (MAC, WIN) and name != runtime:
            continue
        path = source / name
        if path.is_symlink() or path.parent.is_symlink() or not path.is_file():
            raise SystemExit("组件缺失或存在链接 " + name)
        data = path.read_bytes()
        if sha256(data).hexdigest() != digest:
            raise SystemExit("组件指纹不匹配 " + name)
        if name == "ThirdPartyNotices.txt":
            # Compare the full Eigen section against the hash-verified ORT distribution.
            upstream = data.decode("utf8").replace("\r\n", "\n")
            eigen = next((part.strip() for part in upstream.split("\n_____\n")
                          if part.strip().startswith("Eigen\n\nMPL v2.0\n")), None)
            if not eigen or eigen not in (ROOT / "THIRD_PARTY_NOTICES").read_text(encoding="utf8"):
                raise SystemExit("请完整保留 ONNX Runtime 随附的 Eigen 许可声明")
        if name in ("LICENSE", "ThirdPartyNotices.txt"):
            name = "ONNXRuntime-" + name
        files[name] = data
    files["DATA_PROVENANCE.md"] = (ROOT / "DATA_PROVENANCE.md").read_bytes()
    return files


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--mac", type=Path)
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    if bool(args.mac) != bool(args.output):
        parser.error("--mac 和 --output 需同时指定")
    if args.mac:
        for filename, content in assets(args.mac, MAC).items():
            dest = args.output / filename
            dest.parent.mkdir(parents=True, exist_ok=True)
            if args.output.is_symlink() or dest.parent.is_symlink():
                raise SystemExit("不接受链接目录")
            with dest.open("xb") as f:
                f.write(content)
    else:
        manifest()
