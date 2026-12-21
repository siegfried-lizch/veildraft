# 参与 VeilDraft

请用最小合成用例说明预期输出和实际差异。禁止提交客户名称、真实合同或财报、真实脱敏样本、映射本、密钥、签名凭据、私有路径及带个人信息的截图。合成证件号和统一社会信用代码须生成合法校验位。大模型和安装包放在被忽略的 target 目录。

## 提交前

依赖已缓存时，在仓库根目录执行以下命令。依赖公告库需预先准备。若使用历史浅克隆，请改用完整副本。

~~~sh
python3 scripts/model_assets.py
cargo fmt --all --check
cargo deny --offline --locked check
cargo clippy --offline --workspace --all-targets --locked -- -D warnings
cargo test --offline --workspace --locked
cargo run --offline --locked -p veildraft-cli -- self-check
python3 fixtures/ooxml/verify.py
npm --prefix apps/desktop ci --offline --ignore-scripts --no-audit --no-fund
npm --prefix apps/desktop run build
npm --prefix apps/desktop test
npm --prefix apps/desktop run gate
python3 scripts/test_macos_package.py
python3 scripts/test_oss_audit.py
python3 scripts/oss-audit.py
~~~

界面门禁使用无头 Chrome，可设置 CHROME 指向本地程序。识别弹窗由单测逐格比对 [公开基准](docs/MODEL_BENCHMARKS.md)。调整识别规则时同时补充命中、误报和还原测试。请勿降低样例阈值、覆盖留出集或跳过失败用例。

## 模型与文档回归

按 README 准备双模型和本平台运行库。以下命令使用 macOS shell。Windows 下请使用对应 DLL、带 .exe 后缀的评测程序及绝对路径。

~~~sh
export VEILDRAFT_TEST_NER="$PWD/target/ner"
export VEILDRAFT_TEST_PDFIUM="$PWD/target/pdfium/libpdfium.dylib"
cargo build --offline --locked --release -p veildraft-core --features ner-eval --example ner_eval
cargo build --offline --locked --release -p veildraft-ner --example prompt_eval
cp target/release/examples/prompt_eval target/ner/
python3 scripts/check-recognition.py
cargo test --offline --locked -p veildraft-core --test office_cases_corpus -- --include-ignored
cargo test --offline --locked -p veildraft --test dual_office -- --ignored
cargo test --offline --locked -p veildraft real_switch_and_degrade -- --ignored
cargo test --offline --locked -p veildraft desktop_office_e2e -- --ignored
VEILDRAFT_TEST_LARGE=1 cargo test --offline --locked -p veildraft desktop_office_e2e -- --ignored
python3 scripts/redline-regression.py
~~~

评测器只接收文本。评分程序在外部核对区间、类别、公共机构误替和额外提示。审计覆盖工作区、暂存区、全部可达提交及其文件，含嵌套办公压缩包。它能发现已知标记和常见凭据模式，无法证明任意名称均为虚构。请独立复核新增语料的生成方式、文件属性及内嵌对象。
