import { Eq } from "./Eq";
import type {
  AgentStatus,
  HubStatus,
  MediaInfo,
  NetSpeedMode,
  PillMetricsConfig,
  Session,
  SysMessage,
  SystemStats,
  TickerMode,
} from "../types";
import { compactActivities, aggregateStatus, agentLabel, formatNetSpeed, formatTime, hubSourceLabel } from "../lib/format";
import { getPillNotifySummary } from "../lib/notifications";
import { TickerText } from "./TickerText";
import { TrafficLight } from "./TrafficLight";

const DEFAULT_METRICS_CONFIG: PillMetricsConfig = {
  ram: true,
  cpuPct: false,
  cpuTemp: true,
  gpuPct: false,
  gpuTemp: true,
  minimalHideLabels: true,
};

interface Props {
  sessions: Session[];
  hub: HubStatus;
  media: MediaInfo | null;
  messages?: SysMessage[];
  showNotifyBadge?: boolean;
  systemStats: SystemStats | null;
  now: number;
  minimalMode?: boolean;
  standardShowClock?: boolean;
  minimalShowClock?: boolean;
  showNetSpeedInPill?: boolean;
  netSpeedMode?: NetSpeedMode;
  tickerMode?: TickerMode;
  pillMetricsConfig?: PillMetricsConfig;
}

type MetricTone = "normal" | "warn" | "err";

interface MetricSubItem {
  key: string;
  shortVal: string;
  fullVal: string;
  tone: MetricTone;
}

interface MetricGroup {
  key: "ram" | "cpu" | "gpu";
  label: string;
  dotTone: "ram" | "cpu" | "gpu" | "warn" | "err";
  items: MetricSubItem[];
}

function ramTone(pct: number): MetricTone {
  if (pct >= 88) return "err";
  if (pct >= 75) return "warn";
  return "normal";
}

function cpuTempTone(temp: number): MetricTone {
  if (temp >= 85) return "err";
  if (temp >= 70) return "warn";
  return "normal";
}

function gpuTempTone(temp: number): MetricTone {
  if (temp >= 83) return "err";
  if (temp >= 70) return "warn";
  return "normal";
}

function loadPctTone(pct: number): MetricTone {
  if (pct >= 90) return "err";
  if (pct >= 75) return "warn";
  return "normal";
}

function resolveGroupDotTone(
  base: "ram" | "cpu" | "gpu",
  items: MetricSubItem[]
): "ram" | "cpu" | "gpu" | "warn" | "err" {
  if (items.some((it) => it.tone === "err")) return "err";
  if (items.some((it) => it.tone === "warn")) return "warn";
  return base;
}

function buildHardwareMetrics(
  stats: SystemStats,
  cfg: PillMetricsConfig,
  netTip?: string
): { groups: MetricGroup[]; tip: string } {
  const ramPct = Math.max(0, Math.min(100, Math.round(stats.memory_pct)));
  const cpuPct =
    typeof stats.cpu_pct === "number" && Number.isFinite(stats.cpu_pct)
      ? Math.max(0, Math.min(100, Math.round(stats.cpu_pct)))
      : null;
  const cpuTemp =
    typeof stats.cpu_temp_c === "number" && Number.isFinite(stats.cpu_temp_c)
      ? Math.round(stats.cpu_temp_c)
      : null;
  const gpuPct =
    typeof stats.gpu_pct === "number" && Number.isFinite(stats.gpu_pct)
      ? Math.max(0, Math.min(100, Math.round(stats.gpu_pct)))
      : null;
  const gpuTemp =
    typeof stats.gpu_temp_c === "number" && Number.isFinite(stats.gpu_temp_c)
      ? Math.round(stats.gpu_temp_c)
      : null;

  const groups: MetricGroup[] = [];

  if (cfg.ram) {
    const items: MetricSubItem[] = [
      { key: "ram", shortVal: `${ramPct}%`, fullVal: `${ramPct}%`, tone: ramTone(ramPct) },
    ];
    groups.push({
      key: "ram",
      label: "RAM",
      dotTone: resolveGroupDotTone("ram", items),
      items,
    });
  }

  const cpuItems: MetricSubItem[] = [];
  if (cfg.cpuPct && cpuPct !== null) {
    cpuItems.push({
      key: "cpuPct",
      shortVal: `${cpuPct}%`,
      fullVal: `${cpuPct}%`,
      tone: loadPctTone(cpuPct),
    });
  }
  if (cfg.cpuTemp && cpuTemp !== null) {
    cpuItems.push({
      key: "cpuTemp",
      shortVal: `${cpuTemp}°`,
      fullVal: `${cpuTemp}°C`,
      tone: cpuTempTone(cpuTemp),
    });
  }
  if (cpuItems.length > 0) {
    groups.push({
      key: "cpu",
      label: "CPU",
      dotTone: resolveGroupDotTone("cpu", cpuItems),
      items: cpuItems,
    });
  }

  const gpuItems: MetricSubItem[] = [];
  if (cfg.gpuPct && gpuPct !== null) {
    gpuItems.push({
      key: "gpuPct",
      shortVal: `${gpuPct}%`,
      fullVal: `${gpuPct}%`,
      tone: loadPctTone(gpuPct),
    });
  }
  if (cfg.gpuTemp && gpuTemp !== null) {
    gpuItems.push({
      key: "gpuTemp",
      shortVal: `${gpuTemp}°`,
      fullVal: `${gpuTemp}°C`,
      tone: gpuTempTone(gpuTemp),
    });
  }
  if (gpuItems.length > 0) {
    groups.push({
      key: "gpu",
      label: "GPU",
      dotTone: resolveGroupDotTone("gpu", gpuItems),
      items: gpuItems,
    });
  }

  const tipParts = [`内存 ${ramPct}%`];
  if (stats.memory_total_mb > 0) {
    tipParts[0] += ` (${(stats.memory_used_mb / 1024).toFixed(1)}/${(stats.memory_total_mb / 1024).toFixed(0)} GB)`;
  }
  if (cpuPct !== null) tipParts.push(`CPU ${cpuPct}%`);
  if (cpuTemp !== null) tipParts.push(`CPU ${cpuTemp}°C`);
  if (gpuPct !== null) tipParts.push(`GPU ${gpuPct}%`);
  if (gpuTemp !== null) tipParts.push(`GPU ${gpuTemp}°C`);
  if (netTip) tipParts.push(netTip);

  return { groups, tip: tipParts.join(" · ") };
}

function MinimalDot({ status }: { status: AgentStatus }) {
  return <span className={`mpill-dot ${status}`} aria-hidden />;
}

function pickNetValues(
  stats: SystemStats | null
): { up: number | null; down: number | null } {
  if (!stats) return { up: null, down: null };
  const up =
    typeof stats.net_up_bps === "number" && Number.isFinite(stats.net_up_bps) && stats.net_up_bps >= 0
      ? stats.net_up_bps
      : null;
  const down =
    typeof stats.net_down_bps === "number" && Number.isFinite(stats.net_down_bps) && stats.net_down_bps >= 0
      ? stats.net_down_bps
      : null;
  return { up, down };
}

function renderNetParts(
  stats: SystemStats | null,
  mode: NetSpeedMode
): { downText?: string; upText?: string; singleText?: string; tip?: string } | null {
  const { up, down } = pickNetValues(stats);
  if (up === null && down === null) return null;
  const tip = `下载 ${formatNetSpeed(down)} · 上传 ${formatNetSpeed(up)}`;
  if (mode === "down") {
    if (down === null) return null;
    return { singleText: `↓${formatNetSpeed(down, true)}`, tip };
  }
  if (mode === "max") {
    const d = down ?? 0;
    const u = up ?? 0;
    const isUp = u > d;
    return {
      singleText: `${isUp ? "↑" : "↓"}${formatNetSpeed(isUp ? u : d, true)}`,
      tip,
    };
  }
  return {
    downText: `↓${formatNetSpeed(down ?? 0, true)}`,
    upText: `↑${formatNetSpeed(up ?? 0, true)}`,
    tip,
  };
}

export function CompactPill({
  sessions,
  hub,
  media,
  messages = [],
  showNotifyBadge = true,
  systemStats,
  now,
  minimalMode = false,
  standardShowClock = true,
  minimalShowClock = false,
  showNetSpeedInPill = true,
  netSpeedMode = "both",
  tickerMode = "once",
  pillMetricsConfig = DEFAULT_METRICS_CONFIG,
}: Props) {
  const netParts = showNetSpeedInPill ? renderNetParts(systemStats, netSpeedMode) : null;
  const marqueeEnabled = tickerMode === "marquee" || tickerMode === "once";
  const agg = aggregateStatus(sessions, hub);
  const { active, topPending, runningHub } = compactActivities(sessions, hub);
  const topAgent = active[0];
  const realTaskCount = hub.tasks.filter((t) => !t.dryRun).length;
  const totalCount = realTaskCount + active.length;
  const clock = formatTime(new Date(now));

  const unread = typeof hub.badges?.unread === "number" ? hub.badges.unread : 0;
  const pendingRead = typeof hub.badges?.pendingRead === "number" ? hub.badges.pendingRead : 0;
  const hasBadge = unread > 0 || pendingRead > 0;
  const notifySummary = showNotifyBadge ? getPillNotifySummary(messages) : null;

  if (minimalMode) {
    let body: React.ReactNode = null;
    if (topPending) {
      body = (
        <>
          <MinimalDot status="waiting" />
          <span className="mpill-pending mpill-prefix">待确认 {hub.pending.length}</span>
          <TickerText
            text={topPending.title}
            enabled={marqueeEnabled}
            repeat={tickerMode === "marquee"}
            className="mpill-label mpill-ticker-text"
          />
        </>
      );
    } else if (runningHub) {
      body = (
        <>
          <MinimalDot status={runningHub.state === "error" ? "error" : "working"} />
          <TickerText
            text={runningHub.title}
            enabled={marqueeEnabled}
            repeat={tickerMode === "marquee"}
            className="mpill-label mpill-ticker-solo"
          />
        </>
      );
    } else if (topAgent) {
      const label = topAgent.project || agentLabel(topAgent.agent);
      const summary = topAgent.title?.trim() || topAgent.action;
      body = (
        <>
          <MinimalDot status={topAgent.status} />
          <span className="mpill-label mpill-ticker-label">
            <span className="mpill-k mpill-prefix" title={label}>
              {label}
            </span>
            <TickerText
              text={summary}
              enabled={marqueeEnabled}
              repeat={tickerMode === "marquee"}
              className="mpill-ticker-text"
            />
          </span>
        </>
      );
    } else if (media?.playing) {
      body = (
        <>
          <Eq />
          <TickerText
            text={media.title || "播放中"}
            enabled={marqueeEnabled}
            repeat={tickerMode === "marquee"}
            className="mpill-label mpill-ticker-solo"
          />
        </>
      );
    } else if (systemStats) {
      const { groups, tip } = buildHardwareMetrics(systemStats, pillMetricsConfig, netParts?.tip);
      const hideLabels = pillMetricsConfig.minimalHideLabels;

      if (groups.length === 0 && !netParts) {
        body = (
          <>
            <MinimalDot status={agg} />
            <span className="mpill-k">就绪</span>
          </>
        );
      } else {
        body = (
          <div
            className={`mpill-metrics${hideLabels ? " is-values-only" : ""}`}
            title={tip}
          >
            {agg !== "idle" && <MinimalDot status={agg} />}
            {groups.map((g, idx) => (
              <span className="mpill-item" key={g.key}>
                {idx > 0 && <span className="mpill-sep" aria-hidden />}
                {!hideLabels && <span className="mpill-k">{g.label}</span>}
                <span className="mpill-vals">
                  {g.items.map((it) => (
                    <span
                      key={it.key}
                      className={`mpill-v${it.tone !== "normal" ? ` ${it.tone}` : ""}`}
                    >
                      {it.shortVal}
                    </span>
                  ))}
                </span>
              </span>
            ))}
            {netParts && (
              <span className="mpill-item mpill-net-item">
                {groups.length > 0 && <span className="mpill-sep" aria-hidden />}
                {netParts.singleText ? (
                  <span className="mpill-net-val">{netParts.singleText}</span>
                ) : (
                  <span className="mpill-net-pair">
                    <span className="mpill-net-val down">{netParts.downText}</span>
                    <span className="mpill-net-val up">{netParts.upText}</span>
                  </span>
                )}
              </span>
            )}
          </div>
        );
      }
    } else {
      body = (
        <>
          <MinimalDot status={agg} />
          <span className="mpill-k">就绪</span>
        </>
      );
    }

    return (
      <div className="pill pill-minimal">
        {body}
        {hasBadge && !topPending && (
          <>
            <span className="mpill-sep" aria-hidden />
            <span className="mpill-oa" title="OA 消息汇总">
              {unread > 0 ? `未读 ${unread}` : `待阅 ${pendingRead}`}
            </span>
          </>
        )}
        {notifySummary && !topPending && (
          <>
            <span className="mpill-sep" aria-hidden />
            <span
              className={`mpill-msg tone-${notifySummary.tone}`}
              title={notifySummary.title}
            >
              {notifySummary.label}
            </span>
          </>
        )}
        {minimalShowClock && (
          <>
            <span className="mpill-sep" aria-hidden />
            <span className="mpill-clock">{clock}</span>
          </>
        )}
      </div>
    );
  }

  let middle: React.ReactNode = null;
  if (topPending) {
    middle = (
      <div className="pill-mid pill-ticker-wrap">
        <span className="pill-pending-tag pill-ticker-prefix">待确认 {hub.pending.length}</span>
        <TickerText
          text={topPending.title}
          enabled={marqueeEnabled}
          repeat={tickerMode === "marquee"}
          className="pill-label pill-ticker-text"
        />
      </div>
    );
  } else if (runningHub) {
    const sourceText = hubSourceLabel(runningHub.source);
    middle = (
      <div className="pill-mid pill-ticker-wrap">
        <span className="pill-label pill-sub pill-ticker-prefix" title={sourceText}>
          {sourceText}
        </span>
        <span className="pill-ticker-dot" aria-hidden>·</span>
        <TickerText
          text={runningHub.title}
          enabled={marqueeEnabled}
          repeat={tickerMode === "marquee"}
          className="pill-label pill-ticker-text"
        />
      </div>
    );
  } else if (topAgent) {
    const label = topAgent.project || agentLabel(topAgent.agent);
    const summary = topAgent.title?.trim() || topAgent.action;
    middle = (
      <div className="pill-mid pill-ticker-wrap">
        <span className="pill-label pill-sub pill-ticker-prefix" title={label}>
          {label}
        </span>
        <span className="pill-ticker-dot" aria-hidden>·</span>
        <TickerText
          text={summary}
          enabled={marqueeEnabled}
          repeat={tickerMode === "marquee"}
          className="pill-label pill-ticker-text"
        />
      </div>
    );
  } else if (media?.playing) {
    middle = (
      <div className="pill-mid pill-ticker-wrap">
        {media.art ? <img className="pill-art" src={media.art} alt="" /> : <Eq />}
        <TickerText
          text={media.title || "正在播放"}
          enabled={marqueeEnabled}
          repeat={tickerMode === "marquee"}
          className="pill-label pill-ticker-text pill-ticker-solo"
        />
      </div>
    );
  } else if (systemStats) {
    const { groups, tip } = buildHardwareMetrics(systemStats, pillMetricsConfig, netParts?.tip);
    if (groups.length === 0 && !netParts) {
      middle = (
        <div className="pill-mid">
          <span className="pill-label pill-sub">灵动岛就绪</span>
        </div>
      );
    } else {
      middle = (
        <div className="pill-mid pill-stats" title={tip}>
          {groups.map((g) => (
            <span className={`pill-stat-chip tone-${g.dotTone}`} key={g.key}>
              <span className={`pill-stat-dot ${g.dotTone}`} aria-hidden />
              <span className="pill-stat-label">{g.label}</span>
              <span className="pill-stat-vals">
                {g.items.map((it, i) => (
                  <span className="pill-stat-val-wrap" key={it.key}>
                    {i > 0 && <span className="pill-stat-subsep" aria-hidden>·</span>}
                    <span className={`pill-stat-val${it.tone !== "normal" ? ` ${it.tone}` : ""}`}>
                      {it.fullVal}
                    </span>
                  </span>
                ))}
              </span>
            </span>
          ))}
          {netParts && (
            <span className="pill-stat-chip pill-stat-net">
              {netParts.singleText ? (
                <span className="pill-net-val">{netParts.singleText}</span>
              ) : (
                <>
                  <span className="pill-net-val down">{netParts.downText}</span>
                  <span className="pill-net-val up">{netParts.upText}</span>
                </>
              )}
            </span>
          )}
        </div>
      );
    }
  } else {
    middle = (
      <div className="pill-mid">
        <span className="pill-label pill-sub">灵动岛就绪</span>
      </div>
    );
  }

  return (
    <div className="pill">
      <TrafficLight status={agg} count={totalCount} />
      {middle}
      {hasBadge && !topPending && (
        <span className="pill-oa-chip" title="OA 消息汇总">
          {unread > 0 ? `未读 ${unread}` : `待阅 ${pendingRead}`}
        </span>
      )}
      {notifySummary && !topPending && (
        <span
          className={`pill-msg-chip tone-${notifySummary.tone}`}
          title={notifySummary.title}
        >
          {notifySummary.label}
        </span>
      )}
      {standardShowClock && <>
      <span className="pill-divider" />
      <span className="pill-clock">{clock}</span>
      </>}
    </div>
  );
}
