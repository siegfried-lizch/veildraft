"""Remap source locations at compile time and reject private paths in final products."""
from hashlib import sha256
import os
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
SEPARATOR = "\x1f"
CHUNK = 1024 * 1024


def mappings():
    home = Path.home()
    roots = {
        home: "/build/user",
        Path(os.environ.get("CARGO_HOME", home / ".cargo")): "/build/cargo",
        Path(os.environ.get("RUSTUP_HOME", home / ".rustup")): "/build/rustup",
        ROOT: "/build/src",
        Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")): "/build/target",
    }
    # Include logical and canonical paths (Cargo caches can live on another disk).
    result = {}
    for path, dest in roots.items():
        for location in (path.absolute(), path.resolve()):
            if location != location.parent:
                result[str(location)] = dest
                result[location.as_posix()] = dest
    # rustc gives precedence to the last matching prefix.
    return sorted(result.items(), key=lambda pair: len(pair[0]))


def rustflags():
    existing = os.environ.get("CARGO_ENCODED_RUSTFLAGS")
    if existing is None:
        existing = SEPARATOR.join(os.environ.get("RUSTFLAGS", "").split())
    flags = [existing] if existing else []
    for source, dest in mappings():
        if any(c in source for c in ("\n", "\r", SEPARATOR)):
            raise SystemExit("Invalid build path")
        flags.append(f"--remap-path-prefix={source}={dest}")
    return SEPARATOR.join(flags)


def clang_flags():
    return [f"-ffile-prefix-map={src}={dest}" for src, dest in mappings()]


ENCODINGS = ("utf-8", "utf-16le", "utf-16be")
USERS = "/" + "Users" + "/"
RUNNER = USERS + "runner/work/"
UPSTREAM = (RUNNER + "1/", RUNNER + "pypdfium2/")

# macOS ORT 1.23.2 also embeds 220 build strings from its dependencies.
# Bind the entire ordered list to the pinned binary, including offsets and NULs.
# Signing preserves these bytes. Never exempt the runner's temporary directory.
ORT_PATHS = "94ec30239e0e1821890e6b4bbeeb95ad7f750f482c6bbfd3e31ec0ccbc9bf134"
ORT_LIMIT = 128


def private_prefixes():
    # Catch paths from other hosts as well as nonstandard build directories.
    roots = {"/" + "home" + "/", "/" + "Volumes" + "/", chr(92) + "Users" + chr(92)}
    for source, dest in mappings():
        if dest == "/build/user" and source.startswith(USERS):
            continue  # The runner's own home is also a parent of the upstream paths.
        roots.add(source)
    link = ROOT / ".git"
    if link.is_file():
        # Linked worktrees also refer to the main checkout.
        gitdir = ROOT / link.read_text(encoding="utf8").strip().removeprefix("gitdir: ")
        if gitdir.parent.name == "worktrees" and gitdir.parent.parent.name == ".git":
            repo = gitdir.parents[2]
            roots.update((str(repo), repo.as_posix()))
    return tuple(root.encode(enc) for root in roots for enc in ENCODINGS)


def checked_chunks(stream, name):
    private = private_prefixes()
    users = [(USERS.encode(enc), tuple(p.encode(enc) for p in UPSTREAM)) for enc in ENCODINGS]
    # Defer starts near the boundary until even the longest exception can be
    # checked. At EOF inspect the whole tail, including truncated paths.
    overlap = max(ORT_LIMIT, max(map(len, private))) - 1
    tail = b""
    offset = 0
    ort = None
    error = f"Private build path in {Path(name).name}"
    while True:
        block = stream.read(CHUNK)
        window = tail + block
        stop = max(0, len(window) - overlap) if block else len(window)
        if any(prefix in window for prefix in private):
            raise SystemExit(error)
        for prefix, allowed in users:
            pos = window.find(prefix)
            while 0 <= pos < stop:
                if not window.startswith(allowed, pos):
                    if not window.startswith((RUNNER + "_temp/").encode(), pos):
                        raise SystemExit(error)
                    end = window.find(b"\x00", pos, pos + ORT_LIMIT)
                    if end < 0:
                        raise SystemExit(error)
                    if ort is None:
                        ort = sha256()
                    ort.update((offset + pos).to_bytes(8, "little"))
                    ort.update(window[pos:end + 1])
                pos = window.find(prefix, pos + 1)
        if not block:
            break
        tail = window[stop:]
        offset += stop
        yield block
    if ort is not None and ort.hexdigest() != ORT_PATHS:
        raise SystemExit(error)


def check_stream(stream, name):
    for _ in checked_chunks(stream, name):
        pass


def check_tree(folder):
    if not folder.is_dir() or folder.is_symlink():
        raise SystemExit("Missing release bundle")
    for item in folder.rglob("*"):
        if item.is_symlink():
            if not item.resolve().is_relative_to(folder.resolve()):
                raise SystemExit("External link in release bundle")
        elif item.is_file():
            with item.open("rb") as stream:
                check_stream(stream, item)


def check_zip(archive):
    seen = set()
    for item in archive.infolist():
        if item.filename in seen:
            raise SystemExit("Duplicate paths in release archive")
        seen.add(item.filename)
        if not item.is_dir():
            with archive.open(item) as stream:
                check_stream(stream, item.filename)


if __name__ == "__main__":
    if sys.argv[1:] == ["rustflags"]:
        print(rustflags())
    elif len(sys.argv) == 3 and sys.argv[1] == "bundle":
        check_tree(Path(sys.argv[2]))
    else:
        raise SystemExit("Usage: release_paths.py rustflags | bundle APP")
