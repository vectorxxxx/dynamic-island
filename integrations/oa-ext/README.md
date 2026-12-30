# 浏览器扩展联调

将 `hub-reporter.js` 放进扩展包，在具备 `http://127.0.0.1/*` 主机权限的模块化后台用 `import "./hub-reporter.js"` 加载。页面脚本通过扩展消息转交后台。可使用具名导出或 `globalThis.DynamicIslandReporter`。

- 更新角标后调用 `void DynamicIslandReporter.reportBadge({ unread, pendingRead, collector, token })`，每次传完整汇总。
- 任务状态变化时调用 `reportTask({ runId, workflowId, state, title, detail, payload, token })`，沿用同一任务编号。
- 从本机工作流注册表取得 `workflowId`。有单据地址时调用 `launchWithContext({ workflowId, mode, demandUrl, token })`，模式为 `create` 或 `feedback`。单据页面必须和本机 `demandUrlPrefixes` 允许的 HTTPS 页面匹配。索引和邮件工作流直接传 `context`。

令牌只在后台提供。不要上报凭据或邮件正文。请求超时为 1500 毫秒，离线返回 `null`，服务端拒绝时检查返回对象的 `error`。不要等待上报完成再更新界面。

## 兼容未读事件

上报器保留 `reportUnreadPipeline({ runId, state, detail, payload, token })`。每批复用同一 runId，按 `queued` → `running` → `done` 或 `error` 顺序上报。该事件只允许来源 `oa-ext` 通过 `POST /event` 报送，不能用于启动工作流。详见[协议](../../docs/protocol.md)。
