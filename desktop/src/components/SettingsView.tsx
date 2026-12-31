import {
  type LucideIcon, Palette, Activity, Bell, Sparkles, Plug, SlidersHorizontal,
  Search, Power, ChevronRight, ChevronDown, ArrowLeft, Check, X,
} from "lucide-react";
import { useStore } from "zustand";
import { type MotionMode, preferences } from "../lib/stores";
import { SettingContext, SettingIcon, type SettingId } from "./SettingIcon";
import { Row, Toggle } from "./SettingRows";
import { DurationEditor } from "./SettingControls";
import { appearanceSettings } from "./appearanceSettings";
import { monitorSettings } from "./monitorSettings";
import { notificationSettings } from "./notificationSettings";
import { senseSettings } from "./senseSettings";
import { actionsSettings } from "./actionsSettings";
import { IntegrationList } from "./ConnectView";
import { UpdateHistory } from "./UpdateHistory";
import { systemSettings } from "./systemSettings";
import * as Tooltip from "@radix-ui/react-tooltip";
import * as Collapse from "@radix-ui/react-collapsible";
import { matches } from "../lib/settings";
import {
  changeApps,
  getAppNotifyPolicy,
  getNotifyAppMeta,
  isNotificationAllowed,
  isPriorityApp,
  setAppNotifyPolicy,
  togglePriorityApp,
} from "../lib/notifications";
import type { DesktopControls } from "../lib/useDesktop";
import {
  useLayoutEffect,
  useCallback,
  useEffect,
  useRef,
  useState,
} from "react";
import type {
  AppUpdateMeta,
  ClipboardHintKind,
  ClipboardWatchConfig,
  FocusSessionStatus,
  NetSpeedMode,
  NotifyConfig,
  NotifyKnownApp,
  PaletteConfig,
  PillMetricsConfig,
  PopDurationMode,
  PopStyle,
  SelectionWatchConfig,
  SensorStatus,
  TickerMode,
  UpdateState,
} from "../types";
import { tempSourceLabel } from "../lib/format";
import { isTauri, invoke, invokeResult } from "../lib/tauri";
import { SettingsIcon } from "./icons";

export type SettingsSection =
  | "appearance"
  | "notification"
  | "monitor"
  | "sense"
  | "actions"
  | "system";

const SECTION_TABS: ReadonlyArray<{ id: SettingsSection; label: string; icon: LucideIcon }> = [
  { id: "appearance", icon: Palette, label: "外观" },
  { id: "monitor", icon: Activity, label: "监控" },
  { id: "notification", icon: Bell, label: "通知" },
  { id: "sense", icon: Sparkles, label: "智能" },
  { id: "actions", icon: Plug, label: "集成" },
  { id: "system", icon: SlidersHorizontal, label: "系统" },
];

export interface SettingsProps {
  trayTarget?: { action: string } | null;
  desktop: DesktopControls;
  onBack: () => void;
  ui: {
    search: string;
    setSearch: (s: string) => void;
    advanced: boolean;
    setAdvanced: (v: boolean) => void;
  };
  section: SettingsSection;
  onSectionChange: (section: SettingsSection) => void;
  notifyAccess: boolean | null;
  notifyConfig: NotifyConfig;
  notifyKnownApps: NotifyKnownApp[];
  focusStatus: FocusSessionStatus;
  realLaunch: boolean;
  minimalMode: boolean;
  standardShowClock: boolean;
  minimalShowClock: boolean;
  showNetSpeedInPill: boolean;
  showNetSpeedInPanel: boolean;
  netSpeedMode: NetSpeedMode;
  motionMode: MotionMode;
  onChangeMotionMode: (mode: MotionMode) => void;
  tickerMode: TickerMode;
  popStyle: PopStyle;
  popCompact: boolean;
  popDurationMode: PopDurationMode;
  popDurationMs: number;
  updateMeta: AppUpdateMeta;
  updateState: UpdateState;
  pillMetricsConfig: PillMetricsConfig;
  clipboardConfig: ClipboardWatchConfig;
  selectionConfig: SelectionWatchConfig;
  paletteConfig: PaletteConfig;
  onToggleRealLaunch: () => void;
  onToggleMinimalMode: () => void;
  onToggleStandardShowClock: () => void;
  onToggleMinimalShowClock: () => void;
  onToggleShowNetSpeedInPill: () => void;
  onToggleShowNetSpeedInPanel: () => void;
  onChangeNetSpeedMode: (mode: NetSpeedMode) => void;
  onChangeTickerMode: (mode: TickerMode) => void;
  onChangePopStyle: (style: PopStyle) => void;
  onTogglePopCompact: () => void;
  onChangePopDurationMode: (mode: PopDurationMode) => void;
  onChangePopDurationMs: (ms: number) => void;
  onPreviewPop: (kind: "message" | "qq" | "done" | "progress") => void;
  onUpdateNotifyConfig: (patch: Partial<NotifyConfig>) => void;
  onRefreshNotifyApps: () => void;
  onCheckForUpdate: () => void;
  onDismissUpdate: (skip: boolean) => void;
  onInstallUpdate: () => void;
  onUpdatePillMetricsConfig: (patch: Partial<PillMetricsConfig>) => void;
  onUpdateClipboardConfig: (patch: Partial<ClipboardWatchConfig>) => void;
  onUpdateSelectionConfig: (patch: Partial<SelectionWatchConfig>) => void;
  onPreviewClipboardHint: (kind: ClipboardHintKind) => void;
  onUpdatePaletteConfig: (patch: Partial<PaletteConfig>) => void;
  onOpenPalettePreview: () => void;
}

function Group({
  title,
  action,
  children,
}: {
  title: string;
  action?: React.ReactNode;
  children: React.ReactNode;
}) {
  return (
    <section className="settings-group">
      {action ? (
        <div className="settings-group-head">
          <div className="settings-group-label">{title}</div>
          {action}
        </div>
      ) : (
        <div className="settings-group-label" style={{ paddingLeft: 4 }}>
          {title}
        </div>
      )}
      <div className="settings-card">{children}</div>
    </section>
  );
}

const detailTitles = { skills: "工作流与技能", apps: "应用管理", agent: "AI 代理", history: "更新历史" };
type Detail = keyof typeof detailTitles;

export type SettingExtras = {
  sensorHintText: string;
  sensorHintFull: string;
  sensorStatus: SensorStatus | null;
  summary: string;
  openNotificationSettings: () => void;
  quickDraft: string;
  setQuickDraft: (s: string) => void;
  keywordDraft: string;
  setKeywordDraft: (s: string) => void;
  autostart: boolean;
  toggleAutostart: (v: boolean) => void;
  openDetail: (detail: Detail) => void;
};
type Item = {
  id: SettingId;
  label: string;

  requires?: "minimal" | "pill" | "copy" | "selection" | "either" | "palette";
  half?: boolean;
  advanced?: boolean;
} & (
  | { type?: "custom"; render: (label: string) => React.ReactElement }
  | {
      type: "switch";
      hint: string;
      ariaLabel?: string;
      value: boolean;
      save: (v: boolean) => void;
    }
  | { type: "duration"; value: number; save: (ms: number) => void }
);
function renderItem(i: Item) {
  if (i.type === "switch")
    return (
      <Row label={i.label} hint={i.hint}>
        <Toggle label={i.ariaLabel ?? i.label} on={i.value} onChange={i.save} />
      </Row>
    );
  if (i.type === "duration")
    return (
      <Row
        label={i.label}
        stacked
        hint="复制与划词共用，悬停暂停倒计时"
      >
        <DurationEditor ms={i.value} save={i.save} />
      </Row>
    );
  return i.render(i.label);
}

export type SectionGroup = {
  section: SettingsSection;
  title: string;
  items: Item[];
  action?: React.ReactNode;
};
const builders = {
  appearance: appearanceSettings,
  monitor: monitorSettings,
  notification: notificationSettings,
  sense: senseSettings,
  actions: actionsSettings,
  system: systemSettings,
};
function useSettingsPreferences() {
  const state = useStore(preferences);
  return {
    ...state,
    onToggleRealLaunch: () => state.toggle("realLaunch"),
    onToggleMinimalMode: () => state.toggle("minimalMode"),
    onToggleStandardShowClock: () => state.toggle("standardShowClock"),
    onToggleMinimalShowClock: () => state.toggle("minimalShowClock"),
    onToggleShowNetSpeedInPill: () => state.toggle("showNetSpeedInPill"),
    onToggleShowNetSpeedInPanel: () => state.toggle("showNetSpeedInPanel"),
    onChangeMotionMode: (mode: MotionMode) => state.choose("motionMode", mode),
    onChangeTickerMode: (mode: TickerMode) => state.choose("tickerMode", mode),
    onChangeNetSpeedMode: (mode: NetSpeedMode) => state.choose("netSpeedMode", mode),
    onTogglePopCompact: () => state.toggle("popCompact"),
    onChangePopDurationMode: (mode: PopDurationMode) => state.choose("popDurationMode", mode),
    onChangePopDurationMs: state.setPopDurationMs,
    onUpdatePillMetricsConfig: state.metrics,
  };
}

export function SettingsView(input: Omit<SettingsProps, keyof ReturnType<typeof useSettingsPreferences>>) {
  const props: SettingsProps = { ...input, ...useSettingsPreferences() };
  const {
    onBack,
    section,
    onSectionChange,
    notifyConfig,
    notifyKnownApps,
    minimalMode,
    showNetSpeedInPill,
    updateMeta,
    clipboardConfig,
    selectionConfig,
    paletteConfig,
    onUpdateNotifyConfig,
    onRefreshNotifyApps,
    ui: { search, setSearch, advanced, setAdvanced },
  } = props;
  const [autostart, setAutostart] = useState(false);
  const [sensorStatus, setSensorStatus] = useState<SensorStatus | null>(null);
  const [quickDraft, setQuickDraft] = useState(
    (clipboardConfig.utoolsQuickKeywords ?? []).join(", "),
  );
  const [keywordDraft, setKeywordDraft] = useState("");

  useEffect(() => {
    setQuickDraft((clipboardConfig.utoolsQuickKeywords ?? []).join(", "));
  }, [clipboardConfig.utoolsQuickKeywords]);
  const scrollRef = useRef<HTMLDivElement>(null);
  const [scrollEdge, setScrollEdge] = useState({ top: false, bottom: false });

  const updateScrollEdge = useCallback(() => {
    const el = scrollRef.current;
    if (!el) return;
    const top = el.scrollTop > 2;
    const bottom = el.scrollTop + el.clientHeight < el.scrollHeight - 2;
    setScrollEdge((prev) =>
      prev.top === top && prev.bottom === bottom ? prev : { top, bottom },
    );
  }, []);

  const positions = useRef<Record<string, number>>({});
  const [detail, setDetail] = useState<Detail | null>(null);
  const [filter, setFilter] = useState("");
  function openDetail(next: Detail) {
    setFilter("");
    positions.current[next] = 0;
    setDetail(next);
  }
  useLayoutEffect(() => {
    if (!props.trayTarget) return;
    const { action } = props.trayTarget;
    setSearch("");
    setDetail(null);
    if (action === "connect" || action === "skills") {
      onSectionChange("actions");
      openDetail(action === "connect" ? "agent" : "skills");
    } else if (action === "update") {
      positions.current.system = 0;
      onSectionChange("system");
      if (scrollRef.current) scrollRef.current.scrollTop = 0;
    }
  }, [props.trayTarget]);
  const page = detail ?? (search ? "search" : section);
  useLayoutEffect(() => {
    const el = scrollRef.current;
    if (el) el.scrollTop = positions.current[page] ?? 0;
    updateScrollEdge();
  }, [page, updateScrollEdge]);
  useLayoutEffect(() => {
    updateScrollEdge();
  });
  useEffect(() => {
    const el = scrollRef.current;
    if (!el) return;
    updateScrollEdge();
    const ro = new ResizeObserver(updateScrollEdge);
    ro.observe(el);
    return () => ro.disconnect();
  }, [updateScrollEdge]);

  const openNotificationSettings = async () => {
    if (!isTauri) return;
    try {
      const m = await import("@tauri-apps/plugin-opener");
      await m.openUrl("ms-settings:notifications");
    } catch {
      /* ignore */
    }
  };

  useEffect(() => {
    if (!isTauri) {
      setSensorStatus({
        connected: true,
        source: "sensors",
        is_admin: true,
        pawnio_status: "running",
        task_registered: true,
        last_sample_at: null,
        last_error: null,
      });
      return;
    }
    import("@tauri-apps/plugin-autostart")
      .then((m) => m.isEnabled())
      .then((v) => setAutostart(!!v))
      .catch(() => {});
    invokeResult<SensorStatus>("get_sensor_status")
      .then((res) => {
        if (res.ok) setSensorStatus(res.data);
      })
      .catch(() => {});
  }, []);

  const toggleAutostart = async (v: boolean) => {
    setAutostart(v);
    if (!isTauri) return;
    try {
      const m = await import("@tauri-apps/plugin-autostart");
      if (v) await m.enable();
      else await m.disable();
    } catch {
      /* ignore */
    }
  };

  const sensorSourceShort = (source?: string | null) => {
    if (source === "sensors") return "内置采集";
    if (source === "lhm_http") return "HTTP 兜底";
    return tempSourceLabel(source);
  };

  const pawnioShort = (status?: string | null) => {
    if (!status) return "未知";
    const s = status.toLowerCase();
    if (s === "running") return "正常";
    if (s === "stopped") return "未运行";
    return status;
  };

  const sensorHintFull = sensorStatus
    ? `${tempSourceLabel(sensorStatus.source)} · PawnIO ${sensorStatus.pawnio_status || "未知"} · 计划任务${
        sensorStatus.task_registered === true
          ? "已注册"
          : sensorStatus.task_registered === false
            ? "未注册"
            : "未知"
      }${sensorStatus.is_admin === false ? "（非提权）" : ""}`
    : "内置 LibreHardwareMonitorLib 采集器（8085 HTTP 作为兜底）";

  const sensorHintText = sensorStatus
    ? `${sensorSourceShort(sensorStatus.source)} · PawnIO ${pawnioShort(sensorStatus.pawnio_status)} · 任务${
        sensorStatus.task_registered === true
          ? "已注册"
          : sensorStatus.task_registered === false
            ? "未注册"
            : "未知"
      }${sensorStatus.is_admin === false ? "（非提权）" : ""}`
    : "内置采集器（8085 HTTP 兜底）";

  const scrollClass = `settings-scroll${scrollEdge.top ? " can-scroll-top" : ""}${
    scrollEdge.bottom ? " can-scroll-bottom" : ""
  }`;

  const filtered = notifyKnownApps.filter((a) =>
    matchesApp(a, filter),
  );
  function matchesApp(a: NotifyKnownApp, q: string) {
    return (a.label + " " + a.appKey)
      .toLowerCase()
      .includes(q.trim().toLowerCase());
  }
  const enabled = (a: NotifyKnownApp) =>
    isNotificationAllowed({ app: a.label, aumid: a.appKey }, notifyConfig);
  const count = notifyKnownApps.filter(enabled).length;
  const summary =
    notifyConfig.mode === "all"
      ? "已屏蔽 " + (notifyKnownApps.length - count)
      : "已接收 " + count;
  const apps = detail === "apps" && (
    <Group title={"本机应用 · " + summary}>
      <div className="app-tools">
        <input
          className="settings-input"
          aria-label="搜索应用"
          placeholder="搜索应用"
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        />
        {(["all", "invert"] as const).map((action) => (
          <button
            key={action}
            disabled={!filtered.length}
            className="cb-demo-chip"
            onClick={() =>
              onUpdateNotifyConfig(changeApps(notifyConfig, filtered, action))
            }
          >
            {action === "all" ? "全选" : "反选"} ({filtered.length})
          </button>
        ))}
        <button className="cb-demo-chip" onClick={onRefreshNotifyApps}>
          刷新
        </button>
      </div>
      <div className="app-policy-list">
        {!filtered.length && (
          <div className="settings-empty-note">未找到应用，请刷新或调整搜索词</div>
        )}
        {filtered.map((a) => {
          const policy = getAppNotifyPolicy(a, notifyConfig);
          const priority = isPriorityApp({ app: a.label, aumid: a.appKey }, notifyConfig);
          const isAutoAi =
            notifyConfig.mode === "ai" &&
            getNotifyAppMeta(a.label, a.appKey).isAi;
          return (
            <div key={a.appKey} className="app-policy-row" title={a.appKey}>
              <div className="app-policy-name">
                <span>{a.label}</span>
                {isAutoAi ? <span className="app-policy-tag">自动</span> : null}
              </div>
              <div className="app-policy-controls">
                <div className="seg-group app-policy-seg" role="group" aria-label={`${a.label} 通知策略`}>
                  {(
                    [
                      { id: "popup", label: "弹出" },
                      { id: "inbox", label: "仅入面板" },
                      { id: "block", label: "屏蔽" },
                    ] as const
                  ).map((opt) => (
                    <button
                      key={opt.id}
                      type="button"
                      className={`seg-btn${policy === opt.id ? " is-active" : ""}`}
                      onClick={() =>
                        onUpdateNotifyConfig(setAppNotifyPolicy(notifyConfig, a, opt.id))
                      }
                    >
                      {opt.label}
                    </button>
                  ))}
                </div>
                {policy === "popup" && (
                  <button
                    type="button"
                    className={`cb-demo-chip app-priority-btn${priority ? " is-active" : ""}`}
                    aria-pressed={priority}
                    title="优先应用：专注会话或限时静音期间仍允许弹窗"
                    onClick={() =>
                      onUpdateNotifyConfig(togglePriorityApp(notifyConfig, a.appKey))
                    }
                  >
                    {priority ? "★ 优先" : "优先"}
                  </button>
                )}
              </div>
            </div>
          );
        })}
      </div>
    </Group>
  );
  const query = search.trim();
  const extras = {
    sensorHintText,
    sensorHintFull,
    sensorStatus,
    summary,
    openNotificationSettings,
    quickDraft,
    setQuickDraft,
    keywordDraft,
    setKeywordDraft,
    autostart,
    toggleAutostart,
    openDetail,
  };
  const groups = SECTION_TABS.filter(
    (tab) => query || section === tab.id,
  ).flatMap((tab) => builders[tab.id](props, extras));
  const active: Record<string, boolean> = {
    minimal: minimalMode,
    pill: showNetSpeedInPill,
    copy: clipboardConfig.enabled,
    selection: selectionConfig.enabled,
    either: clipboardConfig.enabled || selectionConfig.enabled,
    palette: paletteConfig.enabled,
  };
  const needed = new Set(
    groups.flatMap((g) =>
      g.items
        .filter((i) =>
          matches(
            i.label,
            query,
            SECTION_TABS.find((t) => t.id === g.section)?.label +
              " · " +
              g.title,
          ),
        )
        .map((i) => i.requires),
    ),
  );
  const results = groups.flatMap((g) => {
    if (!query && section !== g.section) return [];
    const title = query
      ? SECTION_TABS.find((t) => t.id === g.section)?.label + " · " + g.title
      : g.title;
    const found = g.items.filter((i) => matches(i.label, query, title));

    const items = g.items.filter(
      (i) =>
        found.includes(i) ||
        [...needed].some((key) => key === i.id) ||
        (needed.has("either") && ["copy", "selection"].includes(i.id)),
    );
    if (
      !items.length ||
      (!query && items.every((i) => i.requires && !active[i.requires]))
    )
      return [];
    return [
      <Group key={g.title} title={title} action={g.action}>
        <div className="setting-grid">
          {items.map((i) => {
            const unavailable = i.requires && !active[i.requires];
            if (unavailable && !query) return null;
            const parent =
              i.requires === "either"
                ? "复制建议或划词建议"
                : g.items.find((p) => p.id === i.requires)?.label;
            return (
              <SettingContext.Provider key={i.id} value={i.id}>
                <div className={i.half ? "half" : "whole"}>
                  {unavailable ? (
                    <div className="settings-row">
                      <SettingIcon />{i.label} · 请先开启{parent}
                    </div>
                  ) : i.advanced && !query ? (
                    <Collapse.Root open={advanced} onOpenChange={setAdvanced}>
                      <Collapse.Trigger className="settings-link-btn advanced">
                        {advanced ? <ChevronDown size={13} aria-hidden /> : <ChevronRight size={13} aria-hidden />} 高级选项
                      </Collapse.Trigger>
                      <Collapse.Content>{renderItem(i)}</Collapse.Content>
                    </Collapse.Root>
                  ) : (
                    renderItem(i)
                  )}
                </div>
              </SettingContext.Provider>
            );
          })}
        </div>
      </Group>,
    ];
  });
  const back = useCallback(() => {
    if (detail) setDetail(null);
    else if (search) setSearch("");
    else onBack();
  }, [detail, search, setSearch, onBack]);

  // Opening a detail unmounts the trigger, so focus can be on document.body.
  useEffect(() => {
    if (!detail && !search) return;
    const handleEscape = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented || event.isComposing) return;
      event.preventDefault();
      event.stopPropagation();
      back();
    };
    document.addEventListener("keydown", handleEscape);
    return () => document.removeEventListener("keydown", handleEscape);
  }, [back, detail, search]);

  return (
    <div
      className="panel settings-view"
      onClick={(e) => e.stopPropagation()}
      style={{ width: "100%" }}
    >
      <div className="settings-head">
        <div className="view-head">
          <div className="panel-title">
            <SettingsIcon size={14} />
            {detail ? detailTitles[detail] : "设置"}
          </div>

          {(!detail || detail === "history") && (
            <label className="setting-search">
              <Search size={13} aria-hidden="true" />
              <input
                className="settings-input"
                type="search"
                placeholder={detail ? "版本号或更新内容" : "搜索设置"}
                aria-label={detail ? "搜索更新历史" : "搜索设置"}
                value={detail ? filter : search}
                onChange={(e) => {
                  if (detail) {
                    setFilter(e.target.value);
                    if (scrollRef.current) scrollRef.current.scrollTop = 0;
                  } else setSearch(e.target.value);
                }}
              />
            </label>
          )}
          <button type="button" className="settings-done-btn" onClick={back}>
            {detail ? <ArrowLeft size={13} aria-hidden /> : search ? <X size={13} aria-hidden /> : <Check size={13} aria-hidden />}
            {detail ? "返回" : search ? "清除" : "完成"}
          </button>
        </div>
        {!detail && <div className="settings-tabs" role="tablist" aria-label="设置分类">
          {SECTION_TABS.map((tab, index) => (
            <button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={section === tab.id}
              tabIndex={section === tab.id ? 0 : -1}
              onKeyDown={(e) => {
                const n = SECTION_TABS.length;
                const next = e.key === "Home" ? 0 : e.key === "End" ? n - 1
                  : e.key === "ArrowLeft" ? (index + n - 1) % n
                  : e.key === "ArrowRight" ? (index + 1) % n : null;
                if (next === null) return;
                e.preventDefault();
                e.stopPropagation();
                const button = e.currentTarget.parentElement?.querySelectorAll("button")[next];
                button?.focus();
                button?.click();
              }}
              className={`settings-tab${section === tab.id ? " active" : ""}`}
              onClick={(e) => {
                e.stopPropagation();
                setSearch("");
                onSectionChange(tab.id);
              }}
            >
              <tab.icon size={14} aria-hidden="true" />
              {tab.label}
            </button>
          ))}
        </div>}
      </div>

      <Tooltip.Provider delayDuration={300}>
        <div
          ref={scrollRef}
          className={scrollClass}
          onScroll={(e) => {
            positions.current[page] = e.currentTarget.scrollTop;
            updateScrollEdge();
          }}
        >
          {detail === "history" ? (
            <UpdateHistory filter={filter} current={updateMeta.version} />
          ) : detail === "agent" || detail === "skills" ? (
            <Group title={detail === "agent" ? "本地会话监听" : "本机技能"}>
              <IntegrationList skills={detail === "skills"} />
            </Group>
          ) : detail === "apps" ? (
            apps
          ) : results.length ? (
            results
          ) : (
            <div className="settings-row">未找到匹配的设置</div>
          )}
        </div>
      </Tooltip.Provider>
      <div className="settings-foot">
        <div className="settings-about">
          <span className="settings-about-name">灵动岛</span>
          <button type="button" className="settings-ver-badge" title="查看更新历史"
            aria-label={"查看更新历史，当前版本 " + updateMeta.version}
            disabled={!!detail} onClick={() => openDetail("history")}>v{updateMeta.version}</button>
          <span className="settings-about-sub">Windows 桌面效率悬浮岛</span>
        </div>
        <button
          type="button"
          className="settings-quit-btn"
          onClick={(e) => {
            e.stopPropagation();
            invoke("quit_app");
          }}
        >
          <Power size={12} aria-hidden /> 退出
        </button>
      </div>
    </div>
  );
}
