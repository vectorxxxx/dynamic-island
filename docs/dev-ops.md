# Windows 本机部署

一般用户请使用[签名安装包](release.md)。仅在需要独立开发副本时，从项目根目录运行 pnpm deploy:local。默认目标为当前用户本地应用数据目录下的 DynamicIsland-Dev。可在 PowerShell 7 中运行下列命令指定目标。

    ./scripts/deploy-local.ps1 -TargetDir (Join-Path $env:LOCALAPPDATA 'DynamicIsland-Dev')

- 在 desktop 安装依赖并准备 Windows 构建工具。脚本支持 -SkipBuild、-NoRestart 和 -SkipSidecar。仅在已有最新产物时跳过构建。
- 如需同步已存在的采集器计划任务，先核对任务的可执行路径，显式指定其对应的开发副本根目录。文件占用时按实际路径定位进程，不按名称批量停止。
- 核对主程序、CLI 和采集器的 SHA256。正常启动后复核进程 PID 及路径。如果输出 SKIP_RESTART，表示文件已部署而界面未启动，请从真实桌面打开目标目录中的 dynamic-island.exe。
- 回退前先退出开发副本，核对目标路径，再恢复已验证的备份。不要覆盖安装版或删除本机工作流配置。
