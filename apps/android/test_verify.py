import unittest
from verify import permissions


class Permissions(unittest.TestCase):
    def test_forbidden(self):
        for name in ('INTERNET', 'ACCESS_NETWORK_STATE'):
            with self.subTest(name=name), self.assertRaises(SystemExit):
                permissions("package: org.veildraft.android\nuses-permission: name='android.permission." + name + "'")

    def test_malformed_output(self):
        with self.assertRaises(SystemExit):
            permissions('')

    def test_own_permission(self):
        permissions("package: org.veildraft.android\nuses-permission: name='org.veildraft.android.DYNAMIC_RECEIVER_NOT_EXPORTED_PERMISSION'")


class ReleaseBinaryTests(unittest.TestCase):
    def test_blocks_compressed_dex_and_native_paths_before_receipt(self):
        import os
        from pathlib import Path
        import tempfile
        from unittest.mock import patch
        from zipfile import ZIP_DEFLATED, ZipFile

        import verify

        flags = " ".join(
            f"android:{key}(0x100)=(type 0x12)0x0 "
            for key in ("allowBackup", "fullBackupContent", "usesCleartextTraffic")
        ) + "android:dataExtractionRules"
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ, {"ANDROID_HOME": tmp}):
            package = Path(tmp) / "release.apk"
            for member in ("classes.dex", "lib/arm64-v8a/libveildraft_mobile.so", "assets/config"):
                with ZipFile(package, "w", ZIP_DEFLATED) as archive:
                    archive.writestr(member, b"\0/Users/demo/checkout/native.c")
                with (
                    self.subTest(member=member),
                    patch.object(verify.subprocess, "run"),
                    patch.object(verify.subprocess, "check_output", side_effect=[
                        "package: org.veildraft.android\n", flags,
                    ]),
                    self.assertRaisesRegex(SystemExit, "Private build path"),
                ):
                    verify.verify(package)
                self.assertFalse((package.parent / "SHA256SUMS").exists())


if __name__ == "__main__":
    unittest.main()
