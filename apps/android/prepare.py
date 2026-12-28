"""Stage verified arm64 inputs after scripts/build-mobile.sh."""
import os
import sys
from pathlib import Path
from hashlib import sha256
from zipfile import ZipFile
import subprocess
import shutil

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / 'scripts'))
from release_assets import download, manifest, MODELS
from release_paths import clang_flags

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
OUT = HERE / 'build/mobile'
LIB = OUT / 'jni/arm64-v8a'
ASSETS = OUT / 'assets'
AAR = '82048d1f462218adae4ba76477089ab0ba76093d84f733540066db1a8ba6b827'
ORT = 'e40f09d07dc53726b8bfbf48a7907673b8f86718a057655a62790a39874a7302'
BASE = 'https://repo.maven.apache.org/maven2/com/microsoft/onnxruntime/onnxruntime-android/1.23.2/'


def obtain(path, url, digest):
    if not path.exists():
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(download(url, digest))
    if sha256(path.read_bytes()).hexdigest() != digest:
        raise SystemExit('Unexpected input: ' + path.name)
    return path


def prepare():
    LIB.mkdir(parents=True, exist_ok=True)
    ASSETS.mkdir(parents=True, exist_ok=True)
    aar = obtain(ROOT/'target/ort.aar', BASE+'onnxruntime-android-1.23.2.aar', AAR)
    with ZipFile(aar) as archive:
        (LIB/'libonnxruntime.so').write_bytes(archive.read('jni/arm64-v8a/libonnxruntime.so'))
    shutil.copyfile(ROOT/'target/aarch64-linux-android/release/libveildraft_mobile.so',
                    LIB/'libveildraft_mobile.so')
    host = 'darwin' if sys.platform == 'darwin' else 'linux'
    clang = Path(os.environ['ANDROID_NDK_HOME']) / 'toolchains/llvm/prebuilt' / (
        host + '-x86_64/bin/aarch64-linux-android26-clang')
    subprocess.run([clang, *clang_flags(), '-shared', '-fPIC', '-O2', '-Wl,-z,defs,-z,max-page-size=16384',
                    HERE/'src/main/bridge.c', '-L', LIB, '-lveildraft_mobile',
                    '-o', LIB/'libbridge.so'], check=True)
    for name, digest in manifest().items():
        if name.startswith('base-int8/'):
            src = obtain(Path(os.environ.get('VD_NER', ROOT/'target/ner'))/name,
                         MODELS+'/resolve/main/'+name, digest)
            (ASSETS/name).parent.mkdir(exist_ok=True)
            shutil.copyfile(src, ASSETS/name)
    for name in ('LICENSE', 'THIRD_PARTY_NOTICES', 'DATA_PROVENANCE.md'):
        shutil.copyfile(ROOT/name, ASSETS/name)
    shutil.copyfile(HERE/'runtime.txt', ASSETS/'android-runtime.txt')


if __name__ == '__main__':
    prepare()
