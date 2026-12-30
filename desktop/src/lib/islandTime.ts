import type { MediaInfo } from "../types";

export function tickInterval(overview: boolean, playing: boolean, clock: boolean, visible: boolean) {
  if (overview) return playing ? 500 : 1000;
  return visible && clock ? 60_000 : 0;
}

export function positionAt(media: MediaInfo | null, received: number, now: number) {
  if (!media?.playing) return media?.position_secs ?? 0;
  const pos = media.position_secs + Math.max(0, now - received) / 1000;
  return media.duration_secs > 0 ? Math.min(media.duration_secs, pos) : pos;
}
