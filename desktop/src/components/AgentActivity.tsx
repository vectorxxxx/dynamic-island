import { motion } from "framer-motion";
import type { Session } from "../types";
import { AGENT_STATE, agentGlyph, agentLabel, formatElapsed } from "../lib/format";
import { TrafficLight } from "./TrafficLight";
import { SPRING } from "../lib/animations";

interface Props {
  session: Session;
  now: number;
}

export function AgentActivity({ session, now }: Props) {
  const ended = session.status === "done" || session.status === "error" || session.status === "idle";
  const elapsed = formatElapsed(Math.max(0, (ended ? session.updated_at : now) - session.started_at));
  const title = session.title?.trim() || "";
  const isCommand = session.action.startsWith("$ ");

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
            <span className="agent-project" title={session.cwd || session.project}>
              {session.project}
            </span>
          ) : null}
        </div>
        {title ? (
          <div className="agent-title" title={title}>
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
      <div className="agent-elapsed">{elapsed}</div>
    </motion.div>
  );
}
