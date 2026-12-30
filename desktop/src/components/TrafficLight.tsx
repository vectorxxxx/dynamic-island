import { useContext } from "react";
import { TickerSurface } from "./TickerText";
import { motion } from "framer-motion";
import type { AgentStatus } from "../types";

interface Props {
  status: AgentStatus;
  count?: number;
  size?: number;
}

/** The Codex / Claude Code status light: red / amber / green like a traffic light. */
export function TrafficLight({ status, count, size = 11 }: Props) {
  const measuring = useContext(TickerSurface) === "measure";
  return (
    <span className="tl">
      {measuring ? (
        <span className={`tl-dot ${status}`} style={{ width: size, height: size }} />
      ) : (
        <motion.span
          className={`tl-dot ${status}`}
          style={{ width: size, height: size }}
          layout
        >
          {status === "done" && (
            <motion.svg
              viewBox="0 0 24 24"
              initial={{ scale: 0, opacity: 0 }}
              animate={{ scale: 1, opacity: 1 }}
              style={{ position: "absolute", inset: 0, width: "100%", height: "100%" }}
              fill="none"
              stroke="rgba(0,0,0,0.7)"
              strokeWidth="3.5"
              strokeLinecap="round"
              strokeLinejoin="round"
            >
              <path d="m6 12 4 4 8-9" />
            </motion.svg>
          )}
        </motion.span>
      )}
      {count && count > 1 ? <span className="tl-count">{count}</span> : null}
    </span>
  );
}
