# VeilDraft 代码签名政策

## v1.0.0

[发行工作流](../.github/workflows/release.yml)在 GitHub Actions 的 Windows x64 原生主机上从 `v1.0.0` 标签构建便携包，并在独立目录解压、启动和自检。

发布当日 GitHub 免费 macOS arm64 主机容量受限。维护者在 Apple Silicon 维护机上从同一公开标签对应的提交离线构建 macOS 应用及磁盘映像，使用临时签名并核验随包组件。

两端安装包与两份解压文件清单统一列入 `SHA256SUMS`，一并发布在 [GitHub Releases](https://github.com/siegfried-lizch/veildraft/releases)。请下载对应的安装包和总清单。

- Windows 便携包中的 VeilDraft.exe 没有第三方代码签名，SmartScreen 可能显示未知发布者。解压前在 PowerShell 中运行 `Get-FileHash -Algorithm SHA256 .\VeilDraft-1.0.0-Windows-x64-portable.zip`，与清单中同名文件的摘要逐位比对。
- macOS 应用及磁盘映像使用临时签名，未获 Apple 公证。系统可能阻止打开。在终端中运行 `shasum -a 256 文件名`，核对下载的 ZIP 或 DMG。

摘要能检查文件是否与发布清单一致，无法验证发布者身份。来源存疑、校验不符或设备策略禁止运行时，请勿运行，并通过项目问题区报告。

## 后续计划

计划在公开版稳定后申请 SignPath Foundation 的开源项目免费签名服务，并在具备条件后接入 Apple Developer ID 签名与公证。审批和接入进度将随版本更新，具体签名状态以该版发行说明为准。
