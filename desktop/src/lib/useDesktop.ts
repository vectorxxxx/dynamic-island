import { useEffect, useState } from "react";
import { invoke, isTauri } from "./tauri";

export interface DesktopPrefs {
  liveSpectrum: boolean;
  dualIsland: boolean;
  avoidFullscreen: boolean;
  follow: boolean;
  align: "left" | "center" | "right";
}

const key = "dynamic-island.desktop.v1";
function load(): DesktopPrefs {
  let value: Partial<DesktopPrefs> = {};
  try { value = JSON.parse(localStorage.getItem(key) || "{}") || {}; } catch { /* defaults */ }
  return {
    liveSpectrum: value.liveSpectrum !== false,
    dualIsland: value.dualIsland !== false,
    avoidFullscreen: value.avoidFullscreen !== false,
    follow: value.follow === true,
    align: value.align === "left" || value.align === "right" ? value.align : "center",
  };
}

export function useDesktop(busy: boolean) {
  const [prefs, setPrefs] = useState(load);
  const [fullscreen, setFullscreen] = useState(false);
  useEffect(() => {
    try { localStorage.setItem(key, JSON.stringify(prefs)); } catch { /* session only */ }
    if (!isTauri) return;
    let disposed = false;
    let previous: [number, number] | null = null;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      const status = await invoke<{ fullscreen: boolean; candidate: [number, number] | null }>(
        "sync_desktop", { follow: prefs.follow, align: prefs.align, busy, previous }
      );
      if (disposed) return;
      previous = status?.candidate ?? null;
      setFullscreen(status?.fullscreen ?? false);
      timer = setTimeout(poll, prefs.follow && !busy ? 180 : 450);
    }
    void poll();
    return () => { disposed = true; clearTimeout(timer); };
  }, [prefs, busy]);
  return {
    prefs,
    update: (patch: Partial<DesktopPrefs>) => setPrefs(prev => ({ ...prev, ...patch })),
    hidden: prefs.avoidFullscreen && fullscreen,
  };
}
export type DesktopControls = ReturnType<typeof useDesktop>;
