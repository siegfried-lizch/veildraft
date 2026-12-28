"""Remap source locations at compile time and reject private paths in final products."""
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


# A guard must also work on an archive built by a different user or CI machine.
PREFIXES = tuple(
    text.encode(encoding)
    for text in ("/" + "Users" + "/", "/" + "home" + "/", chr(92) + "Users" + chr(92))
    for encoding in ("utf-8", "utf-16le", "utf-16be")
)
OVERLAP = max(map(len, PREFIXES)) - 1


def checked_chunks(stream, name):
    tail = b""
    while True:
        block = stream.read(CHUNK)
        if not block:
            break
        window = tail + block
        if any(prefix in window for prefix in PREFIXES):
            raise SystemExit(f"Private build path in {Path(name).name}")
        tail = window[-OVERLAP:]
        yield block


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
