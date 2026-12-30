import { createContext, useContext, useEffect, useRef } from "react";
import { useReducedMotion } from "framer-motion";
import { emit } from "@tauri-apps/api/event";
import { isTauri, listen } from "../lib/tauri";

export const SpectrumEnabled = createContext(false);

export function Eq({ preview = false }: { preview?: boolean }) {
  const ref = useRef<HTMLSpanElement>(null);
  const enabled = useContext(SpectrumEnabled);
  const reduce = useReducedMotion();
  useEffect(() => {
    const el = ref.current;
    if (!el || preview || !isTauri || !enabled || reduce || el.closest(".measure")) return;

    // Don't re-render the island for each audio frame. The measured copy
    // never subscribes and the settings demo never requests audio.
    let active = true;
    const bars = Array.from(el.children) as HTMLElement[];
    const reset = () => bars.forEach(bar => bar.style.removeProperty("transform"));
    const visible = () => {
      if (document.hidden) reset();
      void emit("spectrum:visible", !document.hidden);
    };
    const stop = listen<number[]>("media:spectrum", ({ payload }) => {
      if (!active || document.hidden) return;
      bars.forEach((bar, i) => {
        const level = Math.pow((payload[i] ?? 0) / 255, 1.4);
        bar.style.transform = `scaleY(${0.16 + 0.84 * level})`;
      });
    });
    visible();
    const pulse = window.setInterval(visible, 1000);
    document.addEventListener("visibilitychange", visible);
    return () => {
      active = false;
      clearInterval(pulse);
      document.removeEventListener("visibilitychange", visible);
      void stop.then(unlisten => unlisten());
      void emit("spectrum:visible", false);
      reset();
    };
  }, [enabled, preview, reduce]);

  return (
    <span ref={ref} className={preview ? "eq eq-preview" : "eq eq-live"} aria-hidden>
      <span /><span /><span /><span />
    </span>
  );
}
