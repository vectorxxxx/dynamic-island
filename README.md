# Dynamic Island · Windows 灵动岛

[下载 Windows x64 安装包](https://github.com/vectorxxxx/dynamic-island/releases/latest) · [更新日志](CHANGELOG.md) · [构建与发布](docs/release.md)

公开源码和安装包从 v0.9.0 开始。更新日志保留之前版本的说明。

安装 v0.8.0 或更早版本的用户，请从上面的链接下载新版并覆盖安装一次。安装后可在设置中检查后续更新。请保留本机工作流配置。

桌面端从本机技能目录发现工作流，按用户选择的开关提供启动和状态查询。模拟 Hub 仅读取用户注册表进行预演，关闭即清空模拟状态。

| 工具 | 分工 |
| --- | --- |
| Hub | 读取注册表，校验入口，维护任务和角标 |
| 灵动岛 | 展示会话、任务和确认队列，支持从总览和提醒返回原会话 |
| uTools | 通过拼音、标题和关键词搜索启动 |
| Quicker | 快捷动作启动和进度上报 |
| Edge OA 扩展 | 提供索引、邮件、单据及未读汇总 |
| Claude Code / Codex / Antigravity | 自动监听会话日志，支持可选 Hook 实时增强。Antigravity 监听 `~/.gemini/antigravity/brain`、`~/.gemini/antigravity-cli/brain` 和可选的 `~/.gemini/antigravity-ide/brain`，可通过 `hooks.json` 接入实时事件。 |

## 返回 AI 会话

在「总览 → AI 会话」里，按卡片上的按钮返回工作现场。等待、出错和完成提醒也支持直接返回已识别的会话。键盘可用 Tab 选中按钮，按 Enter 或空格执行。

| 操作 | 何时可用 |
| --- | --- |
| 返回会话 | 已安装并注册协议的 Windows 版 Codex 可按[本地线程链接](https://learn.chatgpt.com/docs/reference/commands#deep-links)打开对话。灵动岛核对日志首条记录和文件名中的线程编号，排除子代理。无需额外安装 Hook。 |
| 返回终端 | 在「运行任务」点终端图标。仅适用于本次运行中由灵动岛实际启动且仍存活的终端。同名任务先展开再选。如果使用配套 CLI 转发 Codex Hook，会话行也可以关联到该终端。 |
| 打开目录 | 如果只知道本地项目位置，例如 Claude Code 或 Antigravity 上报的工作目录，可在资源管理器中打开。没有可靠目标时隐藏按钮。 |

Windows Terminal 已切换到其他标签、标题同步被关闭或目标不唯一时，灵动岛不会按标题猜测。原终端不可用时，可再点一次打开已核实的 Codex 对话或目录。按 Esc 可取消备用操作。Windows 限制前台切换时，查看任务栏提示。

## 本地运行

根目录使用 Node.js 22.12+ 和 pnpm 10。工作流校验依赖 Ajv，首次运行或锁文件变化后先安装根目录依赖。桌面端另在 desktop 中安装。

```powershell
pnpm install --frozen-lockfile
node scripts/validate-workflows.mjs
node scripts/test-mock-hub.mjs
node server/mock-hub.mjs
```

也可依次使用 `npm run validate`、`npm test`、`npm start`。启动后访问 http://127.0.0.1:8787/workflows ，按 Ctrl+C 停止。测试使用独立随机端口。

## 目录与维护

- 桌面端默认签名发布并通过客户端更新。仅按需使用 `pnpm deploy:local`，详见[本机部署与回滚](docs/dev-ops.md)。
- [签名发布与自动更新说明](docs/release.md)

## 本机目录

工作流默认从当前用户目录启动，可用环境变量 `DYNAMIC_ISLAND_WORKDIR` 指定现有绝对路径。项目缓存扫描默认查看用户目录下的 source/repos、projects 和 workspace。自定义位置可在 Windows 设置 `DYNAMIC_ISLAND_PROJECTS`，多个项目根目录以分号分隔。修改环境变量后请重新启动应用。

## 工作流配置

首次启动时打开「工作流与技能」并重新扫描。桌面端读取本机已安装的技能，按技能元数据展示，发现的独立技能默认关闭。多个联接指向同一份文件时只展示一次。无需私有配置也能逐项启用本机技能。

需要自定义别名、入口、默认提示或剪贴板匹配时，在用户目录维护 UTF-8 JSON。Windows 默认读取 `%LOCALAPPDATA%\DynamicIsland\workflows.json`，其他平台默认读取 `~/.config/DynamicIsland/workflows.json`。可用环境变量 `DYNAMIC_ISLAND_WORKFLOWS` 指向其他可信文件。文件缺失时没有预设工作流。旧版本用户升级前请将自己的注册表复制到这一位置，保留原有 `id` 以沿用开关，技能改名时更新 `skill`。

最小空注册表可按下例创建。

```json
{"version":1,"updatedAt":"2026-01-01T00:00:00Z","hub":"http://127.0.0.1:8787","workflows":[]}
```

- 用 [JSON Schema](config/workflows.schema.json) 核对字段。每项 `skill` 填已安装的技能名，避免绝对路径。开关偏好优先于注册表的 `enabled`，`requiresApproval` 标记本身不授予操作权限。
- `clipboardKeywords` 和可选的 `clipboardAction` 控制剪贴板建议。需要单据上下文时，配置 `contextMode` 为 `demand`，并在顶层 `demandUrlPrefixes` 列出允许的 HTTPS 页面完整路径，不含查询参数。缺省不接受单据链接。
- 可将具备预览、清理脚本和规则文件的本地技能绑定到 `nativeAction` 为 `disk-cleanup` 的工作流，启用原生磁盘面板。只绑定可信技能。
- 修改后运行 `pnpm validate`，桌面端重新扫描，模拟 Hub 重启生效，无需重新编译。可用 `node scripts/validate-workflows.mjs <文件路径>` 单独校验指定配置。不要将私有配置打包、提交或放入公共目录。本机查询接口可读启用项，请勿在提示词中保存密钥或敏感正文。

[本地总线协议](docs/protocol.md) 说明请求、状态及工具联动。

[划词建议与交互验收](docs/selection-evaluation-mvp.md)

[灵动岛需求路线图与首批验收方案](docs/capability-roadmap.md)

[设置中心 2.0 · 分类、交互与验收方案](docs/settings-center-v2.md)

[依赖优化方案](docs/dependency-optimization.md) · [v0.1.20 性能与兼容性记录](docs/performance-0.1.20.md) · [v0.1.21 架构与体验记录](docs/architecture-0.1.21.md) · [v0.1.22 安装版性能对比](docs/performance-0.1.22.md) · [v0.1.23–24 日志、划词与显存](docs/performance-0.1.23.md) · [v0.1.25 状态动效与显存实验](docs/performance-0.1.25.md)
