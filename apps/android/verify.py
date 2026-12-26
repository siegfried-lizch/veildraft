"""Check the signed package, not the source manifest. Run after assembleRelease."""
import os
import re
import subprocess
import sys
from hashlib import sha256
from pathlib import Path
from zipfile import ZipFile, ZIP_STORED

from prepare import ROOT, HERE, ORT, manifest


def require(ok, msg):
    if not ok:
        raise SystemExit(msg)


def permissions(text):
    require(text.startswith('package: org.veildraft.android\n'), 'Unexpected package')
    for name in ('INTERNET', 'ACCESS_NETWORK_STATE', 'READ_EXTERNAL_STORAGE',
                 'WRITE_EXTERNAL_STORAGE', 'MANAGE_EXTERNAL_STORAGE'):
        require('android.permission.' + name not in text, 'Forbidden permission: ' + name)


def verify(apk):
    tools = Path(os.environ['ANDROID_HOME'])/'build-tools/35.0.0'
    subprocess.run([tools/'apksigner', 'verify', '--verbose', apk], check=True)
    subprocess.run([tools/'zipalign', '-c', '-P', '16', '4', apk], check=True)
    dump = subprocess.check_output([tools/'aapt', 'dump', 'permissions', apk], text=True)
    permissions(dump)
    tree = subprocess.check_output([tools/'aapt', 'dump', 'xmltree', apk, 'AndroidManifest.xml'], text=True)
    permissions(dump + tree)
    for key in ('allowBackup', 'fullBackupContent', 'usesCleartextTraffic'):
        require(re.search(r'android:' + key + r'\(0x\w+\)=\(type 0x12\)0x0\s', tree), key)
    require('android:dataExtractionRules' in tree and 'android:debuggable' not in tree, 'Release flags')
    require(apk.stat().st_size <= 200_000_000, 'Package larger than 200 MB')
    with ZipFile(apk) as z:
        files = set(z.namelist())
        require(len(files) == len(z.namelist()), 'Duplicate paths')
        model = 'assets/base-int8/int8.onnx'
        require({p for p in files if p.endswith('.onnx')} == {model}, 'Model inventory')
        require(z.getinfo(model).compress_type == ZIP_STORED, 'Compressed model')
        for n, digest in manifest().items():
            if n.startswith('base-int8/'):
                require(sha256(z.read('assets/' + n)).hexdigest() == digest, n)
        require(sha256(z.read('lib/arm64-v8a/libonnxruntime.so')).hexdigest() == ORT, 'Unexpected runtime')
        for n in ('LICENSE', 'THIRD_PARTY_NOTICES', 'DATA_PROVENANCE.md'):
            require(z.read('assets/' + n) == (ROOT/n).read_bytes(), n)
        require(z.read('assets/android-runtime.txt') == (HERE/'runtime.txt').read_bytes(), 'Runtime inventory')
        notices = z.read('assets/THIRD_PARTY_NOTICES')
        require((ROOT/'apps/ios/Typography/OFL.txt').read_bytes() in notices, 'VeilDraft Serif license')
        require(notices in z.read('lib/arm64-v8a/libveildraft_mobile.so'), 'In-app notices')
        start = notices.index(b'Eigen\n\nMPL v2.0\n')
        section = notices[start:].split(b'\n_____\n', 1)[0].strip()
        require(sha256(section).hexdigest() ==
                '29169b7cc5d46e4572cacd82f02c7c748fd1b062b56e111d35d3ab2b4c252606', 'Eigen license')
    print(dump, apk.stat().st_size, 'bytes')
    (apk.parent/'SHA256SUMS').write_text(sha256(apk.read_bytes()).hexdigest() + '  ' + apk.name + '\n')


if __name__ == '__main__':
    verify(Path(sys.argv[1]))
