import type {
  SettingsProps,
  SectionGroup,
  SettingExtras,
} from "./SettingsView";
import { Row, Toggle, ShortcutRecorder } from "./SettingRows";
import { ChevronRight } from "./icons";
export function actionsSettings(
  {
    realLaunch,
    paletteConfig,
    onToggleRealLaunch,
    onUpdateClipboardConfig,
    onUpdatePaletteConfig,
    onOpenPalettePreview,
  }: SettingsProps,
  { quickDraft, setQuickDraft, openDetail }: SettingExtras,
): SectionGroup[] {
  return [
    {
      section: "actions",
      title: "命令框",
      items: [
        {
          id: "palette",
          label: "命令框热键",
          render: (label) => (
            <Row
              status={paletteConfig.enabled && paletteConfig.error ? <span className="pal-shortcut-err">{paletteConfig.error}</span> : null}
              label={label}
              hint={
                paletteConfig.enabled ? (
                  `按 ${paletteConfig.shortcut || "Alt+I"} 唤出带剪贴板上下文的命令框`
                ) : (
                  "开启后可用全局快捷键唤出命令框，并带入剪贴板上下文"
                )
              }
            >
              <div className="pal-shortcut-row">
                <button
                  type="button"
                  className="cb-demo-chip"
                  onClick={(e) => {
                    e.stopPropagation();
                    onOpenPalettePreview();
                  }}
                >
                  试一下
                </button>
                <Toggle
                  on={paletteConfig.enabled}
                  label={label}
                  onChange={(v) => onUpdatePaletteConfig({ enabled: v })}
                />
              </div>
            </Row>
          ),
        },
        {
          id: "shortcut",
          requires: "palette",
          label: "快捷键组合",
          render: (label) => (
            <Row
              sub
              label={label}
              hint="点击后直接按组合键录入（默认避让 Alt+Space）"
            >
              <ShortcutRecorder
                value={paletteConfig.shortcut || "Alt+I"}
                placeholder="点击录入"
                ariaLabel="录入命令框快捷键"
                onCommit={(next) => {
                  if (next) onUpdatePaletteConfig({ shortcut: next });
                }}
              />
            </Row>
          ),
        },
      ],
    },
    {
      section: "actions",
      title: "uTools",
      items: [
        {
          id: "bridge",
          label: "uTools 桥接热键",
          render: (label) => (
            <Row
              label={label}
              hint="录入 island-bridge 的全局热键，Backspace 可清除"
            >
              <ShortcutRecorder
                value={paletteConfig.bridgeShortcut || ""}
                placeholder="点击按键录入"
                allowClear
                ariaLabel="录入 uTools 桥接热键"
                onCommit={(next) =>
                  onUpdatePaletteConfig({ bridgeShortcut: next })
                }
              />
            </Row>
          ),
        },
        {
          id: "quick",
          label: "uTools 插件直达",
          render: (label) => (
            <Row
              label={label}
              hint="逗号分隔最多 2 个关键词，显示在剪贴板卡片上"
            >
              <div className="pal-shortcut-row">
                <input
                  type="text"
                  className="settings-input"
                  style={{ width: 120 }}
                  value={quickDraft}
                  placeholder="飞书, 翻译"
                  onClick={(e) => e.stopPropagation()}
                  onChange={(e) => setQuickDraft(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") {
                      e.stopPropagation();
                      const list = quickDraft
                        .split(/[,，]/)
                        .map((s) => s.trim())
                        .filter(Boolean)
                        .slice(0, 2);
                      onUpdateClipboardConfig({ utoolsQuickKeywords: list });
                    }
                  }}
                  onBlur={() => {
                    const list = quickDraft
                      .split(/[,，]/)
                      .map((s) => s.trim())
                      .filter(Boolean)
                      .slice(0, 2);
                    onUpdateClipboardConfig({ utoolsQuickKeywords: list });
                  }}
                />
              </div>
            </Row>
          ),
        },
      ],
    },
    {
      section: "actions",
      title: "AI 与工作流",
      items: [
        {
          id: "skills",
          label: "工作流与技能",
          render: (label) => (
            <Row label={label} hint="扫描本机 SKILL.md，选择在工作流面板和快捷入口中可用的技能">
              <button type="button" className="settings-link-btn" onClick={() => openDetail("skills")}>
                管理技能 <ChevronRight size={12} />
              </button>
            </Row>
          ),
        },
        {
          id: "agent",
          label: "AI 代理",
          render: (label) => (
            <Row label={label} hint="检测本机会话目录，选择要监听的 AI 代理">
              <button
                type="button"
                className="settings-link-btn"
                onClick={(e) => {
                  e.stopPropagation();
                  openDetail("agent");
                }}
              >
                管理监听
                <ChevronRight size={12} />
              </button>
            </Row>
          ),
        },
        {
          id: "launch",
          label: "执行方式",
          render: (label) => (
            <Row
              label={label}
              hint="模拟执行只记录任务。直接启动会打开 Codex 终端执行工作流。"
            >
              <div className="seg-group">
                {["模拟执行", "直接启动"].map((item, i) => (
                  <button
                    key={item}
                    aria-pressed={realLaunch === !!i}
                    className={
                      "seg-btn" + (realLaunch === !!i ? " is-active" : "")
                    }
                    onClick={() => {
                      if (realLaunch !== !!i) onToggleRealLaunch();
                    }}
                  >
                    {item}
                  </button>
                ))}
              </div>
            </Row>
          ),
        },
      ],
    },
  ];
}
