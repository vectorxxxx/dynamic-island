import type {
  SettingsProps,
  SectionGroup,
  SettingExtras,
} from "./SettingsView";
import { Row, StatusBadge } from "./SettingRows";
import type { PillMetricKey } from "../types";
const PILL_METRIC_OPTIONS: ReadonlyArray<{
  key: PillMetricKey;
  label: string;
  desc: string;
}> = [
  { key: "ram", label: "内存占用", desc: "内存占用百分比 (RAM %)" },
  { key: "cpuPct", label: "CPU 占用", desc: "处理器实时使用率 (CPU %)" },
  { key: "cpuTemp", label: "CPU 温度", desc: "处理器实时温度 (CPU °C)" },
  { key: "gpuPct", label: "GPU 占用", desc: "显卡核心使用率 (GPU %)" },
  { key: "gpuTemp", label: "GPU 温度", desc: "显卡实时温度 (GPU °C)" },
];

export function monitorSettings(
  {
    showNetSpeedInPill,
    showNetSpeedInPanel,
    netSpeedMode,
    pillMetricsConfig,
    onToggleShowNetSpeedInPill,
    onToggleShowNetSpeedInPanel,
    onChangeNetSpeedMode,
    onUpdatePillMetricsConfig,
  }: SettingsProps,
  { sensorHintText, sensorHintFull, sensorStatus }: SettingExtras,
): SectionGroup[] {
  return [
    {
      section: "monitor",
      title: "硬件指标",
      items: [
        {
          id: "metrics",
          label: "显示指标",
          render: (label) => (
            <Row
              stacked
              label={label}
              hint="固定按「内存 · CPU · GPU」顺序展示，可自由开关隐藏"
            >
              <div className="cb-kind-chip-row pill-metric-chip-row">
                {PILL_METRIC_OPTIONS.map((opt) => {
                  const on = pillMetricsConfig[opt.key];
                  return (
                    <button
                      key={opt.key}
                      type="button"
                      aria-pressed={on}
                      className={`cb-kind-chip${on ? " is-on" : ""}`}
                      title={opt.desc}
                      onClick={(e) => {
                        e.stopPropagation();
                        onUpdatePillMetricsConfig({ [opt.key]: !on });
                      }}
                    >
                      {opt.label}
                    </button>
                  );
                })}
              </div>
            </Row>
          ),
        },
        {
          id: "sensor",
          label: "硬件温度采集",
          render: (label) => (
            <Row
              label={label}
              hint={sensorHintFull || "显示当前温度数据的采集来源及连接状态。"}
              status={sensorHintText}
              hintTitle={sensorHintFull}
            >
              <StatusBadge
                tone={
                  sensorStatus?.connected
                    ? "ok"
                    : sensorStatus?.source === "lhm_http"
                      ? "warn"
                      : "muted"
                }
              >
                {sensorStatus?.connected
                  ? "管道在线"
                  : sensorStatus?.source === "lhm_http"
                    ? "HTTP兜底"
                    : sensorStatus
                      ? "待启动"
                      : "未检测"}
              </StatusBadge>
            </Row>
          ),
        },
      ],
    },
    {
      section: "monitor",
      title: "实时网速",
      items: [
        {
          id: "pill",
          half: true,
          label: "胶囊网速",
          type: "switch",
          hint: "在收起状态显示网速",
          value: showNetSpeedInPill,
          save: onToggleShowNetSpeedInPill,
        },
        {
          id: "panel",
          half: true,
          label: "面板网速",
          type: "switch",
          hint: "在展开面板显示双向网速",
          value: showNetSpeedInPanel,
          save: onToggleShowNetSpeedInPanel,
        },
        {
          id: "speed",
          requires: "pill",
          label: "网速样式",
          render: (label) => (
            <Row sub label={label} hint="选择双向、仅下行或显示当前较高项">
              <div className="seg-group" role="group" aria-label={label}>
                {(
                  [
                    { id: "both", label: "双向" },
                    { id: "down", label: "仅下行" },
                    { id: "max", label: "最高项" },
                  ] as const
                ).map((opt) => (
                  <button
                    key={opt.id}
                    type="button"
                    className={`seg-btn${netSpeedMode === opt.id ? " is-active" : ""}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      onChangeNetSpeedMode(opt.id);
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
