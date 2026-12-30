import type { SettingsProps, SectionGroup } from "./SettingsView";
import { Row, Toggle } from "./SettingRows";
import { SplitPreview } from "./Satellite";
export function appearanceSettings({
  desktop,
  minimalMode,
  standardShowClock,
  minimalShowClock,
  motionMode,
  onChangeMotionMode,
  tickerMode,
  popStyle,
  pillMetricsConfig,
  onToggleMinimalMode,
  onToggleStandardShowClock,
  onToggleMinimalShowClock,
  onChangeTickerMode,
  onUpdatePillMetricsConfig,
}: SettingsProps): SectionGroup[] {
  return [
    {
      section: "appearance",
      title: "位置与行为",
      items: [
        {
          id: "align",
          label: "顶部位置",
          render: (label) => (
            <Row
              label={label}
              hint={desktop.prefs.follow ? "跟随鼠标所在屏幕" : "固定在主屏幕"}
            >
              <div className="seg-group" role="group" aria-label={label}>
                {(["left", "center", "right"] as const).map((align, i) => (
                  <button
                    key={align}
                    type="button"
                    aria-pressed={desktop.prefs.align === align}
                    className={`seg-btn${desktop.prefs.align === align ? " is-active" : ""}`}
                    onClick={() => desktop.update({ align })}
                  >
                    {["靠左", "居中", "靠右"][i]}
                  </button>
                ))}
              </div>
            </Row>
          ),
        },
        {
          id: "follow",
          half: true,
          label: "跨屏跟随",
          type: "switch",
          hint: "鼠标在另一屏停留后移动，操作通知时保持原位",
          value: desktop.prefs.follow,
          save: (follow) => desktop.update({ follow }),
        },
        {
          id: "avoid",
          half: true,
          label: "全屏避让",
          type: "switch",
          hint: "本屏全屏时隐藏岛和横幅，仍可用快捷键呼出命令框",
          value: desktop.prefs.avoidFullscreen,
          save: (avoidFullscreen) => desktop.update({ avoidFullscreen }),
        },
      ],
    },
    {
      section: "appearance",
      title: "显示模式",
      items: [
        {
          id: "dual",
          label: "双岛模式",
          render: (label) => (
            <Row
              label={label}
              hint="任务并行时分出音乐或 AI 小岛，展开主岛时合并"
            >
              <SplitPreview />
              <Toggle
                label={label}
                on={desktop.prefs.dualIsland}
                onChange={(dualIsland) => desktop.update({ dualIsland })}
              />
            </Row>
          ),
        },
        {
          id: "minimal",
          label: "精简模式",
          render: (label) => (
            <Row
              label={label}
              hint={
                minimalMode
                  ? "收起为超窄状态条，悬停仍展开完整面板"
                  : "收起时切换为超窄状态条，占用更小空间"
              }
            >
              <Toggle
                on={minimalMode}
                label={label}
                onChange={() => onToggleMinimalMode()}
              />
            </Row>
          ),
        },
        {
          id: "labels",
          requires: "minimal",
          label: "隐藏指标名称",
          render: (label) => (
            <Row
              sub
              label={label}
              hint="精简模式仅展示 65% · 56° 等纯数值；标准模式保留完整标签与分组样式"
            >
              <Toggle
                on={pillMetricsConfig.minimalHideLabels}
                label={label}
                onChange={(v) =>
                  onUpdatePillMetricsConfig({ minimalHideLabels: v })
                }
              />
            </Row>
          ),
        },
      ],
    },
    {
      section: "appearance",
      title: "时钟",
      items: [
        {
          id: "standardClock",
          half: true,
          label: "标准模式",
          type: "switch",
          ariaLabel: "标准模式时钟",
          hint: "控制标准模式下收起时的时钟显示，不影响精简模式。",
          value: standardShowClock,
          save: onToggleStandardShowClock,
        },
        {
          id: "minimalClock",
          half: true,
          label: "精简模式",
          type: "switch",
          ariaLabel: "精简模式时钟",
          hint: "控制精简模式下收起时的时钟显示，不影响标准模式。",
          value: minimalShowClock,
          save: onToggleMinimalShowClock,
        },
      ],
    },
    {
      section: "appearance",
      title: "动态效果",
      items: [
        {
          id: "music",
          label: "音乐频谱",
          type: "switch",
          hint: "根据播放应用的音频绘制频谱，浏览器可能包含多个标签页",
          value: desktop.prefs.liveSpectrum,
          save: (liveSpectrum) => desktop.update({ liveSpectrum }),
        },
        {
          id: "motion",
          label: "状态动效",
          render: (label) => (
            <Row label={label} hint="节能仅动几次，均衡持续轻柔呼吸和慢转，流畅持续正常速度，关闭保留静态标识。遵循系统减少动效设置。">
              <div className="seg-group" role="group" aria-label={label}>
                {([["eco","节能"],["balanced","均衡"],["smooth","流畅"],["off","关闭"]] as const).map(([id,title]) => (
                  <button type="button" key={id} aria-pressed={motionMode === id}
                    className={`seg-btn${motionMode === id ? " is-active" : ""}`}
                    onClick={() => onChangeMotionMode(id)}>{title}</button>
                ))}
              </div>
            </Row>
          ),
        },
        {
          id: "ticker",
          label: "文字滚动",
          render: (label) => (
            <Row
              label={label}
              hint={popStyle === "expand"
                ? "长标题可滚动一轮后回到开头，或连续滚动。新消息模式仅用于胶囊通知，独立横幅不受影响。"
                : "长标题可滚动一轮后回到开头，或连续滚动。选「新消息」时只滚动新到的胶囊通知。"}
            >
              <div className="seg-group" role="group" aria-label={label}>
                {(
                  [
                    { id: "once", label: "单次" },
                    { id: "marquee", label: "连续" },
                    { id: "pop", label: "新消息" },
                    { id: "off", label: "关闭" },
                  ] as const
                ).map((opt) => (
                  <button
                    key={opt.id}
                    type="button"
                    aria-pressed={tickerMode === opt.id}
                    className={`seg-btn${tickerMode === opt.id ? " is-active" : ""}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      onChangeTickerMode(opt.id);
                    }}
                  >
                    {opt.label}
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
