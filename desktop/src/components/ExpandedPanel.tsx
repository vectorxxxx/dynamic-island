import { useMemo, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import type {
  ClipboardHint,
  DiskCleanResponse,
  DiskScanResponse,
  FocusSessionStatus,
  HubDecision,
  HubStatus,
  HubWorkflow,
  MediaInfo,
  NotifyConfig,
  Pop,
  QuickToolId,
  Session,
  SysMessage,
  SystemStats,
} from "../types";
import {
  STATUS_PRIORITY,
  collectorLabel,
  formatElapsed,
  formatNetSpeed,
  formatTime,
  hubSourceLabel,
  hubTaskStateLabel,
  hubTaskToDot,
  isDryRunTask,
  tempSourceLabel,
} from "../lib/format";
import {
  aggregateMessages,
  extractNotifyQuickActions,
  formatNotifyHeading,
  isFocusSilencing,
  isNotifySnoozed,
} from "../lib/notifications";
import { AgentActivity, SessionReturnButton } from "./AgentActivity";
import { PopSessionAction } from "./PopPeek";
import type { SessionReturnHandlers } from "../lib/sessionReturn";
import { ClipboardBanner } from "./ClipboardPill";
import { DiskCleanupPanel, warmDisk, warmSettings } from "./lazyPanels";
import { NowPlaying } from "./NowPlaying";
import { TrafficLight } from "./TrafficLight";
import {
  BellIcon,
  CalculatorIcon,
  CheckIcon,
  CloseIcon,
  MinimalIcon,
  NotepadIcon,
  PinIcon,
  RefreshIcon,
  SearchIcon,
  SettingsIcon,
  Sparkle,
  TrashIcon,
  ZapIcon,
} from "./icons";

export type PanelTab = "overview" | "workflows" | "disk";

interface Props extends SessionReturnHandlers {
  sessions: Session[];
  showAllAgents: boolean;
  onToggleAgents: () => void;
  hub: HubStatus;
  workflows: HubWorkflow[];
  media: MediaInfo | null;
  messages: SysMessage[];
  notifyConfig?: NotifyConfig;
  focusStatus?: FocusSessionStatus;
  pop: Pop | null;
  clipboardHint: ClipboardHint | null;
  clipboardPaused: boolean;
  clipboardBusyActionId: string | null;
  clipboardQuickKeywords: string[];
  position: number;
  now: number;
  pinned: boolean;
  realLaunch: boolean;
  minimalMode: boolean;
  showNetSpeedInPanel: boolean;
  tab: PanelTab;
  query: string;
  diskScan: DiskScanResponse | null;
  diskScanning: boolean;
  diskIncludeDev: boolean;
  diskScanError: string | null;
  diskBusy: boolean;
  diskPreview: DiskCleanResponse | null;
  diskResult: DiskCleanResponse | null;
  diskActionError: string | null;
  diskSelectedIds: string[];
  diskRecycleDrives: string[];
  diskAllowRecent: boolean;
  systemStats: SystemStats | null;
  trimBusy: boolean;
  quickCleanBusy: boolean;
  highlightedTaskId: string | null;
  onPopDismiss: () => void;
  onPopClick: () => void;
  onPopHoverChange: (hovering: boolean) => void;
  onClipboardAction: (actionId: string) => void;
  onClipboardQuickUtools: (keyword: string) => void;
  onClipboardDismiss: () => void;
  onClipboardHoverChange: (hovering: boolean) => void;
  onTogglePin: () => void;
  onToggleRealLaunch: () => void;
  onToggleMinimalMode: () => void;
  onTabChange: (tab: PanelTab) => void;
  onQueryChange: (q: string) => void;
  onControl: (action: "toggle" | "next" | "prev") => void;
  onMessageClick: (m: SysMessage) => void;
  onMessageMarkRead?: (id: number) => void;
  onCopyOtp?: (code: string) => void;
  onJoinMeeting?: (url: string) => void;
  onClearSnooze?: () => void;
  onMessageDismiss: (id: number) => void;
  onMessageDismissGroup: (appKey: string) => void;
  onMessageClearAll: () => void;
  onConfirmHubTask: (runId: string, decision: HubDecision) => void;
  onDismissHubTask: (runId: string) => void;
  onClearDryRunTasks: () => void;
  onLaunchWorkflow: (wf: HubWorkflow) => void;
  onOpenSettings: () => void;
  onDiskToggleIncludeDev: () => void;
  onDiskScan: (deep?: boolean) => void;
  onDiskPreview: (ids: string[], recycleBinDrives: string[], allowRecent: boolean, permanent?: boolean) => void;
  onDiskExecute: (
    ids: string[],
    recycleBinDrives: string[],
    allowRecent: boolean,
    previewToken?: string,
    permanent?: boolean
  ) => void;
  onDiskSelectedIdsChange: (next: string[] | ((prev: string[]) => string[])) => void;
  onDiskRecycleDrivesChange: (next: string[] | ((prev: string[]) => string[])) => void;
  onDiskAllowRecentChange: (allow: boolean) => void;
  onDiskClearPreview: () => void;
  onDiskClearResult: () => void;
  onDiskAnalyze: () => void;
  onTrimMemory: () => void;
  onQuickCleanCache: () => void;
  onLaunchTool: (tool: QuickToolId) => void;
}

export function ExpandedPanel({
  sessions,
  showAllAgents,
  onToggleAgents,
  hub,
  workflows,
  media,
  messages,
  notifyConfig,
  focusStatus,
  pop,
  clipboardHint,
  clipboardPaused,
  clipboardBusyActionId,
  clipboardQuickKeywords,
  position,
  now,
  pinned,
  realLaunch,
  minimalMode,
  showNetSpeedInPanel,
  tab,
  query,
  diskScan,
  diskScanning,
  diskIncludeDev,
  diskScanError,
  diskBusy,
  diskPreview,
  diskResult,
  diskActionError,
  diskSelectedIds,
  diskRecycleDrives,
  diskAllowRecent,
  systemStats,
  trimBusy,
  quickCleanBusy,
  highlightedTaskId,
  onPopDismiss,
  onPopClick,
  onPopHoverChange,
  onClipboardAction,
  onClipboardQuickUtools,
  onClipboardDismiss,
  onClipboardHoverChange,
  onTogglePin,
  onToggleRealLaunch,
  onToggleMinimalMode,
  onTabChange,
  onQueryChange,
  onControl,
  onMessageClick,
  onMessageMarkRead,
  onCopyOtp,
  onJoinMeeting,
  onClearSnooze,
  onMessageDismiss,
  onMessageDismissGroup,
  onMessageClearAll,
  onConfirmHubTask,
  onReturnSession,
  onReturnTask,
  onDismissHubTask,
  onClearDryRunTasks,
  onLaunchWorkflow,
  onOpenSettings,
  onDiskToggleIncludeDev,
  onDiskScan,
  onDiskPreview,
  onDiskExecute,
  onDiskSelectedIdsChange,
  onDiskRecycleDrivesChange,
  onDiskAllowRecentChange,
  onDiskClearPreview,
  onDiskClearResult,
  onDiskAnalyze,
  onTrimMemory,
  onQuickCleanCache,
  onLaunchTool,
}: Props) {
  const ramPct = systemStats ? Math.max(0, Math.min(100, Math.round(systemStats.memory_pct))) : null;
  const ramTone: "ok" | "warn" | "err" =
    ramPct === null ? "ok" : ramPct >= 88 ? "err" : ramPct >= 75 ? "warn" : "ok";
  const ramDetail =
    systemStats && systemStats.memory_total_mb > 0
      ? `${(systemStats.memory_used_mb / 1024).toFixed(1)} / ${(systemStats.memory_total_mb / 1024).toFixed(0)} GB`
      : null;
  const cpuTemp =
    systemStats && typeof systemStats.cpu_temp_c === "number" && Number.isFinite(systemStats.cpu_temp_c)
      ? Math.round(systemStats.cpu_temp_c)
      : null;
  const gpuTemp =
    systemStats && typeof systemStats.gpu_temp_c === "number" && Number.isFinite(systemStats.gpu_temp_c)
      ? Math.round(systemStats.gpu_temp_c)
      : null;
  const cpuTempTone: "cool" | "warn" | "err" =
    cpuTemp === null ? "cool" : cpuTemp >= 85 ? "err" : cpuTemp >= 70 ? "warn" : "cool";
  const gpuTempTone: "ok" | "warn" | "err" =
    gpuTemp === null ? "ok" : gpuTemp >= 83 ? "err" : gpuTemp >= 70 ? "warn" : "ok";
  const tempSourceHint = tempSourceLabel(systemStats?.temp_source);
  const netDownBps =
    systemStats && typeof systemStats.net_down_bps === "number" && Number.isFinite(systemStats.net_down_bps)
      ? systemStats.net_down_bps
      : null;
  const netUpBps =
    systemStats && typeof systemStats.net_up_bps === "number" && Number.isFinite(systemStats.net_up_bps)
      ? systemStats.net_up_bps
      : null;
  const hasNetSpeed = showNetSpeedInPanel && (netDownBps !== null || netUpBps !== null);

  const [expandedMsgGroups, setExpandedMsgGroups] = useState<Record<string, boolean>>({});
  const [expandedTaskGroups, setExpandedTaskGroups] = useState<Record<string, boolean>>({});
  const [copiedMsgId, setCopiedMsgId] = useState<number | null>(null);
  const messageGroups = useMemo(() => aggregateMessages(messages), [messages]);
  const totalMessageCount = useMemo(
    () => messageGroups.reduce((sum, g) => sum + g.totalCount, 0),
    [messageGroups]
  );
  const unreadMessageCount = useMemo(
    () => messageGroups.reduce((sum, g) => sum + g.unreadCount, 0),
    [messageGroups]
  );
  const isSnoozed = notifyConfig ? isNotifySnoozed(notifyConfig, now) : false;
  const isQuiet = notifyConfig ? isFocusSilencing(notifyConfig, focusStatus, now) : false;
  const toggleMsgGroup = (appKey: string) => {
    setExpandedMsgGroups((prev) => ({ ...prev, [appKey]: !prev[appKey] }));
  };
  const toggleTaskGroup = (groupKey: string) => {
    setExpandedTaskGroups((prev) => ({ ...prev, [groupKey]: !prev[groupKey] }));
  };
  const shownAgents = [...sessions]
    .sort((a, b) => STATUS_PRIORITY[b.status] - STATUS_PRIORITY[a.status] || b.updated_at - a.updated_at)
    .slice(0, showAllAgents ? sessions.length : 3);
  const working = sessions.filter(s => s.status === "working" && s.source !== "activity").length;
  const recentActivity = sessions.filter(s => s.source === "activity").length;
  const attention = sessions.filter(s => s.status === "waiting" || s.status === "error").length;
  const runningTasks = useMemo(
    () => hub.tasks.filter((t) => t.state !== "need_confirm" && !isDryRunTask(t)),
    [hub.tasks]
  );
  const taskGroups = useMemo(() => {
    const sorted = [...runningTasks].sort((a, b) => {
      const ta = Date.parse(a.startedAt || a.timestamp) || 0;
      const tb = Date.parse(b.startedAt || b.timestamp) || 0;
      return tb - ta;
    });
    const map = new Map<string, typeof sorted>();
    for (const t of sorted) {
      const key = `${t.workflowId || t.title}|${t.source}|${t.state}`;
      const bucket = map.get(key);
      if (bucket) bucket.push(t);
      else map.set(key, [t]);
    }
    return Array.from(map.entries()).map(([key, items]) => ({
      key,
      head: items[0],
      items,
      dismissibleIds: items
        .filter((x) => x.state === "error" || x.state === "done" || x.state === "queued")
        .map((x) => x.runId),
    }));
  }, [runningTasks]);
  const dismissibleTaskIds = useMemo(
    () =>
      runningTasks
        .filter((t) => t.state === "error" || t.state === "done" || t.state === "queued")
        .map((t) => t.runId),
    [runningTasks]
  );
  const dryRunTasks = hub.tasks.filter((t) => t.state !== "need_confirm" && isDryRunTask(t));
  const hasMedia = Boolean(media?.has_media);

  const unread = typeof hub.badges?.unread === "number" ? hub.badges.unread : null;
  const pendingRead = typeof hub.badges?.pendingRead === "number" ? hub.badges.pendingRead : null;
  const collector =
    typeof hub.badges?.collector === "string" ? collectorLabel(hub.badges.collector) : null;
  const showOaBar = unread !== null || pendingRead !== null || collector !== null;

  const [wfGroup, setWfGroup] = useState<string>("all");
  const [showDryRuns, setShowDryRuns] = useState<boolean>(false);

  const enabledWorkflows = useMemo(
    () => workflows.filter((w) => w.enabled),
    [workflows]
  );

  const workflowGroups = useMemo(
    () => [...new Set(enabledWorkflows.map((w) => w.group))],
    [enabledWorkflows]
  );

  const activeGroup = wfGroup !== "all" && workflowGroups.includes(wfGroup) ? wfGroup : "all";

  const filteredWorkflows = useMemo(() => {
    const q = query.trim().toLowerCase();
    return enabledWorkflows.filter((w) => {
      if (activeGroup !== "all" && w.group !== activeGroup) return false;
      if (!q) return true;
      return [w.id, w.title, w.skill, w.group, ...(w.aliases ?? [])].some((s) =>
        s.toLowerCase().includes(q)
      );
    });
  }, [enabledWorkflows, activeGroup, query]);

  const inlinePop =
    pop && (pop.kind === "error" || pop.kind === "attention") ? pop : null;
  const floatingPop =
    pop && (pop.kind === "done" || pop.kind === "message") ? pop : null;

  return (
    <div className="panel">
      <div className="panel-head">
        <div className="panel-title">
          <Sparkle size={14} />
          灵动岛
        </div>
        <div className="panel-head-right">
          <div className="seg-tabs" role="tablist" aria-label="面板切换">
            {(
              [
                { id: "overview", label: hub.pending.length > 0 ? `总览 · ${hub.pending.length}` : "总览" },
                { id: "workflows", label: "工作流" },
                { id: "disk", label: "磁盘" },
              ] as const
            ).map((item) => (
              <button
                key={item.id}
                type="button"
                role="tab"
                aria-selected={tab === item.id}
                onPointerEnter={item.id === "disk" ? warmDisk : undefined}
                onFocus={item.id === "disk" ? warmDisk : undefined}
                className={`seg-tab${tab === item.id ? " active" : ""}`}
                onClick={(e) => {
                  e.stopPropagation();
                  onTabChange(item.id);
                }}
              >
                {item.label}
              </button>
            ))}
          </div>
          <span className="panel-clock">{formatTime(new Date(now))}</span>
          <button
            type="button"
            className={`pin-btn${minimalMode ? " active" : ""}`}
            title={minimalMode ? "精简模式已开启（点击切回标准胶囊）" : "切换为精简模式（NVIDIA / 小黑盒风格）"}
            aria-label={minimalMode ? "关闭精简模式" : "开启精简模式"}
            aria-pressed={minimalMode}
            onClick={(e) => {
              e.stopPropagation();
              onToggleMinimalMode();
            }}
          >
            <MinimalIcon size={12} />
          </button>
          <button
            type="button"
            className="pin-btn"
            title="设置"
            aria-label="打开设置" onPointerEnter={warmSettings} onFocus={warmSettings}
            onClick={(e) => {
              e.stopPropagation();
              onOpenSettings();
            }}
          >
            <SettingsIcon size={12} />
          </button>
          <button
            type="button"
            className={`pin-btn${pinned ? " active" : ""}`}
            title={pinned ? "已固定（点击恢复自动收起）" : "固定展开"}
            aria-label={pinned ? "取消固定" : "固定展开"}
            aria-pressed={pinned}
            onClick={(e) => {
              e.stopPropagation();
              onTogglePin();
            }}
          >
            <PinIcon size={12} />
          </button>
        </div>
      </div>

      <AnimatePresence initial={false}>
        {inlinePop ? (
          <motion.div
            key={`banner-${inlinePop.id ?? `${inlinePop.kind}-${inlinePop.title}`}`}
            className={`pop-banner pop-${inlinePop.kind}`}
            onClick={inlinePop.returnTarget ? (e) => {
              e.stopPropagation();
              if (e.detail <= 1) onPopClick();
            } : undefined}
            role={inlinePop.kind === "error" ? "alert" : "status"}
            initial={{ opacity: 0, y: -6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -6 }}
            transition={{ duration: 0.2, ease: "easeOut" }}
            onMouseEnter={() => {
              onPopHoverChange(true);
            }}
            onMouseLeave={() => {
              onPopHoverChange(false);
            }}
          >
            <div className="pop-icon" aria-hidden>
              <span className="pop-glyph">!</span>
            </div>
            <div className="pop-info">
              <div className="pop-title">{inlinePop.title}</div>
              {inlinePop.text ? <div className="pop-text">{inlinePop.text}</div> : null}
            </div>
            <PopSessionAction pop={inlinePop} onClick={onPopClick} />
            <button
              type="button"
              className="pop-close"
              title="关闭提示"
              aria-label="关闭提示"
              onClick={(e) => {
                e.stopPropagation();
                onPopDismiss();
              }}
            >
              <CloseIcon size={11} />
            </button>
          </motion.div>
        ) : clipboardHint ? (
          <motion.div
            key={`cb-banner-${clipboardHint.id}`}
            initial={{ opacity: 0, y: -6, height: 0, marginTop: -9 }}
            animate={{ opacity: 1, y: 0, height: "auto", marginTop: 0 }}
            exit={{ opacity: 0, y: -6, height: 0, marginTop: -9 }}
            transition={{ duration: 0.2, ease: "easeOut" }}
          >
            <ClipboardBanner
              hint={clipboardHint}
              paused={clipboardPaused}
              busyActionId={clipboardBusyActionId}
              utoolsQuickKeywords={clipboardQuickKeywords}
              onAction={onClipboardAction}
              onQuickUtools={onClipboardQuickUtools}
              onDismiss={onClipboardDismiss}
              onHoverChange={(h) => {
                onClipboardHoverChange(h);
              }}
            />
          </motion.div>
        ) : null}
      </AnimatePresence>

      {tab === "overview" ? (
        <div className="hub-stack">
          {/* OA 汇总状态条 */}
          {showOaBar && (
            <div className="oa-strip">
              {unread !== null && (
                <span className="oa-chip">
                  <span className={`oa-dot ${unread > 0 ? "blue" : "muted"}`} />
                  未读 <strong>{unread}</strong>
                </span>
              )}
              {pendingRead !== null && (
                <span className="oa-chip">
                  <span className={`oa-dot ${pendingRead > 0 ? "amber" : "muted"}`} />
                  待阅 <strong>{pendingRead}</strong>
                </span>
              )}
              {collector && (
                <span className="oa-chip oa-chip-right">
                  <span className={`oa-dot ${collector.tone}`} />
                  {collector.text}
                </span>
              )}
            </div>
          )}

          {/* 待确认审批卡片（优先级最高，永远置顶） */}
          {hub.pending.length > 0 && (
            <section className="hub-section">
              <div className="section-label">待你确认 · {hub.pending.length}</div>
              <div className="approval-list">
                <AnimatePresence initial={false}>
                  {hub.pending.map((task) => (
                    <motion.div
                      key={task.runId}
                      className="approval-card"
                      layout
                      initial={{ opacity: 0, y: -6 }}
                      animate={{ opacity: 1, y: 0 }}
                      exit={{ opacity: 0, scale: 0.96 }}
                    >
                      <div className="approval-head">
                        <div className="approval-title-wrap">
                          <TrafficLight status="waiting" size={9} />
                          <span className="approval-title">{task.title}</span>
                          <span className="source-pill">{hubSourceLabel(task.source)}</span>
                        </div>
                        <span className="agent-elapsed">
                          {formatElapsed(now - Date.parse(task.timestamp))}
                        </span>
                      </div>
                      {task.detail ? <div className="approval-detail">{task.detail}</div> : null}
                      <div className="approval-actions">
                        <button
                          type="button"
                          className="btn-approval btn-approve"
                          onClick={(e) => {
                            e.stopPropagation();
                            onConfirmHubTask(task.runId, "approve");
                          }}
                        >
                          <CheckIcon size={12} />
                          批准继续
                        </button>
                        <button
                          type="button"
                          className="btn-approval btn-reject"
                          onClick={(e) => {
                            e.stopPropagation();
                            onConfirmHubTask(task.runId, "reject");
                          }}
                        >
                          <CloseIcon size={11} />
                          驳回
                        </button>
                      </div>
                    </motion.div>
                  ))}
                </AnimatePresence>
              </div>
            </section>
          )}

          {/* 系统快捷条：紧凑双行（RAM/温度 + 一行四操作） */}
          <section className="sys-strip" aria-label="系统快捷工具">
            <div className="sys-strip-top">
              <div className="sys-ram-block">
                <div className="sys-ram-line">
                  <span className="sys-ram-label">RAM</span>
                  <span className={`sys-ram-pct ${ramTone}`}>
                    {ramPct !== null ? `${ramPct}%` : "—"}
                  </span>
                  {ramDetail && <span className="sys-ram-detail">{ramDetail}</span>}
                  {(cpuTemp !== null || gpuTemp !== null) && (
                    <span className="sys-temp-inline" aria-label="硬件温度">
                      {cpuTemp !== null && (
                        <span className="sys-temp-chip" title={`CPU 温度（${tempSourceHint}）`}>
                          <span>CPU</span>
                          <span className={`sys-temp-val ${cpuTempTone}`}>{cpuTemp}°</span>
                        </span>
                      )}
                      {gpuTemp !== null && (
                        <span className="sys-temp-chip" title={`GPU 温度（${tempSourceHint}）`}>
                          <span>GPU</span>
                          <span className={`sys-temp-val ${gpuTempTone}`}>{gpuTemp}°</span>
                        </span>
                      )}
                    </span>
                  )}
                </div>
                <div className="sys-ram-bar" aria-hidden>
                  <div
                    className={`sys-ram-fill ${ramTone}`}
                    style={{ width: `${ramPct ?? 0}%` }}
                  />
                </div>
                {hasNetSpeed && (
                  <div
                    className="sys-net-row"
                    aria-label="实时网速"
                    title={`下载 ${formatNetSpeed(netDownBps)} · 上传 ${formatNetSpeed(netUpBps)}`}
                  >
                    <span className="sys-net-label">NET</span>
                    <span className="sys-net-item down">
                      <span className="sys-net-arrow" aria-hidden>↓</span>
                      <span>{formatNetSpeed(netDownBps)}</span>
                    </span>
                    <span className="sys-net-sep" aria-hidden />
                    <span className="sys-net-item up">
                      <span className="sys-net-arrow" aria-hidden>↑</span>
                      <span>{formatNetSpeed(netUpBps)}</span>
                    </span>
                  </div>
                )}
              </div>
            </div>
            <div className="sys-actions-grid">
              <button
                type="button"
                className="sys-act-btn primary"
                disabled={trimBusy}
                title="尝试回收空闲进程工作集内存（EmptyWorkingSet）"
                onClick={(e) => {
                  e.stopPropagation();
                  onTrimMemory();
                }}
              >
                <span className={trimBusy ? "disk-spin" : undefined}>
                  {trimBusy ? <RefreshIcon size={11} /> : <ZapIcon size={11} />}
                </span>
                {trimBusy ? "释放中" : "释放内存"}
              </button>
              <button
                type="button"
                className="sys-act-btn"
                disabled={quickCleanBusy}
                title="将低风险临时缓存（TEMP / D3DSCache）安全移至回收站"
                onClick={(e) => {
                  e.stopPropagation();
                  onQuickCleanCache();
                }}
              >
                <span className={quickCleanBusy ? "disk-spin" : undefined}>
                  {quickCleanBusy ? <RefreshIcon size={11} /> : <TrashIcon size={11} />}
                </span>
                {quickCleanBusy ? "清理中" : "清缓存"}
              </button>
              <button
                type="button"
                className="sys-tool-btn"
                onClick={(e) => {
                  e.stopPropagation();
                  onLaunchTool("calculator");
                }}
              >
                <CalculatorIcon size={11} />
                <span>计算器</span>
              </button>
              <button
                type="button"
                className="sys-tool-btn"
                onClick={(e) => {
                  e.stopPropagation();
                  onLaunchTool("notepad");
                }}
              >
                <NotepadIcon size={11} />
                <span>记事本</span>
              </button>
            </div>
          </section>

          {/* Hub 活动任务（同任务同状态自动折叠聚合，与系统通知一致） */}
          {taskGroups.length > 0 && (
            <section className="hub-section">
              <div className="section-head-row">
                <div className="section-label">
                  运行任务{runningTasks.length > 1 ? ` · ${runningTasks.length}` : ""}
                </div>
                {dismissibleTaskIds.length > 1 && (
                  <button
                    type="button"
                    className="section-clear-btn"
                    onClick={(e) => {
                      e.stopPropagation();
                      dismissibleTaskIds.forEach((id) => onDismissHubTask(id));
                    }}
                  >
                    清空
                  </button>
                )}
              </div>
              <div className="hub-task-list">
                <AnimatePresence initial={false}>
                  {taskGroups.map((g) => {
                    const isGrouped = g.items.length > 1;
                    const isExpanded = isGrouped && Boolean(expandedTaskGroups[g.key]);

                    const renderTaskRow = (
                      t: (typeof g.items)[number],
                      opts?: { groupedHead?: boolean }
                    ) => {
                      const isRunning = t.state === "running";
                      const isQueued = t.state === "queued";
                      const isError = t.state === "error";
                      const canDismiss = opts?.groupedHead
                        ? g.dismissibleIds.length > 0
                        : isError || t.state === "done" || isQueued;
                      const startRef = t.startedAt || t.timestamp;
                      const parsedStart = Date.parse(startRef);
                      const elapsedText = Number.isFinite(parsedStart)
                        ? isQueued
                          ? `等待 ${formatElapsed(now - parsedStart)}`
                          : isRunning
                            ? formatElapsed(now - parsedStart)
                            : formatTime(new Date(parsedStart))
                        : "—";
                      const detailText = isError
                        ? t.error || t.detail || "执行失败，请查看终端输出"
                        : t.detail;
                      const isHighlighted = opts?.groupedHead
                        ? g.items.some((x) => x.runId === highlightedTaskId)
                        : highlightedTaskId === t.runId;

                      return (
                        <motion.div
                          key={opts?.groupedHead ? g.key : t.runId}
                          className={`hub-task-row${isError ? " is-error" : ""}${isQueued ? " is-queued" : ""}${isHighlighted ? " is-highlighted" : ""}`}
                          layout
                          initial={{ opacity: 0, y: -4 }}
                          animate={{ opacity: 1, y: 0 }}
                          exit={{ opacity: 0, scale: 0.97 }}
                        >
                          <TrafficLight status={hubTaskToDot(t)} size={8} />
                          <div className="hub-task-main">
                            <div className="hub-task-top">
                              <span className="hub-task-title">{t.title}</span>
                              <span className="source-pill">{hubSourceLabel(t.source)}</span>
                              <span className={`hub-state-text${isError ? " err" : isQueued ? " muted" : ""}`}>
                                {hubTaskStateLabel(t)}
                              </span>
                              {opts?.groupedHead && (
                                <span
                                  className="msg-count-badge"
                                  title={`共 ${g.items.length} 条记录`}
                                >
                                  ×{g.items.length}
                                </span>
                              )}
                            </div>
                            {detailText ? (
                              <div className="hub-task-detail" title={detailText}>
                                {detailText}
                              </div>
                            ) : null}
                          </div>
                          {opts?.groupedHead && (
                            <button
                              type="button"
                              className="msg-stack-toggle"
                              title={`展开查看全部 ${g.items.length} 条记录`}
                              onClick={(e) => {
                                e.stopPropagation();
                                toggleTaskGroup(g.key);
                              }}
                            >
                              展开 ▾
                            </button>
                          )}
                          <span className="agent-elapsed">{elapsedText}</span>
                          {!opts?.groupedHead && t.canReturnTerminal && t.dryRun === false && (
                            <SessionReturnButton
                              key={t.runId}
                              target="terminal"
                              label={`${t.title} · ${elapsedText}`}
                              canOpenFolder={false}
                              onReturn={() => onReturnTask(t.runId)}
                            />
                          )}
                          {canDismiss && (
                            <button
                              type="button"
                              className="hub-task-dismiss"
                              title={opts?.groupedHead ? "移除该组记录" : "移除此记录"}
                              aria-label={opts?.groupedHead ? "移除该组记录" : "移除此记录"}
                              onClick={(e) => {
                                e.stopPropagation();
                                if (opts?.groupedHead) {
                                  g.dismissibleIds.forEach((id) => onDismissHubTask(id));
                                } else {
                                  onDismissHubTask(t.runId);
                                }
                              }}
                            >
                              <CloseIcon size={10} />
                            </button>
                          )}
                        </motion.div>
                      );
                    };

                    if (!isExpanded) {
                      return renderTaskRow(g.head, { groupedHead: isGrouped });
                    }

                    return (
                      <motion.div
                        key={g.key}
                        className="msg-group-expanded"
                        layout
                        initial={{ opacity: 0, y: -4 }}
                        animate={{ opacity: 1, y: 0 }}
                        exit={{ opacity: 0, scale: 0.97 }}
                      >
                        <div className="msg-group-head">
                          <span className="msg-group-name">
                            {g.head.title} · {g.items.length} 条记录
                          </span>
                          <div className="msg-group-actions">
                            <button
                              type="button"
                              className="msg-stack-toggle"
                              onClick={(e) => {
                                e.stopPropagation();
                                toggleTaskGroup(g.key);
                              }}
                            >
                              收起 ▴
                            </button>
                            {g.dismissibleIds.length > 0 && (
                              <button
                                type="button"
                                className="msg-stack-toggle"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  g.dismissibleIds.forEach((id) => onDismissHubTask(id));
                                }}
                              >
                                清空
                              </button>
                            )}
                          </div>
                        </div>
                        {g.items.map((t) => renderTaskRow(t))}
                      </motion.div>
                    );
                  })}
                </AnimatePresence>
              </div>
            </section>
          )}

          {/* Coding Agents（紧跟运行任务，避免被预演记录挤出首屏） */}
          {shownAgents.length > 0 && (
            <section className="hub-section">
              <div className="section-label agent-summary">
                AI 会话 · {sessions.length}
                {working > 0 && <span>{working} 执行中</span>}
                {recentActivity > 0 && <span>{recentActivity} 有活动</span>}
                {attention > 0 && <span className="agent-attention">{attention} 需关注</span>}
                {sessions.length > 3 && <button type="button" aria-expanded={showAllAgents} onClick={onToggleAgents}>
                  {showAllAgents ? "收起" : "查看全部"}
                </button>}
              </div>
              <motion.div className="agent-list" layout>
                <AnimatePresence initial={false}>
                  {shownAgents.map((s) => (
                    <AgentActivity key={`${s.agent}:${s.id}:${s.started_at}`} session={s} now={now} onReturnSession={onReturnSession} />
                  ))}
                </AnimatePresence>
              </motion.div>
            </section>
          )}

          {/* 干跑预演记录（默认折叠为单行摘要，避免挤压实时状态） */}
          {dryRunTasks.length > 0 && (
            <section className="hub-section">
              <div className="dry-run-bar">
                <button
                  type="button"
                  className="dry-run-toggle"
                  aria-expanded={showDryRuns}
                  onClick={(e) => {
                    e.stopPropagation();
                    setShowDryRuns((v) => !v);
                  }}
                >
                  <span className="dry-run-dot" aria-hidden />
                  <span>预演记录 · {dryRunTasks.length} 条（未执行）</span>
                  <span className="dry-run-caret">{showDryRuns ? "收起" : "展开"}</span>
                </button>
                <button
                  type="button"
                  className="section-clear-btn"
                  onClick={(e) => {
                    e.stopPropagation();
                    onClearDryRunTasks();
                  }}
                >
                  清空
                </button>
              </div>
              {showDryRuns && (
                <div className="hub-task-list">
                  <AnimatePresence initial={false}>
                    {dryRunTasks.map((t) => {
                      const parsedTs = Date.parse(t.timestamp);
                      const createdAt = Number.isFinite(parsedTs)
                        ? formatTime(new Date(parsedTs))
                        : "未启动";
                      return (
                        <motion.div
                          key={t.runId}
                          className="hub-task-row is-dry-run"
                          layout
                          initial={{ opacity: 0, y: -4 }}
                          animate={{ opacity: 1, y: 0 }}
                          exit={{ opacity: 0, scale: 0.97 }}
                        >
                          <TrafficLight status={hubTaskToDot(t)} size={8} />
                          <div className="hub-task-main">
                            <div className="hub-task-top">
                              <span className="hub-task-title">{t.title}</span>
                              <span className="source-pill">{hubSourceLabel(t.source)}</span>
                              <span className="hub-dry-badge">未执行</span>
                            </div>
                            <div className="hub-task-detail">
                              {t.detail || "干跑模式仅预演记录，切至「真实启动」后才会拉起 Codex"}
                            </div>
                          </div>
                          <span className="hub-static-meta" title="记录创建时间（任务未启动）">
                            {createdAt}
                          </span>
                          <button
                            type="button"
                            className="hub-task-dismiss"
                            title="移除预演记录"
                            aria-label="移除预演记录"
                            onClick={(e) => {
                              e.stopPropagation();
                              onDismissHubTask(t.runId);
                            }}
                          >
                            <CloseIcon size={10} />
                          </button>
                        </motion.div>
                      );
                    })}
                  </AnimatePresence>
                </div>
              )}
            </section>
          )}

          {/* 系统消息（同内容合并计数 + 同应用苹果式折叠堆叠） */}
          {(messageGroups.length > 0 || isQuiet) && (
            <>
              <div className="hr" />
              <section className="hub-section">
                <div className="section-head">
                  <div className="section-label">
                    系统通知
                    {totalMessageCount > 0 ? (
                      unreadMessageCount < totalMessageCount
                        ? ` · 未读 ${unreadMessageCount} / 共 ${totalMessageCount} 条`
                        : ` · ${totalMessageCount} 条`
                    ) : ""}
                    {messageGroups.length > 1 ? `（${messageGroups.length} 个应用）` : ""}
                    {isQuiet && (
                      <span
                        className="notify-quiet-pill"
                        title={
                          isSnoozed && notifyConfig?.snoozeUntil
                            ? `限时静音中，至 ${formatTime(new Date(notifyConfig.snoozeUntil))}`
                            : "Windows 专注会话中，非优先通知自动静默入面板"
                        }
                      >
                        {isSnoozed && notifyConfig?.snoozeUntil
                          ? `静音至 ${formatTime(new Date(notifyConfig.snoozeUntil))}`
                          : "专注静音"}
                      </span>
                    )}
                  </div>
                  <div className="section-head-actions">
                    {isSnoozed && onClearSnooze && (
                      <button
                        type="button"
                        className="section-clear-btn"
                        onClick={(e) => {
                          e.stopPropagation();
                          onClearSnooze();
                        }}
                      >
                        恢复弹窗
                      </button>
                    )}
                    {messageGroups.length > 0 && (
                      <button
                        type="button"
                        className="section-clear-btn"
                        onClick={(e) => {
                          e.stopPropagation();
                          onMessageClearAll();
                        }}
                      >
                        清空
                      </button>
                    )}
                  </div>
                </div>
                {messageGroups.length > 0 && (
                <div className="msg-list">
                  <AnimatePresence initial={false}>
                    {messageGroups.map((g) => {
                      const isGrouped = g.items.length > 1;
                      const isOpen = isGrouped && Boolean(expandedMsgGroups[g.appKey]);
                      const head = g.items[0];
                      const renderMsgIcon = (tone: string, monogram: string | null, iconSize: number) => (
                        <div className={`msg-icon tone-${tone}`}>
                          {monogram ? (
                            <span className="msg-monogram" aria-hidden>{monogram}</span>
                          ) : (
                            <BellIcon size={iconSize} />
                          )}
                        </div>
                      );
                      const renderMsgTitle = (m: SysMessage) => {
                        const { appLabel, detailTitle } = formatNotifyHeading(m);
                        return (
                          <div className="msg-app">
                            {appLabel}
                            {detailTitle ? <span className="msg-title"> · {detailTitle}</span> : null}
                            {m.read ? <span className="msg-read-tag">已读</span> : null}
                            {(m.count ?? 1) > 1 ? (
                              <span
                                className="msg-count-badge"
                                title={
                                  m.recentTs && m.recentTs.length > 1
                                    ? `最近 ${m.recentTs.length} 次：${m.recentTs
                                        .map((t) => formatTime(new Date(t)))
                                        .join(" / ")}`
                                    : `已合并 ${m.count} 条相同通知`
                                }
                              >
                                ×{m.count}
                              </span>
                            ) : null}
                          </div>
                        );
                      };
                      const renderMsgActions = (m: SysMessage) => {
                        const qa = extractNotifyQuickActions(m);
                        const canMarkRead = Boolean(!m.read && onMessageMarkRead);
                        if (!(qa.otpCode && onCopyOtp) && !(qa.meeting && onJoinMeeting) && !canMarkRead) {
                          return null;
                        }
                        return (
                          <div className="msg-quick-actions" onClick={(e) => e.stopPropagation()}>
                            {qa.otpCode && onCopyOtp && (
                              <button
                                type="button"
                                className="msg-quick-btn is-accent"
                                onClick={() => {
                                  onCopyOtp(qa.otpCode!);
                                  setCopiedMsgId(m.id);
                                }}
                              >
                                {copiedMsgId === m.id ? "已复制" : `复制 ${qa.otpCode}`}
                              </button>
                            )}
                            {qa.meeting && onJoinMeeting && (
                              <button
                                type="button"
                                className="msg-quick-btn is-accent"
                                onClick={() => onJoinMeeting(qa.meeting!.url)}
                              >
                                加入{qa.meeting.label}
                              </button>
                            )}
                            {canMarkRead && (
                              <button
                                type="button"
                                className="msg-quick-btn"
                                onClick={() => onMessageMarkRead?.(m.id)}
                              >
                                标为已读
                              </button>
                            )}
                          </div>
                        );
                      };

                      if (!isGrouped || !isOpen) {
                        return (
                          <motion.div
                            key={g.appKey}
                            className={`msg-stack-wrap${isGrouped ? " is-stacked" : ""}`}
                            layout
                            initial={{ opacity: 0, y: -6 }}
                            animate={{ opacity: 1, y: 0 }}
                            exit={{ opacity: 0, scale: 0.96 }}
                          >
                            <div
                              className={`msg-row${head.read ? " is-read" : ""}`}
                              onClick={(e) => {
                                e.stopPropagation();
                                onMessageClick(head);
                              }}
                              title={head.aumid ? `打开 ${g.appLabel}` : undefined}
                            >
                              {renderMsgIcon(g.meta.tone, g.meta.monogram, 13)}
                              <div className="msg-info">
                                {renderMsgTitle(head)}
                                {head.body ? <div className="msg-body">{head.body}</div> : null}
                                {renderMsgActions(head)}
                              </div>
                              {isGrouped && (
                                <button
                                  type="button"
                                  className="msg-stack-toggle"
                                  title="展开同应用通知"
                                  onClick={(e) => {
                                    e.stopPropagation();
                                    toggleMsgGroup(g.appKey);
                                  }}
                                >
                                  {g.items.length} 条 ▾
                                </button>
                              )}
                              <span className="msg-time">{formatElapsed(now - head.ts)}</span>
                              <button
                                type="button"
                                className="msg-dismiss"
                                title={isGrouped ? "忽略该应用全部通知" : "忽略"}
                                onClick={(e) => {
                                  e.stopPropagation();
                                  if (isGrouped) onMessageDismissGroup(g.appKey);
                                  else onMessageDismiss(head.id);
                                }}
                              >
                                <CloseIcon size={12} />
                              </button>
                            </div>
                          </motion.div>
                        );
                      }

                      return (
                        <motion.div
                          key={g.appKey}
                          className="msg-group-expanded"
                          layout
                          initial={{ opacity: 0, y: -4 }}
                          animate={{ opacity: 1, y: 0 }}
                          exit={{ opacity: 0, scale: 0.97 }}
                        >
                          <div className="msg-group-head">
                            <span className="msg-group-name">
                              {g.appLabel} · {g.items.length} 组通知
                              {g.totalCount > g.items.length ? `（共 ${g.totalCount} 次）` : ""}
                            </span>
                            <div className="msg-group-actions">
                              <button
                                type="button"
                                className="msg-stack-toggle"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  toggleMsgGroup(g.appKey);
                                }}
                              >
                                收起 ▴
                              </button>
                              <button
                                type="button"
                                className="msg-stack-toggle"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  onMessageDismissGroup(g.appKey);
                                }}
                              >
                                清空
                              </button>
                            </div>
                          </div>
                          {g.items.map((m) => (
                            <div
                              key={m.id}
                              className={`msg-row msg-row-sub${m.read ? " is-read" : ""}`}
                              onClick={(e) => {
                                e.stopPropagation();
                                onMessageClick(m);
                              }}
                              title={m.aumid ? `打开 ${g.appLabel}` : undefined}
                            >
                              {renderMsgIcon(g.meta.tone, g.meta.monogram, 12)}
                              <div className="msg-info">
                                {renderMsgTitle(m)}
                                {m.body ? <div className="msg-body">{m.body}</div> : null}
                                {renderMsgActions(m)}
                              </div>
                              <span className="msg-time">{formatElapsed(now - m.ts)}</span>
                              <button
                                type="button"
                                className="msg-dismiss"
                                title="忽略"
                                onClick={(e) => {
                                  e.stopPropagation();
                                  onMessageDismiss(m.id);
                                }}
                              >
                                <CloseIcon size={12} />
                              </button>
                            </div>
                          ))}
                        </motion.div>
                      );
                    })}
                  </AnimatePresence>
                </div>
                )}
              </section>
            </>
          )}

          {/* 正在播放 */}
          {hasMedia && (
            <>
              <div className="hr" />
              <section className="hub-section">
                <div className="section-label">正在播放</div>
                <NowPlaying media={media!} position={position} onControl={onControl} />
              </section>
            </>
          )}
        </div>
      ) : tab === "disk" ? (
        <DiskCleanupPanel
          scan={diskScan}
          scanning={diskScanning}
          includeDev={diskIncludeDev}
          scanError={diskScanError}
          busy={diskBusy}
          preview={diskPreview}
          result={diskResult}
          actionError={diskActionError}
          selectedIds={diskSelectedIds}
          recycleDrives={diskRecycleDrives}
          allowRecent={diskAllowRecent}
          onSelectedIdsChange={onDiskSelectedIdsChange}
          onRecycleDrivesChange={onDiskRecycleDrivesChange}
          onAllowRecentChange={onDiskAllowRecentChange}
          onToggleIncludeDev={onDiskToggleIncludeDev}
          onScan={onDiskScan}
          onPreview={onDiskPreview}
          onExecute={onDiskExecute}
          onClearPreview={onDiskClearPreview}
          onClearResult={onDiskClearResult}
          onAnalyzeWithCodex={onDiskAnalyze}
        />
      ) : (
        <div
          className="hub-workflows"
          onClick={(e) => e.stopPropagation()}
        >
          <div className="wf-toolbar">
            <div className="wf-search">
              <SearchIcon size={12} />
              <input
                type="text"
                value={query}
                onChange={(e) => onQueryChange(e.target.value)}
                placeholder="按名称、分组或别名搜索…"
                aria-label="筛选工作流"
              />
              {query && (
                <button
                  type="button"
                  className="wf-clear"
                  onClick={() => onQueryChange("")}
                  aria-label="清空"
                >
                  <CloseIcon size={10} />
                </button>
              )}
            </div>
            <button
              type="button"
              className={`wf-mode-btn${realLaunch ? " live" : ""}`}
              title={realLaunch ? "当前为真实启动，点击切回安全干跑模式" : "当前为干跑预演（不会执行），点击切换为真实拉起 Codex 终端"}
              onClick={onToggleRealLaunch}
            >
              <span className={`wf-mode-dot${realLaunch ? " live" : ""}`} />
              {realLaunch ? "真实启动" : "干跑预演"}
            </button>
          </div>

          {workflowGroups.length > 1 && (
            <div className="wf-group-chips" role="tablist" aria-label="工作流分组">
              <button
                type="button"
                role="tab"
                aria-selected={activeGroup === "all"}
                className={`wf-chip${activeGroup === "all" ? " active" : ""}`}
                onClick={() => setWfGroup("all")}
              >
                全部 · {enabledWorkflows.length}
              </button>
              {workflowGroups.map((g) => (
                <button
                  key={g}
                  type="button"
                  role="tab"
                  aria-selected={activeGroup === g}
                  className={`wf-chip${activeGroup === g ? " active" : ""}`}
                  onClick={() => setWfGroup(g)}
                >
                  {g}
                </button>
              ))}
            </div>
          )}

          <div className="wf-groups">
            {filteredWorkflows.length > 0 ? (
              <div className="wf-grid">
                {filteredWorkflows.map((wf) => {
                  const needsDemand = wf.contextMode === "demand";
                  const modeKey = needsDemand ? "ctx" : wf.requiresApproval ? "approval" : "auto";
                  const modeLabel = needsDemand ? "链接" : wf.requiresApproval ? "授权" : "直接";
                  const modeHint = needsDemand
                    ? "需通过页面链接发起"
                    : wf.requiresApproval
                      ? "执行前需授权确认"
                      : "可直接执行";
                  return (
                    <button
                      key={wf.id}
                      type="button"
                      className={`wf-tile${needsDemand ? " is-contextual" : ""}`}
                      title={`${wf.title} · ${wf.skill}（${wf.group} / ${modeHint}）`}
                      onClick={() => {
                        onLaunchWorkflow(wf);
                        if (!needsDemand) onTabChange("overview");
                      }}
                    >
                      <div className="wf-tile-top">
                        <span className="wf-tile-title">{wf.title}</span>
                        <span className={`wf-tile-mode ${modeKey}`}>
                          <span className="wf-tile-dot" aria-hidden />
                          {modeLabel}
                        </span>
                      </div>
                      <div className="wf-tile-sub">
                        <span className="wf-tile-group">{wf.group}</span>
                        <span aria-hidden>·</span>
                        <span className="wf-tile-skill">{wf.skill}</span>
                      </div>
                    </button>
                  );
                })}
              </div>
            ) : (
              <div className="empty-hint">{enabledWorkflows.length
                ? "未匹配到工作流，请调整搜索词或分组。"
                : "暂无已开启的工作流，请在「设置 → 集成 → 工作流与技能」中开启。" }</div>
            )}
          </div>

          <div className="wf-footnote">
            热键避让：键盘搜索用 uTools（Alt+Space）· 鼠标场景用 Quicker（中键）
          </div>
        </div>
      )}

      <div className="pop-toast-layer" aria-live="polite" aria-atomic="true">
        <AnimatePresence initial={false}>
          {floatingPop && (
            <motion.div
              key={`toast-${floatingPop.id ?? `${floatingPop.kind}-${floatingPop.title}`}`}
              className={`pop-toast pop-${floatingPop.kind}${floatingPop.kind === "message" || floatingPop.returnTarget ? " is-clickable" : ""}`}
              role="status"
              title={
                floatingPop.text
                  ? `${floatingPop.title} · ${floatingPop.text}`
                  : floatingPop.title
              }
              initial={{ opacity: 0, y: -10, scale: 0.97 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={{ opacity: 0, y: -8, scale: 0.97 }}
              transition={{ duration: 0.18, ease: "easeOut" }}
              onMouseEnter={() => onPopHoverChange(true)}
              onMouseLeave={() => onPopHoverChange(false)}
              onClick={(e) => {
                if (floatingPop.kind === "message" || floatingPop.returnTarget) {
                  e.stopPropagation();
                  if (!floatingPop.returnTarget || e.detail <= 1) onPopClick();
                }
              }}
            >
              <span className="pop-toast-icon" aria-hidden>
                {floatingPop.kind === "message" ? (
                  <BellIcon size={12} />
                ) : (
                  <CheckIcon size={12} />
                )}
              </span>
              <span className="pop-toast-copy">
                <span className="pop-toast-title">{floatingPop.title}</span>
                {floatingPop.text ? (
                  <span className="pop-toast-text">· {floatingPop.text}</span>
                ) : null}
              </span>
              <PopSessionAction pop={floatingPop} onClick={onPopClick} />
              <button
                type="button"
                className="pop-close pop-toast-close"
                title="关闭提示"
                aria-label="关闭提示"
                onClick={(e) => {
                  e.stopPropagation();
                  onPopDismiss();
                }}
              >
                <CloseIcon size={10} />
              </button>
            </motion.div>
          )}
        </AnimatePresence>
      </div>
    </div>
  );
}
