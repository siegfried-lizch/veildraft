# 素稿 iOS

iPhone、iOS 16.4 起，使用 Apple Silicon 和 Xcode。测试目标需要 iOS 17 或以上。应用与扩展分别使用 `org.veildraft.ios` 和 `org.veildraft.ios.share`，二者均须绑定 `group.org.veildraft.ios`。签名团队通过构建参数指定，不写入仓库。

## 本地构建

在仓库根目录准备以下离线输入。

* 将 [Microsoft.ML.OnnxRuntime 1.23.2](https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.23.2/microsoft.ml.onnxruntime.1.23.2.nupkg) 原包放在 `target/ort.zip`。
* 将仓库 README 指向的均衡模型放在 `target/ner/base-int8/`，目录中只放 `int8.onnx`、`tokenizer.json` 和 `manifest.json`。
* Rust 工具链需已装 `aarch64-apple-ios` 和 `aarch64-apple-ios-sim` 目标，预先缓存锁文件依赖。修改 Rust 或更新原生输入后重新执行准备脚本。脚本检查原包、框架双切片与模型摘要。

```bash
bash apps/ios/prepare.sh
python3 apps/ios/verify.py
project=apps/ios/VeilDraft.xcodeproj
for scheme in VeilDraft Interaction; do
    xcodebuild -project "$project" -scheme "$scheme" -destination "platform=iOS Simulator,name=$SIMULATOR" test
done
xcodebuild -project "$project" -scheme VeilDraft -destination 'generic/platform=iOS' \
    -archivePath "$PWD/target/VeilDraft.xcarchive" DEVELOPMENT_TEAM="$TEAM" archive
python3 apps/ios/verify.py target/VeilDraft.xcarchive
```

仅在空白测试模拟器运行测试。交互测试使用中文系统和合成文本，要求系统分享列表中能选到素稿，保留测试记录和截图。应用只在离开完成页或重启时清理导出件。收文后立即清理共享副本，正在处理其他文稿时会等到返回工作台再接收。仅用于本地检查的压缩文件以 `.inspection.zip` 结尾。不具备签名条件时可用 `CODE_SIGNING_ALLOWED=NO` 检查结构，此结果不能证明设备安装或分发签名通过。

Rust 和运行时仅静态链接到应用目标。扩展只接收一个输入并按 64 KiB 分块写入受保护目录。应用通过系统粘贴控件接收用户主动粘贴的文字。打印诊断时禁止包含文件名、路径、密钥、正文及总线载荷。

标题优先使用系统宋体。缺少简体宋体时使用随包的 VeilDraft Serif，来自 Noto Serif CJK SC Regular 的界面用字子集，按 SIL OFL 1.1 许可重新命名并分发。字体和许可一同保存在 Typography 中，不需要联网下载。更新标题后应检查新增字形。
