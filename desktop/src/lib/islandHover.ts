// Hover timing adapted from Islet renderer/notch.js (see public/Islet-LICENSE.txt).
export type HoverPhase = "idle" | "peek" | "open";

export function createIslandHover(change: (phase: HoverPhase) => void) {
  let phase: HoverPhase = "idle";
  let overIsland = false;
  let overBanner = false;
  let timer: ReturnType<typeof setTimeout> | undefined;

  function commit(next: HoverPhase) {
    clearTimeout(timer);
    timer = undefined;
    phase = next;
    change(next);
  }

  function move(inside: boolean) {
    overIsland = inside;
    clearTimeout(timer);
    if (inside) {
      if (phase === "open") return;
      commit("peek");
      timer = setTimeout(() => commit("open"), 120);
    } else if (phase === "open") {
      // Allow a short excursion beyond the panel while aiming at its controls.
      if (!overBanner) timer = setTimeout(() => commit("idle"), 400);
    } else {
      commit("idle");
    }
  }

  return {
    move,
    // A native hit test found neither the island nor its banner. WebView can
    // miss mouseleave when the transparent window becomes click-through.
    reconcileOutside() {
      if (!overIsland && !overBanner && (phase !== "open" || timer !== undefined)) return;
      overBanner = false;
      move(false);
    },
    banner(inside: boolean) {
      if (overBanner === inside) return;
      overBanner = inside;
      if (!overIsland && phase === "open") move(false);
    },
    reset() {
      overIsland = false;
      commit("idle");
    },
    open: () => commit("open"),
    dispose: () => clearTimeout(timer),
  };
}
