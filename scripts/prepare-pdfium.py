"""仅构建机使用。提取固定版本的独立 PDFium 动态库，不安装或执行 wheel。"""
import hashlib
from pathlib import Path
import platform
import subprocess
import sys
from zipfile import ZipFile

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "target/pdfium"
LIBS = {
    "win": ("pdfium.dll", "42d87f68957d745ce9377dfb1d8d63691e19082a7ec29ff421d22779d3142b29",
            "74d1bace34fb01c660d0b64344d5a4b7d276942b7c6623c88ab59ea21c5acfbd",
            "fe/7f/8aa446529fa14523e5c18f89e823afc95526689f76a75efe68a82a10d850/pypdfium2-5.15.2-py3-none-win_amd64.whl"),
    "arm64": ("libpdfium.dylib", "5574cd4164a1317bc6b2f3168a4f433ca84561aa1b33f570422ce20f199d3765",
              "e71fe832e94421ac3c28d6a6ed4a9e61f22417089652d339f391c4ffc2a44c35",
              "e7/bb/bf88a781a53c905022b25b2d1fb742c908f86b8076403471f626cc41a508/pypdfium2-5.15.2-py3-none-macosx_13_0_arm64.whl"),
}


def prepare(target):
    name, digest, wheel_digest, url = LIBS[target]
    OUT.mkdir(exist_ok=True, parents=True)
    lib = OUT / name
    if not lib.exists():
        wheel = OUT / Path(url).name
        if not wheel.exists():
            subprocess.run(["curl", "-fsSL", "--retry", "2", "-o", wheel, "https://files.pythonhosted.org/packages/" + url], check=True)
        if hashlib.sha256(wheel.read_bytes()).hexdigest() != wheel_digest:
            raise SystemExit("PDFium 下载校验失败")
        with ZipFile(wheel) as z:
            data = z.read("pypdfium2_raw/" + name)
        if hashlib.sha256(data).hexdigest() != digest:
            raise SystemExit("PDFium 平台或版本不匹配")
        lib.write_bytes(data)
    if lib.is_symlink() or hashlib.sha256(lib.read_bytes()).hexdigest() != digest:
        raise SystemExit("PDFium 本地库校验失败")
    print(lib)


if __name__ == "__main__":
    prepare(sys.argv[1] if len(sys.argv) > 1 else ("win" if sys.platform == "win32" else platform.machine()))
