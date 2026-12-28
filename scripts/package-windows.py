"""只打包已构建的 x64 Windows 主程序、便携标记和开源声明。"""
from pathlib import Path
import os
import json
from model_assets import WIN, assets
from release_paths import check_zip
from hashlib import sha256
from struct import unpack_from
from zipfile import ZIP_DEFLATED, ZipFile

root = Path(__file__).resolve().parents[1]
release = root / "target/x86_64-pc-windows-msvc/release"
if (release / "WebView2Loader.dll").exists():
    raise SystemExit("禁止使用依赖独立加载器的构建，请核对 MSVC 目标")
exe = (release / "veildraft.exe").read_bytes()
if exe[:2] != b"MZ" or len(exe) < 64:
    raise SystemExit("缺少 Windows PE 文件头")
offset = unpack_from("<I", exe, 60)[0]
if exe[offset:offset + 6] != b"PE\x00\x00\x64\x86":
    raise SystemExit("请使用 x64 Windows 主程序")

# 只检查 PE 资源节，避免将程序内嵌的窗口图标误认为资源管理器使用的文件图标。
sections = offset + 24 + unpack_from("<H", exe, offset + 20)[0]
resources = b""
for i in range(unpack_from("<H", exe, offset + 6)[0]):
    section = sections + i * 40
    if exe[section:section + 8] == b".rsrc\0\0\0":
        size, start = unpack_from("<II", exe, section + 16)
        resources = exe[start:start + size]
        break
version = json.loads((root / "apps/desktop/package.json").read_text(encoding="utf8"))["version"]
major, minor, patch = map(int, version.split("."))
pair = (major << 16 | minor, patch << 16)
pos = resources.find(b"\xbd\x04\xef\xfe")
if pos < 0 or unpack_from("<IIII", resources, pos + 8) != pair * 2:
    raise SystemExit("Windows 文件或产品版本不一致，请从锁定源码重新构建")
ico = (root / "apps/desktop/src-tauri/icons/icon.ico").read_bytes()
for i in range(unpack_from("<H", ico, 4)[0]):
    size, start = unpack_from("<II", ico, 6 + 16 * i + 8)
    if ico[start:start + size] not in resources:
        raise SystemExit("Windows 程序图标未同步，请重新编译后打包")

pdf = (root / "target/pdfium/pdfium.dll").read_bytes()
if sha256(pdf).hexdigest() != "42d87f68957d745ce9377dfb1d8d63691e19082a7ec29ff421d22779d3142b29":
    raise SystemExit("请用 scripts/prepare-pdfium.py 准备指定的 Windows PDF 组件")
if b"webview2loader.dll\0" in exe.lower():
    raise SystemExit("请确认没有依赖外置 WebView2 加载器")
files = {
    "pdfium.dll": pdf,
    "VeilDraft.exe": exe,
    "portable.flag": b"",
    "LICENSE": (root / "LICENSE").read_bytes(),
    "THIRD_PARTY_NOTICES": (root / "THIRD_PARTY_NOTICES").read_bytes(),
}
if os.environ.get("VEILDRAFT_NER_DIR"):
    files.update({"ner/" + k: v for k, v in assets(Path(os.environ["VEILDRAFT_NER_DIR"]), WIN).items()})
out = root / "target/artifacts/VeilDraft-Windows-x64-portable.zip"
out.parent.mkdir(parents=True, exist_ok=True)
with ZipFile(out, "w", ZIP_DEFLATED) as archive:
    for name, data in files.items():
        archive.writestr(name, data)
with ZipFile(out) as archive:
    check_zip(archive)
    if archive.namelist() != list(files) or any(archive.read(k) != v for k, v in files.items()):
        raise SystemExit("便携包内容校验失败")
print(out)
