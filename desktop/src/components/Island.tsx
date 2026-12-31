import { TickerSurface } from "./TickerText";
import { useHitRegions } from "../lib/useHitRegions";
import { useStore } from "zustand";
import { live, preferences } from "../lib/stores";
import { SpectrumEnabled } from "./Eq";
import type { DesktopControls } from "../lib/useDesktop";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { AnimatePresence, motion, useReducedMotion } from "framer-motion";
import type {
  AppUpdateMeta,
  ClipboardHint,
  ClipboardHintKind,
  ClipboardWatchConfig,
  DiskCleanResponse,
  DiskScanResponse,
  FocusSessionStatus,
  HubDecision,
  HubStatus,
  HubWorkflow,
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
  UpdateState,
  View,
} from "../types";
import { isTauri, listen } from "../lib/tauri";
import { BANNER_ENTER, FADE_FAST, ISLAND_CLOSE, SPRING } from "../lib/animations";
import { Satellite } from "./Satellite";
import { CompactPill } from "./CompactPill";
import { CompactPop } from "./CompactPop";
import { sessionReturnActions, type SessionReturnHandlers } from "../lib/sessionReturn";
import { POP_CARD_COMPACT_W, POP_CARD_W, PopPeek } from "./PopPeek";
import { ClipboardPill } from "./ClipboardPill";
import { CommandPalette, type PaletteItem } from "./CommandPalette";
import { ExpandedPanel, type PanelTab } from "./ExpandedPanel";
import { ConnectView } from "./ConnectView";
import type { SettingsSection } from "./SettingsView";
import { SettingsView } from "./lazyPanels";
import { positionAt, tickInterval } from "../lib/islandTime";

const EXPANDED_W = 460;
const MAX_COMPACT_W = 620;
const PALETTE_W = 520;
const CB_CARD_W = 460;
const COMPACT_H = 40;
const MINIMAL_H = 26;
const MINIMAL_RADIUS = 9;

interface Props extends SessionReturnHandlers {
  desktop: DesktopControls;
  hidden: boolean;
  waitingCount: number;
  view: View;
  expanded: boolean;
  peeking: boolean;
  onOpenImmediately: () => void;
  pinned: boolean;
  updateMeta: AppUpdateMeta;
  updateState: UpdateState;
  sessions: Session[];
  hub: HubStatus;
  workflows: HubWorkflow[];
  messages: SysMessage[];
  pop: Pop | null;
  popPaused: boolean;
  clipboardHint: ClipboardHint | null;
  clipboardPaused: boolean;
  clipboardBusyActionId: string | null;
  clipboardConfig: ClipboardWatchConfig;
  selectionConfig: SelectionWatchConfig;
  paletteOpen: boolean;
  paletteContext: PaletteContext | null;
  paletteConfig: PaletteConfig;
  trayTarget: { action: string } | null;
  wfJumpRequest: { query: string; seq: number } | null;
  notifyAccess: boolean | null;
  notifyConfig: NotifyConfig;
  notifyKnownApps: NotifyKnownApp[];
  focusStatus: FocusSessionStatus;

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
  onClipboardExpand: () => void;
  onUpdateClipboardConfig: (patch: Partial<ClipboardWatchConfig>) => void;
  onUpdateSelectionConfig: (patch: Partial<SelectionWatchConfig>) => void;
  onPreviewClipboardHint: (kind: ClipboardHintKind) => void;
  onUpdatePaletteConfig: (patch: Partial<PaletteConfig>) => void;
  onOpenPalettePreview: () => void;
  onPaletteClearContext: () => void;
  onPaletteExecute: (item: PaletteItem, query: string) => void;
  onPaletteClose: () => void;
  onTogglePin: () => void;
  onChangePopStyle: (style: PopStyle) => void;
  onPreviewPop: (kind: "message" | "qq" | "done" | "progress") => void;
  onUpdateNotifyConfig: (patch: Partial<NotifyConfig>) => void;
  onRefreshNotifyApps: () => void;
  onCheckForUpdate: () => void;
  onDismissUpdate: (skip: boolean) => void;
  onInstallUpdate: () => void;
  onHoverChange: (hover: boolean) => void;
  onControl: (action: "toggle" | "next" | "prev") => void;
  onMessageClick: (m: SysMessage) => void;
  onMessageMarkRead: (id: number) => void;
  onCopyOtp: (code: string) => void;
  onJoinMeeting: (url: string) => void;
  onClearSnooze: () => void;
  onMessageDismiss: (id: number) => void;
  onMessageDismissGroup: (appKey: string) => void;
  onMessageClearAll: () => void;
  onConfirmHubTask: (runId: string, decision: HubDecision) => void;
  onDismissHubTask: (runId: string) => void;
  onClearDryRunTasks: () => void;
  onLaunchWorkflow: (wf: HubWorkflow) => void;
  onOpenSettings: () => void;
  onBack: () => void;
  diskVisibleRef: React.RefObject<boolean>;
  onDiskTabEnter: () => void;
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
  onDiskAnalyze: () => boolean;
  onTrimMemory: () => void;
  onQuickCleanCache: () => void;
  onLaunchTool: (tool: QuickToolId) => void;
}

export function Island(props: Props) {
  const { view, expanded } = props;
  const [pageHidden, setPageHidden] = useState(() => document.hidden);
  const [trayHidden, setTrayHidden] = useState(false);
  useEffect(() => {
    const sync = () => setPageHidden(document.hidden);
    document.addEventListener("visibilitychange", sync);
    sync();
    const off = listen<boolean>("island:visible", e => setTrayHidden(!e.payload));
    return () => {
      document.removeEventListener("visibilitychange", sync);
      void off.then(stop => stop());
    };
  }, []);
  const paused = props.hidden || pageHidden || trayHidden;
  const realLaunch = useStore(preferences, s => s.realLaunch);
  const minimalMode = useStore(preferences, s => s.minimalMode);
  const standardShowClock = useStore(preferences, s => s.standardShowClock);
  const minimalShowClock = useStore(preferences, s => s.minimalShowClock);
  const showNetSpeedInPill = useStore(preferences, s => s.showNetSpeedInPill);
  const showNetSpeedInPanel = useStore(preferences, s => s.showNetSpeedInPanel);
  const netSpeedMode = useStore(preferences, s => s.netSpeedMode);
  const motionMode = useStore(preferences, s => s.motionMode);
  const tickerMode = useStore(preferences, s => s.tickerMode);
  const popStyle = useStore(preferences, s => s.popStyle);
  const popCompact = useStore(preferences, s => s.popCompact);
  const pillMetricsConfig = useStore(preferences, s => s.pillMetricsConfig);
  // Settings has a separate sensor status query. Resume from the latest
  // snapshot on return without refreshing the settings panel on every sample.
  const suspendLive = paused || (expanded && view === "settings");
  const media = useStore(live, s => suspendLive ? null : s.media);
  const mediaAt = useStore(live, s => suspendLive ? 0 : s.mediaAt);
  const systemStats = useStore(live, s => suspendLive ? null : s.systemStats);

  const compactRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const reducedMotion = useReducedMotion();
  const focusAgents = useRef(false);

  const [compactW, setCompactW] = useState(190);
  const [expandedH, setExpandedH] = useState(220);
  const [paletteH, setPaletteH] = useState(260);
  const [cbCardH, setCbCardH] = useState(88);
  const [showAllAgents, setShowAllAgents] = useState(false);
  const [panelTab, setPanelTab] = useState<PanelTab>("overview");
  const visible = !paused && !props.paletteOpen && view === "island";
  const interval = tickInterval(visible && expanded && panelTab === "overview",
    !!media?.playing, expanded || (minimalMode ? minimalShowClock : standardShowClock), visible);
  const [, repaint] = useState(0);
  useEffect(() => {
    if (!interval) return;
    let timer: ReturnType<typeof setTimeout>;
    const schedule = () => {
      timer = setTimeout(() => {
        repaint(n => n + 1);
        schedule();
      }, interval - Date.now() % interval);
    };
    schedule();
    return () => clearTimeout(timer);
  }, [interval]);
  const now = Date.now();
  const [search,setSearch]=useState("")
  const [advanced,setAdvanced]=useState(false)
  useEffect(()=>{if(view!=="settings"){setSearch("")}},[view])
  const [settingsSection, setSettingsSection] = useState<SettingsSection>("appearance");
  const [cbMoreOpen, setCbMoreOpen] = useState(false);
  const [wfQuery, setWfQuery] = useState("");
  const [paletteQuery, setPaletteQuery] = useState("");

  useEffect(() => {
    setCbMoreOpen(false);
  }, [props.clipboardHint?.id]);

  useEffect(() => {
    if (props.paletteOpen) {
      setPaletteQuery("");
    }
  }, [props.paletteOpen, props.paletteContext?.kind, props.paletteContext?.url]);

  useEffect(() => {
    if (!props.wfJumpRequest) return;
    setWfQuery(props.wfJumpRequest.query);
    setPanelTab("workflows");
  }, [props.wfJumpRequest]);

  const handleTabChange = (next: PanelTab) => {
    setPanelTab(next);
    if (next === "disk") props.onDiskTabEnter();
  };

  const inPanel = expanded && !props.paletteOpen;
  // Keep the same banner mounted across transitions so its countdown and full text survive.
  const banner = popStyle === "expand" || (inPanel && view !== "island") ? props.pop : null;
  const { diskVisibleRef } = props;
  useLayoutEffect(() => {
    diskVisibleRef.current = inPanel && !props.hidden && view === "island" && panelTab === "disk";
    return () => { diskVisibleRef.current = false; };
  }, [diskVisibleRef, inPanel, props.hidden, view, panelTab]);
  const pillPop = popStyle === "pill" ? props.pop : null;
  const urgentPop = pillPop?.kind === "error" || pillPop?.kind === "attention";
  const activeClipboardPill = !expanded && !urgentPop ? props.clipboardHint : null;
  const showCompactPop = !activeClipboardPill && pillPop;
  const paletteOpen = props.paletteOpen;
  const cbCardOpen = !paletteOpen && !!activeClipboardPill;

  const compact = !paletteOpen && !cbCardOpen && !expanded;
  const compactTarget = compact && showCompactPop ? showCompactPop.returnTarget : undefined;
  const hit = useHitRegions(paused, compact);
  const surface = paletteOpen ? "palette" : cbCardOpen ? "clipboard" : expanded ? view : "compact";
  useLayoutEffect(() => {
    const pill = compactRef.current;
    if (!pill || paused) return;
    const minW = minimalMode && !props.clipboardHint ? 68 : 132;
    const measure = () => {
      const width = Math.ceil(pill.getBoundingClientRect().width) + 2;
      setCompactW(Math.min(MAX_COMPACT_W, Math.max(minW, width)));
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(pill);
    return () => ro.disconnect();
  }, [minimalMode, !!props.clipboardHint, paused]);

  // The inner wrapper has the final panel width even during the outer spring.
  // Cache each surface height and measure before paint on first mount.
  useLayoutEffect(() => {
    const el = contentRef.current;
    if (!el || paused || surface === "compact") return;
    const measure = () => {
      const height = el.offsetHeight + 2;
      if (paletteOpen) setPaletteH(Math.max(120, height));
      else if (cbCardOpen) setCbCardH(Math.max(76, height));
      else setExpandedH(Math.max(COMPACT_H, height));
    };
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    return () => ro.disconnect();
  }, [surface, paletteOpen, cbCardOpen, activeClipboardPill?.id, paused]);

  useLayoutEffect(() => {
    if (!expanded || !focusAgents.current || panelTab !== "overview") return;
    focusAgents.current = false;
    const stack = hit.targets.current.island?.querySelector(".hub-stack");
    const summary = stack?.querySelector(".agent-summary");
    if (stack && summary) {
      stack.scrollTop += summary.getBoundingClientRect().top - stack.getBoundingClientRect().top;
    }
  }, [expanded, panelTab]);

  const renderExpandedContent = () =>
    view === "connect" ? (
      <ConnectView onBack={props.onBack} />
    ) : view === "settings" ? (
      <SettingsView
        desktop={props.desktop}
        onBack={props.onBack}
        trayTarget={props.trayTarget}
        section={settingsSection} ui={{search,setSearch,advanced,setAdvanced}}
        onSectionChange={setSettingsSection}
        notifyAccess={props.notifyAccess}
        notifyConfig={props.notifyConfig}
        notifyKnownApps={props.notifyKnownApps}
        focusStatus={props.focusStatus}
        updateMeta={props.updateMeta}
        updateState={props.updateState}
        clipboardConfig={props.clipboardConfig}
        selectionConfig={props.selectionConfig}
        paletteConfig={props.paletteConfig}
        onChangePopStyle={props.onChangePopStyle}
        onPreviewPop={props.onPreviewPop}
        onUpdateNotifyConfig={props.onUpdateNotifyConfig}
        onRefreshNotifyApps={props.onRefreshNotifyApps}
        onCheckForUpdate={props.onCheckForUpdate}
        onDismissUpdate={props.onDismissUpdate}
        onInstallUpdate={props.onInstallUpdate}
        onUpdateClipboardConfig={props.onUpdateClipboardConfig}
        onUpdateSelectionConfig={props.onUpdateSelectionConfig}
        onPreviewClipboardHint={props.onPreviewClipboardHint}
        onUpdatePaletteConfig={props.onUpdatePaletteConfig}
        onOpenPalettePreview={props.onOpenPalettePreview}
      />
    ) : (
      <ExpandedPanel
        showAllAgents={showAllAgents}
        onToggleAgents={() => setShowAllAgents(v => !v)}
        sessions={props.sessions}
        hub={props.hub}
        workflows={props.workflows}
        media={media}
        messages={props.messages}
        notifyConfig={props.notifyConfig}
        focusStatus={props.focusStatus}
        pop={popStyle === "pill" ? props.pop : null}
        clipboardHint={props.clipboardHint}
        clipboardPaused={props.clipboardPaused}
        clipboardBusyActionId={props.clipboardBusyActionId}
        clipboardQuickKeywords={props.clipboardConfig.utoolsQuickKeywords}
        position={positionAt(media, mediaAt, now)}
        now={now}
        pinned={props.pinned}
        realLaunch={realLaunch}
        minimalMode={minimalMode}
        showNetSpeedInPanel={showNetSpeedInPanel}
        tab={panelTab}
        query={wfQuery}
        diskScan={props.diskScan}
        diskScanning={props.diskScanning}
        diskIncludeDev={props.diskIncludeDev}
        diskScanError={props.diskScanError}
        diskBusy={props.diskBusy}
        diskPreview={props.diskPreview}
        diskResult={props.diskResult}
        diskActionError={props.diskActionError}
        diskSelectedIds={props.diskSelectedIds}
        diskRecycleDrives={props.diskRecycleDrives}
        diskAllowRecent={props.diskAllowRecent}
        systemStats={systemStats}
        trimBusy={props.trimBusy}
        quickCleanBusy={props.quickCleanBusy}
        highlightedTaskId={props.highlightedTaskId}
        onPopDismiss={props.onPopDismiss}
        onPopClick={props.onPopClick}
        onPopHoverChange={props.onPopHoverChange}
        onClipboardAction={props.onClipboardAction}
        onClipboardQuickUtools={props.onClipboardQuickUtools}
        onClipboardDismiss={props.onClipboardDismiss}
        onClipboardHoverChange={props.onClipboardHoverChange}
        onTogglePin={props.onTogglePin}
        onToggleRealLaunch={() => preferences.getState().toggle("realLaunch")}
        onToggleMinimalMode={() => preferences.getState().toggle("minimalMode")}
        onTabChange={handleTabChange}
        onQueryChange={setWfQuery}
        onControl={props.onControl}
        onMessageClick={props.onMessageClick}
        onMessageMarkRead={props.onMessageMarkRead}
        onCopyOtp={props.onCopyOtp}
        onJoinMeeting={props.onJoinMeeting}
        onClearSnooze={props.onClearSnooze}
        onMessageDismiss={props.onMessageDismiss}
        onMessageDismissGroup={props.onMessageDismissGroup}
        onMessageClearAll={props.onMessageClearAll}
        onConfirmHubTask={props.onConfirmHubTask}
        onReturnSession={props.onReturnSession}
        onReturnTask={props.onReturnTask}
        onDismissHubTask={props.onDismissHubTask}
        onClearDryRunTasks={props.onClearDryRunTasks}
        onLaunchWorkflow={props.onLaunchWorkflow}
        onOpenSettings={props.onOpenSettings}
        onDiskToggleIncludeDev={props.onDiskToggleIncludeDev}
        onDiskScan={props.onDiskScan}
        onDiskPreview={props.onDiskPreview}
        onDiskExecute={props.onDiskExecute}
        onDiskSelectedIdsChange={props.onDiskSelectedIdsChange}
        onDiskRecycleDrivesChange={props.onDiskRecycleDrivesChange}
        onDiskAllowRecentChange={props.onDiskAllowRecentChange}
        onDiskClearPreview={props.onDiskClearPreview}
        onDiskClearResult={props.onDiskClearResult}
        onDiskAnalyze={() => {
          const launched = props.onDiskAnalyze();
          if (launched) {
            setPanelTab("overview");
          } else {
            setWfQuery("磁盘");
            setPanelTab("workflows");
          }
        }}
        onTrimMemory={props.onTrimMemory}
        onQuickCleanCache={props.onQuickCleanCache}
        onLaunchTool={props.onLaunchTool}
      />
    );

  const renderClipboardCard = (hint: ClipboardHint) => (
    <ClipboardPill
      hint={hint}
      paused={props.clipboardPaused}
      busyActionId={props.clipboardBusyActionId}
      utoolsQuickKeywords={props.clipboardConfig.utoolsQuickKeywords}
      moreOpen={cbMoreOpen}
      onToggleMore={() => {
        setCbMoreOpen((v) => !v);
      }}
      onAction={props.onClipboardAction}
      onQuickUtools={props.onClipboardQuickUtools}
      onDismiss={props.onClipboardDismiss}
      onHoverChange={(h) => {
        props.onClipboardHoverChange(h);
      }}
      onExpand={props.onClipboardExpand}
    />
  );

  const renderPopPeek = (pop: Pop) => (
    <PopPeek
      pop={pop}
      now={now}
      paused={props.popPaused}
      waitingCount={props.waitingCount}
      compact={popCompact}
      onClick={props.onPopClick}
      onDismiss={props.onPopDismiss}
      onHoverChange={props.onPopHoverChange}
      onCopyOtp={props.onCopyOtp}
      onJoinMeeting={props.onJoinMeeting}
      onMarkRead={props.onMessageMarkRead}
    />
  );

  const compactContent =
    showCompactPop && popStyle === "pill" ? (
      <CompactPop
        pop={showCompactPop}
        now={now}
        minimalMode={minimalMode}
        standardShowClock={standardShowClock}
        minimalShowClock={minimalShowClock}
        tickerMode={tickerMode}
      />
    ) : (
      <CompactPill
        sessions={props.sessions}
        hub={props.hub}
        media={media}
        messages={props.messages}
        showNotifyBadge={props.notifyConfig.showBadgeInPill}
        systemStats={systemStats}
        now={now}
        minimalMode={minimalMode}
        standardShowClock={standardShowClock}
        minimalShowClock={minimalShowClock}
        showNetSpeedInPill={showNetSpeedInPill}
        netSpeedMode={netSpeedMode}
        tickerMode={tickerMode}
        pillMetricsConfig={pillMetricsConfig}
      />
    );

  const useMinimalCompact = minimalMode && !cbCardOpen;
  const peek = compact && props.peeking && !reducedMotion;
  const compactH = useMinimalCompact ? MINIMAL_H : COMPACT_H;
  const compactRadius = useMinimalCompact ? MINIMAL_RADIUS : COMPACT_H / 2;
  const width = paletteOpen
    ? PALETTE_W
    : cbCardOpen
      ? CB_CARD_W
        : expanded
          ? EXPANDED_W
          : compactW;
  const height = paletteOpen
    ? paletteH
    : cbCardOpen
      ? cbCardH
        : expanded
          ? expandedH
          : compactH;
  const radius = paletteOpen
    ? 20
    : cbCardOpen
      ? 24
        : expanded
          ? 26
          : compactRadius;
  const contentKey = paletteOpen
    ? "palette"
    : cbCardOpen && activeClipboardPill
      ? `cb-${activeClipboardPill.id}`
        : expanded
          ? `exp-${view}`
          : showCompactPop
            ? `pop-${useMinimalCompact ? "min" : "std"}`
            : `compact-${useMinimalCompact ? "min" : "std"}`;

  const renderPalette = () => (
    <CommandPalette
      workflows={props.workflows}
      context={props.paletteContext}
      query={paletteQuery}
      realLaunch={realLaunch}
      shortcutLabel={props.paletteConfig.shortcut || "Alt+I"}
      onQueryChange={setPaletteQuery}
      onClearContext={props.onPaletteClearContext}
      onExecute={props.onPaletteExecute}
      onClose={props.onPaletteClose}
    />
  );

  return (
    <TickerSurface.Provider value={paused ? "paused" : "active"}>
    <SpectrumEnabled.Provider value={props.desktop.prefs.liveSpectrum && !paused}>
    <div className="stage" data-motion={motionMode} data-paused={paused} style={{ visibility: props.hidden ? "hidden" : undefined }}>
      <div
        ref={compactRef}
        aria-hidden="true"
        className="measure"
        style={{ position: "absolute", visibility: "hidden", pointerEvents: "none", top: 0, left: -99999, display: "inline-block" }}
      >
        <TickerSurface.Provider value="measure">{compactContent}</TickerSurface.Provider>
      </div>
      <motion.div
        ref={hit.islandRef}
        onUpdate={hit.update}
        onAnimationComplete={hit.update}
        data-compact={compact}
        className={`island${paletteOpen ? " is-palette" : ""}${!paletteOpen && !expanded && !cbCardOpen && useMinimalCompact ? " is-minimal" : ""}${
          cbCardOpen
            ? " has-clipboard"
              : !paletteOpen && showCompactPop
                ? ` pop pop-${showCompactPop.kind}`
                : !paletteOpen && props.hub.pending.length > 0
                  ? " has-pending"
                  : ""
        }`}
        animate={{ width, height, borderRadius: radius, scale: peek ? 1.025 : 1 }}
        transition={reducedMotion ? { duration: 0 } : compact ? ISLAND_CLOSE : SPRING}
        role={compactTarget ? "button" : undefined}
        tabIndex={compactTarget ? 0 : undefined}
        aria-label={compactTarget ? sessionReturnActions[compactTarget].title : undefined}
        title={compactTarget ? sessionReturnActions[compactTarget].title : undefined}
        onKeyDown={compactTarget ? (e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            if (!e.repeat) props.onPopClick();
          }
        } : undefined}
        onClick={compactTarget ? (e) => {
          e.stopPropagation();
          if (e.detail <= 1) props.onPopClick();
        } : compact && !showCompactPop ? props.onOpenImmediately : undefined}
        onMouseEnter={() => {
          if (!isTauri) props.onHoverChange(true);
        }}
        onMouseLeave={() => {
          if (!isTauri) props.onHoverChange(false);
        }}
      >
        <div
          className="island-content"
          style={{
            width: paletteOpen
              ? PALETTE_W
              : cbCardOpen
                ? CB_CARD_W
                  : expanded
                    ? EXPANDED_W
                    : Math.max(0, compactW - 2),
          }}
        >
          <motion.div
            key={contentKey}
            ref={contentRef}
            initial={{ opacity: 0.92 }}
            animate={{ opacity: 1 }}
            transition={FADE_FAST}
            style={{ width: "100%" }}
          >
            {paletteOpen
              ? renderPalette()
              : cbCardOpen && activeClipboardPill
                ? renderClipboardCard(activeClipboardPill)
                  : expanded
                    ? renderExpandedContent()
                    : compactContent}
          </motion.div>
        </div>
      </motion.div>
      <Satellite
        buttonRef={hit.satelliteRef}
        onMotion={hit.update}
        enabled={props.desktop.prefs.dualIsland && compact && !showCompactPop && !props.hidden}
        width={compactW}
        size={compactH}
        sessions={props.sessions}
        hub={props.hub}
        media={media}
        onToggle={() => props.onControl("toggle")}
        onAgents={() => {
          focusAgents.current = true;
          setPanelTab("overview");
          setShowAllAgents(true);
          props.onTogglePin();
        }}
      />
      <AnimatePresence>
        {banner && (
          <motion.div
            key="notification"
            ref={hit.bannerRef}
            onUpdate={hit.update}
            onAnimationComplete={hit.update}
            className={`notification-banner${inPanel ? " in-panel" : ""}${popCompact ? " is-compact" : ""}`}
            style={{ width: banner.kind === "done" ? "fit-content" : popCompact ? POP_CARD_COMPACT_W : POP_CARD_W }}
            initial={{ opacity: 0, y: reducedMotion ? 0 : inPanel ? -8 : -42, scale: reducedMotion || inPanel ? 1 : 0.88 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: reducedMotion ? 0 : inPanel ? -8 : -24, scale: reducedMotion ? 1 : 0.95, transition: { duration: 0.15 } }}
            transition={reducedMotion ? FADE_FAST : BANNER_ENTER}
          >
            {renderPopPeek(banner)}
          </motion.div>
        )}
      </AnimatePresence>
    </div>
    </SpectrumEnabled.Provider>
    </TickerSurface.Provider>
  );
}
