# Windows 灵动岛交互选型

## 结论

继续使用当前的 Tauri 应用。Crest 适合希望用其任务栏、控制中心和桌面工具作为主要产品的团队。我们的核心是业务工作流、命令面板、审批、剪贴板和传感器。保留这些模块和签名升级链路，逐项引入成熟交互，迁移范围更小。

## 本次核对的源码

| 参考版本 | 关键实现 | 处理方式 |
| --- | --- | --- |
| [Crest 09a8392](https://github.com/andrealo20/crest/blob/09a839288258f234f1feb1a731ca4b6d480739d2/src/notch/useNotchState.ts) | 悬停先预览，再展开，移出有宽限时间。[动效预设](https://github.com/andrealo20/crest/blob/09a839288258f234f1feb1a731ca4b6d480739d2/src/design/motion.ts)区分进入和退出 | 参考交互行为，用项目已有的 Framer Motion 11 实现。未合并 GPL 源码 |
| [Islet 08f6f9b](https://github.com/goprocker/Islet/blob/08f6f9ba46b6cfa542f041cdaa1806385b63b2af/renderer/notch.js#L55-L70) | 进入 120 ms，离开 400 ms，反向操作取消计时器 | 适配到 islandHover.ts，浏览器和 Windows 共用。跨到独立通知时保留已展开的面板 |
| [WinIslands f151451](https://github.com/JudeKwong/WinIslands/blob/f15145184eff7f0c489d5830450d7afd041562e7/src/WinIslands/UI/IslandWindow.Notifications.cs#L94-L117) | WPF 铃铛衰减摆动 | 将 0.95 秒曲线移植到 animations.ts，保留应用标识，系统减少动态效果时停用 |

Islet 和 WinIslands 的 MIT 声明随 desktop/public 下的许可证文件进入前端构建产物。

## 直接基于 Crest 的代价

- [Crest 的配置](https://github.com/andrealo20/crest/blob/09a839288258f234f1feb1a731ca4b6d480739d2/src-tauri/tauri.conf.json)使用自己的应用标识和更新地址。替换应用需保留现有签名密钥对应的公钥、NSIS 升级路径和本地设置，并测试从旧版覆盖升级。
- [Crest 的横幅模块](https://github.com/andrealo20/crest/blob/09a839288258f234f1feb1a731ca4b6d480739d2/src-tauri/src/banners.rs)支持修改 Windows 应用通知设置。当前项目保持岛与横幅独立，不改系统通知偏好。
- Crest 采用 GPLv3，当前 desktop 采用 MIT。若对外分发基于 Crest 的修改版，应先评估 GPLv3 第 5、6 条对整体许可和对应源码提供方式的要求。
- 如今后需要完整桌面外壳，先在独立分支验证工作流触发、通知共存、快捷键、设备采集及旧版升级，再决定是否切换。

## 复验

在 desktop 目录使用 Node 24 执行 node --test scripts/island-hover.test.mjs。手动检查快速划过浏览器标签、点击胶囊、移出后立即返回、悬停独立横幅及系统关闭动画五种场景。

后续进展见 [Windows 交互开发路线](windows-interaction-roadmap.md)。
