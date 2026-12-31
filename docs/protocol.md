# 本地总线协议（第 1 版）

默认基址为 `http://127.0.0.1:8787`，只绑定 IPv4 回环地址。原型可用 PORT 覆盖端口。后续 aixiasang/Dynamic-Island-for-Windows 的 Tauri 2 Rust 后端应保持相同路径、字段和响应语义。

## 传输与安全

请求和响应采用 UTF-8 JSON。POST 顶层必须为对象，客户端发送 `Content-Type: application/json`。按原始字节限制为 512 KiB（524288 字节），包括分块上传。设置非空环境变量 DYNAMIC_ISLAND_TOKEN 后所有 POST 均须携带 `Authorization: Bearer <token>`。GET 包括健康检查均免鉴权。本机其他程序可读状态，建议启用令牌，勿在事件中传递凭据或邮件正文。服务不开放跨域许可。扩展应从具备回环地址访问权限的后台发起请求。

成功统一返回 200。错误形如 `{"error":"未知工作流"}`。400 表示 JSON、参数或上下文无效，401 表示鉴权失败，404 表示路由、工作流或确认目标不存在，409 表示工作流冲突或当前不可确认，413 表示超限，429 表示活动任务已达 128 条。启动白名单仅包含注册表中启用的项。

## 查询

| 请求 | 返回 |
| --- | --- |
| GET /health | `{"ok":true}` |
| GET /workflows?q=yw | `{"workflows":[...]}`，返回完整启用项。可省略 q，按 id、标题、分组、Skill 和别名做忽略大小写的子串匹配 |
| GET /status | `{"tasks":[],"pending":[],"badges":{}}`，依次为活动任务、其中等待确认的任务、最近一次扩展汇总 |

## POST /launch

```json
{"workflowId":"sample-export","source":"utools","date":"2026-12-22","dryRun":true}
```

必填 workflowId 和 source。来源限 island、utools、quicker、oa-ext 且须在该项 entryPoints 中。可选 date 是有效日历日期 YYYY-MM-DD，prompt 为非空白字符串，最多 4000 个 Unicode 码点且不含 NUL。dryRun 为可选布尔值，省略时只预演。桌面端收到显式的 `dryRun: false` 会尝试真实启动，模拟 Hub 始终只入队。以下为预演示例。

```json
{"runId":"示例编号","workflowId":"sample-export","source":"utools","title":"导出示例","state":"queued","dryRun":true,"timestamp":"2026-12-22T00:00:00.000Z"}
```

context 通常可省略或为 null。none 无需上下文，index 传 OA 消息索引对象，mail 传邮件及检查点对象。demand 强依赖单据，sample-link 从灵动岛或 uTools 启动也须先取得扩展提供的有效上下文。示例中的编号仅用于展示格式。

```json
{
  "workflowId": "sample-link",
  "source": "oa-ext",
  "context": {
    "workflow": "sample-link",
    "mode": "create",
    "demand": {
      "url": "https://example.org/requests/detail?RowGuid=12345678-1234-1234-1234-123456789abc"
    }
  }
}
```

mode 允许 create 或 feedback。页面地址须逐项匹配私有注册表的 `demandUrlPrefixes`，缺省拒绝。RowGuid 后可依次附加 ProcessVersionInstanceGuid、WorkItemGuid，均为 GUID。沿用原启动脚本格式校验，不联网核验单据。启动参数中的上下文和提示词不写入状态。

## POST /event

必填非空字符串 source、title 及枚举 state。可选 runId、workflowId、detail 为字符串，payload 为对象，timestamp 建议使用 ISO 8601 日期时间，省略时取服务端时间。扩展用以下请求整体替换角标，不创建任务，返回 `{"ok":true}`。

```json
{"source":"oa-ext","state":"badge","title":"消息汇总","payload":{"unread":3,"pendingRead":1,"collector":"online"}}
```

任务事件省略 runId 时分配新编号，跟踪已有任务须回传其编号。queued、running、need_confirm 分别表示排队、运行、等待确认。done、error 表示结束。模拟 Hub 会移除终态记录，桌面端可保留实际任务供用户查看。按到达顺序更新，无历史持久化。

桌面端任务快照中的可选字段 `canReturnTerminal` 表明已登记本机启动的终端。终端关闭时撤销，任务先结束且终端仍在时可以继续查看。通过 `/event` 上报 PID、同名标题或该字段不能创建或转移窗口绑定。回跳仅由桌面按钮触发，无 HTTP 激活接口。

```json
{"source":"quicker","runId":"示例编号","state":"need_confirm","title":"请核对结果","detail":"等待用户确认"}
```

## POST /confirm

`{"runId":"示例编号","decision":"approve","note":"已核对"}` 中 note 为可选字符串。仅接受等待确认的任务。approve 模拟恢复为 running，reject 以 error 结束并移除。返回含 decision 的任务快照。确认不会触发任何实际写入。

## POST /hook/claude 与 POST /hook/codex

模拟 Hub 接受 JSON 对象并返回 `{"ok":true,"simulated":true}`。桌面端按代理和 `session_id` 更新会话，返回 `{}`。等待、失败和完成提醒携带会话标识与本次开始时间，复用相同编号的新会话不会继承旧提醒的操作。

如已配置 `island-cli` 转发 Codex Hook，配套 CLI 可通过子进程环境关联灵动岛启动的终端。关联值仅在本次运行的活跃子进程中匹配，不写入日志或状态接口。无需手填该字段或改动全局设置。其他客户端沿用现有协议。

## POST /hook/antigravity

桌面端按 `conversationId`（回退 `session_id`）区分会话，缺失或空白时忽略。事件取 `hookEventName`、`hook_event_name` 或 `event`。可选字段包括 `cwd`、`workspacePaths`、`title`、`lastUserInput`、`toolCall.name`、`toolCall.args` 和 `error`。Mock 只校验鉴权和 JSON 对象并返回模拟成功。同步命令 `island-cli antigravity <事件名>` 透传对象，缺少事件名时补入，转发失败也输出 `{}` 并退出 0。

`Stop` 时若 `fullyIdle` 为布尔值 false，保持 working。否则按 `terminationReason` 处理：

- 缺失、空或 `NO_TOOL_CALL` → done，提示完成。
- `ERROR`、`MAX_INVOCATIONS`、`MAX_FORCED_INVOCATIONS`、`MAX_TOKEN_BUDGET_EXCEEDED` → error，提示异常。
- 用户取消、终止钩子、终止步骤、注入响应及其他未知值 → idle，无提示。

## 双向调用与交互避让

- uTools 通过 POST /launch 调用总线。反向调用格式为 `utools://插件应用名称/指令?参数`。
- Quicker 使用 POST /launch 和 POST /event。反向调用格式为 `C:\Program Files\Quicker\QuickerStarter.exe -c "runaction:动作ID?参数"` 或 `quicker:runaction:动作ID?参数`。
- 浏览器扩展 通过 POST /launch 传 index、mail 或 demand，通过 POST /event 上报 badge。反向调用仅为后续约定，参数应按 URI 编码，模拟服务不会打开链接或启动进程。
- 绝不占用 uTools 默认 Alt+Space，也不接管鼠标中键、长按右键和轮盘手势，保留 Quicker 与 uTools 超级面板操作。屏幕顶部 y=0 保持鼠标穿透，禁止布置拦截点击的透明热区，避免遮挡浏览器标签栏。

## 今日未读自动流水线（仅事件）

扩展通过 `POST /event` 发送 `source: "oa-ext"`、`workflowId: "oa-unread-today"`、`title: "今日未读"`。同一批次沿用 runId，状态依次为 `queued`、`running`、`done` 或以 `error` 结束。可选 payload 建议携带 trigger、newCount、processed、failed、mode，分别表示触发来源、新增数、成功数、失败数和运行模式。角标仍用独立的 `badge`，不改变 `POST /launch`。

模拟与桌面 Hub 已支持 `source: "oa-ext"` 通过 `POST /event` 上报 `oa-unread-today`。其他来源上报该 ID、上报其他未知 ID 或对该 ID 请求 `POST /launch` 均返回 404。启动仍受注册表白名单限制。
