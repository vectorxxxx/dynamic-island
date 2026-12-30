# Quicker 场景与轮盘

在 Quicker 中为应用窗口建立场景，用本机注册表中的工作流 ID 绑定动作。脚本读取 `%LOCALAPPDATA%/DynamicIsland/workflows.json`，也可通过环境变量 `DYNAMIC_ISLAND_WORKFLOWS` 指定路径。请将示例编号和脚本路径替换为本机值。

在“运行程序”步骤选择 `powershell.exe` 或 `pwsh.exe`，参数示例如下。

```text
-NoProfile -File "C:\Tools\dynamic-island\integrations\quicker\launch-island.ps1" -WorkflowId demo-task -DryRun
```

`-DryRun` 只打印 JSON。移除后向本机发送预览请求。只有已启用且 `entryPoints` 包含 `quicker` 的工作流可以启动。可用 `-BaseUrl http://127.0.0.1:8787` 调整端口。脚本自动读取 `DYNAMIC_ISLAND_TOKEN`。

上报进度时追加 `-State event -EventState running -Title "示例任务" -Detail "正在核对" -RunId "已有任务编号"`。省略编号会创建新任务。

也可用内置 HTTP 模块向 `http://127.0.0.1:8787/launch` 发送 POST，设置 `Content-Type: application/json`，启用鉴权时添加 `Authorization: Bearer <token>`。请求体如下。

```json
{"workflowId":"demo-task","source":"quicker","dryRun":true}
```

反向调用约定为 `C:\Program Files\Quicker\QuickerStarter.exe -c "runaction:动作ID?参数"`，参数按 URI 编码。模拟总线不会启动进程。
