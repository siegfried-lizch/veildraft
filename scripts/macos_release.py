"""Check the signed macOS build, Apple submission receipts and mounted images."""
import argparse
import json
import os
from pathlib import Path
import plistlib
import subprocess
from uuid import UUID

from release_assets import MAC, inspect_archive
from release_paths import check_tree


def check_notary_receipt(path):
    result = json.loads(path.read_bytes())
    submission = UUID(result["id"])
    if result["status"] != "Accepted":
        raise SystemExit(f"公证未通过，请按提交编号 {submission} 查询 Apple 日志")
    return submission


def verify_volume(volume, app):
    mounted = volume / app.name
    if mounted.is_symlink() or not mounted.is_dir():
        raise SystemExit("请从仅含 VeilDraft.app 的父目录制盘，确保卷根包含完整应用")
    check_tree(mounted)
    subprocess.run(["diff", "-qr", app, mounted], check=True)
    subprocess.run(["codesign", "--verify", "--deep", "--strict", mounted], check=True)


def verify_image(dmg, app, modern):
    attach = (["diskutil", "image", "attach", "--readOnly", "--nobrowse", "--plist"]
              if modern else ["hdiutil", "attach", "-readonly", "-nobrowse", "-plist"])
    data = subprocess.check_output([*attach, dmg.resolve()])
    entities = plistlib.loads(data)["system-entities"]
    device = entities[0]["dev-entry"]
    try:
        volume, = [Path(e["mount-point"]) for e in entities if "mount-point" in e]
        verify_volume(volume, app)
    finally:
        subprocess.run(["diskutil", "eject", device], check=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser()
    commands = cli.add_subparsers(required=True, dest="command")
    commands.add_parser("receipt").add_argument("file", type=Path)
    commands.add_parser("archive").add_argument("file", type=Path)
    image = commands.add_parser("image")
    image.add_argument("file", type=Path)
    image.add_argument("app", type=Path)
    image.add_argument("tool", choices=("diskutil", "hdiutil"))
    args = cli.parse_args()
    if args.command == "receipt":
        print("Apple Accepted", check_notary_receipt(args.file))
    elif args.command == "archive":
        inspect_archive(args.file, MAC, mac_signed_hashes=(
            os.environ["VEILDRAFT_MAC_PDFIUM_HASH"], os.environ["VEILDRAFT_SIGNED_ORT_SHA256"]))
    else:
        verify_image(args.file, args.app, args.tool == "diskutil")
