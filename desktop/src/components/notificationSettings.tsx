import type {
  SettingsProps,
  SectionGroup,
  SettingExtras,
} from "./SettingsView";
import { Row, Toggle, StatusBadge } from "./SettingRows";
import { DurationEditor } from "./SettingControls";
import { popDuration } from "../lib/settings";
import { ChevronRight } from "./icons";
export function notificationSettings(
  {
    notifyAccess,
    notifyConfig,
    popStyle,
    popCompact,
    popDurationMode,
    popDurationMs,
    onChangePopStyle,
    onTogglePopCompact,
    onChangePopDurationMode,
    onChangePopDurationMs,
    onPreviewPop,
    onUpdateNotifyConfig,
  }: SettingsProps,
  { summary, openNotificationSettings, openDetail }: SettingExtras,
): SectionGroup[] {
  return [
    {
      section: "notification",
      title: "提醒方式",
      items: [
        {
          id: "style",
          label: "提醒样式",
          render: (label) => (
            <Row
              label={label}
              hint={
                popStyle === "expand"
                  ? "收起时在岛下方显示，展开时悬浮在岛内顶部，悬停暂停"
                  : "收起时在胶囊内单行滚动，展开时悬浮在岛内顶部"
              }
            >
              <div className="seg-group" role="group" aria-label={label}>
                {(
                  [
                    { id: "expand", label: "独立横幅" },
                    { id: "pill", label: "胶囊滚动" },
                  ] as const
                ).map((opt) => (
                  <button
                    key={opt.id}
                    type="button"
                    className={`seg-btn${popStyle === opt.id ? " is-active" : ""}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      onChangePopStyle(opt.id);
                    }}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>
            </Row>
          ),
        },
        {
          id: "popCompact",
          label: "卡片精简模式",
          render: (label) => (
            <Row
              sub
              label={label}
              hint={
                popStyle === "expand"
                  ? "独立于灵动岛精简模式，将提醒横幅收紧为单行紧凑卡片"
                  : "仅作用于独立横幅；当前胶囊滚动跟随灵动岛精简模式"
              }
            >
              <Toggle
                on={popCompact}
                label={label}
                onChange={() => onTogglePopCompact()}
              />
            </Row>
          ),
        },
        {
          id: "popDuration",
          label: "消息停留时长",
          render: (label) => (
            <div className="pop-duration-setting">
              <Row
                sub
                label={label}
                hint="「自动」按提醒类型与字数计算；「自定义」后所有提醒统一按设定秒数停留（横幅与胶囊均生效，悬停暂停）"
              >
                <div className="seg-group" role="group" aria-label={label}>
                  {(
                    [
                      { id: "auto", label: "自动" },
                      { id: "custom", label: "自定义" },
                    ] as const
                  ).map((opt) => (
                    <button
                      key={opt.id}
                      type="button"
                      aria-pressed={popDurationMode === opt.id}
                      className={`seg-btn${popDurationMode === opt.id ? " is-active" : ""}`}
                      onClick={(e) => {
                        e.stopPropagation();
                        onChangePopDurationMode(opt.id);
                      }}
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>
              </Row>
              {popDurationMode === "custom" && (
                <div className="settings-sub-duration">
                  <DurationEditor
                    ms={popDurationMs}
                    config={popDuration}
                    ariaLabel="消息停留时长（秒）"
                    inputLabel="消息停留秒数"
                    save={onChangePopDurationMs}
                  />
                </div>
              )}
            </div>
          ),
        },
        {
          id: "preview",
          label: "预览提醒动画",
          render: (label) => (
            <Row
              sub
              label={label}
              hint={
                popStyle === "expand"
                  ? "在设置面板顶部预览消息和完成提示"
                  : "收起岛体并模拟胶囊内滚动提示效果"
              }
            >
              <div className="cb-demo-row">
                <button
                  type="button"
                  className="cb-demo-chip"
                  onClick={(e) => {
                    e.stopPropagation();
                    onPreviewPop("qq");
                  }}
                >
                  QQ
                </button>
                <button
                  type="button"
                  className="cb-demo-chip"
                  onClick={(e) => {
                    e.stopPropagation();
                    onPreviewPop("message");
                  }}
                >
                  新消息
                </button>
                <button
                  type="button"
                  className="cb-demo-chip"
                  onClick={(e) => {
                    e.stopPropagation();
                    onPreviewPop("done");
                  }}
                >
                  完成提示
                </button>
                <button
                  type="button"
                  className="cb-demo-chip"
                  onClick={() => onPreviewPop("progress")}
                >
                  进度
                </button>
              </div>
            </Row>
          ),
        },
        {
          id: "badge",
          label: "胶囊未读提示",
          render: (label) => (
            <Row
              sub
              label={label}
              hint="收起态显示未读通知计数（如 Codex 2 / 消息 3）"
            >
              <Toggle
                on={notifyConfig.showBadgeInPill}
                label={label}
                onChange={(v) => onUpdateNotifyConfig({ showBadgeInPill: v })}
              />
            </Row>
          ),
        },
      ],
    },
    {
      section: "notification",
      title: "通知来源",
      items: [
        {
          id: "access",
          label: "系统通知",
          render: (label) => (
            <Row
              label={label}
              hint={
                notifyAccess === false
                  ? "尚未授权，请前往 Windows 开启通知访问"
                  : notifyAccess
                    ? "只读取系统横幅。QQ 请选「Windows通知」，微信视版本支持"
                    : "镜像 Windows 系统通知到灵动岛"
              }
            >
              {notifyAccess === false ? (
                <button
                  type="button"
                  className="btn-pill btn-primary settings-cta-btn"
                  onClick={(e) => {
                    e.stopPropagation();
                    openNotificationSettings();
                  }}
                >
                  前往开启
                </button>
              ) : (
                <StatusBadge tone={notifyAccess ? "ok" : "muted"}>
                  {notifyAccess ? "已开启" : "未检测"}
                </StatusBadge>
              )}
            </Row>
          ),
        },
        {
          id: "range",
          label: "接收范围",
          render: (label) => (
            <Row
              sub
              label={label}
              hint={
                notifyConfig.mode === "ai"
                  ? "自动接收常见 AI 应用及下方已勾选的本机应用；QQ/微信等建议保持系统原生横幅通知"
                  : notifyConfig.mode === "selected"
                    ? "严格白名单：仅接收下方手动勾选的本机应用通知"
                    : "汇总所有未屏蔽的本机应用通知"
              }
            >
              <div
                className="seg-group"
                role="group"
                aria-label="系统通知接收范围"
              >
                {(
                  [
                    { id: "ai", label: "AI + 自选" },
                    { id: "selected", label: "仅自选" },
                    { id: "all", label: "全部" },
                  ] as const
                ).map((opt) => (
                  <button
                    key={opt.id}
                    type="button"
                    className={`seg-btn${notifyConfig.mode === opt.id ? " is-active" : ""}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      onUpdateNotifyConfig({ mode: opt.id });
                    }}
                  >
                    {opt.label}
                  </button>
                ))}
              </div>
            </Row>
          ),
        },
        {
          id: "apps",
          label: "应用管理",
          render: (label) => (
            <Row label={label} hint="按应用选择要接收的通知。全选和反选只作用于当前搜索结果。">
              <button
                className="settings-link-btn"
                onClick={() => openDetail("apps")}
              >
                {summary} 个应用 <ChevronRight size={12} />
              </button>
            </Row>
          ),
        },
      ],
    },
  ];
}
