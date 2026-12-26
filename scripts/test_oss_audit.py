"""Integration tests for the release audit. Use synthetic markers in disposable repositories."""
from io import BytesIO
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from zipfile import ZipFile, ZIP_DEFLATED


def archive(filename, data):
    buf = BytesIO()
    with ZipFile(buf, "w", compression=ZIP_DEFLATED) as z:
        z.writestr(filename, data)
    return buf.getvalue()


class AuditTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.env = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
        self.env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
        self.git("init", "-q", "-b", "main")
        self.git("config", "user.name", "VeilDraft Contributors")
        self.git("config", "user.email", "noreply@veildraft.local")
        (self.root / "scripts").mkdir()
        self.audit = self.root / "scripts/oss-audit.py"
        shutil.copyfile(Path(__file__).with_name("oss-audit.py"), self.audit)
        self.file = self.root / "input.txt"

    def git(self, *args):
        subprocess.run(["git", *args], cwd=self.root, check=True, env=self.env)

    def check(self, expected=0, reason=""):
        result = subprocess.run([sys.executable, self.audit], cwd=self.root, env=self.env,
                                capture_output=True)
        errors = result.stderr.decode("utf8")
        self.assertEqual(result.returncode, expected, errors)
        self.assertIn(reason, errors)

    def test_clean_commit_and_local_paths(self):
        (self.root / "theme.css").write_text("a { color: #123" "4; }")
        self.file.write_text("/Users/demo/preview")
        self.git("add", ".")
        self.git("commit", "-qm", "Example")
        self.check()
        self.file.write_text("/Us" "ers/fixture/private")
        self.check(1, "本机路径")

    def test_public_maintainer(self):
        handle = "sieg" "fried-lizch"
        email = "362681414+" + handle + "@users.noreply.github.com"
        self.git("config", "user.name", handle)
        self.git("config", "user.email", email)
        self.file.write_text("\n".join([
            handle, email, f"https://github.com/{handle}/veildraft",
            f"[Download](https://github.com/{handle}/veildraft/releases)",
            f"[Issues](https://github.com/{handle}/veildraft/issues)",
            f"[Privacy](https://github.com/{handle}/veildraft/blob/main/docs/PRIVACY.md)",
            f"[Support](https://github.com/{handle}/veildraft/blob/main/docs/SUPPORT.md)",
            "[Email](mailto:veildraft@outlook.com)",
            f"https://huggingface.co/{handle}/veildraft-ner-zh",
        ]))
        self.git("add", ".")
        self.git("commit", "-qm", "Release")
        self.git("tag", "-a", "v1.0.0", "-m", "Version 1.0.0")
        self.check()

    def test_public_exceptions_are_exact(self):
        private = "sieg" "fried"
        handle = private + "-lizch"
        domain = "@users.noreply.github.com"
        public = f"https://github.com/{handle}/veildraft"
        for value in [
            'password="' + handle + '"', "https://设备." "local/path",
            private.capitalize(), "/Us" "ers/" + private, "/Us" "ers/" + handle,
            "/Vol" "umes/work", private + "@gma" "il.com", handle + "@mail.test",
            "mac-" "mini", "https://host." "local/file", "name@" "other.test",
            "123+" + handle + domain, "123+other" + domain,
            "362681414+" + handle + domain + ".example.org",
            "prefix-" + handle, handle + "-private", handle.upper(),
            public + "/issues/1", public + "/issues?ref=1",
            public + "/blob/main/docs/other.md", public + "/blob/main/docs/PRIVACY.md.bak",
            public + "/blob/main/docs/SUPPORT.md?ref=1",
            "other@" "outlook.com", "veildraft@" "outlook.com.cn", "xveildraft@" "outlook.com",
            public + "-fork", public + "/other", public + "?ref=1",
            "https://example.org/" + handle, "http://" + public[8:],
            f"https://huggingface.co/{handle}/other", "bond-" "dog",
            "mac" "data", "gra" "ni", "T-" "398", "项 " "12", "#" "13456",
            "mir" "asim", "anony" "mizer", "an" "on-core", "an" "on-test", "m31-" "base", "m32-" "large",
        ]:
            with self.subTest(value=value):
                self.file.write_text(public + "\n" + value, encoding="utf8")
                self.check(1)

    def test_tag_metadata(self):
        self.git("commit", "-q", "--allow-empty", "-m", "Clean")
        self.git("tag", "-a", "v1.0.0", "-m", "sieg" "fried")
        self.check(1, "个人或设备")

    def test_prior_blob_still_blocks(self):
        self.file.write_text("anony" "mizer")
        self.git("add", ".")
        self.git("commit", "-qm", "Example")
        self.file.write_text("clean")
        self.git("commit", "-qam", "Correction")
        self.check(1, "旧名称")

    def test_index_and_nested_metadata(self):
        xml = ("vd" "44").encode("utf-16-le")
        self.file.write_bytes(archive("nested.xlsx", archive("metadata.bin", xml)))
        self.git("add", ".")
        self.file.write_text("clean")
        self.check(1, "内部编号")

    def test_author_and_message(self):
        self.git("config", "user.email", "test@" + "desktop." + "local")
        self.git("commit", "-q", "--allow-empty", "-m", "Reference #" + "12345")
        self.git("config", "user.email", "noreply@veildraft.local")
        self.git("commit", "-q", "--allow-empty", "-m", "Clean")
        self.check(1, "提交身份")
        self.check(1, "内部编号")

    def test_credentials_and_size(self):
        self.file.write_text("-----BEGIN " + "PRIVATE KEY-----")
        self.check(1, "凭据")
        self.file.write_text("a" * 40)
        self.check(1, "签名身份")
        with self.file.open("wb") as f:
            f.truncate(10_000_001)
        self.git("add", ".")
        self.check(1, "10 MB")


if __name__ == "__main__":
    unittest.main()
