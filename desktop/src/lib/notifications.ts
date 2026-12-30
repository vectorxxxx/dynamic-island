import type { NotifyConfig, NotifyKnownApp, SysMessage } from "../types";

export type NotifyAppTone =
  | "ai"
  | "qq"
  | "wechat"
  | "wecom"
  | "feishu"
  | "dingtalk"
  | "default";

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
}

export const NOTIFY_POLICY_VERSION = 3;

export const DEFAULT_NOTIFY_CONFIG: NotifyConfig = {
  mode: "ai",
  allowedApps: [],
  mutedApps: [],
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

export function aggregateMessages(messages: SysMessage[]): MessageGroup[] {
  const map = new Map<string, MessageGroup>();
  for (const m of messages) {
    const appKey = getMsgAppKey(m);
    const meta = getNotifyAppMeta(m.app, m.aumid);
    const itemCount = m.count ?? 1;
    const existing = map.get(appKey);
    if (existing) {
      existing.items.push(m);
      existing.totalCount += itemCount;
      if (m.ts > existing.latestTs) existing.latestTs = m.ts;
    } else {
      map.set(appKey, {
        appKey,
        appLabel: meta.label,
        meta,
        items: [m],
        latestTs: m.ts,
        totalCount: itemCount,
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
  const groups = aggregateMessages(messages);
  const total = groups.reduce((sum, g) => sum + g.totalCount, 0);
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
  const summary = groups.map((g) => `${g.appLabel} ${g.totalCount}`).join(" / ");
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
