# 30 秒接入 uTools

已有开发插件的用户，在「uTools 开发者工具」中重新加载本目录的 `plugin.json` 即可启用 `island-bridge`。点击灵动岛的具体插件指令时，此无界面入口从本机总线取出一次性任务，通过 `utools.redirect` 将原文直接交给指定插件。原有列表入口保持不变。

1. 保留仓库目录结构，在 uTools 开发者工具中选择本目录的 `plugin.json` → 接入开发。
2. 输入“灵动岛”、`island` 或 `hub` 打开列表，再输入本机工作流的名称、别名、分组或技能标识进行筛选。
3. 选中后按北京时间当天预览入队。需要单据上下文的工作流须从详情页发起。

优先读取本机总线，离线时读取 用户级 `%LOCALAPPDATA%/DynamicIsland/workflows.json`，可用 `DYNAMIC_ISLAND_WORKFLOWS` 指定其他路径。文件缺失时列表为空。启用鉴权时让 uTools 进程继承 `DYNAMIC_ISLAND_TOKEN`。插件不注册全局热键。
