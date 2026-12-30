import type { AgentStatus, HubSource, HubStatus, HubTask, HubTaskState, MediaInfo, Session } from "../types";

export const STATUS_PRIORITY: Record<AgentStatus, number> = {
  error: 4,
  waiting: 3,
  working: 2,
  done: 1,
  idle: 0,
};

export const AGENT_STATE: Record<AgentStatus, string> = {
  idle: "空闲", working: "执行中", waiting: "待处理", error: "出错", done: "已完成",
};

export function isDryRunTask(task: HubTask): boolean {
  return task.dryRun === true;
}

export function aggregateStatus(sessions: Session[], hub?: HubStatus | null): AgentStatus {
  let best: AgentStatus = "idle";
  for (const s of sessions) {
    if (STATUS_PRIORITY[s.status] > STATUS_PRIORITY[best]) best = s.status;
  }
  if (hub) {
    if (hub.pending.length > 0 && STATUS_PRIORITY.waiting > STATUS_PRIORITY[best]) {
      best = "waiting";
    }
    for (const t of hub.tasks) {
      const mapped = hubTaskToDot(t);
      if (STATUS_PRIORITY[mapped] > STATUS_PRIORITY[best]) best = mapped;
    }
  }
  return best;
}

/** Sessions that are doing something the user cares to watch, newest first. */
export function activeSessions(sessions: Session[]): Session[] {
  return sessions
    .filter((s) => s.status === "working" || s.status === "waiting" || s.status === "error")
    .sort((a, b) => b.updated_at - a.updated_at);
}

export function agentLabel(agent: string): string {
  if (agent === "claude") return "Claude Code";
  if (agent === "codex") return "Codex";
  if (agent === "antigravity") return "Antigravity";
  return agent.charAt(0).toUpperCase() + agent.slice(1);
}

export function agentGlyph(agent: string): string {
  if (agent === "claude") return "C";
  if (agent === "codex") return "›_";
  if (agent === "antigravity") return "✦";
  return agent.charAt(0).toUpperCase();
}

export function hubSourceLabel(source: HubSource): string {
  switch (source) {
    case "utools":
      return "uTools";
    case "quicker":
      return "Quicker";
    case "oa-ext":
      return "OA 扩展";
    case "island":
      return "灵动岛";
    default:
      return source;
  }
}

export function hubStateLabel(state: HubTaskState): string {
  switch (state) {
    case "queued":
      return "等待中";
    case "running":
      return "运行中";
    case "need_confirm":
      return "待确认";
    case "done":
      return "已完成";
    case "error":
      return "已中止";
    default:
      return state;
  }
}

export function hubTaskStateLabel(task: HubTask): string {
  if (isDryRunTask(task) && task.state === "queued") return "仅预演 · 未执行";
  if (isDryRunTask(task) && task.state === "running") return "预演中";
  if (task.state === "error" && task.exitCode !== undefined && task.exitCode !== 0) {
    return `失败 (${task.exitCode})`;
  }
  return hubStateLabel(task.state);
}

export function hubStateToDot(state: HubTaskState): AgentStatus {
  if (state === "need_confirm") return "waiting";
  if (state === "error") return "error";
  if (state === "done") return "done";
  if (state === "running" || state === "queued") return "working";
  return "idle";
}

export function hubTaskToDot(task: HubTask): AgentStatus {
  if (isDryRunTask(task)) {
    if (task.state === "need_confirm") return "waiting";
    if (task.state === "error") return "error";
    return "idle";
  }
  return hubStateToDot(task.state);
}

export function collectorLabel(collector?: string): { text: string; tone: "ok" | "warn" | "off" } {
  if (!collector) return { text: "未知", tone: "off" };
  if (collector === "online" || collector === "idle" || collector === "completed") {
    return { text: "采集在线", tone: "ok" };
  }
  if (collector === "error") return { text: "采集异常", tone: "warn" };
  return { text: "采集离线", tone: "off" };
}

export function formatElapsed(ms: number): string {
  if (ms < 0) ms = 0;
  const total = Math.floor(ms / 1000);
  const m = Math.floor(total / 60);
  const s = total % 60;
  if (m >= 60) {
    const h = Math.floor(m / 60);
    return `${h}h${String(m % 60).padStart(2, "0")}`;
  }
  return `${m}:${String(s).padStart(2, "0")}`;
}

export function formatTime(d: Date): string {
  return d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}

export function formatClock(secs: number): string {
  if (!isFinite(secs) || secs < 0) secs = 0;
  const m = Math.floor(secs / 60);
  const s = Math.floor(secs % 60);
  return `${m}:${String(s).padStart(2, "0")}`;
}

export function formatBytes(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes)) return "—";
  if (bytes < 0) return "—";
  if (bytes < 1024) return `${Math.round(bytes)} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let value = bytes / 1024;
  let i = 0;
  while (value >= 1024 && i < units.length - 1) {
    value /= 1024;
    i += 1;
  }
  const digits = value >= 100 ? 0 : value >= 10 ? 1 : 2;
  return `${value.toFixed(digits)} ${units[i]}`;
}

export function diskMeasurementLabel(status: string): string {
  switch (status) {
    case "skipped_heavy":
      return "未递归";
    case "missing":
      return "不存在";
    case "snapshot":
      return "快照";
    case "unavailable":
      return "不可测";
    default:
      return "";
  }
}

export function diskRecentLabel(status?: string): { text: string; tone: "recent" | "safe" | "unknown" } | null {
  if (!status || status === "unknown") return null;
  if (status === "recent") return { text: "近期写入", tone: "recent" };
  return { text: "可清理", tone: "safe" };
}

export function diskSkipReasonLabel(reason?: string | null): string {
  const raw = (reason || "").trim();
  const key = raw.toLowerCase();
  if (!raw) return "跳过";
  if (key === "changed") return "目录大小已变，请重新扫描";
  if (key === "recent") return "24h 内有写入";
  if (key === "reparse") return "联接/符号链接保护";
  if (key === "unknown") return "状态未知/不可读";
  if (key === "missing") return "目标不存在";
  if (key.includes("unconfigured") || key.includes("sageset")) return "尚未配置";
  return raw;
}

export function diskExitLabel(code: number): { text: string; tone: "ok" | "warn" | "err" } {
  switch (code) {
    case 0:
      return { text: "完成", tone: "ok" };
    case 2:
      return { text: "已跳过/阻断", tone: "warn" };
    case 3:
      return { text: "部分完成", tone: "warn" };
    case 4:
      return { text: "工具缺失", tone: "err" };
    case 5:
      return { text: "参数非法", tone: "err" };
    default:
      return { text: `异常(${code})`, tone: "err" };
  }
}

export function formatNetSpeed(bps: number | null | undefined, compact = false): string {
  if (bps === null || bps === undefined || !Number.isFinite(bps) || bps < 0) return "—";
  if (compact) {
    if (bps < 1024) return `${Math.round(bps)}B`;
    const kb = bps / 1024;
    if (kb < 1024) return `${kb >= 100 ? Math.round(kb) : kb >= 10 ? Math.round(kb) : kb.toFixed(1)}K`;
    const mb = kb / 1024;
    if (mb < 1024) return `${mb >= 100 ? Math.round(mb) : mb >= 10 ? mb.toFixed(1) : mb.toFixed(1)}M`;
    const gb = mb / 1024;
    return `${gb.toFixed(1)}G`;
  }
  if (bps < 1024) return `${Math.round(bps)} B/s`;
  const kb = bps / 1024;
  if (kb < 1024) return `${kb >= 100 ? Math.round(kb) : kb.toFixed(1)} KB/s`;
  const mb = kb / 1024;
  if (mb < 1024) return `${mb >= 100 ? Math.round(mb) : mb.toFixed(1)} MB/s`;
  return `${(mb / 1024).toFixed(2)} GB/s`;
}

export function tempSourceLabel(source?: string | null): string {
  switch (source) {
    case "sensors":
      return "内置采集器 (LibreHardwareMonitorLib)";
    case "lhm_http":
      return "LibreHardwareMonitor HTTP 兜底 (8085)";
    default:
      return "硬件温度传感器";
  }
}

// The main pill always prefers a pending/running workflow, then the newest
// active session. Never repeat its activity on the satellite.
export function compactActivities(sessions: Session[], hub: HubStatus) {
  const active = activeSessions(sessions);
  const topPending = hub.pending[0];
  const runningHub = hub.tasks.find(t => !t.dryRun && (t.state === "running" || t.state === "queued"));
  return { active, topPending, runningHub };
}

export function secondaryActivity(sessions: Session[], hub: HubStatus, media: MediaInfo | null, pausedGrace: boolean) {
  const { active, topPending, runningHub } = compactActivities(sessions, hub);
  const hasWorkflow = !!(topPending || runningHub);
  if (!hasWorkflow && !active.length) return null;
  if (media?.has_media && (media.playing || pausedGrace)) {
    return { kind: "media" as const, media };
  }
  const others = hasWorkflow ? active : active.slice(1);
  const session = others.sort((a, b) => STATUS_PRIORITY[b.status] - STATUS_PRIORITY[a.status])[0];
  return session ? { kind: "agent" as const, session } : null;
}
