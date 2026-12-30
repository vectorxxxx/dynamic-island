import { useEffect, useState, type RefCallback } from "react";
import { AnimatePresence, motion, useIsPresent, useReducedMotion } from "framer-motion";
import { AGENT_STATE, agentGlyph, agentLabel, secondaryActivity } from "../lib/format";
import { ISLAND_CLOSE, SPRING } from "../lib/animations";
import type { HubStatus, MediaInfo, Session } from "../types";
import { Eq } from "./Eq";
import { PauseIcon, PlayIcon } from "./icons";

type Activity = NonNullable<ReturnType<typeof secondaryActivity>>;
type Props = {
  buttonRef: RefCallback<HTMLButtonElement>;
  onMotion: () => void;
  enabled: boolean;
  width: number;
  size: number;
  sessions: Session[];
  hub: HubStatus;
  media: MediaInfo | null;
  onToggle: () => void;
  onAgents: () => void;
};

// Stretch along the direction of travel, then settle back into a circle.
// Both the real control and the settings preview use this same trajectory.
function splitMotion(edge: number, size: number, reduce: boolean) {
  const out = edge + (size < 32 ? 7 : 10);
  const tucked = { x: edge - size, scaleX: 1.22, scaleY: 0.58, opacity: 0 };
  return {
    initial: reduce ? false as const : tucked,
    animate: { x: out, scaleX: 1, scaleY: 1, opacity: 1 },
    transition: reduce ? { duration: 0 } : { ...SPRING, stiffness: 360, damping: 23 },
    exit: reduce ? { opacity: 0, transition: { duration: 0 } } : {
      ...tucked, transition: { ...ISLAND_CLOSE, opacity: { delay: 0.07, duration: 0.09 } },
    },
  };
}

function Orb({ onMotion, buttonRef, activity, width, size, onToggle, onAgents, onHover }: Pick<Props,
  "onMotion" | "buttonRef" | "width" | "size" | "onToggle" | "onAgents"> & { activity: Activity; onHover: (over: boolean) => void }) {
  const present = useIsPresent();
  const reduce = !!useReducedMotion();
  const media = activity.kind === "media" ? activity.media : null;
  const agent = activity.kind === "agent" ? activity.session : null;
  const title = agent
    ? `${agentLabel(agent.agent)} · ${agent.source === "activity" ? "有活动" : AGENT_STATE[agent.status]} · 点击固定并查看 AI 会话`
    : `${media?.playing ? "暂停" : "继续播放"} · ${media?.title || "音乐"}${media?.artist ? " · " + media.artist : ""}`;
  return (
    <motion.button
      ref={buttonRef}
      onUpdate={onMotion}
      onAnimationComplete={onMotion}
      type="button"
      data-active={present}
      className={`satellite ${agent ? "sat-" + agent.status : "sat-media"}`}
      style={{ width: size, height: size, pointerEvents: present ? "auto" : "none" }}
      disabled={!present}
      title={title}
      aria-label={title}
      onMouseEnter={() => onHover(true)}
      onMouseLeave={() => onHover(false)}
      onClick={agent ? onAgents : onToggle}
      {...splitMotion(width / 2, size, reduce)}
      whileTap={reduce ? undefined : { scaleX: 0.9, scaleY: 0.9 }}
    >
      {agent ? (
        <span className="sat-glyph" aria-hidden>{agentGlyph(agent.agent)}</span>
      ) : media && (
        <>
          {media.art && <img className="sat-art" src={media.art} alt="" />}
          {media.playing && <Eq />}
          <span className={media.playing ? "sat-pause" : "sat-resume"}>
            {media.playing ? <PauseIcon size={size * 0.42} /> : <PlayIcon size={size * 0.42} />}
          </span>
        </>
      )}
    </motion.button>
  );
}

export function Satellite(props: Props) {
  const { media, sessions, hub, enabled } = props;
  const [over, setOver] = useState(false);
  const [resumeTrack, setResumeTrack] = useState<string | null>(null);
  useEffect(() => {
    if (media?.playing || !media?.has_media || media.track_key !== resumeTrack) {
      setResumeTrack(null);
      return;
    }
    // Avoid replacing a play button with an unrelated AI action under the pointer.
    if (over && enabled) return;
    const timer = setTimeout(() => setResumeTrack(null), 5000);
    return () => clearTimeout(timer);
  }, [media?.playing, media?.has_media, media?.track_key, resumeTrack, over, enabled]);
  const activity = enabled && secondaryActivity(sessions, hub, media, resumeTrack !== null && resumeTrack === media?.track_key);
  useEffect(() => { if (!activity) setOver(false); }, [!!activity]);
  return (
    <AnimatePresence>
      {activity && (
        <Orb key="satellite" {...props} activity={activity} onHover={setOver} onToggle={() => {
          if (media?.playing) setResumeTrack(media.track_key);
          props.onToggle();
        }} />
      )}
    </AnimatePresence>
  );
}

export function SplitPreview() {
  const [split, setSplit] = useState(false);
  const reduce = !!useReducedMotion();
  useEffect(() => {
    if (!split) return;
    const timer = setTimeout(() => setSplit(false), 2200);
    return () => clearTimeout(timer);
  }, [split]);
  return (
    <button type="button" className="split-preview" aria-label="试玩双岛分裂与融合"
      aria-pressed={split} onClick={() => setSplit(v => !v)}>
      <span className="preview-pill">{split ? "融合" : "试玩"}</span>
      <AnimatePresence>
        {split && <motion.span className="satellite sat-media" {...splitMotion(48, 24, reduce)}><Eq preview /></motion.span>}
      </AnimatePresence>
    </button>
  );
}
