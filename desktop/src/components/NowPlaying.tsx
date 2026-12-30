import type { MediaInfo } from "../types";
import { formatClock } from "../lib/format";
import { NextIcon, PauseIcon, PlayIcon, PrevIcon, MusicNote } from "./icons";

interface Props {
  media: MediaInfo;
  position: number;
  onControl: (action: "toggle" | "next" | "prev") => void;
}

export function NowPlaying({ media, position, onControl }: Props) {
  const duration = media.duration_secs;
  const pct = duration > 0 ? Math.min(100, (position / duration) * 100) : 0;

  const stop = (fn: () => void) => (e: React.MouseEvent) => {
    e.stopPropagation();
    fn();
  };

  return (
    <div className="now-playing">
      {media.art ? (
        <img className="np-art" src={media.art} alt="" />
      ) : (
        <div className="np-art placeholder">
          <MusicNote size={22} />
        </div>
      )}

      <div className="np-meta">
        <div className="np-title">{media.title || "未知曲目"}</div>
        <div className="np-artist">{media.artist || media.album || "—"}</div>
        <div className="np-progress">
          <div className="np-progress-fill" style={{ width: `${pct}%` }} />
        </div>
        {duration > 0 && (
          <div
            style={{
              display: "flex",
              justifyContent: "space-between",
              fontSize: 10,
              color: "var(--text-tertiary)",
              marginTop: 3,
              fontVariantNumeric: "tabular-nums",
            }}
          >
            <span>{formatClock(position)}</span>
            <span>{formatClock(duration)}</span>
          </div>
        )}
      </div>

      <div className="np-controls">
        <button
          className="np-btn"
          disabled={!media.can_prev}
          onClick={stop(() => onControl("prev"))}
          style={{ opacity: media.can_prev ? 1 : 0.4 }}
        >
          <PrevIcon size={15} />
        </button>
        <button className="np-btn play" onClick={stop(() => onControl("toggle"))}>
          {media.playing ? <PauseIcon size={17} /> : <PlayIcon size={17} />}
        </button>
        <button
          className="np-btn"
          disabled={!media.can_next}
          onClick={stop(() => onControl("next"))}
          style={{ opacity: media.can_next ? 1 : 0.4 }}
        >
          <NextIcon size={15} />
        </button>
      </div>
    </div>
  );
}
