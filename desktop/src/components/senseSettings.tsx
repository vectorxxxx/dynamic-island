import type { SettingsProps, SectionGroup } from "./SettingsView";
import { Row, Toggle } from "./SettingRows";

import { CLIPBOARD_KINDS, isClipboardKindEnabled } from "../lib/clipboardKinds";
export function senseSettings({
  clipboardConfig,
  selectionConfig,
  onUpdateClipboardConfig,
  onUpdateSelectionConfig,
  onPreviewClipboardHint,
}: SettingsProps): SectionGroup[] {
  return [
    {
      section: "sense",
      title: "剪贴板",
      action: clipboardConfig.enabled ? (
        <div
          className="cb-demo-row"
          role="group"
          aria-label="预览剪贴板微展开卡片"
        >
          <button
            type="button"
            className="cb-demo-chip"
            onClick={(e) => {
              e.stopPropagation();
              onPreviewClipboardHint("local_path");
            }}
          >
            路径
          </button>
          <button
            type="button"
            className="cb-demo-chip"
            onClick={(e) => {
              e.stopPropagation();
              onPreviewClipboardHint("command");
            }}
          >
            命令
          </button>
          <button
            type="button"
            className="cb-demo-chip"
            onClick={(e) => {
              e.stopPropagation();
              onPreviewClipboardHint("text");
            }}
          >
            文本
          </button>
          <button
            type="button"
            className="cb-demo-chip"
            onClick={(e) => {
              e.stopPropagation();
              onPreviewClipboardHint("oa_url");
            }}
          >
            页面链接
          </button>
        </div>
      ) : undefined,
      items: [
        {
          id: "copy",
          label: "复制建议",
          render: (label) => (
            <Row
              label={label}
              hint={
                clipboardConfig.enabled
                  ? "顶部轻展几秒弹出可点动作，悬停暂停不抢焦点"
                  : "静默模式：平时不弹出，仅按热键呼出命令框时带入"
              }
            >
              <Toggle
                on={clipboardConfig.enabled}
                label={label}
                onChange={(v) => onUpdateClipboardConfig({ enabled: v })}
              />
            </Row>
          ),
        },
        {
          id: "kinds",
          requires: "copy",
          label: "触发范围",
          render: (label) => (
            <Row sub stacked label={label} hint="勾选需要自动轻展的剪贴板类型">
              <div className="cb-kind-chip-row pill-metric-chip-row">
                {CLIPBOARD_KINDS.map((kind) => {
                  const on = isClipboardKindEnabled(
                    kind.id,
                    clipboardConfig.disabledKinds,
                  );
                  return (
                    <button
                      key={kind.id}
                      type="button"
                      aria-pressed={on}
                      className={`cb-kind-chip${on ? " is-on" : ""}`}
                      title={kind.desc}
                      onClick={(e) => {
                        e.stopPropagation();
                        const cur = clipboardConfig.disabledKinds ?? [];
                        const next = on
                          ? Array.from(new Set([...cur, kind.id]))
                          : cur.filter((id) => id !== kind.id);
                        onUpdateClipboardConfig({ disabledKinds: next });
                      }}
                    >
                      {kind.label}
                    </button>
                  );
                })}
              </div>
            </Row>
          ),
        },
      ],
    },
    {
      section: "sense",
      title: "划词",
      items: [
        {
          id: "selection",
          label: "划词建议",
          render: (label) => (
            <Row
              label={label}
              hint={
                selectionConfig.enabled
                  ? "拖选文字松手后显示建议（跳过终端与密码框）"
                  : "关闭后仅响应复制或 Alt+I 命令框"
              }
            >
              <Toggle
                on={selectionConfig.enabled}
                label={label}
                onChange={(v) => onUpdateSelectionConfig({ enabled: v })}
              />
            </Row>
          ),
        },
        {
          id: "place",
          requires: "selection",
          label: "建议位置",
          render: (label) => (
            <Row sub label={label} hint="普通复制仍在灵动岛提示">
              <div className="seg-group" role="group" aria-label={label}>
                {(["cursor", "island"] as const).map((placement) => (
                  <button
                    key={placement}
                    type="button"
                    aria-pressed={selectionConfig.placement === placement}
                    className={`seg-btn${selectionConfig.placement === placement ? " is-active" : ""}`}
                    onClick={() => onUpdateSelectionConfig({ placement })}
                  >
                    {placement === "cursor" ? "光标附近" : "灵动岛"}
                  </button>
                ))}
              </div>
            </Row>
          ),
        },
        {
          id: "fallback",
          requires: "selection",
          advanced: true,
          label: "兼容自绘窗口",
          render: (label) => (
            <Row
              sub
              label={label}
              hint="默认无感读取；开启后对读不到的窗口临时复制还原"
            >
              <Toggle
                on={selectionConfig.allowCopyFallback}
                label={label}
                onChange={(v) =>
                  onUpdateSelectionConfig({ allowCopyFallback: v })
                }
              />
            </Row>
          ),
        },
      ],
    },
    {
      section: "sense",
      title: "建议卡片",
      items: [
        {
          id: "duration",
          requires: "either",
          label: "停留时长",
          type: "duration",
          value: clipboardConfig.ttlMs,
          save: (ttlMs) => onUpdateClipboardConfig({ ttlMs }),
        },
      ],
    },
    {
      section: "sense",
      title: "隐私保护",
      items: [
        {
          id: "sensitive",
          label: "敏感内容拦截",
          render: (label) => (
            <Row
              label={label}
              hint={
                clipboardConfig.filterSensitive
                  ? "跳过疑似密钥、Token、超长编码串及敏感链接"
                  : "已放行长编码内部链接（仍遵守隐私标记，不落盘）"
              }
            >
              <Toggle
                on={clipboardConfig.filterSensitive}
                label={label}
                onChange={(v) =>
                  onUpdateClipboardConfig({ filterSensitive: v })
                }
              />
            </Row>
          ),
        },
      ],
    },
  ];
}
