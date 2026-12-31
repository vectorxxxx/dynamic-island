import { useEffect, useId, useRef, useState } from "react";
import { motion, useIsPresent } from "framer-motion";
import { ArrowUpRight } from "lucide-react";
import type { Session } from "../types";
import { AGENT_STATE, agentGlyph, agentLabel, formatElapsed } from "../lib/format";
import {
  sessionReturnActions,
  sessionReturnFeedback,
  sessionReturnTarget,
  type SessionReturnResult,
  type SessionReturnTarget,
} from "../lib/sessionReturn";
import { TrafficLight } from "./TrafficLight";
import { CheckIcon, ClockIcon, FolderIcon, TerminalIcon } from "./icons";
import { SPRING } from "../lib/animations";
import "../styles/session-return.css";

interface ReturnButtonProps {
  target: SessionReturnTarget;
  canOpenFolder: boolean;
  canOpenCodex?: boolean;
  onReturn: (target: SessionReturnTarget) => Promise<SessionReturnResult>;
  label?: string;
  describedBy?: string;
  showText?: boolean;
}

const returnIcons = { codex: ArrowUpRight, terminal: TerminalIcon, folder: FolderIcon };

export function SessionReturnButton({
  target, canOpenFolder, canOpenCodex, onReturn, label, describedBy, showText,
}: ReturnButtonProps) {
  const present = useIsPresent();
  const button = useRef<HTMLButtonElement>(null);
  const inFlight = useRef(false);
  const [busy, setBusy] = useState(false);
  const [fallback, setFallback] = useState<"codex" | "folder" | null>(null);
  const [feedback, setFeedback] = useState<ReturnType<typeof sessionReturnFeedback> | null>(null);
  const destination = fallback === "codex" && canOpenCodex ? "codex"
    : fallback === "folder" && canOpenFolder ? "folder" : target;
  const action = sessionReturnActions[destination];
  const Icon = busy ? ClockIcon : feedback?.success ? CheckIcon : returnIcons[destination];

  useEffect(() => {
    if (!feedback) return;
    const timer = setTimeout(() => {
      setFeedback(null);
      if (feedback.success || document.activeElement !== button.current) setFallback(null);
    }, feedback.success ? 1400 : 3500);
    return () => clearTimeout(timer);
  }, [feedback]);

  const run = async () => {
    if (!present || inFlight.current) return;
    inFlight.current = true;
    setBusy(true);
    setFeedback(null);
    let result: SessionReturnResult;
    try {
      result = await onReturn(destination);
    } catch {
      result = "failed";
    } finally {
      inFlight.current = false;
      setBusy(false);
    }
    const next = sessionReturnFeedback(destination, result, canOpenFolder, canOpenCodex);
    if (next.offerCodex) setFallback("codex");
    else if (next.offerFolder) setFallback("folder");
    setFeedback(next);
  };

  return (
    <span className="session-return">
      <button
        ref={button}
        type="button"
        className={`session-return-btn${showText ? " with-text" : ""}`}
        data-target={destination}
        title={action.title}
        aria-label={`${action.label} · ${action.title}${label ? " · " + label : ""}`}
        aria-describedby={describedBy}
        disabled={!present}
        aria-disabled={busy}
        aria-busy={busy}
        onBlur={() => {
          if (!inFlight.current && fallback) {
            setFallback(null);
            setFeedback(null);
          }
        }}
        onKeyDown={(e) => {
          if (e.key === "Escape" && fallback) {
            e.preventDefault();
            e.stopPropagation();
            setFallback(null);
            setFeedback(null);
          }
          if (e.repeat && (e.key === "Enter" || e.key === " ")) e.preventDefault();
        }}
        onClick={(e) => {
          e.stopPropagation();
          // A double-click must not accept a newly offered destination.
          if (e.detail <= 1) void run();
        }}
      >
        <Icon size={14} aria-hidden="true" />
        {showText && action.label}
      </button>
      <span role="status" className={feedback && !feedback.success ? "session-return-hint" : "sr-only"}>
        {busy ? "正在打开" : feedback?.message}
      </span>
    </span>
  );
}

interface Props {
  session: Session;
  now: number;
  onReturnSession?: (session: Session, target: SessionReturnTarget) => Promise<SessionReturnResult>;
}

export function AgentActivity({ session, now, onReturnSession }: Props) {
  const titleId = useId();
  const ended = session.status === "done" || session.status === "error" || session.status === "idle";
  const elapsed = formatElapsed(Math.max(0, (ended ? session.updated_at : now) - session.started_at));
  const title = session.title?.trim() || "";
  const isCommand = session.action.startsWith("$ ");
  const target = sessionReturnTarget(session.return_target);
  const canReturn = target !== null && onReturnSession !== undefined;

  return (
    <motion.div
      className={`agent-row${title ? " has-title" : ""}`}
      layout
      initial={{ opacity: 0, y: -6 }}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0, scale: 0.96 }}
      transition={SPRING}
    >
      <div className="agent-badge-wrap">
        <div className={`agent-badge ${session.agent}`}>{agentGlyph(session.agent)}</div>
        <span className="agent-status-ring">
          <TrafficLight status={session.status} size={9} />
        </span>
      </div>
      <div className="agent-info">
        <div className="agent-name">
          <span className="agent-name-text">{agentLabel(session.agent)}</span>
          <span className={`agent-state is-${session.status}`} title={session.source === "hook" ? "来自 Hook" : session.source === "log" ? "来自日志" : undefined}>
            {session.source === "process" ? "运行中" : session.source === "activity" ? "有活动" : AGENT_STATE[session.status]}
          </span>
          {session.project ? (
            <span className="agent-project" title={session.project}>
              {session.project}
            </span>
          ) : null}
          {canReturn && <span className="agent-elapsed">{elapsed}</span>}
        </div>
        {title ? (
          <div className="agent-title" id={titleId} title={title}>
            {title}
          </div>
        ) : null}
        <div
          className={`agent-action${isCommand ? " is-cmd" : ""}`}
          title={session.action}
        >
          {session.action}
        </div>
      </div>
      {canReturn ? (
        <SessionReturnButton
          key={`${session.started_at}:${target}`}
          target={target}
          label={[agentLabel(session.agent), session.project].filter(Boolean).join(" · ")}
          describedBy={title ? titleId : undefined}
          canOpenFolder={session.can_open_folder === true}
          canOpenCodex={session.can_open_codex === true}
          onReturn={(destination) => onReturnSession(session, destination)}
          showText
        />
      ) : <div className="agent-elapsed">{elapsed}</div>}
    </motion.div>
  );
}
