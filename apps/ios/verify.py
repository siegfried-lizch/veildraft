"""Run with Python 3, optionally passing a local .xcarchive."""
from pathlib import Path
import hashlib
import plistlib
import re
import subprocess
import sys
import zipfile

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
from release_paths import check_tree

root = Path(__file__).resolve().parent
repo = root.parents[1]


def plist(path):
    return plistlib.loads(path.read_bytes())


def verify_info(path):
    info = plist(path)
    for key in ("LSSupportsOpeningDocumentsInPlace", "UIFileSharingEnabled"):
        assert info[key] is False
    # Answer the export compliance questionnaire in App Store Connect for each version.
    for key in ("ITSAppUsesNonExemptEncryption", "ITSEncryptionExportComplianceCode"):
        assert key not in info, f"{path}: omit {key} for per-version export compliance"
    assert info["UISupportedInterfaceOrientations"] == ["UIInterfaceOrientationPortrait"]
    assert info["UIUserInterfaceStyle"] == "Light"
    assert len(set(info["CFBundleDocumentTypes"][0]["LSItemContentTypes"])) == 8
    assert not any(k in info for k in ("NSAppTransportSecurity", "UIBackgroundModes",
                                       "NSLocalNetworkUsageDescription", "NSBonjourServices"))


verify_info(root / "App/Info.plist")
notices = (repo / "THIRD_PARTY_NOTICES").read_bytes()
license_text = (root / "Typography/OFL.txt").read_bytes()
assert hashlib.sha256(license_text).hexdigest() == "eba32c75a444c3f1d4e753f9d93b6ab2712ef70d702e1e4906cbff3b4e90c0eb"
assert b"VeilDraftSerif.otf" in notices and license_text in notices
assert plist(root / "Shared/Group.entitlements") == {
    "com.apple.security.application-groups": ["group.org.veildraft.ios"]}
library = (root / "App/Library.swift").read_text()
limits = library.split("case .limits:", 1)[1].split("case .engine:", 1)[0]
about = library.split('Text("关于素稿")', 1)[1].split("func makeTarget", 1)[0]
for page, filename in [("privacy", "PRIVACY.md"), ("support", "SUPPORT.md")]:
    url = "https://github.com/siegfried-lizch/veildraft" + f"/blob/main/docs/{filename}"
    assert re.search(rf'static let {page} = URL\(\s*string: "{re.escape(url)}"\)', library), page
    assert f"Link(destination: PublicPage.{page})" in about, page
    assert (repo / "docs" / filename).is_file(), filename
assert "Link(destination: PublicPage.privacy)" in limits
routes = (root / "App/Routes.swift").read_text()
desktop = (repo / "apps/desktop/src/lib/errors.ts").read_text()
pairs = dict(re.findall(r'"(\w+)"\s*:\s*\.(\w+)', routes))
expected = dict(re.findall(r'^  ([A-Z]\w+): "(\w+)"', desktop, re.M))
expected.update(ERR_OUTPUT_EXISTS="retry", ERR_CREDENTIALS_UNAVAILABLE="retry",
                ERR_QUICK_BATCH_NOT_FOUND="importKey",
                ERR_QUICK_BATCH_UNDECRYPTABLE_FOREIGN_HOST="importKey",
                ERR_NER_ENGINE_LOADING="useRuleOnly")
for key, action in expected.items():
    assert pairs.get(key) == action, key
for path in (repo / "crates/veildraft-app/src").glob("mobile*/**/*.rs"):
    assert set(re.findall(r'"(ERR_\w+)"', path.read_text())) <= pairs.keys()
assert set(re.findall(r'"(ERR_\w+)"', (repo/"crates/veildraft-app/src/mobile.rs").read_text())) <= pairs.keys()
assert pairs["Overlap"] == "dismiss"
assert len(pairs) >= 93
for path in list((root/"App").glob("*.swift")) + list((root/"Share").glob("*.swift")):
    src = path.read_text()
    assert not re.search(r"安卓|android", src, re.I), path
    assert not re.search(r'URLSession|NWConnection|UIPasteboard\.general\.(?:items|strings|data)\b', src)
    for literal in re.findall(r'"([^"\n]*)"', src):
        if not re.search(r'[一-龥]', literal):
            continue
        assert not re.search(r'隐匿|[（(]弱[）)]|(?<!其他)定量|等比例缩放|便携模式|标准模式|AI 人名|精细识别|'
                             r'(?<![A-Za-z])(?:ONNX|ORT|XNNPACK|Jetsam|OOM|scrypt|age|FFI|C ABI|JSON|'
                             r'Share Extension|FileProvider|ContentResolver|Keystore|Keychain|FLAG_SECURE|UTF-16)(?![A-Za-z])', literal), literal
    for role, title in re.findall(r'\b(Button|Menu|Picker|Toggle)\(\s*"([^"\\]+)"', src):
        assert len(title.replace(" ","")) <= (6 if role=="Button" else 10), title
    for title in re.findall(r'Text\(\s*"([^"\\]+)"\s*\)\.(?:warning|note)\(', src):
        assert len(title.replace(" ","")) <= 22, title
print("privacy, copy and routes OK", len(pairs))
if len(sys.argv)==1:
    sys.exit(0)

archive = Path(sys.argv[1])
app = archive / "Products/Applications/VeilDraft.app"
ext = app / "PlugIns/Handoff.appex"
check_tree(app)
verify_info(app/"Info.plist")
assert plist(ext/"Info.plist")["NSExtension"]["NSExtensionPointIdentifier"]=="com.apple.share-services"
assert not list(ext.rglob("*.onnx"))
assert not list(app.rglob("large-int8"))
assert not list(app.rglob("*.xctest"))
for path in [app,ext]:
    assert "Typography/VeilDraftSerif.otf" in plist(path/"Info.plist")["UIAppFonts"]
    for name in ["VeilDraftSerif.otf", "OFL.txt"]:
        assert (path/"Typography"/name).read_bytes() == (root/"Typography"/name).read_bytes()
    assert plist(path/"PrivacyInfo.xcprivacy")["NSPrivacyTracking"] is False
    assert subprocess.check_output(["lipo","-archs",path/path.stem], text=True).strip()=="arm64"
ext_binary=(ext/"Handoff").read_bytes()
assert len(ext_binary)<1_000_000
for token in [b"OrtGetApiBase",b"vd_call",b"veildraft_core",b"onnxruntime",b"scrypt"]:
    assert token not in ext_binary
assert notices == (app/"THIRD_PARTY_NOTICES").read_bytes()
assert notices in (app/"VeilDraft").read_bytes()
for token in [b"ONNX Runtime 1.23.2",b"Eigen",b"Mozilla Public License Version 2.0",b"eigen-mirror/eigen/tree/1d8b82b07408"]:
    assert token in notices
for path in (repo/"target/ner/base-int8").iterdir():
    assert path.read_bytes()==(app/"base-int8"/path.name).read_bytes()
raw=sum(p.stat().st_size for p in app.rglob("*") if p.is_file())
out=archive.with_suffix(".inspection.zip")
with zipfile.ZipFile(out,"w",compression=zipfile.ZIP_DEFLATED) as z:
    for p in app.rglob("*"):
        if p.is_file():
            z.write(p, "Payload/"+str(p.relative_to(app.parent)))
print("app",raw,"zip",out.stat().st_size,"extension binary",len(ext_binary))
print("notices",len(notices),hashlib.sha256(notices).hexdigest())
assert max(raw,out.stat().st_size)<=200_000_000
