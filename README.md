# 素稿 · VeilDraft

**素稿（VeilDraft）**是一款纯离线的中文办公文档脱敏与可逆还原桌面工具，主要面向**政府公文、金融投行、法律实务与财务会计**等高敏感文书场景。将文档拖入工作区，在本地核对机构、人名、证件与金额并导出代号副本（便于外发协作或交由 AI 辅助审阅）；收到改稿后，再用原项目或批次记录一键还原。

VeilDraft is an offline desktop app for redacting Chinese office documents and restoring placeholders locally, designed for sensitive workflows in **government, finance, legal, and accounting**. It combines deterministic rules with two optional CPU models—documents and encrypted mappings never leave your device.

## 下载安装

- **[GitHub Releases](https://github.com/siegfried-lizch/veildraft/releases)**　Windows x64 请完整解压便携包，保留同级文件和模型目录，再运行 VeilDraft.exe。需要系统 WebView2。macOS Apple Silicon 可使用磁盘映像或应用压缩包，按系统提示验证来源。请用随附 SHA256SUMS 核对下载件。
- **[Hugging Face · veildraft-ner-zh](https://huggingface.co/siegfried-lizch/veildraft-ner-zh)**　双模型桌面包已含权重。单独准备源码构建时可取用 base-int8 与 large-int8 两个目录。软件不会联网补装组件。

## 使用建议

1. 偶尔处理单份文件可用极速模式。多次往返、统一术语或处理文字版 PDF 时建立项目，妥善保存主口令和纸面恢复码。
2. 查看摘要。可选的本地模型复用一次预测做双向复筛，不增加第二轮模型推理。低置信候选需人工确认。数值可按列选择，金额支持随机等比缩放或遮罩，公开锚点强制遮罩。金额、比率和定量处理采用十进制运算。
3. 导出前检查文档、表格、批注、嵌入和缓存。DOCX、XLSX、PPTX 按字节区间改写，保留未改部件的压缩数据，CSV 保留编码与字段结构。全包残留检查发现受保护的原文时拦截导出。
4. 映射本用 age 双钥匙加密。跨设备交接请使用加密交接包，分开传递口令。只向外部接收方提供核对过的脱敏副本。

## 识别模式

| 对比维度 | 纯规则 | 均衡识别 · 本地小模型 | 精细识别 · 本地大模型 |
| --- | --- | --- | --- |
| **联网与上传** | 纯本地，不联网不上传 | **纯本地模型，不联网不上传** | **纯本地模型，不联网不上传** |
| **扫描速度（1 万字合同）** | **< 0.5 秒（秒出）** | **约 6 秒**（千字 ~0.65 秒） | **约 13 秒**（千字 ~1.28 秒） |
| **扫描速度（5 万字长文）** | **约 1–2 秒** | **约 32 秒** | **约 1 分钟** |
| **首次加载模型耗时** | 0 秒 | 约 0.4 秒 | 约 0.9 秒 |
| **模型体量与参数** | 无模型 | 153 MB（12 层，约 1.1 亿参数） | 394 MB（24 层，约 3.3 亿参数） |
| **内存占用与配置要求** | 软件仅占 ~0.2 GB<br>现役 Win10/11/Mac 均可 | 额外约 0.4 GB<br>最低 4–8 GB，**8 GB 多开流畅** | 额外约 0.9 GB<br>**最低 8 GB 可用，推荐 12–16 GB+** |
| **债券/城投等** | 机构与简称覆盖 **57%** | 协同覆盖 **71%**<br>漏网人名找回 **97%**（准确率 96%） | 协同覆盖 **78%**<br>漏网人名找回 **97%**（准确率 **100%**） |
| **IPO/股权等** | 机构与简称覆盖 **12%** | 协同覆盖 **51%**（准确率 97%）<br>漏网人名找回 **86%** | 协同覆盖 **58%**（准确率 **97%**）<br>漏网人名找回 **76%** |
| **政府公文/招投标等** | 机构与简称覆盖 **60%** | 协同覆盖 **71%**<br>漏网人名找回 **92%**（准确率 97%） | 协同覆盖 **72%**<br>漏网人名找回 **90%**（准确率 **100%**） |
| **法律/行政处罚等** | 机构与简称覆盖 **51%** | 协同覆盖 **83%**（准确率 **100%**）<br>漏网人名找回 **94%**（准确率 **100%**） | 协同覆盖 **83%**（准确率 **100%**）<br>漏网人名找回 **94%**（准确率 **100%**） |
| **会计/财务/资产评估等** | 机构与简称覆盖 **72%** | 协同覆盖 **94%**（准确率 **100%**）<br>（本批样本无人名对照） | 协同覆盖 **94%**（准确率 **100%**）<br>（本批样本无人名对照） |

以上数据为「内置规则 + 本地模型协同」在 499 段真实公开五大行业文档上的离线评测结果（公共机构误替全为 0）；扫描速度与内存占用以实测 Windows 办公本（四线程 CPU）为参考，实际耗时随电脑配置与文档复杂度浮动，外发前请快速核对可疑词列表。

详见[评测口径与建议配置](docs/MODEL_BENCHMARKS.md)。电脑内存有限时先选均衡识别。任何模式都可能漏识，请核查速览和原件。比例缩放会保留相对关系，敏感程度高时优先遮罩。

## 支持范围

支持 DOCX、XLSX、PPTX、CSV、TXT、Markdown。旧版 .doc、.xls、.ppt 及宏文档请先另存为受支持的格式。项目模式的电子 PDF 可提取为可还原的 TXT，或导出单向涂黑、不可还原的图片 PDF。扫描件不支持 OCR。请单独检查图片、印章及截图。清除的元数据不会随文字一同恢复。

## 从源码构建

使用稳定版 Rust（edition 2024）、Node.js 24 或更新版本、Python 3.9+、cargo-deny 和本平台的 Tauri 2 构建工具。先在构建环境准备 Cargo 与 npm 缓存。缓存齐备后可离线运行以下命令。

~~~sh
npm --prefix apps/desktop ci --offline --ignore-scripts --no-audit --no-fund
npm --prefix apps/desktop run build
npm --prefix apps/desktop test
cargo build --offline --locked -p veildraft-cli
cargo test --offline --locked --workspace
cargo run --offline --locked -p veildraft-cli -- self-check
~~~

桌面构建还需准备 PDFium 和可选识别组件。将对应平台 PDFium 放入 target/pdfium，文件名和摘要见 scripts/prepare-pdfium.py。该构建脚本在本地库和 wheel 均缺失时会从 PyPI 获取固定版本，离线环境须预置文件。

将模型库中的两个子目录放入 target/ner，再放入本平台 ONNX Runtime 1.23.2 CPU 动态库及上游 LICENSE、ThirdPartyNotices.txt。按 [组件清单](crates/veildraft-ner/SHA256SUMS) 比对，设置 VEILDRAFT_NER_DIR 为该目录的绝对路径。未设置时构建纯规则包。可用下列命令构建桌面发行文件。

**macOS arm64**

~~~sh
export CARGO_NET_OFFLINE=true
export npm_config_offline=true
export VEILDRAFT_NER_DIR="$PWD/target/ner"
bash scripts/package-macos.sh
~~~

默认使用本地临时签名，未公证。系统可能限制本地构建的动态库加载。

**Windows x64 MSVC · PowerShell**

~~~powershell
$env:CARGO_NET_OFFLINE = "true"
$env:npm_config_offline = "true"
$env:VEILDRAFT_NER_DIR = (Resolve-Path target/ner).Path
python scripts/prepare-pdfium.py win
npm --prefix apps/desktop run tauri -- build --ci --no-bundle --target x86_64-pc-windows-msvc -- --locked --offline
python scripts/package-windows.py
~~~

构建产物位于 target/artifacts。更多门禁与模型复验见[贡献指南](CONTRIBUTING.md)。

## 许可与设计

[Apache-2.0](LICENSE) · [第三方声明](THIRD_PARTY_NOTICES) · [代码签名政策](docs/CODE_SIGNING_POLICY.md) · [模型与数据来源](DATA_PROVENANCE.md) · [架构与安全边界](docs/ARCHITECTURE.md) · [界面规范](DESIGN.md) · [隐私政策](docs/PRIVACY.md) · [支持与帮助](docs/SUPPORT.md)

应用不包含联网客户端、后台更新或遥测。依赖和内容安全策略均设有离线限制。构建工具只在准备依赖时需要外部资源。
