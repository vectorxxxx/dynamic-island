import { useStore } from "zustand";
import { changesSince, updateAction, type UpdateSource } from "./lib/updates";
import { historyEntries } from "./lib/history";
import { live, preferences } from "./lib/stores";
import { emit } from "@tauri-apps/api/event";
import type { Choice, SuggestionState } from "./components/SelectionToolbar";
import { useDesktop } from "./lib/useDesktop";
import { enqueue, messageProgress, resolvePopDurationMs } from "./lib/popQueue";
import { createIslandHover, type HoverPhase } from "./lib/islandHover";
import { useEffect, useMemo, useRef, useState } from "react";
import type {
  AppUpdateMeta,
  ClipboardActionResult,
  ClipboardHint,
  ClipboardHintKind,
  ClipboardWatchConfig,
  DiskCleanResponse,
  DiskScanResponse,
  FocusSessionStatus,
  HubDecision,
  HubStatus,
  HubTask,
  HubWorkflow,
  MediaInfo,
  MemoryTrimResult,
  NotifyConfig,
  NotifyKnownApp,
  PaletteConfig,
  PaletteContext,
  Pop,
  PopStyle,
  QuickToolId,
  SelectionWatchConfig,
  Session,
  SysMessage,
  SystemStats,
  UpdateCheckResult,
  UpdateProgressEvent,
  UpdateState,
  View,
} from "./types";
import { invoke, invokeResult, isTauri, listen } from "./lib/tauri";
import { sessionForPop, sessionReturnFeedback, type SessionReturnResult, type SessionReturnTarget } from "./lib/sessionReturn";
import { getDefaultDisabledKinds, isClipboardKindEnabled } from "./lib/clipboardKinds";
import {
  DEFAULT_NOTIFY_CONFIG,
  NOTIFY_POLICY_VERSION,
  evaluateNotification,
  formatNotifyHeading,
  getMsgAppKey,
  isFocusSilencing,
  isNotificationAllowed,
  mergeKnownNotifyApps,
  recordKnownNotifyApp,
} from "./lib/notifications";
import { createDemoDiskScan } from "./lib/demoData";
import { Island } from "./components/Island";
import type { PaletteItem } from "./components/CommandPalette";

const EMPTY_HUB: HubStatus = { tasks: [], pending: [], badges: {} };
const DEFAULT_UPDATE_ENDPOINT =
  "https://github.com/vectorxxxx/dynamic-island/releases/latest/download/latest.json";
const UPDATE_INITIAL_DELAY_MS = 12_000;
const EMPTY_UPDATE_STATE: UpdateState = {
  phase: "idle",
  availableVersion: null,
  releaseNotes: null,
  downloaded: 0,
  total: null,
  lastCheckedAt: null,
  error: null,
};
const CLIPBOARD_CONFIG_STORAGE_KEY = "dynamic-island.clipboardConfig";
const SELECTION_CONFIG_STORAGE_KEY = "dynamic-island.selectionConfig";
const PALETTE_CONFIG_STORAGE_KEY = "dynamic-island.paletteConfig";
const NOTIFY_CONFIG_STORAGE_KEY = "dynamic-island.notifyConfig";
const NOTIFY_KNOWN_APPS_STORAGE_KEY = "dynamic-island.notifyKnownApps.v2";


function loadNotifyConfig(): NotifyConfig {
  try {
    const raw = window.localStorage.getItem(NOTIFY_CONFIG_STORAGE_KEY);
    if (!raw) return DEFAULT_NOTIFY_CONFIG;
    const parsed = JSON.parse(raw) as Partial<NotifyConfig>;
    const migrated = parsed.policyVersion !== NOTIFY_POLICY_VERSION;
    const mode =
      !migrated &&
      (parsed.mode === "ai" ||
        parsed.mode === "selected" ||
        parsed.mode === "all" ||
        parsed.mode === "chat")
        ? parsed.mode
        : "ai";
    const filterStrings = (arr: unknown) =>
      Array.isArray(arr)
        ? arr.filter((x): x is string => typeof x === "string" && x.trim().length > 0)
        : [];
    const rawSnooze =
      typeof parsed.snoozeUntil === "number" && Number.isFinite(parsed.snoozeUntil)
        ? parsed.snoozeUntil
        : null;
    const next: NotifyConfig = {
      mode,
      allowedApps: filterStrings(parsed.allowedApps),
      mutedApps: filterStrings(parsed.mutedApps),
      silentApps: filterStrings(parsed.silentApps),
      priorityApps: filterStrings(parsed.priorityApps),
      silentKeywords: filterStrings(parsed.silentKeywords).slice(0, 20),
      followWindowsFocus:
        typeof parsed.followWindowsFocus === "boolean" ? parsed.followWindowsFocus : true,
      snoozeUntil: rawSnooze && rawSnooze > Date.now() ? rawSnooze : null,
      showBadgeInPill:
        typeof parsed.showBadgeInPill === "boolean" ? parsed.showBadgeInPill : true,
      policyVersion: NOTIFY_POLICY_VERSION,
    };
    if (migrated) saveNotifyConfig(next);
    return next;
  } catch {
    return DEFAULT_NOTIFY_CONFIG;
  }
}

function saveNotifyConfig(cfg: NotifyConfig): void {
  try {
    window.localStorage.setItem(NOTIFY_CONFIG_STORAGE_KEY, JSON.stringify(cfg));
  } catch {
    /* ignore */
  }
}

function loadNotifyKnownApps(): NotifyKnownApp[] {
  try {
    const raw = window.localStorage.getItem(NOTIFY_KNOWN_APPS_STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter(
        (x): x is NotifyKnownApp =>
          !!x &&
          typeof x === "object" &&
          typeof (x as NotifyKnownApp).appKey === "string" &&
          typeof (x as NotifyKnownApp).label === "string"
      )
      .slice(0, 16);
  } catch {
    return [];
  }
}

function saveNotifyKnownApps(items: NotifyKnownApp[]): void {
  try {
    window.localStorage.setItem(NOTIFY_KNOWN_APPS_STORAGE_KEY, JSON.stringify(items));
  } catch {
    /* ignore */
  }
}

const DEFAULT_SELECTION_CONFIG: SelectionWatchConfig = {
  placement: "cursor",
  enabled: false,
  allowCopyFallback: false,
};

function loadSelectionConfig(): SelectionWatchConfig {
  try {
    const raw = window.localStorage.getItem(SELECTION_CONFIG_STORAGE_KEY);
    if (!raw) return DEFAULT_SELECTION_CONFIG;
    const parsed = JSON.parse(raw) as Partial<SelectionWatchConfig>;
    return {
      // Preserve the original surface for users who already opted into selection.
      placement: parsed.placement === "island" || (!parsed.placement && parsed.enabled === true)
        ? "island" : "cursor",
      enabled: typeof parsed.enabled === "boolean" ? parsed.enabled : false,
      allowCopyFallback: typeof parsed.allowCopyFallback === "boolean" ? parsed.allowCopyFallback : false,
    };
  } catch {
    return DEFAULT_SELECTION_CONFIG;
  }
}

function saveSelectionConfig(cfg: SelectionWatchConfig): void {
  try {
    window.localStorage.setItem(SELECTION_CONFIG_STORAGE_KEY, JSON.stringify(cfg));
  } catch {
    /* ignore */
  }
}

const DEFAULT_PALETTE_CONFIG: PaletteConfig = {
  enabled: true,
  shortcut: "Alt+I",
  bridgeShortcut: "",
  registered: true,
  error: null,
};

function loadPaletteConfig(): PaletteConfig {
  try {
    const raw = window.localStorage.getItem(PALETTE_CONFIG_STORAGE_KEY);
    if (!raw) return DEFAULT_PALETTE_CONFIG;
    const parsed = JSON.parse(raw) as Partial<PaletteConfig>;
    return {
      enabled: typeof parsed.enabled === "boolean" ? parsed.enabled : true,
      shortcut:
        typeof parsed.shortcut === "string" && parsed.shortcut.trim()
          ? parsed.shortcut.trim()
          : "Alt+I",
      bridgeShortcut:
        typeof parsed.bridgeShortcut === "string" ? parsed.bridgeShortcut.trim() : "",
      registered: true,
      error: null,
    };
  } catch {
    return DEFAULT_PALETTE_CONFIG;
  }
}

function savePaletteConfig(cfg: PaletteConfig): void {
  try {
    window.localStorage.setItem(
      PALETTE_CONFIG_STORAGE_KEY,
      JSON.stringify({
        enabled: cfg.enabled,
        shortcut: cfg.shortcut,
        bridgeShortcut: cfg.bridgeShortcut ?? "",
      })
    );
  } catch {
    /* ignore */
  }
}

const DEFAULT_CLIPBOARD_CONFIG: ClipboardWatchConfig = {
  enabled: true,
  disabledKinds: getDefaultDisabledKinds(),
  ttlMs: 5500,
  filterSensitive: true,
  utoolsQuickKeywords: [],
};

function normalizeQuickKeywords(input: unknown): string[] {
  if (!Array.isArray(input)) return [];
  return input
    .filter((x): x is string => typeof x === "string")
    .map((x) => x.trim())
    .filter((x) => x.length > 0 && x.length <= 24)
    .slice(0, 2);
}

function loadClipboardConfig(): ClipboardWatchConfig {
  try {
    const raw = window.localStorage.getItem(CLIPBOARD_CONFIG_STORAGE_KEY);
    if (!raw) return DEFAULT_CLIPBOARD_CONFIG;
    const parsed = JSON.parse(raw) as Partial<ClipboardWatchConfig>;
    const rawTtl = typeof parsed.ttlMs === "number" && Number.isFinite(parsed.ttlMs) ? parsed.ttlMs : 5500;
    return {
      enabled: typeof parsed.enabled === "boolean" ? parsed.enabled : true,
      disabledKinds: Array.isArray(parsed.disabledKinds)
        ? parsed.disabledKinds.filter((x): x is string => typeof x === "string")
        : getDefaultDisabledKinds(),
      ttlMs: rawTtl > 0 ? Math.min(30000, Math.max(1, Math.round(rawTtl))) : 5500,
      filterSensitive: typeof parsed.filterSensitive === "boolean" ? parsed.filterSensitive : true,
      utoolsQuickKeywords: normalizeQuickKeywords(parsed.utoolsQuickKeywords),
    };
  } catch {
    return DEFAULT_CLIPBOARD_CONFIG;
  }
}

function saveClipboardConfig(cfg: ClipboardWatchConfig): void {
  try {
    window.localStorage.setItem(
      CLIPBOARD_CONFIG_STORAGE_KEY,
      JSON.stringify({
        enabled: cfg.enabled,
        disabledKinds: cfg.disabledKinds,
        ttlMs: cfg.ttlMs,
        filterSensitive: cfg.filterSensitive,
        utoolsQuickKeywords: cfg.utoolsQuickKeywords,
      })
    );
  } catch {
    /* ignore */
  }
}

const DEMO_PALETTE_CONTEXT: PaletteContext = {
  kind: "oa_url",
  label: "页面链接",
  preview: "https://example.org/items/1",
  url: "https://example.org/items/1",
};

function buildDemoClipboardHint(kind: ClipboardHintKind, ttlMs = 5500): ClipboardHint {
  const ts = Date.now();
  const isText = kind === "text";
  const preview = isText ? "这是一段用于预览的文本。" : DEMO_PALETTE_CONTEXT.preview;
  return {
    id: `demo-cb-${ts}`,
    kind: isText ? "text" : "oa_url",
    label: isText ? "文本" : "页面链接",
    preview,
    detail: isText ? `${preview.length} 个字符` : "识别到链接",
    ts,
    ttlMs,
    actions: [
      isText
        ? { id: "open_utools", label: "在 uTools 中打开", kind: "utools", primary: true }
        : { id: "open_url", label: "打开链接", kind: "link", primary: true },
      { id: "open_palette", label: "命令框", kind: "palette" },
    ],
  };
}

function buildNotifyPop(m: SysMessage): Pop {
  const { appLabel, detailTitle } = formatNotifyHeading(m);
  const rawBody = (m.body || "").trim();

  return {
    kind: "message",
    title: detailTitle || appLabel,
    text: rawBody,
    message: m,
    progress: messageProgress(rawBody) ?? messageProgress(m.title),
    app: detailTitle ? appLabel : undefined,
    aumid: m.aumid,
    ts: m.ts || Date.now(),
    count: 1,
  };
}

function sameMsgContent(a: SysMessage, b: SysMessage): boolean {
  return (
    (a.aumid || "").trim() === (b.aumid || "").trim() &&
    (a.app || "").trim() === (b.app || "").trim() &&
    (a.title || "").trim() === (b.title || "").trim() &&
    (a.body || "").trim() === (b.body || "").trim()
  );
}

function mergeIncomingMessage(prev: SysMessage[], incoming: SysMessage): SysMessage[] {
  // Exact same ID (poll resend): replace without bumping count.
  if (prev.some((x) => x.id === incoming.id)) {
    return prev.map((x) => (x.id === incoming.id ? { ...x, ...incoming } : x));
  }
  const dupIdx = prev.findIndex((x) => sameMsgContent(x, incoming));
  if (dupIdx >= 0) {
    const existing = prev[dupIdx];
    const nextCount = (existing.count ?? 1) + 1;
    const prevRecent = existing.recentTs ?? [existing.ts];
    const merged: SysMessage = {
      ...existing,
      ...incoming,
      ts: incoming.ts,
      count: nextCount,
      recentTs: [incoming.ts, ...prevRecent].slice(0, 5),
    };
    return [merged, ...prev.slice(0, dupIdx), ...prev.slice(dupIdx + 1)].slice(0, 40);
  }
  return [{ ...incoming, count: 1, recentTs: [incoming.ts] }, ...prev].slice(0, 40);
}

export default function App() {
  const [view, setView] = useState<View>("island");
  const [pinned, setPinned] = useState(false);
  const [hoverPhase, setHoverPhase] = useState<HoverPhase>("idle");
  const hover = useMemo(() => createIslandHover(setHoverPhase), []);
  useEffect(() => hover.dispose, [hover]);

  const [sessions, setSessions] = useState<Session[]>([]);
  const [hub, setHub] = useState<HubStatus>(EMPTY_HUB);
  const [workflows, setWorkflows] = useState<HubWorkflow[]>([]);
  const { setMedia, setSystemStats, setArt } = live.getState();
  const [messages, setMessages] = useState<SysMessage[]>([]);
  const [queue, setQueue] = useState<Pop[]>([]);
  const currentPop = queue[0] ?? null;
  const popSession = sessionForPop(currentPop, sessions);
  const popTarget = currentPop?.offerCodex && popSession?.can_open_codex ? "codex" : popSession?.return_target;
  const pop: Pop | null = currentPop && (popTarget === "codex" || popTarget === "terminal")
    ? { ...currentPop, returnTarget: popTarget,
        title: popSession?.project ? `${currentPop.title} · ${popSession.project}` : currentPop.title }
    : currentPop;
  const [popPaused, setPopPaused] = useState(false);
  const [clipboardHint, setClipboardHint] = useState<ClipboardHint | null>(null);
  const [clipboardPaused, setClipboardPaused] = useState(false);
  const [clipboardBusyActionId, setClipboardBusyActionId] = useState<string | null>(null);
  const [cbHoldCompact, setCbHoldCompact] = useState(false);
  const [clipboardConfig, setClipboardConfig] = useState<ClipboardWatchConfig>(() => loadClipboardConfig());
  const [selectionConfig, setSelectionConfig] = useState<SelectionWatchConfig>(() => loadSelectionConfig());
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [paletteContext, setPaletteContext] = useState<PaletteContext | null>(null);
  const [paletteConfig, setPaletteConfig] = useState<PaletteConfig>(() => loadPaletteConfig());
  const [trayTarget, setTrayTarget] = useState<{ action: string } | null>(null);
  const [wfJumpRequest, setWfJumpRequest] = useState<{ query: string; seq: number } | null>(null);
  const [notifyAccess, setNotifyAccess] = useState<boolean | null>(null);
  const [notifyConfig, setNotifyConfig] = useState<NotifyConfig>(() => loadNotifyConfig());
  const [notifyKnownApps, setNotifyKnownApps] = useState<NotifyKnownApp[]>(() => loadNotifyKnownApps());
  const [focusStatus, setFocusStatus] = useState<FocusSessionStatus>({ supported: false, active: false });
  const focusStatusRef = useRef<FocusSessionStatus>(focusStatus);
  const [updateMeta, setUpdateMeta] = useState<AppUpdateMeta>({
    version: historyEntries[0].version,
    endpoint: DEFAULT_UPDATE_ENDPOINT,
    configured: true,
  });
  const [updateState, setUpdateState] = useState<UpdateState>(EMPTY_UPDATE_STATE);

  const diskVisibleRef = useRef(false);
  const [diskScan, setDiskScan] = useState<DiskScanResponse | null>(null);
  const [diskScanning, setDiskScanning] = useState(false);
  const [diskIncludeDev, setDiskIncludeDev] = useState(false);
  const [diskScanError, setDiskScanError] = useState<string | null>(null);
  const [diskBusy, setDiskBusy] = useState(false);
  const [diskPreview, setDiskPreview] = useState<DiskCleanResponse | null>(null);
  const [diskResult, setDiskResult] = useState<DiskCleanResponse | null>(null);
  const [diskActionError, setDiskActionError] = useState<string | null>(null);
  const [diskSelectedIds, setDiskSelectedIds] = useState<string[]>([]);
  const [diskRecycleDrives, setDiskRecycleDrives] = useState<string[]>([]);
  const [diskAllowRecent, setDiskAllowRecent] = useState(false);

  const [trimBusy, setTrimBusy] = useState(false);
  const [quickCleanBusy, setQuickCleanBusy] = useState(false);
  const [highlightedTaskId, setHighlightedTaskId] = useState<string | null>(null);

  const popTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const popStartedAtRef = useRef(0);
  const popRemainingMsRef = useRef(0);
  const popHoveredRef = useRef(false);
  const popPausedRef = useRef(false);
  const popSeqRef = useRef(0);

  const highlightTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const cbTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const cbStartedAtRef = useRef(0);
  const cbRemainingMsRef = useRef(0);
  const cbPausedRef = useRef(false);
  const wfJumpSeqRef = useRef(0);
  const workflowsRef = useRef<HubWorkflow[]>(workflows);
  const clipboardConfigRef = useRef(clipboardConfig);
  const notifyConfigRef = useRef(notifyConfig);
  const selectionConfigRef = useRef(selectionConfig);
  const paletteOpenRef = useRef(paletteOpen);
  const expandedNowRef = useRef(false);
  const hiddenRef = useRef(false);
  const checkUpdates = useStore(preferences, p => p.checkUpdates);
  const updateMinutes = useStore(preferences, p => p.updateMinutes);
  const installMode = useStore(preferences, p => p.installMode);
  const [snoozeUntil, setSnoozeUntil] = useState(0);
  // The tray listener is registered once, before any reminder is deferred.
  const snoozeUntilRef = useRef(snoozeUntil);
  snoozeUntilRef.current = snoozeUntil;
  const updateBusyRef = useRef(false);
  const pendingBgUpdateCheckRef = useRef(false);
  const prevInstallModeRef = useRef(installMode);
  workflowsRef.current = workflows;
  clipboardConfigRef.current = clipboardConfig;
  notifyConfigRef.current = notifyConfig;
  selectionConfigRef.current = selectionConfig;
  paletteOpenRef.current = paletteOpen;


  const onUpdateSelectionConfig = (patch: Partial<SelectionWatchConfig>) => {
    if (clipboardHint?.source === "selection" && (patch.placement || patch.enabled === false)) {
      onClipboardDismiss();
    }
    setSelectionConfig((prev) => {
      const next: SelectionWatchConfig = { ...prev, ...patch };
      saveSelectionConfig(next);
      if (isTauri) {
        void invokeResult<SelectionWatchConfig>("set_selection_config", {
          config: next,
        });
      }
      return next;
    });
  };

  const closePalette = async (restoreFocus = true) => {
    if (!paletteOpenRef.current) return;
    paletteOpenRef.current = false;
    setPaletteOpen(false);
    hover.reset();
    if (isTauri) {
      await invoke("close_palette", { restoreFocus });
    }
  };

  const openPalettePreview = () => {
    setView("island");
    setPinned(false);
    hover.reset();
    setPaletteContext(DEMO_PALETTE_CONTEXT);
    paletteOpenRef.current = true;
    setPaletteOpen(true);
  };

  const onUpdatePaletteConfig = async (patch: Partial<PaletteConfig>) => {
    const nextLocal: PaletteConfig = { ...paletteConfig, ...patch, error: null };
    setPaletteConfig(nextLocal);
    if (!isTauri) {
      savePaletteConfig(nextLocal);
      return;
    }
    const res = await invokeResult<PaletteConfig>("set_palette_config", {
      enabled: patch.enabled ?? nextLocal.enabled,
      shortcut: (patch.shortcut ?? nextLocal.shortcut).trim(),
      bridgeShortcut: (patch.bridgeShortcut ?? nextLocal.bridgeShortcut ?? "").trim(),
    });
    if (res.ok) {
      const merged: PaletteConfig = {
        enabled: res.data.enabled,
        shortcut: res.data.shortcut,
        bridgeShortcut: res.data.bridgeShortcut ?? "",
        registered: res.data.registered,
        error: res.data.error ?? null,
      };
      setPaletteConfig(merged);
      savePaletteConfig(merged);
      if (merged.error) {
        firePop({ kind: "attention", title: "热键注册提示", text: merged.error });
      }
    } else {
      setPaletteConfig((cur) => ({ ...cur, error: res.error || "热键设置失败", registered: false }));
      firePop({ kind: "attention", title: "无法应用热键", text: res.error || "请换一个组合" });
    }
  };

  const clearCbTimer = () => {
    if (cbTimer.current) {
      clearTimeout(cbTimer.current);
      cbTimer.current = null;
    }
  };

  const scheduleCbDismiss = (ms: number) => {
    clearCbTimer();
    cbStartedAtRef.current = Date.now();
    cbRemainingMsRef.current = ms;
    cbTimer.current = setTimeout(() => {
      cbTimer.current = null;
      cbPausedRef.current = false;
      setClipboardPaused(false);
      setClipboardHint(null);
      setCbHoldCompact(false);
    }, ms);
  };

  const showClipboardHint = (hint: ClipboardHint, forceCompact = false) => {
    cbPausedRef.current = false;
    setClipboardPaused(false);
    setClipboardBusyActionId(null);
    setCbHoldCompact(!hint.anchor && (forceCompact || !expandedNowRef.current));
    setClipboardHint(hint);
    scheduleCbDismiss(hint.ttlMs && hint.ttlMs > 0 ? hint.ttlMs : 5500);
  };

  const onClipboardDismiss = () => {
    const id = clipboardHint?.id;
    clearCbTimer();
    cbPausedRef.current = false;
    setClipboardPaused(false);
    setClipboardBusyActionId(null);
    setClipboardHint(null);
    setCbHoldCompact(false);
    hover.reset();
    if (id && isTauri) {
      void invoke("dismiss_clipboard_hint", { hintId: id });
    }
  };

  const onClipboardHoverChange = (hovering: boolean) => {
    if (hovering) {
      if (!cbPausedRef.current && cbTimer.current) {
        const elapsed = Date.now() - cbStartedAtRef.current;
        cbRemainingMsRef.current = Math.max(100, cbRemainingMsRef.current - elapsed);
        clearCbTimer();
        cbPausedRef.current = true;
        setClipboardPaused(true);
      }
      return;
    }
    if (cbPausedRef.current && clipboardHint) {
      cbPausedRef.current = false;
      setClipboardPaused(false);
      scheduleCbDismiss(Math.max(100, cbRemainingMsRef.current || 100));
    }
  };

  const onUpdateClipboardConfig = (patch: Partial<ClipboardWatchConfig>) => {
    setClipboardConfig((prev) => {
      const next: ClipboardWatchConfig = { ...prev, ...patch };
      saveClipboardConfig(next);
      if (isTauri) {
        void invokeResult<ClipboardWatchConfig>("set_clipboard_watch_config", {
          config: {
            enabled: next.enabled,
            disabledKinds: next.disabledKinds,
            ttlMs: next.ttlMs,
            filterSensitive: next.filterSensitive,
          },
        });
      }
      if (!next.enabled) {
        clearCbTimer();
        setClipboardHint(null);
        setClipboardPaused(false);
        setCbHoldCompact(false);
      } else {
        setClipboardHint((cur) => {
          if (cur && !isClipboardKindEnabled(cur.kind, next.disabledKinds)) {
            clearCbTimer();
            setClipboardPaused(false);
            setCbHoldCompact(false);
            return null;
          }
          return cur;
        });
      }
      return next;
    });
  };

  const onPreviewClipboardHint = async (kind: ClipboardHintKind) => {
    // 回到收起态以便直接看到灵动岛顶部浮出药丸的真实效果
    setView("island");
    setPinned(false);
    hover.reset();
    if (!isTauri) {
      showClipboardHint(buildDemoClipboardHint(kind, clipboardConfigRef.current.ttlMs), true);
      return;
    }
    const res = await invokeResult<ClipboardHint>("preview_clipboard_hint", { kind });
    if (res.ok) {
      showClipboardHint(res.data, true);
    } else {
      firePop({
        kind: "error",
        title: "预览剪贴板感应失败",
        text: res.error || "后端暂未就绪",
      });
    }
  };

  const triggerWorkflowFromClipboard = async (
    workflowId: string,
    context: Record<string, unknown> | null | undefined,
    fallbackMsg: string
  ) => {
    const wf = workflowsRef.current.find((w) => w.id === workflowId);
    const title = wf?.title || workflowId;
    const isReal = preferences.getState().realLaunch;

    if (!isTauri) {
      firePop({
        kind: isReal ? "done" : "attention",
        title: `${isReal ? "已启动" : "仅预演"} · ${title}`,
        text: fallbackMsg || "预览模式（桌面版将带上下文调用工作流）",
      });
      return;
    }

    const res = await invokeResult<HubTask>("launch_hub_workflow", {
      workflowId,
      source: "island",
      date: null,
      prompt: null,
      context: context ?? null,
      dryRun: !isReal,
    });
    if (!res.ok) {
      firePop({
        kind: "error",
        title: `启动失败 · ${title}`,
        text: res.error || "请检查工作流上下文",
      });
      return;
    }
    const task = res.data;
    if (task.state === "error") {
      firePop({
        kind: "error",
        title: `启动失败 · ${title}`,
        text: task.error || task.detail || "执行器返回错误",
      });
      return;
    }
    if (task.dryRun) {
      firePop({
        kind: "attention",
        title: `仅预演 · ${title}`,
        text: "干跑模式未实际执行，可切至「真实启动」",
      });
      return;
    }
    pulseHubTask(task.runId);
    firePop({
      kind: "done",
      title: `已拉起 · ${title}`,
      text: "已携剪贴板上下文启动",
    });
  };

  const onClipboardQuickUtools = async (keyword: string) => {
    const hint = clipboardHint;
    if (!hint || clipboardBusyActionId) return;
    setClipboardBusyActionId(`quick:${keyword}`);
    clearCbTimer();
    cbPausedRef.current = false;
    setClipboardPaused(false);
    setClipboardHint(null);
    setCbHoldCompact(false);
    hover.reset();
    if (isTauri) {
      void invoke("dismiss_clipboard_hint", { hintId: hint.id });
    }
    setClipboardBusyActionId(null);

    if (!isTauri) {
      firePop({
        kind: "done",
        title: `已直达 uTools（预览）`,
        text: `唤起并输入关键词：${keyword}`,
      });
      return;
    }
    const res = await invokeResult<void>("open_utools", { query: keyword, submit: true });
    if (!res.ok) {
      firePop({
        kind: "attention",
        title: "无法唤起 uTools",
        text: res.error || "请检查热键或安装状态",
      });
    }
  };

  const onClipboardAction = async (actionId: string) => {
    const hint = clipboardHint;
    if (!hint || clipboardBusyActionId) return;
    setClipboardBusyActionId(actionId);
    clearCbTimer();

    if (!isTauri) {
      await new Promise((r) => setTimeout(r, 80));
      setClipboardBusyActionId(null);
      setClipboardHint(null);
      setCbHoldCompact(false);
      hover.reset();
      if (actionId === "open_utools" || actionId.startsWith("utools_cmd:")) {
        const target = hint.actions.find((a) => a.id === actionId);
        firePop({
          kind: "done",
          title: target?.utoolsKeyword ? `已直达 uTools（预览）` : "已唤起 uTools 匹配（预览）",
          text: target?.utoolsKeyword
            ? `唤起并筛选指令「${target.utoolsKeyword}」`
            : "保持剪贴板原样并弹出 uTools 匹配列表",
        });
      } else if (actionId === "open_palette") {
        setPaletteContext({
          kind: hint.kind === "oa_url" ? "oa_url" : "text",
          label: hint.label,
          preview: hint.preview,
          url: hint.kind === "oa_url" ? hint.preview : null,
          charCount: hint.preview.length,
        });
        paletteOpenRef.current = true;
        setPaletteOpen(true);
      } else {
        firePop({ kind: "done", title: `已执行 · ${hint.label}`, text: hint.preview });
      }
      return;
    }

    const res = await invokeResult<ClipboardActionResult>("execute_clipboard_action", {
      hintId: hint.id,
      actionId,
    });
    setClipboardBusyActionId(null);
    setClipboardHint(null);
    setCbHoldCompact(false);
    hover.reset();
    cbPausedRef.current = false;
    setClipboardPaused(false);

    if (!res.ok) {
      firePop({
        kind: "error",
        title: "剪贴板动作失败",
        text: res.error || "请重试或检查配置",
      });
      return;
    }
    const data = res.data;
    if (!data.ok) {
      firePop({
        kind: "error",
        title: `动作失败 · ${hint.label}`,
        text: data.message || "执行失败",
      });
      return;
    }
    if (data.kind === "utools") {
      const hasKeyword = !!(data.utoolsKeyword && data.utoolsKeyword.trim());
      const shouldSubmit = hasKeyword && data.autoSubmit !== false;
      const utoolsRes = await invokeResult<void>("open_utools", {
        query: data.utoolsKeyword || null,
        submit: shouldSubmit,
        pluginName: data.pluginName || null,
        label: data.featureLabel || null,
        payload: data.utoolsPayload ?? null,
      });
      if (!utoolsRes.ok) {
        firePop({
          kind: "attention",
          title: "无法唤起 uTools",
          text: utoolsRes.error || "请检查热键或安装状态",
        });
      }
      return;
    }
    if (data.kind === "palette") {
      setView("island");
      setPinned(false);
      setPaletteContext(
        data.paletteContext ?? {
          kind: hint.kind === "oa_url" ? "oa_url" : "text",
          label: hint.label,
          preview: hint.preview,
          url: hint.kind === "oa_url" ? hint.preview : null,
          charCount: hint.preview.length,
        }
      );
      paletteOpenRef.current = true;
      setPaletteOpen(true);
      return;
    }
    if (data.kind === "workflow" && data.workflowId) {
      void triggerWorkflowFromClipboard(data.workflowId, data.workflowContext, data.message);
      return;
    }
    if (data.kind === "search" && data.workflowQuery) {
      wfJumpSeqRef.current += 1;
      setWfJumpRequest({ query: data.workflowQuery, seq: wfJumpSeqRef.current });
      setView("island");
      setPinned(true);
      return;
    }
    if (data.kind !== "noop" && data.message) {
      firePop({
        kind: data.kind === "attention" ? "attention" : "done",
        title: data.message,
        text: data.copiedText || "",
      });
    }
  };

  const clearPopTimer = () => {
    if (popTimer.current) {
      clearTimeout(popTimer.current);
      popTimer.current = null;
    }
  };

  const getPopDurationMs = (p: Pop): number => {
    const { popDurationMode, popDurationMs } = preferences.getState();
    return resolvePopDurationMs(p, popDurationMode, popDurationMs);
  };

  const schedulePopDismiss = (ms: number, id: number | undefined) => {
    clearPopTimer();
    popStartedAtRef.current = Date.now();
    popRemainingMsRef.current = ms;
    popTimer.current = setTimeout(() => {
      popTimer.current = null;
      popPausedRef.current = false;
      setPopPaused(false);
      setQueue(items => items[0]?.id === id ? items.slice(1) : items);
    }, ms);
  };

  const pulseHubTask = (runId: string | undefined | null) => {
    if (!runId) return;
    setHighlightedTaskId(runId);
    if (highlightTimer.current) clearTimeout(highlightTimer.current);
    highlightTimer.current = setTimeout(() => {
      highlightTimer.current = null;
      setHighlightedTaskId((cur) => (cur === runId ? null : cur));
    }, 1800);
  };

  useEffect(() => {
    return () => {
      clearPopTimer();
      clearCbTimer();
      if (highlightTimer.current) clearTimeout(highlightTimer.current);
    };
  }, []);

  const onPaletteExecute = async (item: PaletteItem, query: string) => {
    const isExternal = item.kind === "oa_open" || item.kind === "utools";
    await closePalette(!isExternal);

    if (item.kind === "oa_config" && item.url && item.workflow?.enabled) {
      void triggerWorkflowFromClipboard(
        item.workflow.id,
        { workflow: item.workflow.id, mode: "create", demand: { url: item.url } },
        `已携当前链接发起「${item.workflow.title}」`
      );
      return;
    }
    if (item.kind === "oa_open" && item.url) {
      if (!isTauri) {
        firePop({ kind: "done", title: "已在浏览器打开链接（预览）", text: item.url });
        return;
      }
      const res = await invokeResult<void>("open_url_safe", { url: item.url });
      if (!res.ok) {
        firePop({ kind: "error", title: "无法打开链接", text: res.error || item.url });
      }
      return;
    }
    if (item.kind === "utools") {
      if (!isTauri) {
        firePop({
          kind: "done",
          title: "已切换到 uTools（预览）",
          text: query ? `查询词：${query}` : "将打开 uTools 搜索框",
        });
        return;
      }
      const res = await invokeResult<void>("open_utools", { query: query || null });
      if (!res.ok) {
        firePop({ kind: "attention", title: "无法唤起 uTools", text: res.error || "请检查是否已安装 uTools" });
      }
      return;
    }
    if (item.kind === "workflow" && item.workflow) {
      await onLaunchWorkflow(item.workflow);
    }
  };

  // Pressing Esc closes palette or unpins the island; in browser preview Alt+I opens palette.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented) return;
      if (e.key === "Escape") {
        if (paletteOpenRef.current) {
          closePalette(true);
          return;
        }
        setPinned(false);
        setView("island");
      } else if (!isTauri && e.altKey && (e.key === "i" || e.key === "I")) {
        e.preventDefault();
        if (paletteOpenRef.current) {
          closePalette(false);
        } else {
          openPalettePreview();
        }
      }
    };
    const onBlur = () => {
      if (isTauri && paletteOpenRef.current) {
        closePalette(false);
      }
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("blur", onBlur);
    };
  }, []);

  // Plain browser preview gets a tasteful dark desktop backdrop so dark glass reads accurately.
  useEffect(() => {
    if (!isTauri) {
      document.body.classList.add("preview-mode");
      return () => document.body.classList.remove("preview-mode");
    }
  }, []);

  const firePop = (p: Pop) => {
    if (hiddenRef.current) return;
    const arrival = Date.now();
    const entry = { ...p, id: ++popSeqRef.current, ts: p.ts ?? arrival, arrival,
      durationMs: getPopDurationMs(p) };
    setQueue(items => enqueue(items, entry));
  };

  const onPopDismiss = () => {
    setQueue(items => items[0]?.id === pop?.id ? items.slice(1) : items);
  };

  const onPopHoverChange = (hovering: boolean) => {
    hover.banner(hovering && preferences.getState().popStyle === "expand");
    popHoveredRef.current = hovering;
    if (hovering || document.hidden) {
      if (!popPausedRef.current && popTimer.current) {
        const elapsed = Date.now() - popStartedAtRef.current;
        popRemainingMsRef.current = Math.max(100, popRemainingMsRef.current - elapsed);
        clearPopTimer();
        popPausedRef.current = true;
        setPopPaused(true);
      }
      return;
    }
    if (popPausedRef.current) {
      popPausedRef.current = false;
      setPopPaused(false);
      schedulePopDismiss(Math.max(100, popRemainingMsRef.current || 100), pop?.id);
    }
  };

  useEffect(() => {
    clearPopTimer();
    if (!pop) {
      hover.banner(false);
      popHoveredRef.current = false;
      popPausedRef.current = false;
      setPopPaused(false);
      return;
    }
    const ms = pop.durationMs ?? 5000;
    popRemainingMsRef.current = ms;
    popPausedRef.current = popHoveredRef.current || document.hidden;
    setPopPaused(popPausedRef.current);
    if (!popPausedRef.current) schedulePopDismiss(ms, pop.id);
    const syncVisibility = () => onPopHoverChange(popHoveredRef.current);
    document.addEventListener("visibilitychange", syncVisibility);
    return () => {
      clearPopTimer();
      document.removeEventListener("visibilitychange", syncVisibility);
    };
  }, [pop?.id]);

  const onReturnSession = async (session: Session, target: SessionReturnTarget) =>
    (await invoke<SessionReturnResult>("return_to_session", {
      agent: session.agent, sessionId: session.id, startedAt: session.started_at, target,
    })) ?? "failed";

  const onReturnTask = async (runId: string) =>
    (await invoke<SessionReturnResult>("return_to_task", { runId })) ?? "failed";

  const onPopClick = () => {
    if (pop?.kind === "attention" && pop.title.startsWith("待确认")) {
      onPopDismiss();
      setView("island");
      setPinned(true);
      return;
    }
    if (popSession && pop?.returnTarget) {
      const target = pop.returnTarget;
      void onReturnSession(popSession, target).then((result) => {
        const feedback = sessionReturnFeedback(target, result, !!popSession.can_open_folder, popSession.can_open_codex);
        if (feedback.offerCodex) {
          firePop({ kind: "attention", title: "Codex", text: feedback.message, offerCodex: true,
            agent: popSession.agent, sessionId: popSession.id, sessionStartedAt: popSession.started_at });
        } else if (!feedback.success) {
          firePop({ kind: "attention", title: "会话回跳", text: feedback.offerFolder
            ? "原目标不可用，请在总览查看项目目录" : feedback.message });
        }
      });
    } else if (pop?.kind === "message" && pop.aumid && isTauri) {
      void invoke("activate_app", { aumid: pop.aumid });
    }
    onPopDismiss();
  };

  const onMessageClick = (m: SysMessage) => {
    if (isTauri && m.aumid) void invoke("activate_app", { aumid: m.aumid });
    setQueue(items => items.filter(p => p.message?.id !== m.id));
  };
  const retainMessages = (keep: (m: SysMessage) => boolean) => {
    setMessages(items => items.filter(keep));
    setQueue(items => items.filter(p => !p.message || keep(p.message)));
  };
  const onMessageDismiss = (id: number) => retainMessages(m => m.id !== id);
  const onMessageDismissGroup = (appKey: string) => retainMessages(m => getMsgAppKey(m) !== appKey);
  const onMessageClearAll = () => retainMessages(() => false);
  const onMessageMarkRead = (id: number) => {
    setMessages((items) => items.map((m) => (m.id === id ? { ...m, read: true } : m)));
    setQueue((items) => items.filter((p) => p.message?.id !== id));
  };
  const onCopyOtp = (code: string) => {
    if (!code) return;
    if (isTauri) {
      void invoke("copy_text_quietly", { text: code });
    } else if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
      void navigator.clipboard.writeText(code).catch(() => {});
    }
  };
  const onJoinMeeting = (url: string) => {
    if (!url) return;
    if (isTauri) {
      void invoke("open_url_safe", { url });
    } else if (typeof window !== "undefined") {
      window.open(url, "_blank", "noopener,noreferrer");
    }
  };
  const pruneSilencedMessagePops = (cfg: NotifyConfig, focus: FocusSessionStatus) => {
    if (!isFocusSilencing(cfg, focus)) return;
    setQueue((items) =>
      items.filter((p) => {
        if (p.kind !== "message" || !p.message) return true;
        return evaluateNotification(p.message, cfg, { focusActive: focus.active }) === "popup";
      })
    );
  };
  const onClearSnooze = () => onUpdateNotifyConfig({ snoozeUntil: null });
  const onUpdateNotifyConfig = (patch: Partial<NotifyConfig>) => {
    const next = { ...notifyConfigRef.current, ...patch, policyVersion: NOTIFY_POLICY_VERSION };
    notifyConfigRef.current = next;
    setNotifyConfig(next);
    saveNotifyConfig(next);
    retainMessages(m => isNotificationAllowed(m, next));
    pruneSilencedMessagePops(next, focusStatusRef.current);
  };
  const onRefreshNotifyApps = async () => {
    if (!isTauri) return;
    try {
      const list = await invoke<NotifyKnownApp[]>("list_notify_apps");
      if (Array.isArray(list) && list.length > 0) {
        setNotifyKnownApps((prev) => {
          const next = mergeKnownNotifyApps(prev, list);
          saveNotifyKnownApps(next);
          return next;
        });
      }
    } catch {
      /* ignore discovery errors */
    }
  };
  useEffect(() => {
    if (!isTauri) return;
    void onRefreshNotifyApps();
  }, []);

  const onConfirmHubTask = async (runId: string, decision: HubDecision) => {
    if (!isTauri) {
      const target = hub.tasks.find((t) => t.runId === runId);
      setHub((prev) => {
        const tasks: HubTask[] =
          decision === "approve"
            ? prev.tasks.map((t) =>
                t.runId === runId
                  ? {
                      ...t,
                      state: "running",
                      decision,
                      detail: "已获批准（预览模式），模拟继续执行中…",
                      timestamp: new Date().toISOString(),
                    }
                  : t
              )
            : prev.tasks.filter((t) => t.runId !== runId);
        return {
          ...prev,
          tasks,
          pending: tasks.filter((t) => t.state === "need_confirm"),
        };
      });
      firePop({
        kind: decision === "approve" ? "done" : "attention",
        title: decision === "approve" ? "已批准继续" : "已驳回任务",
        text: target?.title || runId,
      });
      return;
    }

    const result = await invoke<HubTask>("confirm_hub_task", { runId, decision });
    if (result) {
      firePop({
        kind: decision === "approve" ? "done" : "attention",
        title: decision === "approve" ? "已批准继续" : "已驳回任务",
        text: result.title || runId,
      });
    } else {
      firePop({ kind: "error", title: "确认操作失败", text: "请检查任务状态是否已变化" });
    }
  };

  const onChangePopStyle = (style: PopStyle) => {
    if (style === preferences.getState().popStyle) return;
    preferences.getState().choose("popStyle", style);
    setQueue([]);
  };

  const formatUpdateError = (raw?: string | null): string => {
    const text = (raw || "").trim();
    if (!text) return "检查更新失败，请稍后重试";
    const lower = text.toLowerCase();
    if (lower.includes("404") || lower.includes("not found") || lower.includes("could not fetch")) {
      return "暂无已发布的签名更新包或更新源不可达";
    }
    return text.length > 90 ? `${text.slice(0, 90)}…` : text;
  };

  const installUpdate = async (expectedVersion = updateState.availableVersion, downloadOnly = false) => {
    if (updateBusyRef.current) return;
    updateBusyRef.current = true;
    setUpdateState((prev) => ({
      ...prev,
      phase: "downloading",
      downloaded: 0,
      total: null,
      error: null,
    }));

    if (!isTauri) {
      await new Promise((r) => setTimeout(r, 250));
      setUpdateState((prev) => ({ ...prev, downloaded: 520_000, total: 1_000_000 }));
      await new Promise((r) => setTimeout(r, 250));
      setUpdateState((prev) => ({
        ...prev,
        phase: "latest",
        availableVersion: null,
        downloaded: 1_000_000,
        total: 1_000_000,
        lastCheckedAt: Date.now(),
      }));
      firePop({ kind: "done", title: "更新完成（预览）", text: "桌面版将验签安装并自动重启" });
      updateBusyRef.current = false;
      return;
    }

    const res = await invokeResult<void>("install_update", { expectedVersion, downloadOnly });
    if (res.ok && downloadOnly) {
      setUpdateState(prev => ({ ...prev, staged: true, phase: "available" }));
      firePop({ kind: "done", title: "更新已下载并验签", text: "请到设置 → 系统确认安装并重启" });
    }
    if (!res.ok) {
      const msg = formatUpdateError(res.error);
      setUpdateState((prev) => ({
        ...prev,
        phase: "error",
        error: msg,
      }));
      firePop({
        kind: "error",
        title: "更新安装失败",
        text: msg,
      });
    }
    releaseUpdateBusy();
  };

  const releaseUpdateBusy = () => {
    updateBusyRef.current = false;
    if (pendingBgUpdateCheckRef.current) {
      pendingBgUpdateCheckRef.current = false;
      queueMicrotask(() => {
        void checkForUpdate("background");
      });
    }
  };

  const checkForUpdate = async (source: UpdateSource) => {
    const background = source === "background";
    if (background && (!preferences.getState().checkUpdates || Date.now() < snoozeUntilRef.current)) return;
    if (updateBusyRef.current) {
      if (background) pendingBgUpdateCheckRef.current = true;
      return;
    }
    updateBusyRef.current = true;
    setUpdateState((prev) => ({
      ...prev,
      phase: "checking",
      error: null,
    }));

    if (!isTauri) {
      await new Promise((r) => setTimeout(r, 320));
      setUpdateState({
        phase: "latest",
        availableVersion: null,
        releaseNotes: null,
        downloaded: 0,
        total: null,
        lastCheckedAt: Date.now(),
        error: null,
      });
      if (!background) {
        firePop({
          kind: "done",
          title: "已是最新版本",
          text: `当前 v${updateMeta.version}（预览模式）`,
        });
      }
      releaseUpdateBusy();
      return;
    }

    const res = await invokeResult<UpdateCheckResult>("check_for_update");
    if (!res.ok) {
      const msg = formatUpdateError(res.error);
      setUpdateState((prev) => ({
        ...prev,
        phase: background ? "idle" : "error",
        error: background ? null : msg,
        lastCheckedAt: Date.now(),
      }));
      releaseUpdateBusy();
      return;
    }

    const info = res.data;
    if (info.available && info.version) {
      const nextVersion = info.version;
      const action = updateAction(source, preferences.getState(), nextVersion, Date.now() < snoozeUntilRef.current);
      if (action === "ignore") {
        setUpdateState({ ...EMPTY_UPDATE_STATE, lastCheckedAt: Date.now() });
        releaseUpdateBusy();
        return;
      }
      setUpdateState((prev) => ({
        phase: action === "notify" ? "available" : "downloading",
        availableVersion: nextVersion,
        releaseNotes: changesSince(info.history, info.currentVersion, nextVersion) || info.body || null,
        staged: prev.availableVersion === nextVersion ? prev.staged : false,
        downloaded: 0,
        total: null,
        lastCheckedAt: Date.now(),
        error: null,
      }));

      if (action !== "notify") {
        // This result already uses the latest mode, including changes made during the check.
        pendingBgUpdateCheckRef.current = false;
        updateBusyRef.current = false;
        firePop({
          kind: "attention",
          title: `发现新版本 v${nextVersion}`,
          text: action === "download" ? "正在下载，安装前会请你确认" : "正在下载签名包并自动重启更新…",
        });
        await installUpdate(nextVersion, action === "download");
      } else {
        firePop({
          kind: "attention",
          title: `发现新版本 v${nextVersion}`,
          text: "可在「设置 → 系统」查看更新说明并确认安装",
        });
        releaseUpdateBusy();
      }
      return;
    }

    setUpdateState({
      phase: "latest",
      availableVersion: null,
      releaseNotes: null,
      staged: false,
      downloaded: 0,
      total: null,
      lastCheckedAt: Date.now(),
      error: null,
    });
    if (!background) {
      firePop({
        kind: "done",
        title: "已是最新版本",
        text: `当前 v${info.currentVersion}`,
      });
    }
    releaseUpdateBusy();
  };

  const onPreviewPop = (kind: "message" | "done" | "qq" | "progress") => {
    if (preferences.getState().popStyle === "pill") {
      setView("island");
      setPinned(false);
      hover.reset();
    }

    if (kind === "done") {
      firePop(
        {
          kind: "done",
          title: "已同步最新配置",
          text: "共更新 3 条规则",
          ts: Date.now(),
        },
      );
      return;
    }
    if (kind === "progress") {
      const text = "下载进度 64% · 正在获取项目附件。文件下载完成后将按目录整理，并在本地完成完整性检查。你可以继续使用其他应用，完成后会收到提醒。";
      firePop({ kind: "message", app: "下载管理", title: "项目附件", text, progress: messageProgress(text) });
      return;
    }
    if (kind === "qq") {
      firePop(
        {
          kind: "message",
          app: "QQ",
          aumid: "QQ",
          title: "项目交流群",
          text: "日历提醒：下午 3 点召开例会",
          ts: Date.now(),
        },
      );
      return;
    }
    firePop(
      {
        kind: "message",
        app: "Codex",
        title: "任务完成",
        text: "后台检查与构建已通过，点击查看最新状态",
        ts: Date.now(),
      },
    );
  };

  const onDismissHubTask = async (runId: string) => {
    setHub((prev) => {
      const tasks = prev.tasks.filter((t) => t.runId !== runId);
      return {
        ...prev,
        tasks,
        pending: prev.pending.filter((t) => t.runId !== runId),
      };
    });
    if (isTauri) {
      await invoke("dismiss_hub_task", { runId });
    }
  };

  const onClearDryRunTasks = async () => {
    setHub((prev) => {
      const tasks = prev.tasks.filter((t) => !t.dryRun);
      return {
        ...prev,
        tasks,
        pending: prev.pending.filter((t) => !t.dryRun),
      };
    });
    if (isTauri) {
      await invoke("clear_dry_run_tasks");
    }
    firePop({
      kind: "done",
      title: "已清空预演记录",
      text: "仅移除了干跑记录，不影响真实任务",
    });
  };

  const onLaunchWorkflow = async (wf: HubWorkflow) => {
    const { realLaunch } = preferences.getState();
    if (wf.contextMode === "demand") {
      firePop({
        kind: "attention",
        title: wf.title,
        text: "此工作流需要页面链接，请复制链接后从命令框发起",
      });
      return;
    }

    if (!isTauri) {
      const newTask: HubTask = {
        runId: `demo-${Date.now()}`,
        workflowId: wf.id,
        source: "island",
        title: wf.title,
        state: realLaunch ? "running" : "queued",
        detail: realLaunch
          ? "已模拟拉起 Codex 会话（浏览器预览）"
          : "仅预演 · 未实际启动 Codex",
        dryRun: !realLaunch,
        startedAt: realLaunch ? new Date().toISOString() : undefined,
        timestamp: new Date().toISOString(),
      };
      setHub((prev) => ({
        ...prev,
        tasks: [newTask, ...prev.tasks],
      }));
      if (realLaunch) pulseHubTask(newTask.runId);
      firePop({
        kind: realLaunch ? "done" : "attention",
        title: `${realLaunch ? "已启动" : "仅预演"} · ${wf.title}`,
        text: realLaunch
          ? "预览模式（真实启动需在桌面版运行）"
          : "当前为干跑模式，未实际启动 Codex",
      });
      return;
    }

    const res = await invokeResult<HubTask>("launch_hub_workflow", {
      workflowId: wf.id,
      source: "island",
      date: null,
      prompt: null,
      context: null,
      dryRun: !realLaunch,
    });
    if (!res.ok) {
      firePop({
        kind: "error",
        title: `启动失败 · ${wf.title}`,
        text: res.error || "请查看终端日志或检查 Skill 是否存在",
      });
      return;
    }
    const task = res.data;
    if (task.state === "error") {
      firePop({
        kind: "error",
        title: `启动失败 · ${wf.title}`,
        text: task.error || task.detail || "执行器返回错误，请检查 Codex 是否可用",
      });
      return;
    }
    if (task.dryRun) {
      firePop({
        kind: "attention",
        title: `仅预演 · ${wf.title}`,
        text: "干跑模式未执行，切至「真实启动」后才会拉起 Codex",
      });
      return;
    }
    pulseHubTask(task.runId);
    firePop({
      kind: "done",
      title: `已拉起 Codex · ${wf.title}`,
      text: "新终端窗口已打开",
    });
  };

  useEffect(() => {
    if (!isTauri) {
      setSessions([
        {
          id: "demo-1",
          agent: "codex",
          status: "working",
          title: "加固灵动岛 Hub 与执行器并汉化托盘",
          action: "$ cargo test --manifest-path desktop/src-tauri/Cargo.toml",
          project: "dynamic-island",
          updated_at: Date.now(),
          started_at: Date.now() - 42_000,
        },
        ...(["waiting", "done", "error"] as const).map((status, i) => ({
          id: `demo-${i+2}`, agent: i === 1 ? "codex" : "claude", status,
          title: ["检查依赖", "整理构建产物", "运行集成测试"][i],
          action: ["等待确认", "已完成", "测试服务不可用"][i],
          project: "demo", updated_at: Date.now() - 5000, started_at: Date.now() - 30000,
        })),
      ]);
      setMedia({
        has_media: true,
        playing: false,
        title: "Midnight City",
        artist: "M83",
        album: "Hurry Up, We're Dreaming",
        position_secs: 54,
        duration_secs: 241,
        art: null,
        can_next: true,
        can_prev: true,
        source: "mock",
        track_key: "Midnight City|M83",
      });
      setMessages([
        {
          id: 1,
          app: "Antigravity",
          title: "Antigravity",
          body: "Agent finished: 灵动岛CPU温度显示异常",
          ts: Date.now() - 16_000,
          count: 3,
          recentTs: [Date.now() - 16_000, Date.now() - 589_000, Date.now() - 664_000],
        },
        {
          id: 2,
          app: "Antigravity",
          title: "Antigravity",
          body: "Agent finished: 修复快捷清缓存报错",
          ts: Date.now() - 120_000,
          count: 1,
        },
        {
          id: 3,
          app: "Codex",
          title: "Codex",
          body: "任务执行完成：代码审查与测试全部通过",
          ts: Date.now() - 95_000,
          count: 1,
        },
      ]);
      setSystemStats({
        memory_pct: 64,
        memory_used_mb: 10486,
        memory_total_mb: 16384,
        gpu_pct: null,
        cpu_pct: 14,
        cpu_temp_c: 52,
        gpu_temp_c: 44,
        net_up_bps: 138_240,
        net_down_bps: 2_457_600,
        temp_source: "sensors",
        updated_at: Date.now(),
      });
      // 默认在浏览器预览中展开，方便直接验收所有 Hub 交互
      setPinned(true);
      return;
    }

    const unsubs: Array<() => void> = [];
    let alive = true;
    let gotLiveAgents = false;
    let gotLiveHub = false;
    let gotLiveWorkflows = false;
    let gotLiveStats = false;
    const applyWorkflows = (items: HubWorkflow[]) => {
      setWorkflows(items.filter((wf) => wf.entryPoints?.includes("island")));
    };

    (async () => {
      // Register listeners before fetching initial snapshots to avoid missing early events.
      const listeners = await Promise.all([
        listen<SystemStats>("system:stats", (e) => {
          gotLiveStats = true;
          setSystemStats(e.payload);
        }),
        listen<Session[]>("agents:update", (e) => {
          gotLiveAgents = true;
          setSessions(e.payload);
        }),
        listen<HubWorkflow[]>("workflows:update", (e) => {
          gotLiveWorkflows = true;
          applyWorkflows(e.payload);
        }),
        listen<HubStatus>("hub:update", (e) => {
          gotLiveHub = true;
          setHub((prev) => {
            const next = e.payload;
            const prevIds = new Set(prev.pending.map((t) => t.runId));
            const newPending = next.pending.find((t) => !prevIds.has(t.runId));
            if (newPending) {
              firePop({
                kind: "attention",
                title: `待确认 · ${newPending.title}`,
                text: newPending.detail || "点击展开审批",
              });
            }
            return next;
          });
        }),
        listen<MediaInfo>("media:update", (e) => {
          setMedia(e.payload);
        }),
        listen<{ key: string; art: string | null }>("media:art", (e) => {
          const { key, art } = e.payload;
          if (!key) return;
          setArt(key, art);
        }),
        listen<Pop>("island:pop", (e) => firePop(e.payload)),
        listen<ClipboardHint>("clipboard:hint", (e) => {
          const hint = e.payload;
          if (!hint?.id) return;
          const cbCfg = clipboardConfigRef.current;
          const selCfg = selectionConfigRef.current;
          const isSelection = hint.source === "selection";
          if (isSelection ? !selCfg.enabled : !cbCfg.enabled) {
            return;
          }
          if (!isClipboardKindEnabled(hint.kind, cbCfg.disabledKinds)) {
            return;
          }
          showClipboardHint(isSelection && selCfg.placement === "island"
            ? { ...hint, anchor: undefined }
            : hint);
        }),
        listen<{ context?: PaletteContext }>("palette:toggle", (e) => {
          if (paletteOpenRef.current) {
            closePalette(true);
            return;
          }
          setView("island");
          setPinned(false);
          hover.reset();
          setPaletteContext(e.payload?.context ?? { kind: "none", label: "", preview: "" });
          paletteOpenRef.current = true;
          setPaletteOpen(true);
        }),
        listen<SysMessage>("system:notify", (e) => {
          const m = e.payload;
          setNotifyKnownApps((prev) => {
            const next = recordKnownNotifyApp(prev, m);
            if (next !== prev) saveNotifyKnownApps(next);
            return next;
          });
          const delivery = evaluateNotification(m, notifyConfigRef.current, {
            focusActive: focusStatusRef.current.active,
          });
          if (delivery === "block") {
            return;
          }
          setMessages((prev) => mergeIncomingMessage(prev, m));
          if (delivery === "popup") {
            firePop(buildNotifyPop(m));
          }
        }),
        listen<FocusSessionStatus>("system:focus-session", (e) => {
          const next = e.payload;
          focusStatusRef.current = next;
          setFocusStatus(next);
          pruneSilencedMessagePops(notifyConfigRef.current, next);
        }),
        listen<{ granted: boolean }>("system:notify-access", (e) =>
          setNotifyAccess(e.payload.granted)
        ),
        listen<boolean>("cursor:over", (e) => hover.move(e.payload)),
        listen<string>("ui:open", (e) => {
          if (paletteOpenRef.current) closePalette(false);
          if (e.payload === "workflows") {
            setWfJumpRequest({ query: "", seq: ++wfJumpSeqRef.current });
            setView("island");
            setPinned(true);
          } else {
            setTrayTarget({ action: e.payload });
            setView("settings");
            if (e.payload === "update") void checkForUpdate("manual");
          }
        }),
        listen<UpdateProgressEvent>("update:progress", (e) => {
          const p = e.payload;
          setUpdateState((prev) => ({
            ...prev,
            phase: "downloading",
            availableVersion: p.version || prev.availableVersion,
            downloaded: p.downloaded,
            total: typeof p.total === "number" ? p.total : prev.total,
            error: null,
          }));
        }),
      ]);
      if (!alive) {
        listeners.forEach((u) => u());
        return;
      }
      unsubs.push(...listeners);
      // The first SMTC update can precede WebView listener registration.
      void invoke("media_control", { action: "snapshot" });

      const [initialAgents, initialHub, initialFlows, initialStats, initialMeta, initialFocus] = await Promise.all([
        invoke<Session[]>("get_state"),
        invoke<HubStatus>("get_hub_status"),
        invoke<{ workflows: HubWorkflow[] }>("get_hub_workflows"),
        invoke<SystemStats>("get_system_stats"),
        invokeResult<AppUpdateMeta>("get_app_update_meta"),
        invoke<FocusSessionStatus>("get_focus_session_status"),
      ]);
      if (alive && initialFocus) {
        focusStatusRef.current = initialFocus;
        setFocusStatus(initialFocus);
      }
      if (!alive) return;
      if (!gotLiveAgents && initialAgents) setSessions(initialAgents);
      if (!gotLiveHub && initialHub) setHub(initialHub);
      if (!gotLiveWorkflows && initialFlows?.workflows) applyWorkflows(initialFlows.workflows);
      if (!gotLiveStats && initialStats) setSystemStats(initialStats);
      if (initialMeta.ok && initialMeta.data) {
        setUpdateMeta(initialMeta.data);
        const prefs = preferences.getState();
        const version = initialMeta.data.version;
        if (prefs.showWhatsNew && prefs.seenVersion !== version && historyEntries[0]?.version === version) {
          firePop({ kind: "done", title: "灵动岛 v" + version + " · 更新内容", text: historyEntries[0].notes.split("\n")[1] || "前往设置 → 系统查看更新历史" });
        }
        prefs.choose("seenVersion", version);
      }

      const savedCb = loadClipboardConfig();
      const savedSel = loadSelectionConfig();
      const savedPal = loadPaletteConfig();
      const [, , syncedPal] = await Promise.all([
        invokeResult<ClipboardWatchConfig>("set_clipboard_watch_config", {
          config: {
            enabled: savedCb.enabled,
            disabledKinds: savedCb.disabledKinds,
            ttlMs: savedCb.ttlMs,
            filterSensitive: savedCb.filterSensitive,
          },
        }),
        invokeResult<SelectionWatchConfig>("set_selection_config", {
          config: savedSel,
        }),
        invokeResult<PaletteConfig>("set_palette_config", {
          enabled: savedPal.enabled,
          shortcut: savedPal.shortcut,
          bridgeShortcut: savedPal.bridgeShortcut ?? "",
        }),
      ]);
      if (!alive) return;
      if (syncedPal.ok) {
        setPaletteConfig({
          enabled: syncedPal.data.enabled,
          shortcut: syncedPal.data.shortcut,
          bridgeShortcut: syncedPal.data.bridgeShortcut ?? "",
          registered: syncedPal.data.registered,
          error: syncedPal.data.error ?? null,
        });
      } else {
        setPaletteConfig((prev) => ({
          ...prev,
          registered: false,
          error: syncedPal.error || "热键注册失败",
        }));
      }
    })();

    return () => {
      alive = false;
      unsubs.forEach((u) => u());
    };
  }, []);

  useEffect(() => {
    const prev = prevInstallModeRef.current;
    prevInstallModeRef.current = installMode;
    if (!isTauri || !checkUpdates) return;
    if (prev !== "auto" && installMode === "auto") {
      void checkForUpdate("background");
    }
  }, [checkUpdates, installMode]);

  useEffect(() => {
    if (!isTauri || !checkUpdates) return;
    const startup = setTimeout(() => void checkForUpdate("background"),
      Math.max(UPDATE_INITIAL_DELAY_MS, snoozeUntil - Date.now()));
    const timer = Number(updateMinutes) > 0
      ? setInterval(() => void checkForUpdate("background"), Number(updateMinutes) * 60000)
      : undefined;
    return () => { clearTimeout(startup); clearInterval(timer); };
  }, [checkUpdates, updateMinutes, snoozeUntil]);

  const expanded =
    view !== "island" || pinned || (hoverPhase === "open" && !cbHoldCompact);
  expandedNowRef.current = expanded;
  // One owner for action dispatch and expiry, irrespective of the display surface.
  const [toolbarReady, setToolbarReady] = useState(false);
  const cursorEnabled = selectionConfig.enabled && selectionConfig.placement === "cursor";
  useEffect(() => {
    if (!isTauri || !cursorEnabled || toolbarReady) return;
    let active = true;
    const sub = listen("suggestions:ready", () => { if (active) setToolbarReady(true); });
    void sub.then(async () => {
      if (!active) return;
      await invoke("prepare_selection_window");
      // An existing toolbar may have loaded while the main page reloaded.
      if (active) void emit("suggestions:ping");
    });
    return () => { active = false; void sub.then(off => off()); };
  }, [cursorEnabled, toolbarReady]);
  // Keep suggestions usable on the island until the listener has actually subscribed.
  const floating = toolbarReady && cursorEnabled && clipboardHint?.anchor ? clipboardHint : null;
  const islandHint = floating ? null : clipboardHint;
  const handleChoice = useRef<(id: string, choice: Choice) => void>(() => {});
  handleChoice.current = (id, choice) => {
    if (!floating || (id && floating.id !== id) || clipboardBusyActionId) return;
    switch (choice.type) {
      case "hover": onClipboardHoverChange(choice.value); break;
      case "dismiss": onClipboardDismiss(); break;
      case "action": void onClipboardAction(choice.value); break;
      case "quick":
        if (clipboardConfig.utoolsQuickKeywords.some(k => k.trim() === choice.value)) {
          void onClipboardQuickUtools(choice.value);
        }
        break;
    }
  };
  useEffect(() => {
    const sub = listen<{ id: string; choice: Choice }>("suggestions:choice",
      ({ payload }) => handleChoice.current(payload.id, payload.choice));
    const dismiss = listen("suggestions:dismiss", () => handleChoice.current("", { type: "dismiss" }));
    return () => {
      void sub.then(off => off());
      void dismiss.then(off => off());
    };
  }, []);
  useEffect(() => {
    if (!isTauri) return;
    if (!toolbarReady) return;
    const state: SuggestionState | null = floating && selectionConfig.enabled ? {
      hint: floating, paused: clipboardPaused, busy: clipboardBusyActionId,
      keywords: clipboardConfig.utoolsQuickKeywords,
    } : null;
    void emit("suggestions:state", state);
  }, [toolbarReady, floating, selectionConfig.enabled, clipboardPaused, clipboardBusyActionId, clipboardConfig.utoolsQuickKeywords]);
  const desktop = useDesktop(expanded || paletteOpen || popPaused || !!islandHint, () => {
    hover.reconcileOutside();
    if (popHoveredRef.current) onPopHoverChange(false);
  });
  const hidden = desktop.hidden && view === "island" && !paletteOpen;
  hiddenRef.current = hidden;
  useEffect(() => {
    if (hidden) {
      hover.reset();
      setQueue([]);
    }
  }, [hidden, hover]);

  const syncDiskSelectionWithScan = (report: DiskScanResponse["report"]) => {
    const validIds = new Set(
      report.rules
        .filter((r) => r.risk !== "high" && r.kind !== "deny" && r.kind !== "report-only")
        .map((r) => r.id)
    );
    const validDrives = new Set(
      report.drives
        .map((d) => d.Name.trim().toUpperCase())
        .filter((name) => /^[A-Z]$/.test(name))
    );
    const defaults = report.rules.filter((r) =>
      r.id.startsWith("vscode-") && r.kind === "directory-contents" && r.risk === "low" && r.recentStatus === "safe" &&
      !r.partial && !r.rootIsReparse && !r.containsReparse && !r.errors?.length && (r.logicalBytes ?? 0) > 0
    ).map((r) => r.id);
    setDiskSelectedIds((prev) => diskScan ? prev.filter((id) => validIds.has(id)) : defaults);
    setDiskRecycleDrives((prev) => prev.filter((d) => validDrives.has(d)));
  };

  const runDiskScan = async (includeDev = diskIncludeDev, deep = false) => {
    setDiskScanning(true);
    setDiskAllowRecent(false);
    setDiskScanError(null);
    setDiskActionError(null);
    setDiskPreview(null);
    setDiskResult(null);

    if (!isTauri) {
      await new Promise((r) => setTimeout(r, 260));
      const demo = createDemoDiskScan(includeDev);
      setDiskScan(demo);
      syncDiskSelectionWithScan(demo.report);
      setDiskScanning(false);
      return;
    }

    const res = await invokeResult<DiskScanResponse>("disk_cleanup_scan", {
      includeDevArtifacts: includeDev, deep,
    });
    if (res.ok) {
      setDiskScan(res.data);
      syncDiskSelectionWithScan(res.data.report);
    } else {
      setDiskScanError(res.error || "扫描失败");
    }
    setDiskScanning(false);
  };

  const runDiskCleanup = async (
    ids: string[],
    recycleBinDrives: string[],
    allowRecent: boolean,
    execute: boolean,
    previewToken?: string,
    permanent = false
  ) => {
    setDiskBusy(true);
    setDiskActionError(null);
    if (execute) setDiskResult(null);

    if (!isTauri) {
      await new Promise((r) => setTimeout(r, 280));
      const isRecycle = ids.length === 1 && ids[0] === "recycle-bin";
      const normalizedDrives = isRecycle ? [...recycleBinDrives].sort() : [];
      const records = isRecycle
        ? normalizedDrives.map((d) => ({
            id: "recycle-bin",
            path: d,
            status: execute ? "done" : "preview",
            reason: "回收站（预览模式）",
          }))
        : ids.flatMap((id) => {
            const rule = diskScan?.report.rules.find((r) => r.id === id);
            const skipped = rule?.recentStatus === "recent" && !allowRecent;
            return [
              {
                id,
                path: rule?.path ?? rule?.command ?? id,
                status: skipped ? "skipped" : execute ? "done" : "preview",
                reason: skipped ? "recent" : rule?.command ?? "移至回收站",
              },
            ];
          });
      const summary = {
        preview: records.filter((r) => r.status === "preview").length,
        done: records.filter((r) => r.status === "done").length,
        skipped: records.filter((r) => r.status === "skipped").length,
        failed: records.filter((r) => r.status === "failed").length,
      };
      const fake: DiskCleanResponse = {
        exitCode: summary.done === 0 && execute && summary.skipped > 0 ? 2 : 0,
        execute,
        ids,
        allowRecent,
        recycleBinDrives: normalizedDrives,
        previewToken: execute ? undefined : `demo-${Date.now()}`,
        records,
        messages: isRecycle ? ["清空回收站不受 RecentHours 保护"] : [],
        stderr: "",
        summary,
      };
      if (execute) {
        setDiskPreview(null);
        setDiskResult(fake);
        if (!diskVisibleRef.current) firePop({ kind: "done", title: "磁盘清理完成（预览模式）", text: `完成 ${summary.done} · 跳过 ${summary.skipped}` });
      } else {
        setDiskPreview(fake);
      }
      setDiskBusy(false);
      return;
    }

    const res = await invokeResult<DiskCleanResponse>("disk_cleanup_run", {
      ids,
      execute,
      recycleBinDrives: recycleBinDrives.length > 0 ? recycleBinDrives : null,
      allowRecent,
      permanent,
      previewToken: execute && previewToken ? previewToken : null,
    });
    if (res.ok) {
      if (execute) {
        setDiskPreview(null);
        setDiskResult(res.data);
        if (ids.some(id => id.startsWith("artifact-"))) {
          const done = new Set(res.data.records.filter(r => r.status === "done").map(r => r.id));
          setDiskSelectedIds([]);
          setDiskAllowRecent(false);
          setDiskScan(prev => prev && ({
            ...prev, report: { ...prev.report,
              agentStorage: prev.report.agentStorage?.filter(row => !row.cleanupId || !done.has(row.cleanupId))
            }
          }));
        }
        const success = res.data.exitCode === 0 && !res.data.summary.failed;
        if (!success || !diskVisibleRef.current) {
          firePop({
            kind: success ? "done" : "attention",
            title: success ? "磁盘清理完成" : "磁盘清理已结束",
            text: `完成 ${res.data.summary.done} · 跳过 ${res.data.summary.skipped} · 失败 ${res.data.summary.failed}`,
          });
        }
      } else {
        setDiskPreview(res.data);
      }
    } else {
      setDiskPreview(null);
      setDiskAllowRecent(false);
      setDiskActionError(res.error || (execute ? "清理失败" : "预览失败"));
    }
    setDiskBusy(false);
  };

  const onDiskAnalyze = () => {
    const wf = workflows.find((w) => w.enabled && w.nativeAction === "disk-cleanup");
    if (!wf) return false;
    void onLaunchWorkflow(wf);
    return true;
  };

  const QUICK_CACHE_IDS = ["user-temp", "d3ds-cache"];
  const TOOL_LABELS: Record<QuickToolId, string> = {
    calculator: "计算器",
    notepad: "记事本",
  };

  const onTrimMemory = async () => {
    if (trimBusy) return;
    setTrimBusy(true);
    if (!isTauri) {
      await new Promise((r) => setTimeout(r, 320));
      setSystemStats((prev) => {
        const before = prev?.memory_pct ?? 64;
        const after = Math.max(24, before - 11);
        const total = prev?.memory_total_mb ?? 16384;
        const used = Math.round((total * after) / 100);
        const freed = Math.max(0, Math.round(((before - after) * total) / 100));
        firePop({
          kind: "done",
          title: `已释放约 ${freed} MB 内存（预览）`,
          text: `${before}% → ${after}%`,
        });
        return {
          memory_pct: after,
          memory_used_mb: used,
          memory_total_mb: total,
          gpu_pct: prev?.gpu_pct ?? null,
          net_up_bps: prev?.net_up_bps ?? null,
          net_down_bps: prev?.net_down_bps ?? null,
          temp_source: prev?.temp_source ?? null,
          cpu_pct: prev?.cpu_pct ?? 12,
          cpu_temp_c: prev?.cpu_temp_c ?? 52,
          gpu_temp_c: prev?.gpu_temp_c ?? 44,
          updated_at: Date.now(),
        };
      });
      setTrimBusy(false);
      return;
    }

    const res = await invokeResult<MemoryTrimResult>("trim_memory");
    if (res.ok) {
      const r = res.data;
      setSystemStats((prev) =>
        prev
          ? {
              ...prev,
              memory_pct: r.after_pct,
              memory_used_mb: Math.round((prev.memory_total_mb * r.after_pct) / 100),
              updated_at: r.updated_at,
            }
          : prev
      );
      firePop({
        kind: "done",
        title: r.freed_mb > 0 ? `已释放约 ${r.freed_mb} MB` : "已完成内存整理",
        text: `${r.before_pct}% → ${r.after_pct}% · 处理 ${r.trimmed_processes} 个进程`,
      });
    } else {
      firePop({
        kind: "error",
        title: "释放内存失败",
        text: res.error || "后端命令暂不可用",
      });
    }
    setTrimBusy(false);
  };

  const onQuickCleanCache = async () => {
    if (quickCleanBusy || diskBusy) return;
    setQuickCleanBusy(true);
    if (!isTauri) {
      await new Promise((r) => setTimeout(r, 340));
      firePop({
        kind: "done",
        title: "缓存清理完成（预览）",
        text: "完成 2 · 跳过 0（TEMP / D3DSCache 已移至回收站）",
      });
      setQuickCleanBusy(false);
      return;
    }

    const res = await invokeResult<DiskCleanResponse>("disk_cleanup_run", {
      ids: QUICK_CACHE_IDS,
      execute: true,
      recycleBinDrives: null,
      allowRecent: false,
    });
    if (res.ok) {
      const { done, skipped, failed } = res.data.summary;
      if (failed > 0) {
        firePop({
          kind: "error",
          title: "快捷清缓存部分失败",
          text: `完成 ${done} · 跳过 ${skipped} · 失败 ${failed}`,
        });
      } else if (done === 0 && skipped > 0) {
        const records = res.data.records ?? [];
        let reparseCount = 0;
        let recentCount = 0;
        for (const rec of records) {
          if (rec.status !== "skipped") continue;
          const r = (rec.reason || "").toLowerCase();
          if (r.includes("reparse") || r.includes("联接")) reparseCount += 1;
          else if (r.includes("recent") || r.includes("24h") || r.includes("近期")) recentCount += 1;
        }
        const parts: string[] = [];
        if (recentCount > 0) parts.push(`近期写入保护 ${recentCount}`);
        if (reparseCount > 0) parts.push(`联接保护 ${reparseCount}`);
        const detail = parts.length > 0 ? `（${parts.join(" · ")}）` : "";
        firePop({
          kind: "attention",
          title: "暂无可清理项",
          text: `已跳过 ${skipped} 项${detail}，可在「磁盘」查看`,
        });
      } else {
        firePop({
          kind: "done",
          title: "缓存已移至回收站",
          text: `完成 ${done} · 跳过 ${skipped}（TEMP / D3DSCache）`,
        });
      }
    } else {
      firePop({
        kind: "error",
        title: "快捷清缓存失败",
        text: res.error || "请前往「磁盘」面板排查",
      });
    }
    setQuickCleanBusy(false);
  };

  const onLaunchTool = async (tool: QuickToolId) => {
    const label = TOOL_LABELS[tool];
    if (!isTauri) {
      firePop({
        kind: "done",
        title: `已启动 ${label}（预览）`,
        text: "桌面版中将直接拉起对应系统工具",
      });
      return;
    }
    const res = await invokeResult<void>("launch_quick_tool", { tool });
    if (!res.ok) {
      firePop({
        kind: "error",
        title: `无法打开${label}`,
        text: res.error || "后端命令暂不可用",
      });
    }
  };

  const onControl = (action: "toggle" | "next" | "prev") => {
    const { media } = live.getState();
    if (action === "toggle" && media) {
      setMedia({ ...media, playing: !media.playing });
    }
    invoke("media_control", { action });
  };

  return (
    <Island
      desktop={desktop}
      hidden={hidden}
      waitingCount={Math.max(0, queue.length - 1)}
      view={view}
      expanded={expanded}
      pinned={pinned}
      updateMeta={updateMeta}
      updateState={updateState}
      sessions={sessions}
      hub={hub}
      workflows={workflows}
      messages={messages}
      pop={pop}
      popPaused={popPaused}
      clipboardHint={islandHint}
      clipboardPaused={clipboardPaused}
      clipboardBusyActionId={clipboardBusyActionId}
      clipboardConfig={clipboardConfig}
      selectionConfig={selectionConfig}
      paletteOpen={paletteOpen}
      paletteContext={paletteContext}
      paletteConfig={paletteConfig}
      trayTarget={trayTarget}
      wfJumpRequest={wfJumpRequest}
      notifyAccess={notifyAccess}
      notifyConfig={notifyConfig}
      notifyKnownApps={notifyKnownApps}
      focusStatus={focusStatus}
      diskScan={diskScan}
      diskScanning={diskScanning}
      diskIncludeDev={diskIncludeDev}
      diskScanError={diskScanError}
      diskBusy={diskBusy}
      diskPreview={diskPreview}
      diskResult={diskResult}
      diskActionError={diskActionError}
      diskSelectedIds={diskSelectedIds}
      diskRecycleDrives={diskRecycleDrives}
      diskAllowRecent={diskAllowRecent}
      trimBusy={trimBusy}
      quickCleanBusy={quickCleanBusy}
      highlightedTaskId={highlightedTaskId}
      onPopDismiss={onPopDismiss}
      onPopClick={onPopClick}
      onPopHoverChange={onPopHoverChange}
      onClipboardAction={(actionId) => void onClipboardAction(actionId)}
      onClipboardQuickUtools={(keyword) => void onClipboardQuickUtools(keyword)}
      onClipboardDismiss={onClipboardDismiss}
      onClipboardHoverChange={onClipboardHoverChange}
      onClipboardExpand={() => {
        setCbHoldCompact(false);
        setPinned(true);
      }}
      onUpdateClipboardConfig={onUpdateClipboardConfig}
      onUpdateSelectionConfig={onUpdateSelectionConfig}
      onPreviewClipboardHint={(kind) => void onPreviewClipboardHint(kind)}
      onUpdatePaletteConfig={(patch) => void onUpdatePaletteConfig(patch)}
      onOpenPalettePreview={openPalettePreview}
      onPaletteClearContext={() => setPaletteContext({ kind: "none", label: "", preview: "" })}
      onPaletteExecute={(item, query) => void onPaletteExecute(item, query)}
      onPaletteClose={() => closePalette(true)}
      onTogglePin={() => setPinned((p) => !p)}
      onChangePopStyle={onChangePopStyle}
      onPreviewPop={onPreviewPop}
      onUpdateNotifyConfig={onUpdateNotifyConfig}
      onRefreshNotifyApps={onRefreshNotifyApps}
      onCheckForUpdate={() => void checkForUpdate("manual")}
      onDismissUpdate={(skip) => {
        if (skip && updateState.availableVersion) preferences.getState().choose("skipped", updateState.availableVersion);
        if (!skip) setSnoozeUntil(Date.now() + 3600000);
        setUpdateState({ ...EMPTY_UPDATE_STATE, lastCheckedAt: updateState.lastCheckedAt });
      }}
      onInstallUpdate={() => void installUpdate()}
      onHoverChange={hover.move}
      peeking={hoverPhase === "peek" && !cbHoldCompact}
      onOpenImmediately={hover.open}
      onControl={onControl}
      onMessageClick={onMessageClick}
      onMessageMarkRead={onMessageMarkRead}
      onCopyOtp={onCopyOtp}
      onJoinMeeting={onJoinMeeting}
      onClearSnooze={onClearSnooze}
      onMessageDismiss={onMessageDismiss}
      onMessageDismissGroup={onMessageDismissGroup}
      onMessageClearAll={onMessageClearAll}
      onConfirmHubTask={onConfirmHubTask}
      onReturnSession={onReturnSession}
      onReturnTask={onReturnTask}
      onDismissHubTask={(runId) => void onDismissHubTask(runId)}
      onClearDryRunTasks={() => void onClearDryRunTasks()}
      onLaunchWorkflow={onLaunchWorkflow}
      onOpenSettings={() => { setTrayTarget(null); setView("settings"); }}
      onBack={() => {
        setView("island");
        setPinned(false);
      }}
      diskVisibleRef={diskVisibleRef}
      onDiskTabEnter={() => {
        if (!diskScan && !diskScanning) {
          void runDiskScan(diskIncludeDev);
        }
      }}
      onDiskToggleIncludeDev={() => {
        const next = !diskIncludeDev;
        setDiskIncludeDev(next);
        if (diskScan && !diskScanning && !diskBusy) {
          void runDiskScan(next);
        }
      }}
      onDiskScan={(deep) => void runDiskScan(diskIncludeDev, deep)}
      onDiskPreview={(ids, drives, allow, permanent) => void runDiskCleanup(ids, drives, allow, false, undefined, permanent)}
      onDiskExecute={(ids, drives, allow, token, permanent) => void runDiskCleanup(ids, drives, allow, true, token, permanent)}
      onDiskSelectedIdsChange={setDiskSelectedIds}
      onDiskRecycleDrivesChange={setDiskRecycleDrives}
      onDiskAllowRecentChange={setDiskAllowRecent}
      onDiskClearPreview={() => setDiskPreview(null)}
      onDiskClearResult={() => setDiskResult(null)}
      onDiskAnalyze={onDiskAnalyze}
      onTrimMemory={() => void onTrimMemory()}
      onQuickCleanCache={() => void onQuickCleanCache()}
      onLaunchTool={(tool) => void onLaunchTool(tool)}
    />
  );
}
