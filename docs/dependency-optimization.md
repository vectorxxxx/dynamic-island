# 灵动岛依赖与性能优化建议

第一、二阶段的实际方案、取舍和复测见 [v0.1.20 性能与兼容性记录](performance-0.1.20.md)。第三阶段见 [v0.1.21 架构与体验记录](architecture-0.1.21.md)。

原评估基线为源码提交 81fb437（版本号 0.1.19），工作区有既存的工作流配置改动。本机安装版为 0.1.17。本文是评估记录，实验在内存或独立临时目录运行，均未部署。

## 决策摘要

建议第一轮拆成三个可单独回退的改动。先精简 CLI，再用 Ajv 接管标准校验，最后按需加载两个面板。若当前最在意的是后台耗电，优先采集下文的空闲基线，并把剪贴板事件化提前。文件变小、首屏变快、空闲耗电降低是三个独立目标。

| 顺序 | 改动 | 用户可感知的变化 | 性能与体积证据 | 维护成本与风险 |
|---|---|---|---|---|
| 1 | 精简 ureq 功能 | Hook 行为不变，随应用分发的 CLI 变小 | 独立 EXE 减少 1,061,376 B，约 66.8% | 低，确认本机 HTTP 契约 |
| 2 | Ajv 2020 + ajv-formats | 工作流配置错误可定位到字段 | 仅开发依赖，桌面包增量为零 | 低，保留业务校验，CI 需安装根依赖 |
| 3 | React.lazy 拆设置和磁盘清理 | 普通启动少处理两个低频页面，首次打开可能稍慢 | 入口 JS 降 21.9%，总 JS 基本不变 | 中，测量层和实际窗口须同步 |
| 4 | Win32 剪贴板事件、媒体变更事件 | 复制响应有望更快，减少空闲工作 | 复用 windows，未实测 CPU 降幅 | 中，必须处理失效、退出和回退 |
| 5 | time、reqwest 替换标准协议细节 | 时间边界与异常响应更一致 | 已进入主程序依赖树，增量须重新链接测量 | 中，协议与超时必须兼容 |
| 6 | Zustand 小范围试点、日志监听试点 | 降低无关重绘和日志发现延迟 | 需要 React Profiler 和文件 I/O 数据 | 中至高，先设退出条件 |

## 一、三项可以先做的改动

### 1. CLI 保留 ureq，只启用 JSON

[CLI](../desktop/crates/island-cli/src/main.rs) 固定向本机回环地址发送 HTTP POST，只使用 JSON、可选鉴权头和超时。当前 [Cargo.toml](../desktop/crates/island-cli/Cargo.toml) 启用了 [ureq 2.12.1](https://docs.rs/ureq/2.12.1/ureq/) 的默认 TLS 和 gzip。建议仅对这个二进制修改依赖。

~~~toml
ureq = { version = "2", default-features = false, features = ["json"] }
~~~

复制 CLI 源码、工作区锁文件和 release profile 到临时目录，分别离线构建。原配置 1,588,736 B，精简后 527,360 B。两组 cargo test --release 均为 3/3 通过。测量对象是独立构建的未压缩 EXE，签名安装包差值和启动耗时尚未测。主程序更新器的 HTTPS、代理与签名校验全部保持原样。

合入前在真实工作区用 cargo build -p island-cli --release 复测。覆盖三个 Hook 路由、Hub 离线、连接超时、可选令牌、Antigravity 回复。保留 250 ms 连接和 600 ms 总超时。若以后支持远端 HTTPS，重新开启相应能力。避免为了统一 HTTP 库把整个异步栈引进独立 CLI。

### 2. 用标准校验器替换手写 Schema 解释器

[校验脚本](../scripts/validate-workflows.mjs) 的 check 函数手动解释 [Draft 2020-12 注册表](../config/workflows.schema.json) 的部分关键字。新增 Schema 规则时，脚本可能继续通过却没有执行新约束。

根项目开发依赖使用 [Ajv 2020](https://ajv.js.org/json-schema.html) 与 [ajv-formats](https://ajv.js.org/guide/formats.html)。启用 strict、allErrors，输出 instancePath 和失败规则。保留工作流 ID 集合、上下文模式、去空格与忽略大小写的别名唯一性校验。发布前显式运行校验，并核对根目录安装步骤，不把依赖打进 desktop。

临时验证使用 Ajv 8.20.0、ajv-formats 3.0.1。当前 12 个工作流通过原脚本和新校验器。内存中插入首尾带空格的大写别名副本，单独使用 Ajv 仍通过，证实需要附加业务规则。补测缺字段、额外字段、非法日期、重复 ID 与错误 contextMode。新旧日期格式接受范围有差异时先确认契约。

### 3. 拆分面板，保留布局动画

[Island](../desktop/src/components/Island.tsx) 静态引入设置页，[ExpandedPanel](../desktop/src/components/ExpandedPanel.tsx) 静态引入磁盘清理。使用 [React.lazy](https://react.dev/reference/react/lazy) 和 Suspense，模块级共享同一次 import。鼠标进入入口或键盘聚焦时可预取。占位层维持当前面板高度，加载失败提供重试。后台测量树和前台树共用加载结果，避免同一页面创建两套异步状态。

Vite 生产构建通过临时 transform 改写导入，write=false。数值为字节，gzip 仅作可压缩性比较。后两列分别列出新增异步块和入口原始大小变化。

| 变体 | 入口 JS | 入口 gzip | 新增异步 JS | 入口降幅 |
|---|---:|---:|---:|---:|
| 当前 | 629,055 | 202,710 | 0 | — |
| 仅设置页延迟加载 | 515,748 | 162,570 | 113,155 | 18.0% |
| 设置和磁盘清理延迟加载 | 491,295 | 155,311 | 113,155 + 24,485 | 21.9% |
| 仅精简动画 | 586,273 | 189,956 | 0 | 6.8% |
| 设置延迟加载并精简动画 | 472,959 | 149,840 | 113,155 | 24.8% |

双面板方案上述三个块合计 628,935 B，比基线少 120 B。它的价值集中在首次加载。小型公共块、CSS、Tauri 内嵌压缩和 NSIS 不在表中。

**为什么暂缓精简动画**　[Motion 的 domAnimation](https://motion.dev/docs/react-reduce-bundle-size) 适用于基础动画和手势。ExpandedPanel 中有 7 处 layout，直接改用轻量集会失去列表重排动画。保留原配置，若再优化，优先研究把完整布局能力留在展开面板，并在慢速动画下检查进出、重排和双岛融合。

性能微测使用 Node 24 的 vm.SourceTextModule 在新上下文编译入口，正反交替 30 轮，丢弃前 4 轮。基线与仅设置拆分的第 13 个有序样本分别为 27.14 和 21.34 ms，约降 21%。未执行模块、渲染、调用 IPC 或启动 WebView2。双面板只测了构建体积。验收须另测启动到首次可交互、首次打开两个页面的耗时与高度变化。

## 二、常驻应用的性能重点

按定时器间隔推算的次数只能说明检查频率。以下没有把它换算成 CPU 或电量。

| 位置 | 已有实现 | 优先尝试 | 必须保留 |
|---|---|---|---|
| [剪贴板](../desktop/src-tauri/src/clipboard.rs) | 每 300 ms 醒来，利用序号避免重复读取 | [AddClipboardFormatListener](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-addclipboardformatlistener) 监听 WM_CLIPBOARDUPDATE，工作线程有限重试，注册失败回退 | 序号去重、自写抑制、敏感内容过滤、划词与复制区分，退出注销 |
| [媒体](../desktop/src-tauri/src/media.rs) | 800 ms 超时或命令后读取并发送状态，封面已分离 | 先比较状态避免重复发送，再订阅 [SMTC 变更事件](https://learn.microsoft.com/en-us/uwp/api/windows.media.control.globalsystemmediatransportcontrolssession)，播放中本地推进进度，定期校准 | 切换播放器重绑、暂停和拖动校正、频谱进程生命周期 |
| [日志观察](../desktop/src-tauri/src/observer.rs) | 1.5 秒发现文件，已有缓存、候选上限和尾读 | 有磁盘热点再用 [notify](https://docs.rs/notify/latest/notify/) 监听活动目录，按文件合并事件，保留低频补扫 | 新建日期目录、重命名、截断、休眠恢复、会话过期。持续写入必须设最大等待时间 |
| [根组件](../desktop/src/App.tsx) | 500 ms 更新 now，54 个 useState 调用 | 先按秒、分钟和动画拆订阅，闲置时钟只让可见消费者更新 | 倒计时、任务耗时和动画精度，独立划词窗口 |
| [光标命中](../desktop/src-tauri/src/window.rs) | 30 ms 检查穿透窗口 | 保留近岛高频检测，仅实测后考虑远离区域降频 | 穿透时仍能感知进入，负坐标、高 DPI、双岛间隙、快速划过 |
| [系统通知](../desktop/src-tauri/src/notifications.rs) | 1.5 秒轮询 | 先记录无变化调用占比，评估系统事件加低频补偿 | 权限变化、重复通知、应用屏蔽和未读状态 |

建议同机同电源策略分别测静置、连续复制、媒体播放、持续写日志和多屏切换。每个场景预热 1 分钟、采集 5 分钟、重复 3 次。记录主进程、关联 WebView2 和辅助进程的 CPU 时间、私有工作集、文件操作数、IPC 次数、React 提交次数与操作延迟 P95。只采集计数和耗时，使用合成输入。每次改变一个变量。建议以空闲 CPU 时间下降至少 15% 且无漏事件作为引入额外监听复杂度的条件，基线接近噪声时优先保持简单。

## 三、哪些前端库值得装

独立临时项目用 esbuild 0.28.2、ESM、minify、React 与 React DOM 外置。数字为导出表中功能的独立体积。主项目共享 Radix 等模块，最终增量需在实际接入时扣除共享模块和移除的旧代码。

| 候选 | 原始 / gzip 字节 | 建议 |
|---|---:|---|
| [Zustand](https://zustand.docs.pmnd.rs/reference/middlewares/persist) 5.1.1，create + persist | 2,721 / 1,377 | 最值得试点。先迁移低频偏好，按字段订阅。保留现有 localStorage 键、默认值和读取容错。高频媒体数据独立且不持久化 |
| [Lucide React](https://lucide.dev/guide/packages/lucide-react) 1.96.0，31 个相近图标 | 11,804 / 4,773 | [现有 31 个图标](../desktop/src/components/icons.tsx) 为 9,836 / 1,990。新增通用图标可按名引入，保留实心播放键与特色图标，避免全量替换 |
| [cmdk](https://github.com/pacocoursey/cmdk) 1.1.1，Command | 62,779 / 21,635 | [命令框](../desktop/src/components/CommandPalette.tsx) 有手写方向键、索引和过滤。若出现选中项不可见、键盘导航问题再试内联列表，保留自定义排序、OA 置顶与拼音别名，避免再建弹窗 |
| [TanStack Virtual](https://github.com/TanStack/virtual) 3.15.4，useVirtualizer | 46,186 / 13,505 | 通知应用上限 80，暂缓。只有清理记录等长列表实测卡顿时局部引入，复测动态高度与焦点 |

Zustand 的收益来自订阅范围和写入边界。若把所有状态一次订阅到 App，仍会导致根组件重绘。建议先用 React 自带能力隔离时钟，再决定是否引入。设置元数据、默认值和领域校验继续由项目管理。

## 四、Rust、采集器和集成的替换边界

| 模块 | 建议与代价 |
|---|---|
| [Hub 时间处理](../desktop/src-tauri/src/hub.rs) | 已有间接依赖 [time 0.3](https://docs.rs/time/latest/time/struct.OffsetDateTime.html)。优先替换逐年逐月换算，显式声明直接依赖。保留日期单值、空格分隔、UTC 限制和小数毫秒截断。用闰年、1970 边界、偏移量和旧消息做差异测试 |
| [硬件 HTTP 回退](../desktop/src-tauri/src/system_tools.rs) | 用现有 [reqwest](https://docs.rs/reqwest/latest/reqwest/struct.ClientBuilder.html) 客户端复用连接与响应解析，替代手写分块解码。只用于本机回退，禁用代理和重定向，保留 250 ms 连接、400 ms 读写语义和流式 2 MiB 限制。若需新增运行时或阻塞采集主循环，维持原实现 |
| [快捷键](../desktop/src-tauri/src/palette.rs) | [Tauri global-shortcut](https://v2.tauri.app/plugin/global-shortcut/) 可接管注册，现有双 ID 切换可在冲突时保留旧键。先证明可回滚，再考虑迁移。uTools 输入、焦点恢复与快捷键录入仍需定制 |
| [TS 类型](../desktop/src/types.ts) 与 Rust IPC | [tauri-specta](https://github.com/tauri-apps/tauri-specta) 可试生成一个只读命令的绑定，检查可选字段、枚举、事件和大整数。动态 JSON 与多来源兼容逻辑无法凭类型生成消除，暂缓全面引入 |
| [Hub](../desktop/src-tauri/src/hub.rs)、[模拟服务](../server/mock-hub.mjs)、[uTools](../integrations/utools-hub/preload.js)、[OA](../integrations/oa-ext/hub-reporter.js) | 优先共享请求与响应测试样例，覆盖错误码、字段、预演和上下文。不为几个本机端点改换整套服务器或要求插件共享运行时 |
| 剪贴板与 Hub 链接识别 | 两处 demand_url 分别用于候选识别和严格业务入口。可复用 URL 解析与测试向量，保持各自准入规则。通用剪贴板插件无法替代项目的隐私过滤、命令确认和划词恢复 |
| [清理](../desktop/src-tauri/src/disk_cleanup.rs)、[存储](../desktop/src-tauri/src/agent_storage.rs) | 保留预览绑定、配额和重解析点检查。通用目录遍历库只能替换枚举，不能代替候选验证。暂不引入并行遍历增加后台 I/O |
| [传感器](../desktop/sensors)、[频谱](../desktop/src-tauri/spectrum/IslandSpectrum.cs) | 已使用 LibreHardwareMonitorLib 0.9.6，频谱沿用带 MIT 声明的 Islet 实现。保留进程级音频隔离、命名管道和数据过期机制，避免引入第二套硬件或音频框架 |
| [更新器](../desktop/src-tauri/src/updater.rs) | 已通过 Tauri updater、reqwest、minisign-verify 组合实现。代理、分段下载和安装前验签属于关键兼容逻辑，不参与通用 HTTP 层精简 |

## 五、交付与回退

1. 第一轮每项单独提交。CLI 比较 release EXE 和最终 NSIS，校验器运行正反例并执行 pnpm validate，面板拆分运行类型检查、生产构建及真实 WebView2 冷启动测试。任一面板首次打开出现空白、裁切或高度跳动，先回退该面板的延迟加载。
2. 第二轮按空闲采样排序，每次只换一个事件源，保留原轮询作为失败回退。监听器与轮询不能同时发送重复消息。
3. 第三轮再做偏好迁移和协议替换。旧偏好保持可读，回退版本也能读取。每个新包记录锁定版本、许可证、直接及传递依赖、实际构建增量和移除办法。

本轮未测真实安装包压缩率、WebView2 端到端冷启动、长期 CPU、耗电或实机输入延迟。表内优先级是基于源码、隔离构建与微测给出的工程建议。
