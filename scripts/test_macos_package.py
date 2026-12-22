"""Exercise release gates without a signing identity, network or Apple submission."""
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from uuid import uuid4

from macos_release import check_notary_receipt, verify_volume
from release_assets import ROOT, WIN, inspect_archive


class MacPackageTests(unittest.TestCase):
    def rejected(self, reason, *args, **config):
        env = {k: v for k, v in os.environ.items() if not k.startswith("VEILDRAFT_")}
        result = subprocess.run(
            ["bash", "scripts/package-macos.sh", *args], cwd=ROOT, env={**env, **config},
            capture_output=True, text=True, timeout=10,
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn(reason, result.stderr)

    def test_no_implicit_submission_or_fallback(self):
        self.rejected("明确使用 --notarize", VEILDRAFT_NOTARY_PROFILE="example")
        self.rejected("明确使用 --notarize", VEILDRAFT_MAC_TEAM_ID="A" * 10)
        self.rejected("用法", "--notarise")
        self.rejected("互斥", "--notarize", VEILDRAFT_MAC_DEVELOPMENT="1")

    def test_require_all_inputs(self):
        config = dict(VEILDRAFT_MAC_TEAM_ID="A" * 10, VEILDRAFT_NOTARY_PROFILE="example",
                      VEILDRAFT_NER_DIR="target/ner")
        for name in config:
            with self.subTest(missing=name):
                self.rejected("公证需要", "--notarize", **{k: v for k, v in config.items() if k != name})

    def test_timestamp_filter_drains_codesign_output(self):
        script = (ROOT / "scripts/package-macos.sh").read_text()
        line, = [line for line in script.splitlines() if "codesign -d" in line and "Timestamp=" in line]
        pipeline = line.split(" | ", 1)[1].split(" || ", 1)[0]
        for header, expected in [(b"Timestamp=2026", 0), (b"Timestamp=", 1), (b"Signed Time=2026", 1)]:
            result = subprocess.run(
                ["bash", "-o", "pipefail", "-c", "cat | " + pipeline],
                input=header + b"\n" + b"details\n" * 131072, capture_output=True,
            )
            self.assertEqual(result.returncode, expected,
                             "请读完整段签名输出，grep -q 提前退出会导致上游 SIGPIPE")

    def test_receipt_requires_accepted_and_submission_id(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "receipt.json"
            submission = uuid4()
            for status in ("Invalid", "Rejected", "In Progress", "accepted", "Accepted"):
                path.write_text(json.dumps({"id": str(submission), "status": status}))
                if status == "Accepted":
                    self.assertEqual(check_notary_receipt(path), submission)
                else:
                    with self.assertRaises(SystemExit):
                        check_notary_receipt(path)
            for content in ("", "{}", '{"id":"bad","status":"Accepted"}'):
                path.write_text(content)
                with self.assertRaises((KeyError, ValueError)):
                    check_notary_receipt(path)

    def test_volume_requires_app_at_root(self):
        with tempfile.TemporaryDirectory() as tmp:
            volume = Path(tmp)
            (volume / "Contents").mkdir()
            with self.assertRaisesRegex(SystemExit, "卷根"):
                verify_volume(volume, Path("VeilDraft.app"))

    def test_windows_cannot_use_mac_signatures(self):
        with self.assertRaisesRegex(ValueError, "macOS"):
            inspect_archive(None, WIN, mac_signed_hashes=("a" * 64, "b" * 64))


if __name__ == "__main__":
    unittest.main()
