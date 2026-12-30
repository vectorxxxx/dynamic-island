import { createContext, useContext, useEffect, useLayoutEffect, useRef, useState } from "react";

// Measurement copies preserve text geometry without observers or animations.
export const TickerSurface = createContext<"active" | "paused" | "measure">("active");

interface Props {
  repeat?: boolean;
  text: string;
  /** Whether scrolling is enabled right now. */
  enabled?: boolean;
  /** Play a single pass instead of looping (used for temporary pop banners). */
  once?: boolean;
  /** Scroll speed in CSS px per second. */
  speedPxPerSec?: number;
  /** Initial pause before scrolling begins (ms). */
  startDelayMs?: number;
  /** Pause at the end before fading back / completing (ms). */
  endPauseMs?: number;
  className?: string;
  title?: string;
}

function prefersReducedMotion(): boolean {
  try {
    return window.matchMedia?.("(prefers-reduced-motion: reduce)")?.matches ?? false;
  } catch {
    return false;
  }
}

/**
 * Constrained horizontal marquee ("ticker") for compact island pills.
 * - Stays completely static (with normal ellipsis) when text fits or scrolling is off.
 * - Applies feathered left/right CSS mask fade only while actively scrolling.
 * - Uses Web Animations API `transform` + fade-reset (Apple Music style) instead of snapping.
 */
export function TickerText({
  text,
  enabled = true,
  once = false,
  repeat = true,
  speedPxPerSec = 38,
  startDelayMs = 2000,
  endPauseMs = 1500,
  className,
  title,
}: Props) {
  const surface = useContext(TickerSurface);
  const [finished, setFinished] = useState(false);
  const outerRef = useRef<HTMLSpanElement>(null);
  const trackRef = useRef<HTMLSpanElement>(null);
  const [overflowPx, setOverflowPx] = useState(0);
  const [reducedMotion, setReducedMotion] = useState(prefersReducedMotion);

  useEffect(() => {
    if (surface === "measure") return;
    const mq = window.matchMedia?.("(prefers-reduced-motion: reduce)");
    if (!mq) return;
    const onChange = (e: MediaQueryListEvent) => setReducedMotion(e.matches);
    mq.addEventListener?.("change", onChange);
    return () => mq.removeEventListener?.("change", onChange);
  }, [surface]);

  useLayoutEffect(() => {
    if (surface === "measure") return;
    const outer = outerRef.current;
    const track = trackRef.current;
    if (!outer || !track) return;

    const measure = () => {
      const containerW = outer.clientWidth;
      const textW = track.scrollWidth;
      const diff = Math.ceil(textW - containerW);
      setOverflowPx(diff > 2 ? diff : 0);
    };

    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(outer);
    return () => ro.disconnect();
  }, [text, surface]);

  useLayoutEffect(() => setFinished(false), [text, enabled, repeat]);
  const active = surface === "active" && enabled && !reducedMotion && overflowPx > 0 && !finished;

  useEffect(() => {
    const track = trackRef.current;
    if (!track || !active) {
      if (track) track.style.transform = "";
      return;
    }

    const scrollMs = Math.max(1600, Math.round((overflowPx / Math.max(12, speedPxPerSec)) * 1000));
    const shift = `translateX(-${overflowPx}px)`;

    if (once) {
      const total = startDelayMs + scrollMs + endPauseMs;
      const startOff = startDelayMs / total;
      const endOff = (startDelayMs + scrollMs) / total;
      const anim = track.animate(
        [
          { transform: "translateX(0px)", offset: 0 },
          { transform: "translateX(0px)", offset: startOff },
          { transform: shift, offset: endOff },
          { transform: shift, offset: 1 },
        ],
        {
          duration: total,
          iterations: 1,
          easing: "linear",
          fill: "forwards",
        }
      );
      return () => anim.cancel();
    }

    const fadeMs = 320;
    const resetHoldMs = 140;
    const total = startDelayMs + scrollMs + endPauseMs + fadeMs + resetHoldMs + fadeMs;
    const tStart = startDelayMs / total;
    const tEnd = (startDelayMs + scrollMs) / total;
    const tFadeOut = (startDelayMs + scrollMs + endPauseMs + fadeMs) / total;
    const tReset = (startDelayMs + scrollMs + endPauseMs + fadeMs + resetHoldMs) / total;

    const anim = track.animate(
      [
        { transform: "translateX(0px)", opacity: 1, offset: 0 },
        { transform: "translateX(0px)", opacity: 1, offset: tStart },
        { transform: shift, opacity: 1, offset: tEnd },
        { transform: shift, opacity: 1, offset: (startDelayMs + scrollMs + endPauseMs) / total },
        { transform: shift, opacity: 0, offset: tFadeOut },
        { transform: "translateX(0px)", opacity: 0, offset: tReset },
        { transform: "translateX(0px)", opacity: 1, offset: 1 },
      ],
      {
        duration: total,
        iterations: repeat ? Infinity : 1,
        easing: "linear",
      }
    );

    if (!repeat) anim.onfinish = () => setFinished(true);
    return () => {
      anim.onfinish = null;
      anim.cancel();
    };
  }, [active, overflowPx, repeat, once, speedPxPerSec, startDelayMs, endPauseMs, text]);

  return (
    <span
      ref={outerRef}
      className={`ticker-viewport${active ? " is-scrolling" : ""}${className ? ` ${className}` : ""}`}
      title={title ?? text}
    >
      <span ref={trackRef} className="ticker-track">
        {text}
      </span>
    </span>
  );
}
