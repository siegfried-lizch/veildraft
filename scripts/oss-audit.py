#!/usr/bin/env python3
"""Audit worktree, index and every reachable commit, including historical file contents."""
from hashlib import sha256
from io import BytesIO
import os
from pathlib import Path
import re
import subprocess
import sys
import unicodedata
from zipfile import BadZipFile, ZipFile, is_zipfile

ROOT = Path(__file__).resolve().parents[1]
LIMIT = 10_000_000
# Keep restricted literals split so the policy file itself receives exactly the same checks.
RULES = {
    "个人或设备": r"sieg" r"f|gma" r"il|mac-" r"mini|gra" r"ni|mac" r"data|uu" r"远程",
    "本机路径": r"/(?:users/(?!demo/)|volumes/|home/(?!demo/))|(?<![\w-])[\w-]+\.local\b",
    "关联项目": r"bond-" r"dog|wind-" r"supplement|募集说明书-" r"样本|real-" r"docs/\S+|local-" r"samples/\S+",
    "内部协作": r"mir" r"asim|(?<![a-z])mir" r"a(?![a-z])|产品" r"主控|硬核" r"研发|独立" r"顾问|攻坚" r"特派|自动" r"推进|台" r"账",
    "内部编号": r"t-3\d{2}(?!\d)|#\d{4,5}(?![0-9a-f])|项\s*\d{2}(?!\d)|screenshot_\d{4,5}|"
                r"(?<![a-z0-9])38[a-g](?![a-z0-9])|vd(?:12[1-5]|13[01]|44)(?!\d)|1\.3-m3g",
    "旧名称": r"anony" r"mizer|(?<![a-z])an" r"on[-_][a-z0-9]+|m31-" r"base|m32-" r"large",
    "凭据": r"AGE-SECRET-KEY-(?:PQ-)?1[A-Z0-9]{50,}|-----BEGIN (?:[\w ]+ )?PRIVATE KEY-----|(?:AKIA|ASIA)[A-Z0-9]{16}|"
            r"(?:gh[pousr]_|github_pat_|hf_|sk-(?:proj-)?)[a-z0-9_-]{20,}|"
            r"(?:api[_-]?key|access[_-]?token|client[_-]?secret|password)[\x22']?\s*[:=]\s*[\x22'][^' \x22\n]{12,}|"
            r"authorization:\s*bearer\s+\S{10,}|://[^/\s:@]+:[^/\s@]+@",
    "签名身份": r"(?:apple development|developer id application):\s*[\w .-]+\([a-z0-9]{10}\)|"
                r"(?<![a-f0-9])[a-f0-9]{40}(?![a-f0-9])",
}
POLICY = {k: re.compile(v, re.I) for k, v in RULES.items()}
EMAIL = re.compile(r"[\w.+%-]+@[\w.-]+\.[a-z]{2,}\b", re.I | re.ASCII)
PUBLIC = re.compile(r"@(?:[\w.-]+\.invalid|example\.(?:com|org|net)|veildraft\.local)$", re.I)
OWNER = "sieg" "fried-lizch"
OWNER_EMAIL = f"362681414+{OWNER}@users.noreply.github.com"
SUPPORT_EMAIL = "veildraft@outlook.com"
RELEASE_IDENTITIES = (
    f"https://github.com/{OWNER}/veildraft/releases",
    f"https://github.com/{OWNER}/veildraft/issues",
    f"https://github.com/{OWNER}/veildraft/blob/main/docs/PRIVACY.md",
    f"https://github.com/{OWNER}/veildraft/blob/main/docs/SUPPORT.md",
    f"https://github.com/{OWNER}/veildraft",
    f"https://huggingface.co/{OWNER}/veildraft-ner-zh",
    "noreply@veildraft.local",
    OWNER_EMAIL,
    OWNER,
)
# Delimit whole values. Never erase a handle embedded in a path, URL or address.
PUBLISHED = re.compile(
    r"""(?<![^\s(\[<"'`])(?:""" + "|".join(map(re.escape, RELEASE_IDENTITIES))
    + r""")(?=$|[\s)\]>"'`])"""
)

violations = set()
seen = set()
scanned = set()


def public_address(address):
    return address in (OWNER_EMAIL, SUPPORT_EMAIL) or PUBLIC.search(address)


def git(*args):
    return subprocess.check_output(["git", "--no-replace-objects", *args], cwd=ROOT)


def scan(name, content, metadata=False):
    text = unicodedata.normalize("NFKC", content).replace("\\", "/")
    masked = unicodedata.normalize("NFKC", PUBLISHED.sub(" ", content)).replace("\\", "/")
    if name == "support/dom_query/src/lib.rs":
        # The XML parser compares a Rust field, not a device hostname.
        masked = re.sub(r"&\*(?:a\.)?name\.local(?= == (?:tag|key)\))", "", masked)
    if "@" in text:
        if any(not public_address(m[0]) for m in EMAIL.finditer(text)):
            violations.add((name, "非公开邮箱"))
    if name.endswith(".css"):
        text = re.sub(r"(?i)(?<![\w])#[a-f0-9]{4}(?=[;,\s)}]|$)", "", text)
    # A pinned upstream revision in a source URL is not a signing identity.
    text = re.sub(r"(?i)https://huggingface[.]co/hfl/[a-z-]+/tree/[0-9a-f]{40}(?![0-9a-f])", "", text)
    for key, pattern in POLICY.items():
        subject = masked if key in ("个人或设备", "本机路径") else text
        match = pattern.search(subject)
        if match:
            line = subject.count("\n", 0, match.start()) + 1
            violations.add((name, f"{key}，第 {line} 行"))
    if metadata and re.search(r"(?i)\.local\b", masked):
        violations.add((name, "本机主机名"))


def inspect(name, data, depth=0, budget=None):
    if budget is None:
        budget = [80_000_000]
    if len(data) > LIMIT:
        violations.add((name, "超过 10 MB"))
        return
    signature = (name, sha256(data).digest())
    if signature in scanned:
        return
    scanned.add(signature)
    scan(name, data.decode("utf8", "replace"))
    if b"\0" in data:
        # ASCII markers embedded in wide strings, including unaligned ones.
        scan(name, data.replace(b"\0", b"").decode("utf8", "replace"))
        if data.startswith((b"\xff\xfe", b"\xfe\xff")):
            scan(name, data.decode("utf16", "replace"))
    buf = BytesIO(data)
    if not is_zipfile(buf):
        if name.lower().endswith((".docx", ".xlsx", ".pptx", ".zip")):
            violations.add((name, "压缩包无法解析"))
        return
    if depth >= 6:
        violations.add((name, "过深嵌套"))
        return
    try:
        with ZipFile(buf) as archive:
            for item in archive.infolist():
                inner = name + "!" + item.filename
                scan(inner, item.filename)
                budget[0] -= item.file_size
                if item.file_size > LIMIT or budget[0] < 0:
                    violations.add((name, "解包大小超限"))
                    return
                inspect(inner, archive.read(item), depth + 1, budget)
    except (BadZipFile, RuntimeError, OSError, ValueError):
        violations.add((name, "压缩包校验失败"))


def blob(name, oid, mode):
    scan(name, name)
    if mode not in (b"100644", b"100755"):
        violations.add((name, "禁止链接或子模块"))
        return
    if (name, oid) in seen:
        return
    seen.add((name, oid))
    if int(git("cat-file", "-s", oid)) > LIMIT:
        violations.add((name, "超过 10 MB"))
        return
    inspect(name, git("cat-file", "blob", oid))


def main():
    if git("rev-parse", "--is-shallow-repository").strip() != b"false":
        raise SystemExit("请使用完整历史运行审计")
    tracked = set()
    for entry in git("ls-files", "-sz").split(b"\0"):
        if not entry:
            continue
        info, path = entry.split(b"\t", 1)
        mode, oid, stage = info.split()
        name = os.fsdecode(path)
        tracked.add(name)
        if stage != b"0":
            violations.add((name, "未解决冲突"))
        blob(name, oid, mode)
    others = git("ls-files", "-oz", "--exclude-standard").split(b"\0")
    for name in tracked | {os.fsdecode(p) for p in others if p}:
        path = ROOT / name
        scan(name, name)
        if path.is_symlink() or not path.is_file() or path.resolve() != path:
            violations.add((name, "文件缺失或链接"))
        elif path.stat().st_size > LIMIT:
            violations.add((name, "超过 10 MB"))
        else:
            inspect(name, path.read_bytes())
    for ref in git("for-each-ref", "--format=%(refname)", "refs/tags").splitlines():
        scan("tag", ref.decode("utf8", "replace"))
        if git("cat-file", "-t", ref).strip() == b"tag":
            headers, _, message = git("cat-file", "tag", ref).partition(b"\n\n")
            tagger = next((line for line in headers.splitlines() if line.startswith(b"tagger ")), b"")
            address = re.search(rb"<([^<>]+)>", tagger)
            if not address or not public_address(address[1].decode("utf8", "replace")):
                violations.add(("tag", "标签身份须使用公开的匿名邮箱"))
            scan("tag", (tagger + b"\n" + message).decode("utf8", "replace"), True)
    commits = git("rev-list", "--all").splitlines()
    for oid in commits:
        label = "commit " + oid[:12].decode()
        headers, _, message = git("cat-file", "commit", oid).partition(b"\n\n")
        people = [s for s in headers.splitlines() if s.startswith((b"author ", b"committer "))]
        for line in people:
            address = re.search(rb"<([^<>]+)>", line)
            if not address or not public_address(address[1].decode("utf8", "replace")):
                violations.add((label, "提交身份须使用公开的匿名邮箱"))
        scan(label, b"\n".join(people + [message]).decode("utf8", "replace"), True)
        for record in git("ls-tree", "-rz", oid).split(b"\0"):
            if record:
                info, path = record.split(b"\t", 1)
                mode, _, sha = info.split()
                blob(os.fsdecode(path), sha, mode)
    for name, issue in sorted(violations):
        print(f"{name} — {issue}", file=sys.stderr)
    print(f"跟踪文件 {len(tracked)}，提交 {len(commits)}，违例 {len(violations)}")
    return int(bool(violations))


if __name__ == "__main__":
    sys.exit(main())
