import type { Pop, PopKind, TickerMode } from "../types";
import { formatTime } from "../lib/format";
import { TickerText } from "./TickerText";

const DOT: Record<PopKind, string> = {
  message: "var(--bright-blue)",
  attention: "var(--status-amber)",
  error: "var(--status-red)",
  done: "var(--status-green)",
};

/**
 * A live notification rendered *inside the collapsed pill* (iOS minimal Live
 * Activity). Mirrors the CompactPill layout so the island morphs cleanly
 * between the two instead of expanding the whole panel.
 */
export function CompactPop({
  pop,
  now,
  minimalMode = false,
  standardShowClock = true,
  minimalShowClock = false,
  tickerMode = "marquee",
}: {
  pop: Pop;
  now: number;
  minimalMode?: boolean;
  standardShowClock?: boolean;
  minimalShowClock?: boolean;
  tickerMode?: TickerMode;
}) {
  const scrollEnabled = tickerMode !== "off";
  const bodyText = pop.text ? pop.text : pop.title;

  if (minimalMode) {
    return (
      <div className="pill pill-minimal pill-pop">
        <span
          className="mpill-dot pop-dot-sm"
          style={{ background: DOT[pop.kind], color: DOT[pop.kind] }}
        />
        <span className="mpill-label mpill-ticker-label">
          {pop.text ? (
            <>
              <strong className="mpill-prefix" style={{ color: "var(--white)", fontWeight: 600 }}>
                {pop.title}
              </strong>
              <TickerText
                text={pop.text}
                enabled={scrollEnabled}
                once
                speedPxPerSec={40}
                startDelayMs={900}
                endPauseMs={1400}
                className="mpill-ticker-text"
                title={`${pop.title} · ${pop.text}`}
              />
            </>
          ) : (
            <TickerText
              text={bodyText}
              enabled={scrollEnabled}
              once
              speedPxPerSec={40}
              startDelayMs={900}
              endPauseMs={1400}
              className="mpill-ticker-text"
              title={pop.title}
            />
          )}
        </span>
        {minimalShowClock && (
          <>
            <span className="mpill-sep" aria-hidden />
            <span className="mpill-clock">{formatTime(new Date(now))}</span>
          </>
        )}
      </div>
    );
  }

  return (
    <div className="pill pill-pop">
      <span className="pop-dot" style={{ background: DOT[pop.kind], color: DOT[pop.kind] }} />
      <div className="pill-mid pill-ticker-wrap">
        {pop.text ? (
          <>
            <strong
              className="pill-label pill-ticker-prefix"
              style={{ color: "var(--white)", fontWeight: 700 }}
              title={pop.title}
            >
              {pop.title}
            </strong>
            <span className="pill-ticker-dot" aria-hidden>·</span>
            <TickerText
              text={pop.text}
              enabled={scrollEnabled}
              once
              speedPxPerSec={40}
              startDelayMs={900}
              endPauseMs={1400}
              className="pill-label pill-ticker-text"
              title={`${pop.title} · ${pop.text}`}
            />
          </>
        ) : (
          <TickerText
            text={bodyText}
            enabled={scrollEnabled}
            once
            speedPxPerSec={40}
            startDelayMs={900}
            endPauseMs={1400}
            className="pill-label pill-ticker-text"
            title={pop.title}
          />
        )}
      </div>
      {standardShowClock && <>
      <span className="pill-divider" />
      <span className="pill-clock">{formatTime(new Date(now))}</span>
      </>}
    </div>
  );
}
