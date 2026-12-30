import { useCallback, useLayoutEffect, useRef } from "react";
import { hitRegions, regionsChanged } from "./hitRegions";
import { invoke, isTauri } from "./tauri";

type Targets = {
  island: HTMLDivElement | null;
  banner: HTMLDivElement | null;
  satellite: HTMLButtonElement | null;
};

// ResizeObserver covers intrinsic layout. Motion supplies transform-only changes.
// Coalesce updates from all three targets into at most one read per frame.
export function useHitRegions(hidden: boolean, compact: boolean) {
  const targets = useRef<Targets>({ island: null, banner: null, satellite: null });
  const observer = useRef<ResizeObserver | null>(null);
  const schedule = useRef<(() => void) | null>(null);
  const update = useCallback(() => schedule.current?.(), []);
  const attach = useCallback(<K extends keyof Targets>(key: K, node: Targets[K]) => {
    const old = targets.current[key];
    if (old) observer.current?.unobserve(old);
    targets.current[key] = node;
    if (node) observer.current?.observe(node);
    update();
  }, [update]);
  const islandRef = useCallback((el: Targets["island"]) => attach("island", el), [attach]);
  const bannerRef = useCallback((el: Targets["banner"]) => attach("banner", el), [attach]);
  const satelliteRef = useCallback((el: Targets["satellite"]) => attach("satellite", el), [attach]);

  useLayoutEffect(() => {
    if (!isTauri) return;
    if (hidden) {
      void invoke("set_hit_rect", { island: { x: 0, y: 0, w: 0, h: 0 }, banner: null, satellite: null });
      return;
    }
    let last: ReturnType<typeof hitRegions> | undefined;
    let frame = 0;
    const measure = () => {
      frame = 0;
      const { island, banner, satellite } = targets.current;
      if (!island) return;
      const next = hitRegions(island.getBoundingClientRect(), island.dataset.compact === "true",
        banner?.getBoundingClientRect(),
        satellite?.dataset.active === "true" ? satellite.getBoundingClientRect() : null);
      if (regionsChanged(last, next)) {
        last = next;
        void invoke("set_hit_rect", next);
      }
    };
    schedule.current = () => {
      if (!frame) frame = requestAnimationFrame(measure);
    };
    const ro = new ResizeObserver(update);
    observer.current = ro;
    for (const node of Object.values(targets.current)) if (node) ro.observe(node);
    window.addEventListener("resize", update);
    // A rare guard for monitor changes with no CSS resize.
    const fallback = window.setInterval(update, 2000);
    update();
    return () => {
      ro.disconnect();
      observer.current = null;
      schedule.current = null;
      window.removeEventListener("resize", update);
      window.clearInterval(fallback);
      cancelAnimationFrame(frame);
    };
  }, [hidden, update]);
  useLayoutEffect(update, [compact, update]);
  return { islandRef, bannerRef, satelliteRef, update, targets };
}
