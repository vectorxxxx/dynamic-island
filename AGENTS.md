# 开发验证与发布

修改前端后在 desktop 执行 pnpm exec tsc --noEmit 和 pnpm run build。修改 Rust 后在 desktop/src-tauri 执行 cargo test --lib 和 cargo check。按改动范围补充脚本、CLI 或采集器验证。

- 公开历史始于 v0.9.0，禁止向公开仓库推送早期历史、标签或安装包。仅提交项目文件。工作流从本机发现和读取，不得提交个人目录、内部链接、真实技能配置、提示词、私钥或令牌。提交前运行 pnpm privacy:check。使用当前仓库的 GitHub 隐私邮箱。
- 使用 Conventional Commits。新增用 feat，修复、性能优化及用户可感知重构分别用 fix、perf、refactor。不兼容改动在类型后加 !。文档、测试和维护不单独发版。首个稳定版需明确确认兼容承诺。
- 功能验证并提交后默认执行 pnpm release:prepare。使用 changelog-generator 和 changelog-automation 按 Keep a Changelog 整理中文说明与迁移提示。运行 pnpm release:check、node --test scripts/release.test.mjs 和受影响的验证。发版提交标题使用 release: vX.Y.Z。
- 默认推送 main，在同一仓库的 Windows release 工作流中从 main 签名发布。验证公开说明、更新清单、签名和安装包，详见[发布说明](docs/release.md)。提醒用户在设置中检查更新。
- 仅在明确要求本地部署或需要同步旧版计划任务采集器时使用[本机部署指南](docs/dev-ops.md)。先核对实际目标目录和任务路径。禁止按名称批量停止进程或绕过桌面隔离启动程序。
