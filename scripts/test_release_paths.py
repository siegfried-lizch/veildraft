"""Offline compiler probes and release package rejection tests."""
from io import BytesIO
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch
from zipfile import ZIP_DEFLATED, ZipFile

import release_paths as paths
from macos_release import verify_volume


class ReleasePathTests(unittest.TestCase):
    def test_rustflags_preserve_existing_arguments_and_spaces(self):
        with tempfile.TemporaryDirectory(prefix="cargo cache ") as temp:
            env = {"CARGO_HOME": temp, "RUSTFLAGS": "-C opt-level=2"}
            with patch.dict(os.environ, env, clear=True):
                flags = paths.rustflags().split(paths.SEPARATOR)
                self.assertEqual(flags[:2], ["-C", "opt-level=2"])
                self.assertIn(f"--remap-path-prefix={temp}=/build/cargo", flags)
                self.assertIn(f"-ffile-prefix-map={temp}=/build/cargo", paths.clang_flags())
                os.environ["CARGO_ENCODED_RUSTFLAGS"] = "--cfg\x1fexisting"
                self.assertEqual(paths.rustflags().split(paths.SEPARATOR)[:2], ["--cfg", "existing"])

    @unittest.skipUnless(shutil.which("rustc"), "Rust toolchain needed for compiler probe")
    def test_real_rustc_embedded_file_location(self):
        with tempfile.TemporaryDirectory(prefix="release probe ") as temp:
            source = Path(temp) / "probe.rs"
            binary = Path(temp) / "probe"
            source.write_text('fn main() { println!("{}", file!()); }')
            with patch.dict(os.environ, {"CARGO_HOME": temp, "RUSTFLAGS": "",
                                        "CARGO_ENCODED_RUSTFLAGS": ""}):
                flags = paths.rustflags().split(paths.SEPARATOR)
            subprocess.run(["rustc", *flags, source, "-o", binary], check=True)
            data = binary.read_bytes()
            self.assertNotIn(str(source).encode(), data)
            self.assertIn(b"/build/cargo/probe.rs", data.replace(b"\\", b"/"))

    @unittest.skipUnless(sys.platform == "darwin", "Requires the Apple build toolchain")
    def test_swift_and_c_source_paths_in_objects(self):
        project = (paths.ROOT / "apps/ios/VeilDraft.xcodeproj/project.pbxproj").read_text()
        self.assertIn("ConciseMagicFile", project)
        self.assertIn('"-file-prefix-map"', project)
        self.assertIn('"-ffile-prefix-map=$(HOME)=/build/user"', project)
        with tempfile.TemporaryDirectory(prefix="source path ") as tmp:
            base = Path(tmp).resolve()
            for compiler, filename, code, flags in (
                ("swiftc", "probe.swift", 'print(#file)',
                 ["-file-prefix-map", f"{base}=/build/src", "-enable-upcoming-feature",
                  "ConciseMagicFile", "-emit-object"]),
                ("clang", "probe.c", 'const char *location = __FILE__;',
                 [f"-ffile-prefix-map={base}=/build/src", "-c"]),
            ):
                source = base / filename
                source.write_text(code)
                obj = base / "probe.o"
                subprocess.run([compiler, "-g", *flags, source, "-o", obj], check=True)
                data = obj.read_bytes()
                self.assertNotIn(str(source).encode(), data)
                self.assertIn(b"/build/src", data)

    def test_foreign_user_split_across_chunks_and_encodings(self):
        for encoding in ("utf8", "utf-16-le", "utf-16-be"):
            for prefix in ("/Users/demo/", "/home/demo/", r"C:\Users" + r"\demo"):
                body = b"\x00" * (paths.CHUNK - 3) + prefix.encode(encoding)
                with self.subTest(encoding=encoding, prefix=prefix):
                    with self.assertRaisesRegex(SystemExit, "Private build path") as result:
                        paths.check_stream(BytesIO(body), "release")
                    self.assertNotIn("demo", str(result.exception))
        paths.check_stream(BytesIO(b"/build/user/main.rs"), "clean")

    def test_compressed_archive_and_mounted_app(self):
        sample = BytesIO()
        with ZipFile(sample, "w", ZIP_DEFLATED) as archive:
            archive.writestr("Contents/MacOS/veildraft", b"/Users/demo/build.rs")
        with ZipFile(sample) as archive, self.assertRaisesRegex(SystemExit, "Private build path"):
            paths.check_zip(archive)
        with tempfile.TemporaryDirectory() as tmp:
            volume = Path(tmp)
            app = volume / "VeilDraft.app"
            app.mkdir()
            (app / "plugin").write_bytes(b"/Users/demo/old.o")
            with self.assertRaisesRegex(SystemExit, "Private build path"):
                verify_volume(volume, app)

    def test_ios_archive_ext_and_framework_are_checked_before_export(self):
        with tempfile.TemporaryDirectory() as tmp:
            archive = Path(tmp) / "sample.xcarchive"
            app = archive / "Products/Applications/VeilDraft.app"
            for member in ("VeilDraft", "PlugIns/Handoff.appex/Handoff", "Frameworks/probe"):
                target = app / member
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(b"mach-o\x00/Users/demo/test.swift")
                result = subprocess.run(
                    [sys.executable, paths.ROOT / "apps/ios/verify.py", archive],
                    capture_output=True, text=True, check=False,
                )
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("Private build path", result.stderr)
                self.assertFalse(archive.with_suffix(".inspection.zip").exists())
                target.write_bytes(b"clean")
            paths.check_tree(app)


if __name__ == "__main__":
    unittest.main()
