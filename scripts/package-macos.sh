#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

# 仅构建机取固定版本，应用运行时没有下载逻辑。
python3 scripts/prepare-pdfium.py
lib=target/pdfium/mac/libpdfium.dylib
mkdir -p target/pdfium/mac target/artifacts target/release/bundle/dmg
cp target/pdfium/libpdfium.dylib "$lib"
identity=-
if [[ "${VEILDRAFT_MAC_DEVELOPMENT:-}" == 1 ]]; then
  identity=$(security find-identity -v -p codesigning | awk '/Apple Development:/{print $2}')
  [[ "$identity" =~ ^[[:xdigit:]]{40}$ ]] || { echo '需要唯一有效的 Apple Development 身份'; exit 1; }
  codesign --force --options runtime --sign "$identity" --timestamp=none "$lib"
else
  echo '临时签名仅验包。系统可能阻止加载 PDF 组件，不能据此放行 PDF。'
fi
export VEILDRAFT_MAC_PDFIUM_HASH=$(shasum -a 256 "$lib" | awk '{print $1}')
unset VEILDRAFT_SIGNED_ORT_SHA256
if [[ -n "${VEILDRAFT_NER_DIR:-}" ]]; then
  # 先校验上游原件，仅签临时副本。主程序只绑定该副本的最终字节。
  stage=$(mktemp -d target/ner.XXXXXXXX)
  trap 'rm -rf "$stage"' EXIT
  python3 scripts/model_assets.py --mac "$VEILDRAFT_NER_DIR" --output "$stage"
  ort=libonnxruntime.1.23.2.dylib
  if [[ "$identity" != - ]]; then
    codesign --force --options runtime --sign "$identity" --timestamp=none "$stage/$ort"
    codesign --verify --strict "$stage/$ort"
    VEILDRAFT_SIGNED_ORT_SHA256=$(shasum -a 256 "$stage/$ort" | awk '{print $1}')
    export VEILDRAFT_SIGNED_ORT_SHA256
  fi
fi
CI=true TAURI_CLI_NO_VERSION_CHECK=true npm --prefix apps/desktop run tauri -- build --ci --config '{"bundle":{"resources":{"../../../target/pdfium/mac/libpdfium.dylib":"libpdfium.dylib"}}}' --bundles app -- --locked --offline
app=target/release/bundle/macos/VeilDraft.app
cmp apps/desktop/src-tauri/icons/icon.icns "$app/Contents/Resources/icon.icns"
if [[ -n "${VEILDRAFT_NER_DIR:-}" ]]; then
  ditto "$stage" "$app/Contents/Resources/ner"
fi
if [[ "$identity" != - ]]; then
  codesign --force --options runtime --sign "$identity" --timestamp=none "$app"
elif [[ -n "${VEILDRAFT_NER_DIR:-}" ]]; then
  codesign --force --sign - --timestamp=none "$app"
fi
codesign --verify --deep --strict "$app"
if [[ -n "${VEILDRAFT_NER_DIR:-}" ]]; then
  diff -qr "$stage" "$app/Contents/Resources/ner"
  if [[ "$identity" != - ]]; then
    team=$(codesign -dv --verbose=4 "$app" 2>&1 | sed -n 's/^TeamIdentifier=//p')
    [[ "$team" =~ ^[A-Z0-9]{10}$ ]]
    for dylib in "$app/Contents/Resources/ner/$ort" "$app/Contents/Resources/libpdfium.dylib"; do
      codesign --verify --strict -R="certificate leaf[subject.OU] = \"$team\"" "$dylib"
    done
    # 与应用使用相同指纹、团队签名和硬运行时，实际加载并执行合成推理。
    cargo build --offline --locked --release -p veildraft-ner --example prompt_eval
    cp target/release/examples/prompt_eval "$stage/"
    codesign --force --options runtime --sign "$identity" --timestamp=none "$stage/prompt_eval"
    for mode in --lite --large; do
      printf '%s\n' '"经协商，李星舟与周雨桐共同签署合同。"' | "$stage/prompt_eval" --review "$mode" |
        grep -Fx '[[[12,21],[24,33]],[[12,21],[24,33]]]'
    done
    printf x >> "$stage/$ort"
    if "$stage/prompt_eval" </dev/null 2>"$stage/rejected"; then
      echo '运行库被改动后仍可加载，请检查签后指纹校验' >&2
      exit 1
    fi
    grep -q 'Invalid' "$stage/rejected"
  fi
fi
cmp LICENSE "$app/Contents/Resources/LICENSE"
cmp THIRD_PARTY_NOTICES "$app/Contents/Resources/THIRD_PARTY_NOTICES"
cmp "$lib" "$app/Contents/Resources/libpdfium.dylib"
ditto -c -k --norsrc --noextattr --keepParent "$app" target/artifacts/VeilDraft-macOS.app.zip
version=$(node -p "require('./apps/desktop/package.json').version")
for key in CFBundleShortVersionString CFBundleVersion; do
  [[ "$(/usr/libexec/PlistBuddy -c "Print :$key" "$app/Contents/Info.plist")" == "$version" ]]
done
[[ -x "$app/Contents/MacOS/veildraft" ]]
dmg="target/release/bundle/dmg/VeilDraft_${version}_$(uname -m).dmg"
hdiutil create -ov -format UDZO -volname VeilDraft -srcfolder "$app" "$dmg"
codesign --force --sign "$identity" --timestamp=none "$dmg"
codesign --verify --strict "$dmg"
hdiutil verify "$dmg"
cp "$dmg" target/artifacts/
