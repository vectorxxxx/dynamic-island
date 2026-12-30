import type { Transition } from "framer-motion";

/** The signature island morph: snappy but fluid, like the iOS Dynamic Island. */
export const SPRING: Transition = {
  type: "spring",
  stiffness: 420,
  damping: 34,
  mass: 0.9,
};

export const SPRING_SOFT: Transition = {
  type: "spring",
  stiffness: 300,
  damping: 30,
};

export const FADE_FAST: Transition = { duration: 0.16, ease: [0.32, 0.72, 0, 1] };

// Preserve a little momentum on entry, settle quickly without recoil on exit.
export const ISLAND_CLOSE: Transition = { type: "spring", stiffness: 540, damping: 45, mass: 0.85 };
export const BANNER_ENTER: Transition = { type: "spring", stiffness: 460, damping: 32 };

// Port of WinIslands PlayNoticeBellSwing (see public/WinIslands-LICENSE.txt).
export const BELL_ROTATION = Array.from({ length: 58 }, (_, frame) => {
  const t = frame / 57;
  return Math.sin(t * Math.PI * 4) * (180 / Math.PI) * 0.48 * Math.sqrt(1 - t);
});
