import type { MediaSnapshot } from "./ipc.generated";
import type { SessionReturnTarget } from "./lib/sessionReturn";
export type { SensorStatus, SystemStats, MemoryTrimResult, AppUpdateMeta, UpdateCheckResult, UpdateProgressEvent } from "./ipc.generated";

export type AgentStatus = "idle" | "working" | "waiting" | "error" | "done";

export interface Session {
  id: string;
  agent: string;
  status: AgentStatus;
  title?: string | null; // short session title / first user prompt summary
  action: string;
  cwd?: string | null;
  project?: string | null;
  updated_at: number;
  started_at: number;
  source?: string; // "hook" | "log" | "activity" | "process"
  return_target?: SessionReturnTarget | null;
  can_open_folder?: boolean;
  can_open_codex?: boolean;
}

// Album art travels on a separate channel and is joined by track_key.
export type MediaInfo = MediaSnapshot & { art?: string | null };

/** A captured Windows system notification. */
export interface SysMessage {
  id: number;
  app: string;
  aumid?: string; // AppUserModelId, used to launch/focus the source app
  title: string;
  body: string;
  ts: number;
  count?: number; // frontend merged duplicate count
  recentTs?: number[]; // recent timestamps when identical notifications were merged
  /** Whether marked as read inside Dynamic Island (keeps visible in list, excluded from unread badge). */
  read?: boolean;
}

export interface FocusSessionStatus {
  supported: boolean;
  active: boolean;
}

export type NotifyAggregationMode = "ai" | "selected" | "all" | "chat";

export interface NotifyConfig {
  mode: NotifyAggregationMode;
  /** Manually opted-in local apps (lowercased appKey/AUMID). */
  allowedApps: string[];
  mutedApps: string[];
  /** Apps downgraded to inbox-only (enter message panel silently without popup). */
  silentApps?: string[];
  /** Priority apps allowed to break through Windows Focus / snooze silencing. */
  priorityApps?: string[];
  /** Literal keywords (case-insensitive) that downgrade matching notifications to inbox-only. */
  silentKeywords?: string[];
  /** Automatically silence non-priority notification popups during Windows Focus Sessions. */
  followWindowsFocus?: boolean;
  /** Temporary in-island quiet mode deadline (epoch ms); null when inactive. */
  snoozeUntil?: number | null;
  showBadgeInPill: boolean;
  /** Config policy version for one-time migration to AI-native default. */
  policyVersion?: number;
}

export interface NotifyKnownApp {
  appKey: string;
  label: string;
}

export type PopKind = "attention" | "done" | "error" | "message";
export type PopStyle = "expand" | "pill";
export type PopDurationMode = "auto" | "custom";

/** A transient request to expand or pulse the island ("Live Activity" pop). */
export interface Pop {
  agent?: string;
  sessionId?: string;
  sessionStartedAt?: number;
  returnTarget?: Exclude<SessionReturnTarget, "folder">;
  offerCodex?: boolean;
  arrival?: number;
  progress?: number;
  message?: SysMessage;
  id?: number;
  kind: PopKind;
  title: string;
  text: string;
  /** Optional source app name shown beside the title. */
  app?: string;
  aumid?: string;
  /** Optional arrival timestamp (ms) shown in peek cards. */
  ts?: number;
  /** Burst count when identical messages arrive while peeking. */
  count?: number;
  /** Scheduled auto-dismiss duration (ms) for the peek countdown bar. */
  durationMs?: number;
}

export interface ConnectReport {
  claude_path?: string | null;
  codex_path?: string | null;
  cli_path: string;
  server_url: string;
  errors: string[];
}

export type View = "island" | "connect" | "settings";

/* ===== Dynamic Island Hub (aligned with docs/protocol.md v1) ===== */

export type HubSource = "island" | "utools" | "quicker" | "oa-ext" | string;
export type HubTaskState = "queued" | "running" | "need_confirm" | "done" | "error";
export type HubContextMode = "none" | "index" | "mail" | "demand";
export type HubDecision = "approve" | "reject";

export interface HubWorkflow {
  id: string;
  title: string;
  group: string;
  skill: string;
  nativeAction?: string;
  aliases: string[];
  contextMode: HubContextMode;
  requiresApproval: boolean;
  defaultPrompt: string;
  enabled: boolean;
  entryPoints: string[];
}

export interface HubTask {
  runId: string;
  canReturnTerminal?: boolean;
  workflowId?: string;
  source: HubSource;
  title: string;
  state: HubTaskState;
  detail?: string;
  error?: string;
  exitCode?: number;
  pid?: number;
  dryRun?: boolean;
  decision?: HubDecision;
  note?: string;
  startedAt?: string;
  lastHeartbeat?: string;
  timestamp: string;
}

export interface HubBadges {
  unread?: number;
  pendingRead?: number;
  collector?: "online" | "idle" | "error" | "offline" | string;
  [key: string]: unknown;
}

export interface HubStatus {
  tasks: HubTask[];
  pending: HubTask[];
  badges: HubBadges;
}

/* ===== Disk Cleanup (aligned with disk-cleanup schemaVersion 2 & Rust backend) ===== */

export interface DiskDrive {
  Name: string;
  Used: number | null;
  Free: number | null;
}

export type DiskRisk = "low" | "medium" | "high" | string;
export type DiskRuleKind = "directory-contents" | "recycle-bin" | "native-command" | "report-only" | "deny" | string;
export type DiskRecentStatus = "recent" | "stale" | "old" | "unknown" | string;

export interface DiskRuleItem {
  id: string;
  title: string;
  path?: string | null;
  risk: DiskRisk;
  kind: DiskRuleKind;
  note?: string | null;
  command?: string | null;
  logicalBytes: number | null;
  allocatedBytes: number | null;
  measurementStatus: string;
  partial: boolean;
  errors: string[];
  rootIsReparse: boolean;
  containsReparse: boolean;
  recentStatus: DiskRecentStatus;
  source: string;
}

export interface DiskCleanmgrStatus {
  status: string;
  hasSensitiveItems?: boolean;
  sensitiveItems?: string[];
  selectedItems?: string[];
  [key: string]: unknown;
}

export interface DiskDevArtifact {
  path: string;
  logicalBytes: number | null;
  allocatedBytes?: number | null;
  recentStatus?: DiskRecentStatus;
  projectType?: string;
  age?: string;
  sizeHint?: string;
  source?: string;
}

export interface DiskScanReport {
  schemaVersion: number;
  dataDir?: string;
  cleanmgrStatus?: DiskCleanmgrStatus;
  drives: DiskDrive[];
  rules: DiskRuleItem[];
  agentStorage?: Array<DiskDevArtifact & { category: string; partial: boolean; cleanupId?: string }>;
  devArtifacts?: DiskDevArtifact[];
  staleBackups?: Array<{ path: string; logicalBytes?: number | null; recentStatus?: string }>;
  warnings?: string[];
  wiztree?: {
    topDirs?: Array<{ path?: string; logicalBytes?: number | null; allocatedBytes?: number | null }>;
    unknownLargeDirs?: Array<{ path?: string; logicalBytes?: number | null; allocatedBytes?: number | null }>;
    degradationReasons?: string[];
  };
}

export interface DiskScanResponse {
  exitCode: number;
  scannedAt: string;
  report: DiskScanReport;
}

export interface DiskCleanRecord {
  utc?: string;
  id?: string;
  path?: string | null;
  status: "start" | "preview" | "pending" | "done" | "skipped" | "failed" | string;
  reason?: string | null;
  permanent?: boolean;
  allowRecent?: boolean;
  recentHours?: number;
}

export interface DiskCleanSummary {
  preview: number;
  done: number;
  skipped: number;
  failed: number;
}

export interface DiskCleanResponse {
  exitCode: number;
  execute: boolean;
  ids: string[];
  allowRecent?: boolean;
  recycleBinDrives?: string[];
  previewToken?: string;
  permanent?: boolean;
  records: DiskCleanRecord[];
  messages: string[];
  stderr: string;
  summary: DiskCleanSummary;
}

/* ===== Quick System Strip (RAM / Boost / Quick Cache Clean / Tools) ===== */

export type NetSpeedMode = "both" | "down" | "max";
export type TickerMode = "once" | "marquee" | "pop" | "off";
export type PillMetricKey = "ram" | "cpuPct" | "cpuTemp" | "gpuPct" | "gpuTemp";

export interface PillMetricsConfig {
  ram: boolean;
  cpuPct: boolean;
  cpuTemp: boolean;
  gpuPct: boolean;
  gpuTemp: boolean;
  minimalHideLabels: boolean;
}

export type QuickToolId = "calculator" | "notepad";

/* ===== Clipboard Smart Sense Pill (iOS-style compact expanded notification) ===== */

export type ClipboardHintKind =
  | "oa_url"
  | "local_path"
  | "web_url"
  | "command"
  | "text"
  | string;

export interface ClipboardHintAction {
  id: string;
  label: string;
  primary?: boolean;
  kind?: "skill" | "utools" | "native" | "shell" | "link" | "palette" | string;
  score?: number;
  utoolsKeyword?: string | null;
  pluginName?: string | null;
}

export interface ClipboardHint {
  anchor?: [number, number];
  id: string;
  kind: ClipboardHintKind;
  label: string;
  preview: string;
  detail?: string | null;
  source?: "clipboard" | "selection" | string;
  ts: number;
  ttlMs: number;
  actions: ClipboardHintAction[];
}

export interface SelectionWatchConfig {
  placement: "cursor" | "island";
  enabled: boolean;
  allowCopyFallback: boolean;
}

export interface ClipboardWatchConfig {
  enabled: boolean;
  disabledKinds: string[];
  ttlMs: number;
  filterSensitive: boolean;
  /** 可选：最多 2 个 uTools 快捷插件关键词，直接显示在自动微展开卡片上 */
  utoolsQuickKeywords: string[];
}

export interface ClipboardActionResult {
  ok: boolean;
  kind: "done" | "attention" | "workflow" | "search" | "utools" | "palette" | "noop";
  message: string;
  workflowId?: string | null;
  workflowContext?: Record<string, unknown> | null;
  workflowQuery?: string | null;
  paletteContext?: PaletteContext | null;
  utoolsKeyword?: string | null;
  pluginName?: string | null;
  featureLabel?: string | null;
  utoolsPayload?: string | null;
  autoSubmit?: boolean | null;
  copiedText?: string | null;
}

/* ===== Quick Command Palette (Alt+I, Raycast-style) ===== */

export type PaletteContextKind = "oa_url" | "command" | "text" | "none";

export interface PaletteContext {
  kind: PaletteContextKind;
  label: string;
  preview: string;
  url?: string | null;
  charCount?: number;
}

export interface PaletteConfig {
  enabled: boolean;
  shortcut: string;
  bridgeShortcut?: string;
  registered?: boolean;
  error?: string | null;
}

/* ===== Signed GitHub Release Auto-Updater ===== */

export type UpdatePhase =
  | "idle"
  | "checking"
  | "available"
  | "downloading"
  | "latest"
  | "error";

export interface UpdateState {
  phase: UpdatePhase;
  availableVersion: string | null;
  releaseNotes: string | null;
  staged?: boolean;
  downloaded: number;
  total: number | null;
  lastCheckedAt: number | null;
  error: string | null;
}
