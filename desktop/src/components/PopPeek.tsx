import { useState } from "react";
import { BELL_ROTATION, FADE_FAST } from "../lib/animations";
import { motion, useReducedMotion } from "framer-motion";
import type { Pop, PopKind } from "../types";
import { formatTime } from "../lib/format";
import { extractNotifyQuickActions, getNotifyAppMeta } from "../lib/notifications";
import { sessionReturnActions } from "../lib/sessionReturn";
import { AlertTriangleIcon, BellIcon, CheckIcon, CloseIcon } from "./icons";
import "./pop-session-action.css";

export const POP_CARD_W = 408;
export const POP_CARD_COMPACT_W = 336;

function returnAction(pop: Pop) {
  if (pop.kind === "message" || (pop.kind === "attention" && pop.title.startsWith("待确认"))) return null;
  return pop.returnTarget === "codex" || pop.returnTarget === "terminal"
    ? sessionReturnActions[pop.returnTarget]
    : null;
}

export function PopSessionAction({ pop, onClick }: Pick<PopPeekProps, "pop" | "onClick">) {
  const action = returnAction(pop);
  if (!action) return null;
  return (
    <button
      type="button"
      className="pop-session-action"
      title={action.title}
      aria-label={`${action.label} · ${action.title}`}
      onKeyDown={(e) => {
        if (e.repeat && (e.key === "Enter" || e.key === " ")) e.preventDefault();
      }}
      onClick={(e) => {
        e.stopPropagation();
        if (e.detail <= 1) onClick();
      }}
    >
      {action.label}
    </button>
  );
}

function renderBadge(kind: PopKind, monogram?: string | null, compact = false) {
  if (kind === "error") {
    return <span className="pop-peek-glyph" aria-hidden>!</span>;
  }
  if (kind === "attention") {
    return <AlertTriangleIcon size={compact ? 11 : 14} />;
  }
  if (kind === "done") {
    return <CheckIcon size={compact ? 10 : 12} />;
  }
  if (monogram) {
    return <span className="pop-peek-monogram" aria-hidden>{monogram}</span>;
  }
  return <BellIcon size={compact ? 11 : 13} />;
}

interface PopPeekProps {
  pop: Pop;
  now: number;
  paused: boolean;
  waitingCount: number;
  compact?: boolean;
  onClick: () => void;
  onDismiss: () => void;
  onHoverChange: (hovering: boolean) => void;
  onCopyOtp?: (code: string) => void;
  onJoinMeeting?: (url: string) => void;
  onMarkRead?: (id: number) => void;
}

/**
 * Apple Dynamic Island–style peek-expand notification:
 * - `message` / `attention` / `error`: refined 2-line card (app badge, title,
 *   optional source & burst count, timestamp, body preview, countdown bar).
 * - `done`: lighter, single-line micro-expand bar.
 */
export function PopPeek({
  pop,
  now,
  paused,
  waitingCount,
  compact = false,
  onClick,
  onDismiss,
  onHoverChange,
  onCopyOtp,
  onJoinMeeting,
  onMarkRead,
}: PopPeekProps) {
  const reducedMotion = useReducedMotion();
  const [expandedId, setExpandedId] = useState<number | null>(null);
  const [copiedId, setCopiedId] = useState<number | null>(null);
  const expanded = expandedId != null && expandedId === pop.id;
  const copied = copiedId != null && copiedId === pop.id;
  const long = pop.text.length > 40 || pop.text.includes("\n");
  const waiting = waitingCount > 0 ? (
    <span className="pop-peek-count" title={`还有 ${waitingCount} 条提醒`}>+ {waitingCount}</span>
  ) : null;
  const isDone = pop.kind === "done";
  const isMessage = pop.kind === "message";
  const quickActions = isMessage
    ? extractNotifyQuickActions({
        title: pop.message?.title ?? pop.title,
        body: pop.message?.body ?? pop.text,
      })
    : { otpCode: null, meeting: null };
  const canMarkRead = Boolean(isMessage && pop.message && !pop.message.read && onMarkRead);
  const hasQuickActions = Boolean(
    (quickActions.otpCode && onCopyOtp) ||
    (quickActions.meeting && onJoinMeeting) ||
    canMarkRead
  );
  const appMeta = isMessage ? getNotifyAppMeta(pop.app || pop.title, pop.aumid) : null;
  const sourceLabel = isMessage && pop.app ? appMeta?.label || pop.app : undefined;
  const showSource =
    isMessage &&
    !!sourceLabel &&
    sourceLabel.trim().length > 0 &&
    sourceLabel.trim().toLowerCase() !== pop.title.trim().toLowerCase();
  const timeText = formatTime(new Date(pop.ts || now));
  const durationMs = pop.durationMs && pop.durationMs > 0 ? pop.durationMs : isDone ? 3000 : 5000;
  const sessionAction = returnAction(pop);
  const appOrApproval =
    (isMessage && !!pop.aumid) ||
    (pop.kind === "attention" && pop.title.startsWith("待确认"));
  const clickable = !!sessionAction || appOrApproval;
  const badgeToneClass = isMessage && appMeta ? ` tone-${appMeta.tone}` : "";
  const contentKey = pop.id;
  const titleHint = pop.text ? `${pop.title} · ${pop.text}` : pop.title;
  const compactClass = compact ? " is-compact" : "";

  if (isDone) {
    return (
      <div
        className={`pop-peek pop-peek-done pop-done${compactClass}`}
        role="status"
        aria-live="polite"
        title={sessionAction?.title ?? titleHint}
        onMouseEnter={() => {
          onHoverChange(true);
        }}
        onMouseLeave={() => {
          onHoverChange(false);
        }}
        onClick={(e) => {
          e.stopPropagation();
          if (!sessionAction) onDismiss();
          else if (e.detail <= 1) onClick();
        }}
      >
        <span className="pop-peek-badge is-done" aria-hidden>
          {renderBadge("done", null, compact)}
        </span>
        <div className="pop-peek-done-body">
          <motion.div
            key={contentKey}
            className="pop-peek-done-copy"
            initial={reducedMotion ? false : { opacity: 0.8, y: 4 }}
            animate={{ opacity: 1, y: 0 }}
            transition={FADE_FAST}
          >
            <span className="pop-peek-done-title">{pop.title}</span>
            {pop.text ? (
              <span className="pop-peek-done-text">{pop.text}</span>
            ) : null}
          </motion.div>
        </div>
        {waiting}
        <PopSessionAction pop={pop} onClick={onClick} />
        <button
          type="button"
          className="pop-peek-close"
          title="关闭提示"
          aria-label="关闭提示"
          onClick={(e) => {
            e.stopPropagation();
            onDismiss();
          }}
        >
          <CloseIcon size={compact ? 9 : 10} />
        </button>
        <span
          key={`bar-${pop.id ?? 0}-${pop.count ?? 1}`}
          className={`pop-peek-progress is-done${paused ? " is-paused" : ""}`}
          style={{ animationDuration: `${durationMs}ms` }}
          aria-hidden
        />
      </div>
    );
  }

  return (
    <div
      className={`pop-peek pop-peek-card pop-${pop.kind}${clickable ? " is-clickable" : ""}${compactClass}${expanded ? " is-expanded" : ""}`}
      data-pop-kind={pop.kind}
      role={pop.kind === "error" ? "alert" : "status"}
      aria-live={pop.kind === "error" ? "assertive" : "polite"}
      title={sessionAction?.title ?? (appOrApproval ? `${titleHint}（点击直达）` : titleHint)}
      onMouseEnter={() => {
        onHoverChange(true);
      }}
      onMouseLeave={() => {
        onHoverChange(false);
      }}
      onClick={(e) => {
        e.stopPropagation();
        if (!sessionAction || e.detail <= 1) onClick();
      }}
    >
      <span
        className={`pop-peek-badge is-${pop.kind}${badgeToneClass}`}
        aria-hidden
      >
        {renderBadge(pop.kind, appMeta?.monogram, compact)}
      </span>

      <div className="pop-peek-content">
        <motion.div
          key={contentKey}
          className="pop-peek-copy"
          initial={reducedMotion ? false : { opacity: 0.8, y: 5 }}
          animate={{ opacity: 1, y: 0 }}
          transition={FADE_FAST}
        >
          {compact ? (
            <>
              <div className="pop-peek-inline-row">
                <div className="pop-peek-inline">
                  <span className={`pop-peek-title${!pop.text || expanded ? " is-solo" : ""}`}>
                    {pop.title}
                  </span>
                  {!expanded && pop.text ? (
                    <>
                      <span className="pop-peek-inline-sep" aria-hidden>·</span>
                      <span className="pop-peek-inline-text">{pop.text}</span>
                    </>
                  ) : null}
                </div>
                {pop.count && pop.count > 1 ? (
                  <span className="pop-peek-count">×{pop.count}</span>
                ) : null}
                {waiting}
                {long ? (
                  <button
                    type="button"
                    className="pop-peek-inline-toggle"
                    aria-expanded={expanded}
                    onClick={(e) => {
                      e.stopPropagation();
                      setExpandedId(expanded ? null : pop.id ?? null);
                    }}
                  >
                    {expanded ? "收起" : "展开"}
                  </button>
                ) : null}
                {!sessionAction && <span className="pop-peek-time">{timeText}</span>}
              </div>
              {expanded && pop.text ? (
                <div className="pop-peek-body is-expanded">{pop.text}</div>
              ) : null}
              {pop.progress != null && (
                <progress className="pop-transfer" aria-label="任务进度" value={pop.progress} max={100} />
              )}
              {hasQuickActions && (
                <div className="pop-actions is-compact-actions" onClick={e => e.stopPropagation()}>
                  {quickActions.otpCode && onCopyOtp && (
                    <button
                      type="button"
                      className="is-accent"
                      onClick={() => {
                        onCopyOtp(quickActions.otpCode!);
                        setCopiedId(pop.id ?? -1);
                      }}
                    >
                      {copied ? "已复制验证码" : `复制验证码 ${quickActions.otpCode}`}
                    </button>
                  )}
                  {quickActions.meeting && onJoinMeeting && (
                    <button
                      type="button"
                      className="is-accent"
                      onClick={() => {
                        onJoinMeeting(quickActions.meeting!.url);
                        onDismiss();
                      }}
                    >
                      加入{quickActions.meeting.label}
                    </button>
                  )}
                  {canMarkRead && pop.message && (
                    <button
                      type="button"
                      onClick={() => {
                        onMarkRead?.(pop.message!.id);
                        onDismiss();
                      }}
                    >
                      标为已读
                    </button>
                  )}
                </div>
              )}
            </>
          ) : (
            <>
              <div className="pop-peek-head">
                <span className="pop-peek-title">{pop.title}</span>
                {showSource ? (
                  <span className="pop-peek-source">{sourceLabel}</span>
                ) : null}
                {pop.count && pop.count > 1 ? (
                  <span className="pop-peek-count">×{pop.count}</span>
                ) : null}
                {waiting}
                <span className="pop-peek-time">
                  {isMessage && appMeta?.monogram && (
                    <motion.span
                      aria-hidden
                      style={{ display: "inline-flex", transformOrigin: "50% 10%", marginRight: 4 }}
                      animate={{ rotate: reducedMotion ? 0 : BELL_ROTATION }}
                      transition={{ duration: 0.95, ease: "linear" }}
                    >
                      <BellIcon size={11} />
                    </motion.span>
                  )}
                  {timeText}
                </span>
              </div>
              {pop.text ? (
                <div className={`pop-peek-body${expanded ? " is-expanded" : ""}`}>{pop.text}</div>
              ) : null}
              {pop.progress != null && (
                <progress className="pop-transfer" aria-label="任务进度" value={pop.progress} max={100} />
              )}
              {(long || appOrApproval || hasQuickActions) && (
                <div className="pop-actions" onClick={e => e.stopPropagation()}>
                  {quickActions.otpCode && onCopyOtp && (
                    <button
                      type="button"
                      className="is-accent"
                      onClick={() => {
                        onCopyOtp(quickActions.otpCode!);
                        setCopiedId(pop.id ?? -1);
                      }}
                    >
                      {copied ? "已复制验证码" : `复制验证码 ${quickActions.otpCode}`}
                    </button>
                  )}
                  {quickActions.meeting && onJoinMeeting && (
                    <button
                      type="button"
                      className="is-accent"
                      onClick={() => {
                        onJoinMeeting(quickActions.meeting!.url);
                        onDismiss();
                      }}
                    >
                      加入{quickActions.meeting.label}
                    </button>
                  )}
                  {canMarkRead && pop.message && (
                    <button
                      type="button"
                      onClick={() => {
                        onMarkRead?.(pop.message!.id);
                        onDismiss();
                      }}
                    >
                      标为已读
                    </button>
                  )}
                  {long && <button type="button" aria-expanded={expanded}
                    onClick={() => setExpandedId(expanded ? null : pop.id ?? null)}>
                    {expanded ? "收起" : "展开全文"}
                  </button>}
                  {appOrApproval && <button type="button" onClick={onClick}>{isMessage ? "打开应用" : "查看审批"}</button>}
                </div>
              )}
            </>
          )}
        </motion.div>
      </div>

      <PopSessionAction pop={pop} onClick={onClick} />
      <button
        type="button"
        className="pop-peek-close"
        title="关闭提示"
        aria-label="关闭提示"
        onClick={(e) => {
          e.stopPropagation();
          onDismiss();
        }}
      >
        <CloseIcon size={compact ? 9 : 10} />
      </button>

      <span
        key={`bar-${pop.id ?? 0}-${pop.count ?? 1}`}
        className={`pop-peek-progress is-${pop.kind}${paused ? " is-paused" : ""}`}
        style={{ animationDuration: `${durationMs}ms` }}
        aria-hidden
      />
    </div>
  );
}
