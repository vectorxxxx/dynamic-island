import { createStore } from "zustand/vanilla";
import type { MediaInfo, NetSpeedMode, PillMetricsConfig, PopDurationMode, PopStyle, SystemStats, TickerMode } from "../types";
import { popDuration } from "./settings.ts";

const flags = {
  realLaunch: false,
  minimalMode: false,
  standardShowClock: true,
  minimalShowClock: false,
  showNetSpeedInPill: true,
  showNetSpeedInPanel: true,
  popCompact: false,
  autoUpdate: true,
  checkUpdates: true,
  showWhatsNew: true,
};
export type MotionMode = "eco" | "balanced" | "smooth" | "off";
type Modes = {
  updateMinutes: string;
  installMode: "auto" | "download" | "notify";
  skipped: string;
  seenVersion: string;
  motionMode: MotionMode;
  netSpeedMode: NetSpeedMode;
  tickerMode: TickerMode;
  popStyle: PopStyle;
  popDurationMode: PopDurationMode;
};
type Preferences = typeof flags & Modes & {
  popDurationMs: number;
  pillMetricsConfig: PillMetricsConfig;
  toggle(key: keyof typeof flags): void;
  choose<K extends keyof Modes>(key: K, value: Modes[K]): void;
  setPopDurationMs(ms: number): void;
  metrics(patch: Partial<PillMetricsConfig>): void;
};

// Keep individual v0.1.20 keys. A storage failure must not block session changes.
export function createPreferences(storage?: Pick<Storage, "getItem" | "setItem">) {
  function read(key: string) {
    try { return (storage ?? window.localStorage).getItem("dynamic-island." + key); }
    catch { return null; }
  }
  function write(key: string, value: string) {
    try { (storage ?? window.localStorage).setItem("dynamic-island." + key, value); }
    catch { /* Session only. */ }
  }
  function mode<T extends string>(key: keyof Modes, options: readonly T[]): T {
    const value = read(key);
    return options.find(option => option === value) ?? options[0];
  }
  const initial = { ...flags };
  for (const key of Object.keys(flags) as (keyof typeof flags)[]) {
    const value = read(key);
    if (value !== null) initial[key] = value === "1";
  }
  const metrics: PillMetricsConfig = {
    ram: true, cpuPct: false, cpuTemp: true, gpuPct: false, gpuTemp: true, minimalHideLabels: true,
  };
  try {
    const saved = JSON.parse(read("pillMetricsConfig") ?? "{}");
    for (const key of Object.keys(metrics) as (keyof PillMetricsConfig)[]) {
      if (typeof saved?.[key] === "boolean") metrics[key] = saved[key];
    }
  } catch { /* Malformed older preference. */ }
  return createStore<Preferences>((set, get) => ({
    ...initial,
    updateMinutes: /^(0|[1-9]\d{0,4})$/.test(read("updateMinutes") ?? "") && Number(read("updateMinutes")) <= 10080
      ? read("updateMinutes")! : "120",
    installMode: mode("installMode", initial.autoUpdate ? ["auto", "notify", "download"] : ["notify", "auto", "download"]),
    skipped: read("skipped") ?? "",
    seenVersion: read("seenVersion") ?? "",
    netSpeedMode: mode("netSpeedMode", ["both", "down", "max"]),
    motionMode: mode("motionMode", ["balanced", "eco", "smooth", "off"]),
    tickerMode: mode("tickerMode", ["once", "marquee", "pop", "off"]),
    popStyle: mode("popStyle", ["expand", "pill"]),
    popDurationMode: mode("popDurationMode", ["auto", "custom"]),
    popDurationMs: popDuration.normalize(read("popDurationMs")),
    pillMetricsConfig: metrics,
    toggle(key) {
      const value = !get()[key];
      write(key, value ? "1" : "0");
      set({ [key]: value });
    },
    choose(key, value) {
      if (get()[key] === value) return;
      write(key, value);
      set({ [key]: value });
    },
    setPopDurationMs(ms) {
      const normalized = popDuration.normalize(String(ms));
      if (get().popDurationMs === normalized) return;
      write("popDurationMs", String(normalized));
      set({ popDurationMs: normalized });
    },
    metrics(patch) {
      const pillMetricsConfig = { ...get().pillMetricsConfig, ...patch };
      write("pillMetricsConfig", JSON.stringify(pillMetricsConfig));
      set({ pillMetricsConfig });
    },
  }));
}

type Live = {
  media: MediaInfo | null;
  mediaAt: number;
  systemStats: SystemStats | null;
  setMedia(media: MediaInfo): void;
  setArt(key: string, art: string | null): void;
  setSystemStats(value: SystemStats | ((prev: SystemStats | null) => SystemStats | null)): void;
};

export function createLive() {
  // Art can arrive before or after metadata. Bound the cache of large data URLs.
  const covers = new Map<string, string | null>();
  return createStore<Live>((set, get) => ({
    media: null, mediaAt: 0, systemStats: null,
    setMedia(media) {
      const key = media.track_key;
      const previous = get().media;
      const art = key && covers.has(key)
        ? covers.get(key)!
        : media.art ?? (key && previous?.track_key === key ? previous.art : null) ?? null;
      set({ media: { ...media, art }, mediaAt: Date.now() });
    },
    setArt(key, art) {
      if (!key) return;
      covers.delete(key);
      covers.set(key, art);
      if (covers.size > 4) covers.delete(covers.keys().next().value!);
      const { media } = get();
      if (media?.track_key === key && media.art !== art) set({ media: { ...media, art } });
    },
    setSystemStats(value) {
      set({ systemStats: typeof value === "function" ? value(get().systemStats) : value });
    },
  }));
}

export const preferences = createPreferences();
export const live = createLive();
