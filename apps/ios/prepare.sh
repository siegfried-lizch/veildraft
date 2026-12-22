#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p target/ner/base-int8
verify() { echo "$1  $2" | shasum -a 256 -c -; }
verify 25fe172f7fcdf34f2b5b02c8b997f6b88abc282956849d4af4335af23d0c4e4a target/ort.zip
unzip -p target/ort.zip runtimes/ios/native/onnxruntime.xcframework.zip >target/ios.zip
unzip -oq target/ios.zip -d target
verify c2ee6e4d9e9c2b69603c5a5ce43c63d6fb36dcd1771500febeeb2d2a419f4eda target/onnxruntime.xcframework/ios-arm64/onnxruntime.framework/onnxruntime
verify 84df104076eb03f0748b854fe07ae724010470252860d8a6c9feba778a24a05a target/onnxruntime.xcframework/ios-arm64_x86_64-simulator/onnxruntime.framework/onnxruntime
verify b4a11e3e4ae1e5feafe68e2c71b567f0ee7d95d2b867af19c6ef17bac8c21c04 target/ner/base-int8/int8.onnx
verify 53ff61207898738bbdc000f38abebef01041c8d23b6270c11855fc692d0a3ad6 target/ner/base-int8/tokenizer.json
verify bdf7e0c690e4b85ef24fe8ccc837d8477d8d3e524485cb2952de2ac49d47759d target/ner/base-int8/manifest.json
for triple in aarch64-apple-ios aarch64-apple-ios-sim; do
  scripts/build-mobile.sh "$triple"
done
