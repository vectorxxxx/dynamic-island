import type { Pop, PopDurationMode } from "../types";

export const POP_DURATION_MIN_MS = 1;
export const POP_DURATION_MAX_MS = 30000;
export const POP_DURATION_DEFAULT_MS = 5000;

export function resolvePopDurationMs(
  p: Pick<Pop, "kind" | "title" | "text">,
  mode: PopDurationMode = "auto",
  customMs = POP_DURATION_DEFAULT_MS,
): number {
  if (mode === "custom") {
    const ms = Number.isFinite(customMs) && customMs > 0 ? Math.round(customMs) : POP_DURATION_DEFAULT_MS;
    return Math.min(POP_DURATION_MAX_MS, Math.max(POP_DURATION_MIN_MS, ms));
  }
  const textLen = p.text?.length ?? 0;
  const titleLen = p.title?.length ?? 0;
  if (p.kind === "done") return Math.min(3600, Math.max(2400, 2200 + textLen * 38));
  if (p.kind === "error") return Math.min(10000, Math.max(7000, 6200 + textLen * 85));
  if (p.kind === "message") return Math.min(6800, Math.max(4600, 3800 + (titleLen + textLen) * 55));
  return Math.min(6400, Math.max(4600, 3900 + textLen * 70));
}

// Islet renderer/notch.js uses a bounded backlog. Keep the visible entry
// stable and apply that limit to the waiting list even when the island is visible.
const MAX_WAITING = 5;
const urgent = (p: Pop) => p.kind === "attention" || p.kind === "error";

export function messageProgress(text: string): number | undefined {
  const match = text.match(/(?:进度|下载|上传|安装|更新|传输|复制|同步|progress|download|upload|install)[^%％\d]{0,16}(\d{1,3}(?:\.\d+)?)\s*[%％]/i);
  return match && Number(match[1]) <= 100 ? Number(match[1]) : undefined;
}

function sameToast(a: Pop, b: Pop) {
  return a.message != null && a.message.id === b.message?.id;
}

function matches(a: Pop, b: Pop) {
  if (a.kind !== b.kind || a.aumid !== b.aumid || a.app !== b.app) return false;
  if (a.agent !== b.agent || a.sessionId !== b.sessionId || a.sessionStartedAt !== b.sessionStartedAt) return false;
  if (sameToast(a, b)) return true;
  if (a.title !== b.title) return false;
  if (a.progress != null && b.progress != null) {
    const percent = /[\d.]+\s*[%％]/;
    return a.text.replace(percent, "") === b.text.replace(percent, "");
  }
  return a.text === b.text && Math.abs((a.arrival ?? 0) - (b.arrival ?? 0)) < 3000;
}

export function enqueue(queue: Pop[], incoming: Pop): Pop[] {
  const entries = queue.slice();
  const index = entries.findIndex(p => matches(p, incoming));
  if (index >= 0) {
    const old = entries[index];
    if (incoming.progress != null || old.progress != null || sameToast(old, incoming)) {
      // Preserve the visible timer and expansion while a transfer updates.
      entries[index] = { ...incoming, id: old.id, durationMs: old.durationMs };
    } else if (incoming.kind === "message") {
      entries[index] = { ...incoming, count: (old.count ?? 1) + 1 };
    }
    return entries;
  }
  const insert = urgent(incoming) ? entries.findIndex((p, i) => i > 0 && !urgent(p)) : -1;
  if (insert < 0) entries.push(incoming);
  else entries.splice(insert, 0, incoming);
  if (entries.length > MAX_WAITING + 1) {
    const discard = entries.findIndex((p, i) => i > 0 && !urgent(p));
    entries.splice(discard < 0 ? 1 : discard, 1);
  }
  return entries;
}
