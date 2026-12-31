# Windows x64 构建与发布

[源码与安装包](https://github.com/vectorxxxx/dynamic-island)使用同一个仓库。旧版更新地址已停用。v0.8.0 及更早版本需手动从 [Releases](https://github.com/vectorxxxx/dynamic-island/releases/latest) 下载新版覆盖安装一次。后续在设置中选择「检查更新」。

## 本机验证

使用 Node.js 22、pnpm 10、Rust MSVC、Windows SDK 和 .NET 10 SDK。在根目录和 desktop 分别执行 pnpm install --frozen-lockfile。根目录运行 pnpm test 和 pnpm privacy:check，其他检查见 [AGENTS.md](../AGENTS.md)。

修改 NSIS 安装钩子后，用 PowerShell 7 在根目录运行 `./desktop/scripts/test-installer-lock.ps1`。脚本调用 Tauri 缓存中的 `makensis.exe`，可用 `-MakeNsis` 指定其他位置。测试在临时目录验证全新安装、短暂占用、持续占用和只读文件，未写入实际安装目录。安装器每 200 毫秒重试，最多等待 12 秒。若仍提示文件无法写入，请先关闭占用该文件的程序，再选择重试，避免跳过主程序。

## 签名发布

1. 仅在受信任的维护者仓库配置 Actions Secret TAURI_SIGNING_PRIVATE_KEY。如签名密钥带密码，另配 TAURI_SIGNING_PRIVATE_KEY_PASSWORD。客户端只包含验证用公钥。仓库分支和派生仓库不得共用签名私钥。派生项目需替换更新地址及公钥。
2. 提交功能后执行 pnpm release:prepare，审核 CHANGELOG.md 和版本，运行 pnpm release:check、pnpm privacy:check、node --test scripts/*.test.mjs。发版提交标题为 release: vX.Y.Z。
3. 推送 main，在 Actions 中选择 Windows release，从 main 手动运行。也可以推送对应版本的 vX.Y.Z 标签，同一版本只用一种方式。工作流使用本仓库临时令牌创建 Release。上传前检查提交身份、源码、前端构建和解包后的安装文件。
4. 匿名获取 [latest.json](https://github.com/vectorxxxx/dynamic-island/releases/latest/download/latest.json)，核对版本和说明。确认安装包及 history.json 可下载，清单中的 signature 与同一安装包的 .sig 一致，校验安装包 SHA256。更新签名用于客户端验签，不能替代 Windows Authenticode。

## 隐私检查

开发机可将额外禁用词逐行写入 Git 目录下的 privacy-patterns.txt。持续集成可通过 PRIVACY_PATTERNS 密钥提供相同内容。检查只报告文件名和规则类别。自动检查无法识别所有上下文，发布前仍须人工审核差异。公开 Git 历史从 v0.9.0 的无父提交开始。更早版本只保留更新说明，不在本仓库推送早期标签、分支或旧安装包。首版校验要求完整历史和唯一根提交。后续版本从最近一次发版提交计算版本增量。
