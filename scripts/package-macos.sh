#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

fail() { echo "$*" >&2; exit 1; }
digest() { shasum -a 256 "$1" | awk '{print $1}'; }

# 仅显式指定 --notarize 时才允许提交 Apple。禁止 Tauri 在资源装入前自行签名或公证。
unset APPLE_SIGNING_IDENTITY APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD
unset APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID APPLE_API_KEY APPLE_API_KEY_PATH APPLE_API_ISSUER
unset VEILDRAFT_SIGNED_ORT_SHA256
identity=-
timestamp=--timestamp=none
team=${VEILDRAFT_MAC_TEAM_ID:-}
profile=${VEILDRAFT_NOTARY_PROFILE:-}
notarize=false
if (( $# )); then
  [[ $# == 1 && $1 == --notarize ]] || fail '用法：package-macos.sh [--notarize]'
  [[ ${VEILDRAFT_MAC_DEVELOPMENT:-} != 1 ]] || fail '开发签名与公证互斥'
  [[ "$team" =~ ^[A-Z0-9]{10}$ && -n "$profile" && -n "${VEILDRAFT_NER_DIR:-}" ]] ||
    fail '公证需要 VEILDRAFT_MAC_TEAM_ID、VEILDRAFT_NOTARY_PROFILE 和 VEILDRAFT_NER_DIR'
  identity=$(security find-identity -v -p codesigning |
    awk -v team="$team" '/"Developer ID Application: / && $NF == "(" team ")\"" {print $2}')
  [[ "$identity" =~ ^[[:xdigit:]]{40}$ ]] || fail '指定团队需要唯一有效的 Developer ID Application 身份'
  xcrun --find stapler >/dev/null
  xcrun notarytool history --keychain-profile "$profile" --output-format json >/dev/null
  timestamp=--timestamp
  notarize=true
elif [[ -n "$team" || -n "$profile" ]]; then
  fail '提供了正式签名配置，请明确使用 --notarize 或清除配置'
elif [[ "${VEILDRAFT_MAC_DEVELOPMENT:-}" == 1 ]]; then
  identity=$(security find-identity -v -p codesigning | awk '/"Apple Development: /{print $2}')
  [[ "$identity" =~ ^[[:xdigit:]]{40}$ ]] || fail '需要唯一有效的 Apple Development 身份'
else
  echo '临时签名仅验包。系统可能阻止加载 PDF 组件，不能据此放行 PDF。'
fi

verify_team() {
  local requirement="anchor apple generic and certificate leaf[subject.OU] = \"$team\""
  if $notarize; then
    requirement+=" and certificate leaf[field.1.2.840.113635.100.6.1.13] exists"
  fi
  codesign --verify --strict -R="$requirement" "$1"
}

sign() {
  codesign --force --options runtime "$timestamp" --sign "$identity" "$1"
  codesign --verify --strict "$1"
  if $notarize; then
    verify_team "$1"
    # 读完签名详情，避免提前关闭管道使 codesign 在 pipefail 下返回 141。
    codesign -dv --verbose=4 "$1" 2>&1 | grep '^Timestamp=.' >/dev/null || fail "缺少安全时间戳 $1"
  fi
}

submit() {
  local receipt="$receipts/$1.json"
  echo "公证回执 $receipt"
  xcrun notarytool submit "$2" --keychain-profile "$profile" --wait --output-format json > "$receipt"
  python3 scripts/macos_release.py receipt "$receipt"
  xcrun stapler staple "$3"
  xcrun stapler validate "$3"
}

# 仅构建机取固定版本，应用运行时没有下载逻辑。
python3 scripts/prepare-pdfium.py
lib=target/pdfium/mac/libpdfium.dylib
mkdir -p target/pdfium/mac target/artifacts target/release/bundle/dmg
tmp=$(mktemp -d target/package.XXXXXXXX)
trap 'rm -rf "$tmp"' EXIT
stage="$tmp/ner"
ort=libonnxruntime.1.23.2.dylib
cp target/pdfium/libpdfium.dylib "$lib"
if [[ "$identity" != - ]]; then
  sign "$lib"
fi
VEILDRAFT_MAC_PDFIUM_HASH=$(digest "$lib")
export VEILDRAFT_MAC_PDFIUM_HASH
if [[ -n "${VEILDRAFT_NER_DIR:-}" ]]; then
  # 先校验上游原件，仅签临时副本。主程序只绑定该副本的最终字节。
  python3 scripts/model_assets.py --mac "$VEILDRAFT_NER_DIR" --output "$stage"
  if [[ "$identity" != - ]]; then
    sign "$stage/$ort"
    VEILDRAFT_SIGNED_ORT_SHA256=$(digest "$stage/$ort")
    export VEILDRAFT_SIGNED_ORT_SHA256
  fi
fi
CARGO_ENCODED_RUSTFLAGS=$(python3 scripts/release_paths.py rustflags)
export CARGO_ENCODED_RUSTFLAGS
CI=true TAURI_CLI_NO_VERSION_CHECK=true npm --prefix apps/desktop run tauri -- build --ci --config '{"bundle":{"resources":{"../../../target/pdfium/mac/libpdfium.dylib":"libpdfium.dylib"}}}' --bundles app -- --locked --offline
app=target/release/bundle/macos/VeilDraft.app
resources="$app/Contents/Resources"
cmp apps/desktop/src-tauri/icons/icon.icns "$resources/icon.icns"
if [[ -n "${VEILDRAFT_NER_DIR:-}" ]]; then
  ditto "$stage" "$resources/ner"
fi
if [[ "$identity" != - ]]; then
  sign "$app"
  actual_team=$(codesign -dv --verbose=4 "$app" 2>&1 | sed -n 's/^TeamIdentifier=//p')
  [[ "$actual_team" =~ ^[A-Z0-9]{10}$ ]] || fail '应用缺少团队标识'
  [[ -z "$team" || "$team" == "$actual_team" ]] || fail '应用签名团队不符'
  team=$actual_team
  verify_team "$resources/libpdfium.dylib"
elif [[ -n "${VEILDRAFT_NER_DIR:-}" ]]; then
  codesign --force --sign - --timestamp=none "$app"
fi
codesign --verify --deep --strict "$app"
if [[ -n "${VEILDRAFT_NER_DIR:-}" ]]; then
  diff -qr "$stage" "$resources/ner"
  if [[ "$identity" != - ]]; then
    verify_team "$resources/ner/$ort"
    # 用与应用相同的签后指纹、团队和硬运行时，实际加载并执行合成推理。
    cargo build --offline --locked --release -p veildraft-ner --example prompt_eval
    cp target/release/examples/prompt_eval "$stage/"
    sign "$stage/prompt_eval"
    for mode in --lite --large; do
      printf '%s\n' '"经协商，李星舟与周雨桐共同签署合同。"' | "$stage/prompt_eval" --review "$mode" |
        grep -Fx '[[[12,21],[24,33]],[[12,21],[24,33]]]'
    done
    printf x >> "$stage/$ort"
    if "$stage/prompt_eval" </dev/null 2>"$stage/rejected"; then
      fail '运行库被改动后仍可加载，请检查签后指纹校验'
    fi
    grep -q 'Invalid' "$stage/rejected"
    echo '双模型推理及篡改拒载通过'
  fi
fi
cmp LICENSE "$resources/LICENSE"
cmp THIRD_PARTY_NOTICES "$resources/THIRD_PARTY_NOTICES"
cmp "$lib" "$resources/libpdfium.dylib"
version=$(node -p "require('./apps/desktop/package.json').version")
for key in CFBundleShortVersionString CFBundleVersion; do
  [[ "$(/usr/libexec/PlistBuddy -c "Print :$key" "$app/Contents/Info.plist")" == "$version" ]]
done
[[ -x "$app/Contents/MacOS/veildraft" ]]

python3 scripts/release_paths.py bundle "$app"
zip="$tmp/VeilDraft-macOS.app.zip"
dmg="$tmp/VeilDraft_${version}_$(uname -m).dmg"
ditto -c -k --norsrc --noextattr --keepParent "$app" "$zip"
if [[ -n "${VEILDRAFT_SIGNED_ORT_SHA256:-}" ]]; then
  # 上传前复核完整文件清单，拒绝夹带构建目录中的额外文件。
  python3 scripts/macos_release.py archive "$zip"
fi
if $notarize; then
  receipts=$(mktemp -d target/notary.XXXXXXXX)
  submit app "$zip" "$app"
  zip="$tmp/stapled/VeilDraft-macOS.app.zip"
  mkdir "$tmp/stapled"
  # 重新归档已装订的应用，并检查用户实际解压出的副本。
  ditto -c -k --keepParent "$app" "$zip"
  ditto -x -k "$zip" "$tmp/check"
  unpacked="$tmp/check/VeilDraft.app"
  diff -qr "$app" "$unpacked"
  codesign --verify --deep --strict "$unpacked"
  verify_team "$unpacked"
  verify_team "$unpacked/Contents/Resources/libpdfium.dylib"
  verify_team "$unpacked/Contents/Resources/ner/$ort"
  xcrun stapler validate "$unpacked"
  spctl -a -vv --type execute "$unpacked"
fi
# diskutil 将源目录的内容放到卷根，不能直接把 .app 当作源目录。
if diskutil image create from --help >/dev/null 2>&1; then
  image_tool=diskutil
  mkdir "$tmp/volume"
  ditto "$app" "$tmp/volume/VeilDraft.app"
  diskutil image create from --format UDZO --volumeName VeilDraft "$tmp/volume" "$dmg"
else
  image_tool=hdiutil
  hdiutil create -format UDZO -volname VeilDraft -srcfolder "$app" "$dmg"
fi
if [[ "$identity" != - ]]; then
  sign "$dmg"
else
  codesign --force --sign - --timestamp=none "$dmg"
fi
if $notarize; then
  submit dmg "$dmg" "$dmg"
  verify_team "$dmg"
  spctl -a -vv --type open --context context:primary-signature "$dmg"
fi
codesign --verify --strict "$dmg"
hdiutil verify "$dmg"
python3 scripts/macos_release.py image "$dmg" "$app" "$image_tool"
cp "$zip" "$dmg" target/artifacts/
mv "$dmg" target/release/bundle/dmg/
