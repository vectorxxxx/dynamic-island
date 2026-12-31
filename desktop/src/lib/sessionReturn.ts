import type { Pop, Session } from "../types";

export type SessionReturnTarget = "codex" | "terminal" | "folder";
export type SessionReturnResult = "activated" | "flashed" | "opened" | "unavailable" | "failed";

export interface SessionReturnHandlers {
  onReturnSession: (session: Session, target: SessionReturnTarget) => Promise<SessionReturnResult>;
  onReturnTask: (runId: string) => Promise<SessionReturnResult>;
}

/** Late transcript verification can enable a visible alert without restarting its timer. */
export function sessionForPop(pop: Pop | null, sessions: Session[]) {
  if (!pop?.sessionId || !pop.agent || pop.sessionStartedAt == null || pop.kind === "message" ||
    (pop.kind === "attention" && pop.title.startsWith("待确认"))) return undefined;
  return sessions.find((s) => s.id === pop.sessionId && s.agent === pop.agent &&
    (!pop.offerCodex || s.can_open_codex) &&
    s.started_at === pop.sessionStartedAt && (s.return_target === "codex" || s.return_target === "terminal"));
}

export const sessionReturnActions = {
  codex: { label: "返回会话", title: "用 Codex 打开原会话" },
  terminal: { label: "返回终端", title: "返回此任务的原终端" },
  folder: { label: "打开目录", title: "在文件资源管理器中打开项目目录" },
} as const;

// Only offer destinations explicitly resolved by the desktop. A cwd, project
// name or agent name alone cannot identify a window or authorize opening a path.
export function sessionReturnTarget(target: unknown): SessionReturnTarget | null {
  return target === "codex" || target === "terminal" || target === "folder" ? target : null;
}

export function sessionReturnFeedback(
  target: SessionReturnTarget,
  result: SessionReturnResult,
  canOpenFolder: boolean,
  canOpenCodex = false
) {
  if (target === "terminal" && result === "activated") {
    return { message: "已返回终端", success: true, offerFolder: false };
  }
  if (target === "terminal" && result === "flashed") {
    return { message: "请在任务栏点击闪烁的终端", success: false, offerFolder: false };
  }
  if (target !== "terminal" && result === "opened") {
    const message = target === "codex" ? "已交给 Codex 打开" : "已打开项目目录";
    return { message, success: true, offerFolder: false };
  }
  if (result === "unavailable") {
    if (target === "terminal" && canOpenCodex) {
      return { message: "原终端不可用，可在 Codex 打开", success: false, offerCodex: true, offerFolder: false };
    }
    const offerFolder = canOpenFolder && target !== "folder";
    const reason = { codex: "会话不可用", terminal: "无法定位原终端", folder: "项目目录不可用" }[target];
    return { message: offerFolder ? reason + "，可打开目录" : reason, success: false, offerFolder };
  }
  // Do not echo native errors, which can contain private paths or command lines.
  return { message: "操作未完成，请重试", success: false, offerFolder: false };
}
