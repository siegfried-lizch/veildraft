# VeilDraft 代码签名政策

## v1.1.0

macOS arm64 正式发行时，VeilDraft.app、PDFium、ONNX Runtime 和 DMG 须由同一团队使用 Developer ID Application 证书签名，并启用硬化运行时和安全时间戳。应用和 DMG 须分别通过 Apple 公证并装订票据。发行 ZIP 须包含已装订的应用。发布前，解压后的应用与 DMG 均须通过 Gatekeeper 检查。

Windows x64 便携包仍未签名，SmartScreen 可能显示未知发布者。请从 [GitHub Releases](https://github.com/siegfried-lizch/veildraft/releases) 下载 v1.1.0 的安装包和同版 `SHA256SUMS`。解压前在 PowerShell 中运行 `Get-FileHash -Algorithm SHA256 .\VeilDraft-1.1.0-Windows-x64-portable.zip`，将结果与清单中同名文件的摘要逐位比对。如不一致，请勿运行。

## v1.0.2

macOS arm64 的 VeilDraft.app、PDFium、ONNX Runtime 和 DMG 均由同一团队使用 Developer ID Application 证书签名，启用了硬化运行时和安全时间戳。应用和 DMG 分别通过 Apple 公证并装订票据。发行 ZIP 包含已装订的应用。解压后的应用与 DMG 均通过 Gatekeeper 检查。

Windows x64 便携包仍未签名，SmartScreen 可能显示未知发布者。请从 [GitHub Releases](https://github.com/siegfried-lizch/veildraft/releases) 下载 v1.0.2 的安装包和同版 `SHA256SUMS`。解压前在 PowerShell 中运行 `Get-FileHash -Algorithm SHA256 .\VeilDraft-1.0.2-Windows-x64-portable.zip`，将结果与清单中同名文件的摘要逐位比对。如不一致，请勿运行。

## v1.0.1

macOS arm64 的 VeilDraft.app、PDFium、ONNX Runtime 和 DMG 均由同一团队使用 Developer ID Application 证书签名，启用了硬化运行时和安全时间戳。应用和 DMG 分别通过 Apple 公证并装订票据。发行 ZIP 包含已装订的应用。解压后的应用与 DMG 均通过 Gatekeeper 检查。v1.0.0 保持原有临时签名。

Windows x64 便携包仍未签名，SmartScreen 可能显示未知发布者。请从 [GitHub Releases](https://github.com/siegfried-lizch/veildraft/releases) 获取对应版本的安装包和 `SHA256SUMS`，核对下载文件的 SHA-256。

## v1.0.0

[发行工作流](../.github/workflows/release.yml)在 GitHub Actions 的 Windows x64 原生主机上从 `v1.0.0` 标签构建便携包，并在独立目录解压、启动和自检。

发布当日 GitHub 免费 macOS arm64 主机容量受限。维护者在 Apple Silicon 维护机上从同一公开标签对应的提交离线构建 macOS 应用及磁盘映像，使用临时签名并核验随包组件。

两端安装包与两份解压文件清单统一列入 `SHA256SUMS`，一并发布在 [GitHub Releases](https://github.com/siegfried-lizch/veildraft/releases)。请下载对应的安装包和总清单。

- Windows 便携包中的 VeilDraft.exe 没有第三方代码签名，SmartScreen 可能显示未知发布者。解压前在 PowerShell 中运行 `Get-FileHash -Algorithm SHA256 .\VeilDraft-1.0.0-Windows-x64-portable.zip`，与清单中同名文件的摘要逐位比对。
- macOS 应用及磁盘映像使用临时签名，未获 Apple 公证。系统可能阻止打开。在终端中运行 `shasum -a 256 文件名`，核对下载的 ZIP 或 DMG。

摘要能检查文件是否与发布清单一致，无法验证发布者身份。来源存疑、校验不符或设备策略禁止运行时，请勿运行，并通过项目问题区报告。

## macOS 正式构建与验收

[本地打包脚本](../scripts/package-macos.sh)支持 Developer ID Application 签名和 Apple 公证。默认构建仍使用临时签名，设置 `VEILDRAFT_MAC_DEVELOPMENT=1` 仅供本机开发验包。这两种模式都不能作为正式公证的证明。

维护者在 Apple Silicon 上按 [构建说明](../README.md) 准备双模型和依赖。在钥匙串中配置与私钥配对的有效 Developer ID Application 证书，按 [Apple 公证说明](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow) 用 `xcrun notarytool store-credentials` 交互保存凭据。不要将密码、私钥或回执放入源码、命令行参数或发行附件。

仅在获准向 Apple 提交时运行以下命令。团队标识和配置名用本机实际值替换。

~~~sh
VEILDRAFT_MAC_TEAM_ID='团队标识' VEILDRAFT_NOTARY_PROFILE='钥匙串配置名' \
  VEILDRAFT_NER_DIR="$PWD/target/ner" bash scripts/package-macos.sh --notarize
~~~

脚本先核验上游摘要，分别签署 PDFium 与 ONNX Runtime 的副本，再将签后摘要编入应用。应用和动态库必须来自同一团队。双模型推理和篡改拒载通过后，脚本向 Apple 提交应用压缩包，收到 `Accepted` 后把票据装订到应用，再重新生成 ZIP。随后用已装订的应用制作只读 DMG，单独签名、提交和装订。支持 `diskutil image create from` 的系统使用仅含 VeilDraft.app 的父目录制盘，旧系统沿用 `hdiutil create`。脚本只读挂载成品，核对卷根的应用与原件逐文件一致，并复验签名。

只有当此次命令成功退出，解压出的应用和磁盘映像均通过 `codesign`、`stapler validate` 和 `spctl` 检查，才使用本次生成的发行件。两次提交的 JSON 回执保存在脚本打印的 `target/notary.*` 目录。提交中断应先按编号查询状态，避免重复提交。发行前须核对版本和最终摘要，并在发行说明中明确该版签名状态。

## Windows

Windows 便携包仍未签名。计划申请 SignPath Foundation 开源项目免费签名服务，接入后再更新对应版本的说明。
