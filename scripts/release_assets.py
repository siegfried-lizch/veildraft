"""Fetch pinned build inputs and verify the two native release archives."""
import argparse
from hashlib import sha256
from io import BytesIO
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from zipfile import ZipFile

from model_assets import MAC, WIN, ROOT, assets, manifest
from release_paths import checked_chunks

MODELS = "https://huggingface.co/siegfried-lizch/veildraft-ner-zh"
WHEELS = {
    WIN: ("25de5214923ce941a3523739d34a520aac30f21e631de53bba9174dc9c004435",
          "c0/b4/569d298f9fc4d286c11c45e85d9ffa9e877af12ace98af8cab52396e8f46/"
          "onnxruntime-1.23.2-cp312-cp312-win_amd64.whl"),
    MAC: ("b8f029a6b98d3cf5be564d52802bb50a8489ab73409fa9db0bf583eabb7c2321",
          "1b/9e/f748cd64161213adeef83d0cb16cb8ace1e62fa501033acdd9f9341fff57/"
          "onnxruntime-1.23.2-cp312-cp312-macosx_13_0_arm64.whl"),
}


def download(url, digest):
    with TemporaryDirectory() as tmp:
        path = Path(tmp) / "download"
        subprocess.run(["curl", "-qfsSL", "--proto", "=https", "--retry", "3",
                        "--max-time", "600", "-o", str(path), url], check=True)
        data = path.read_bytes()
    if sha256(data).hexdigest() != digest:
        raise SystemExit("下载摘要不符 " + url)
    return data


def prepare(directory, runtime):
    pins = manifest()
    directory.mkdir(parents=True, exist_ok=False)
    # Both platforms ship the original CRLF license files pinned from the Windows wheel.
    for platform in dict.fromkeys((WIN, runtime)):
        digest, suffix = WHEELS[platform]
        wheel = download("https://files.pythonhosted.org/packages/" + suffix, digest)
        with ZipFile(BytesIO(wheel)) as archive:
            names = ["capi/" + runtime] if platform == runtime else []
            if platform == WIN:
                names.extend(["LICENSE", "ThirdPartyNotices.txt"])
            for member in names:
                name = Path(member).name
                data = archive.read("onnxruntime/" + member)
                if sha256(data).hexdigest() != pins[name]:
                    raise SystemExit("运行库摘要不符 " + name)
                (directory / name).write_bytes(data)
    for name, digest in pins.items():
        if "/" in name:
            dest = directory / name
            dest.parent.mkdir(exist_ok=True)
            dest.write_bytes(download(MODELS + "/resolve/main/" + name, digest))
    assets(directory, runtime)


def inspect_archive(path, runtime, *, mac_signed_hashes=None):
    prefix = "" if runtime == WIN else "VeilDraft.app/Contents/Resources/"
    required = {prefix + "LICENSE", prefix + "THIRD_PARTY_NOTICES"}
    if runtime == WIN:
        required.update({"VeilDraft.exe", "pdfium.dll", "portable.flag"})
    else:
        required.update({prefix + "libpdfium.dylib", prefix + "icon.icns",
                         "VeilDraft.app/Contents/Info.plist", "VeilDraft.app/Contents/MacOS/veildraft",
                         "VeilDraft.app/Contents/_CodeSignature/CodeResources"})
    pins = manifest()
    expected = {}
    for name, digest in pins.items():
        if name in (MAC, WIN) and name != runtime:
            continue
        if name in ("LICENSE", "ThirdPartyNotices.txt"):
            name = "ONNXRuntime-" + name
        expected[prefix + "ner/" + name] = digest
    expected[prefix + "ner/DATA_PROVENANCE.md"] = sha256((ROOT / "DATA_PROVENANCE.md").read_bytes()).hexdigest()
    # 仅本机签名流程传入刚签过的副本摘要。普通发行校验始终使用上游原件摘要。
    if mac_signed_hashes is not None:
        if runtime != MAC:
            raise ValueError("签后摘要仅适用于 macOS")
        pdfium, ort = mac_signed_hashes
        expected[prefix + "libpdfium.dylib"] = pdfium
        expected[prefix + "ner/" + MAC] = ort
    with ZipFile(path) as archive:
        files = [entry.filename for entry in archive.infolist() if not entry.is_dir()]
        if len(files) != len(set(files)) or set(files) != required | expected.keys():
            raise SystemExit("压缩包缺少必要文件或含额外文件")
        sums = {}
        for name in sorted(files):
            with archive.open(name) as stream:
                digest = sha256()
                for chunk in checked_chunks(stream, name):
                    digest.update(chunk)
                sums[name] = digest.hexdigest()
                if name in expected and sums[name] != expected[name]:
                    raise SystemExit("包内组件摘要不符 " + name)
    return "".join(f"{digest}  {name}\n" for name, digest in sums.items())


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("platform", choices=["Windows", "macOS"])
    parser.add_argument("operation", choices=["fetch", "verify"])
    parser.add_argument("path", type=Path)
    args = parser.parse_args()
    runtime = WIN if args.platform == "Windows" else MAC
    if args.operation == "verify":
        output = args.path.with_name(args.platform + "-SHA256SUMS")
        output.write_bytes(inspect_archive(args.path, runtime).encode("utf8"))
    else:
        prepare(args.path, runtime)
