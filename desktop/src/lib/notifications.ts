import type { FocusSessionStatus, NotifyConfig, NotifyKnownApp, SysMessage } from "../types";

export type NotifyAppTone =
  | "ai"
  | "qq"
  | "wechat"
  | "wecom"
  | "feishu"
  | "dingtalk"
  | "default";

export type NotifyDelivery = "popup" | "inbox" | "block";
export type NotifyAppPolicy = "popup" | "inbox" | "block";

export interface NotifyEvalContext {
  focusActive?: boolean;
  now?: number;
}

export interface NotifyQuickMeeting {
  url: string;
  label: string;
}

export interface NotifyQuickActions {
  otpCode: string | null;
  meeting: NotifyQuickMeeting | null;
}

export interface NotifyAppMeta {
  id: NotifyAppTone;
  label: string;
  monogram: string | null;
  tone: NotifyAppTone;
  isChat: boolean;
  /** Widely known AI-native apps/tools allowed automatically in `ai` mode. */
  isAi: boolean;
}

export interface MessageGroup {
  appKey: string;
  appLabel: string;
  meta: NotifyAppMeta;
  items: SysMessage[];
  latestTs: number;
  totalCount: number;
  unreadCount: number;
}

export const NOTIFY_POLICY_VERSION = 3;

export const DEFAULT_NOTIFY_CONFIG: NotifyConfig = {
  mode: "ai",
  allowedApps: [],
  mutedApps: [],
  silentApps: [],
  priorityApps: [],
  silentKeywords: [],
  followWindowsFocus: true,
  snoozeUntil: null,
  showBadgeInPill: true,
  policyVersion: NOTIFY_POLICY_VERSION,
};

const AI_APP_PATTERNS: ReadonlyArray<{ match: string; label?: string; monogram?: string }> = [
  { match: "antigravity", label: "Antigravity", monogram: "A" },
  { match: "codex", label: "Codex", monogram: "C" },
  { match: "chatgpt", label: "ChatGPT", monogram: "G" },
  { match: "openai", label: "OpenAI", monogram: "O" },
  { match: "claude", label: "Claude", monogram: "C" },
  { match: "anthropic", label: "Anthropic", monogram: "A" },
  { match: "gemini", label: "Gemini", monogram: "G" },
  { match: "cursor", label: "Cursor", monogram: "C" },
  { match: "windsurf", label: "Windsurf", monogram: "W" },
  { match: "trae", label: "Trae", monogram: "T" },
  { match: "kiro", label: "Kiro", monogram: "K" },
  { match: "cline", label: "Cline", monogram: "C" },
  { match: "copilot", label: "Copilot", monogram: "C" },
  { match: "deepseek", label: "DeepSeek", monogram: "D" },
  { match: "kimi", label: "Kimi", monogram: "K" },
  { match: "qwen", label: "Qwen", monogram: "Q" },
  { match: "通义", label: "通义" },
  { match: "doubao", label: "豆包", monogram: "豆" },
  { match: "豆包", label: "豆包", monogram: "豆" },
  { match: "元宝", label: "元宝", monogram: "元" },
  { match: "hunyuan", label: "混元", monogram: "混" },
  { match: "perplexity", label: "Perplexity", monogram: "P" },
  { match: "poe", label: "Poe", monogram: "P" },
  { match: "cherry", label: "Cherry Studio", monogram: "C" },
  { match: "chatbox", label: "Chatbox", monogram: "C" },
  { match: "ollama", label: "Ollama", monogram: "O" },
  { match: "lm studio", label: "LM Studio", monogram: "L" },
  { match: "dify", label: "Dify", monogram: "D" },
  { match: "n8n", label: "n8n", monogram: "N" },
  { match: "zed", label: "Zed", monogram: "Z" },
];

export function getMsgAppKey(m: Pick<SysMessage, "app" | "aumid">): string {
  return (m.aumid?.trim() || m.app?.trim() || "system").toLowerCase();
}

export function getNotifyAppMeta(app?: string, aumid?: string): NotifyAppMeta {
  const rawApp = (app || "").trim();
  const rawAumid = (aumid || "").trim();
  const appLower = rawApp.toLowerCase();
  const aumidLower = rawAumid.toLowerCase();
  const combined = `${appLower} ${aumidLower}`;

  if (
    aumidLower === "qq" ||
    /\bqq\b/.test(appLower) ||
    appLower.startsWith("qq") ||
    combined.includes("tencent.qq") ||
    combined.includes("qqnt")
  ) {
    return { id: "qq", label: "QQ", monogram: "Q", tone: "qq", isChat: true, isAi: false };
  }

  if (/\btim\b/.test(appLower) || combined.includes("tencent.tim")) {
    return { id: "qq", label: "TIM", monogram: "T", tone: "qq", isChat: true, isAi: false };
  }

  if (
    combined.includes("企业微信") ||
    combined.includes("wecom") ||
    combined.includes("wxwork")
  ) {
    return { id: "wecom", label: "企业微信", monogram: "企", tone: "wecom", isChat: true, isAi: false };
  }

  if (
    combined.includes("微信") ||
    combined.includes("wechat") ||
    combined.includes("weixin")
  ) {
    return { id: "wechat", label: "微信", monogram: "微", tone: "wechat", isChat: true, isAi: false };
  }

  if (
    combined.includes("飞书") ||
    combined.includes("feishu") ||
    combined.includes("lark")
  ) {
    return { id: "feishu", label: "飞书", monogram: "飞", tone: "feishu", isChat: true, isAi: false };
  }

  if (combined.includes("钉钉") || combined.includes("dingtalk")) {
    return { id: "dingtalk", label: "钉钉", monogram: "钉", tone: "dingtalk", isChat: true, isAi: false };
  }

  for (const item of AI_APP_PATTERNS) {
    const matched =
      item.match.length <= 3
        ? new RegExp(`\\b${item.match}\\b`).test(combined)
        : combined.includes(item.match);
    if (matched) {
      const label = rawApp || item.label || "AI";
      const first = Array.from(label)[0] ?? null;
      const monogram =
        item.monogram ?? (first ? (/^[a-z]$/i.test(first) ? first.toUpperCase() : first) : null);
      return {
        id: "ai",
        label,
        monogram,
        tone: "ai",
        isChat: false,
        isAi: true,
      };
    }
  }

  const label = rawApp || "系统通知";
  const first = label !== "系统通知" ? Array.from(label)[0] ?? null : null;
  const monogram = first ? (/^[a-z]$/i.test(first) ? first.toUpperCase() : first) : null;

  return {
    id: "default",
    label,
    monogram,
    tone: "default",
    isChat: false,
    isAi: false,
  };
}

export function isNotificationAllowed(
  m: Pick<SysMessage, "app" | "aumid">,
  cfg: NotifyConfig
): boolean {
  const key = getMsgAppKey(m);
  if (cfg.mutedApps.some((k) => k.toLowerCase() === key)) {
    return false;
  }
  const inAllowList = (cfg.allowedApps || []).some((k) => k.toLowerCase() === key);
  const meta = getNotifyAppMeta(m.app, m.aumid);
  if (cfg.mode === "ai") {
    return meta.isAi || inAllowList;
  }
  if (cfg.mode === "selected") {
    return inAllowList;
  }
  if (cfg.mode === "chat") {
    return meta.isChat || inAllowList;
  }
  return true;
}

export function mergeKnownNotifyApps(
  prev: NotifyKnownApp[],
  discovered: NotifyKnownApp[]
): NotifyKnownApp[] {
  const map = new Map<string, NotifyKnownApp>();
  for (const item of [...prev, ...discovered]) {
    const appKey = (item.appKey || "").trim().toLowerCase();
    if (!appKey) continue;
    const label = (item.label || "").trim() || appKey;
    const existing = map.get(appKey);
    if (!existing || (existing.label === existing.appKey && label !== appKey)) {
      map.set(appKey, { appKey, label });
    }
  }
  return [...map.values()].sort((a, b) => a.label.localeCompare(b.label, "zh-CN")).slice(0, 80);
}

export function recordKnownNotifyApp(
  prev: NotifyKnownApp[],
  m: Pick<SysMessage, "app" | "aumid">
): NotifyKnownApp[] {
  const appKey = getMsgAppKey(m);
  const meta = getNotifyAppMeta(m.app, m.aumid);
  const label = meta.label;
  const existingIdx = prev.findIndex((item) => item.appKey === appKey);
  if (existingIdx === 0 && prev[0].label === label) {
    return prev;
  }
  const next: NotifyKnownApp[] = [
    { appKey, label },
    ...prev.filter((item) => item.appKey !== appKey),
  ];
  return next.slice(0, 80);
}

export function formatNotifyHeading(
  m: Pick<SysMessage, "app" | "aumid" | "title">
): { appLabel: string; detailTitle: string | null; meta: NotifyAppMeta } {
  const meta = getNotifyAppMeta(m.app, m.aumid);
  const rawTitle = (m.title || "").trim();
  const rawApp = (m.app || "").trim();
  const isDuplicate =
    !rawTitle ||
    rawTitle.toLowerCase() === meta.label.toLowerCase() ||
    (rawApp.length > 0 && rawTitle.toLowerCase() === rawApp.toLowerCase());

  return {
    appLabel: meta.label,
    detailTitle: isDuplicate ? null : rawTitle,
    meta,
  };
}

export function isNotifySnoozed(cfg: NotifyConfig, now = Date.now()): boolean {
  return typeof cfg.snoozeUntil === "number" && Number.isFinite(cfg.snoozeUntil) && cfg.snoozeUntil > now;
}

export function isFocusSilencing(
  cfg: NotifyConfig,
  focus: FocusSessionStatus | null | undefined,
  now = Date.now()
): boolean {
  if (isNotifySnoozed(cfg, now)) return true;
  return cfg.followWindowsFocus !== false && Boolean(focus?.supported && focus?.active);
}

export function isPriorityApp(
  m: Pick<SysMessage, "app" | "aumid">,
  cfg: NotifyConfig
): boolean {
  const key = getMsgAppKey(m);
  return (cfg.priorityApps || []).some((k) => k.toLowerCase() === key);
}

export function isSilentApp(
  m: Pick<SysMessage, "app" | "aumid">,
  cfg: NotifyConfig
): boolean {
  const key = getMsgAppKey(m);
  return (cfg.silentApps || []).some((k) => k.toLowerCase() === key);
}

export function matchesSilentKeyword(
  m: Pick<SysMessage, "title" | "body">,
  cfg: NotifyConfig
): boolean {
  const keywords = (cfg.silentKeywords || [])
    .map((k) => k.trim().toLowerCase())
    .filter((k) => k.length > 0);
  if (keywords.length === 0) return false;
  const haystack = `${m.title || ""}\n${m.body || ""}`.toLowerCase();
  return keywords.some((kw) => haystack.includes(kw));
}

export function evaluateNotification(
  m: Pick<SysMessage, "app" | "aumid" | "title" | "body">,
  cfg: NotifyConfig,
  ctx: NotifyEvalContext = {}
): NotifyDelivery {
  if (!isNotificationAllowed(m, cfg)) {
    return "block";
  }
  if (isSilentApp(m, cfg) || matchesSilentKeyword(m, cfg)) {
    return "inbox";
  }
  const now = ctx.now ?? Date.now();
  const quietMode =
    isNotifySnoozed(cfg, now) ||
    (cfg.followWindowsFocus !== false && Boolean(ctx.focusActive));
  if (quietMode && !isPriorityApp(m, cfg)) {
    return "inbox";
  }
  return "popup";
}

export function getAppNotifyPolicy(
  app: NotifyKnownApp,
  cfg: NotifyConfig
): NotifyAppPolicy {
  const sample = { app: app.label, aumid: app.appKey };
  if (!isNotificationAllowed(sample, cfg)) return "block";
  if (isSilentApp(sample, cfg)) return "inbox";
  return "popup";
}

export function setAppNotifyPolicy(
  cfg: NotifyConfig,
  app: NotifyKnownApp,
  policy: NotifyAppPolicy
): Partial<NotifyConfig> {
  const key = app.appKey.toLowerCase();
  const allowed = new Set((cfg.allowedApps || []).map((k) => k.toLowerCase()));
  const muted = new Set((cfg.mutedApps || []).map((k) => k.toLowerCase()));
  const silent = new Set((cfg.silentApps || []).map((k) => k.toLowerCase()));
  const priority = new Set((cfg.priorityApps || []).map((k) => k.toLowerCase()));
  const meta = getNotifyAppMeta(app.label, app.appKey);
  const auto =
    cfg.mode === "all" ||
    (cfg.mode === "ai" && meta.isAi) ||
    (cfg.mode === "chat" && meta.isChat);

  if (policy === "block") {
    silent.delete(key);
    priority.delete(key);
    if (auto) muted.add(key);
    else allowed.delete(key);
  } else {
    muted.delete(key);
    if (!auto) allowed.add(key);
    if (policy === "inbox") {
      silent.add(key);
      priority.delete(key);
    } else {
      silent.delete(key);
    }
  }

  return {
    allowedApps: [...allowed],
    mutedApps: [...muted],
    silentApps: [...silent],
    priorityApps: [...priority],
  };
}

export function togglePriorityApp(
  cfg: NotifyConfig,
  appKey: string
): Partial<NotifyConfig> {
  const key = appKey.toLowerCase();
  const priority = new Set((cfg.priorityApps || []).map((k) => k.toLowerCase()));
  const silent = new Set((cfg.silentApps || []).map((k) => k.toLowerCase()));
  if (priority.has(key)) {
    priority.delete(key);
  } else {
    priority.add(key);
    silent.delete(key);
  }
  return {
    priorityApps: [...priority],
    silentApps: [...silent],
  };
}

const OTP_CONTEXT_RE =
  /(验证码|校验码|动态码|登录码|安全码|确认码|短信码|一次性密码|verification\s*code|security\s*code|passcode|auth\s*code|one[-\s]?time|\botp\b)/i;
const OTP_EXCLUDE_PREFIX_RE =
  /(订单号?|单号|运单号?|快递单号?|流水号|编号|交易号|工单号?|金额|余额|尾号|手机尾号|第|满|减|共|￥|¥|\$|RMB|CNY)\s*[:：#]?\s*$/i;
const OTP_EXCLUDE_SUFFIX_RE = /^\s*(元|块|分|秒|分钟|小时|天|件|条|人|次|%|折|GB|MB|KB)/i;

export function extractOtpCode(text: string): string | null {
  if (!text || !OTP_CONTEXT_RE.test(text)) return null;
  const candidates = new Set<string>();
  const re = /(?<![A-Za-z0-9])(\d{4,8})(?![A-Za-z0-9])/g;
  let match: RegExpExecArray | null;
  while ((match = re.exec(text)) !== null) {
    const code = match[1];
    const start = match.index;
    const end = start + code.length;
    const before = text.slice(Math.max(0, start - 16), start);
    const after = text.slice(end, Math.min(text.length, end + 8));
    if (OTP_EXCLUDE_PREFIX_RE.test(before)) continue;
    if (OTP_EXCLUDE_SUFFIX_RE.test(after)) continue;
    // Skip obvious years like 2024 / 2025 / 2026 when followed by date separator
    if (/^(19|20)\d{2}$/.test(code) && /^\s*[-/.年]/.test(after)) continue;
    candidates.add(code);
  }
  return candidates.size === 1 ? [...candidates][0] : null;
}

const MEETING_HOSTS: ReadonlyArray<{ suffix: string; label: string }> = [
  { suffix: "meeting.tencent.com", label: "腾讯会议" },
  { suffix: "voovmeeting.com", label: "VooV 会议" },
  { suffix: "vc.feishu.cn", label: "飞书会议" },
  { suffix: "meetings.feishu.cn", label: "飞书会议" },
  { suffix: "vc.larksuite.com", label: "Lark 会议" },
  { suffix: "meeting.dingtalk.com", label: "钉钉会议" },
  { suffix: "meeting.work.weixin.qq.com", label: "企微会议" },
  { suffix: "teams.microsoft.com", label: "Teams" },
  { suffix: "teams.live.com", label: "Teams" },
  { suffix: "zoom.us", label: "Zoom" },
  { suffix: "meet.google.com", label: "Google Meet" },
  { suffix: "webex.com", label: "Webex" },
];

export function extractMeetingLink(text: string): NotifyQuickMeeting | null {
  if (!text) return null;
  const matches = text.match(/https:\/\/[^\s<>"'`）)】》」]+/gi);
  if (!matches) return null;
  for (const raw of matches) {
    const cleaned = raw.replace(/[.,;:!?，。；：！？]+$/, "");
    let parsed: URL;
    try {
      parsed = new URL(cleaned);
    } catch {
      continue;
    }
    if (parsed.protocol !== "https:") continue;
    const host = parsed.hostname.toLowerCase();
    const matched = MEETING_HOSTS.find(
      (item) => host === item.suffix || host.endsWith(`.${item.suffix}`)
    );
    if (matched) {
      return { url: parsed.toString(), label: matched.label };
    }
  }
  return null;
}

export function extractNotifyQuickActions(
  m: Pick<SysMessage, "title" | "body">
): NotifyQuickActions {
  const combined = `${m.title || ""}\n${m.body || ""}`.trim();
  return {
    otpCode: extractOtpCode(combined),
    meeting: extractMeetingLink(combined),
  };
}

export function aggregateMessages(messages: SysMessage[]): MessageGroup[] {
  const map = new Map<string, MessageGroup>();
  for (const m of messages) {
    const appKey = getMsgAppKey(m);
    const meta = getNotifyAppMeta(m.app, m.aumid);
    const itemCount = m.count ?? 1;
    const unreadInc = m.read ? 0 : itemCount;
    const existing = map.get(appKey);
    if (existing) {
      existing.items.push(m);
      existing.totalCount += itemCount;
      existing.unreadCount += unreadInc;
      if (m.ts > existing.latestTs) existing.latestTs = m.ts;
    } else {
      map.set(appKey, {
        appKey,
        appLabel: meta.label,
        meta,
        items: [m],
        latestTs: m.ts,
        totalCount: itemCount,
        unreadCount: unreadInc,
      });
    }
  }
  return [...map.values()]
    .map((g) => ({
      ...g,
      items: [...g.items].sort((a, b) => b.ts - a.ts),
    }))
    .sort((a, b) => b.latestTs - a.latestTs);
}

export function getPillNotifySummary(
  messages: SysMessage[]
): { label: string; tone: NotifyAppTone; count: number; title: string } | null {
  if (!messages.length) return null;
  const groups = aggregateMessages(messages).filter((g) => g.unreadCount > 0);
  const total = groups.reduce((sum, g) => sum + g.unreadCount, 0);
  if (total <= 0) return null;
  if (groups.length === 1) {
    const only = groups[0];
    const shortLabel = only.meta.id === "wecom" ? "企微" : only.appLabel;
    return {
      label: `${shortLabel} ${total}`,
      tone: only.meta.tone,
      count: total,
      title: `${only.appLabel} · ${total} 条未读通知`,
    };
  }
  const summary = groups.map((g) => `${g.appLabel} ${g.unreadCount}`).join(" / ");
  return {
    label: `消息 ${total}`,
    tone: "default",
    count: total,
    title: `聚合通知：${summary}`,
  };
}

// Only edit the filtered set. Automatically included apps use the mute list.
export function changeApps(cfg: NotifyConfig, apps: NotifyKnownApp[], action: "all" | "invert") {
  const allowed = new Set(cfg.allowedApps.map(k => k.toLowerCase()))
  const muted = new Set(cfg.mutedApps.map(k => k.toLowerCase()))
  for (const {label, appKey} of apps) {
    const key = appKey.toLowerCase()
    const meta = getNotifyAppMeta(label, appKey)
    const auto = cfg.mode === "all" || (cfg.mode === "ai" && meta.isAi) || (cfg.mode === "chat" && meta.isChat)
    const enable = action === "all" || !isNotificationAllowed({app: label, aumid: appKey}, cfg)
    if (enable) muted.delete(key)
    else if (auto) muted.add(key)
    if (!auto) {
      if (enable) allowed.add(key)
      else allowed.delete(key)
    }
  }
  return {allowedApps: [...allowed], mutedApps: [...muted]}
}
