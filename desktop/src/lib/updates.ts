import type { preferences } from "./stores";

export type UpdateSource = "manual" | "background";
type UpdatePrefs = Pick<ReturnType<typeof preferences.getState>, "installMode" | "checkUpdates" | "skipped">;

export function updateAction(source: UpdateSource, prefs: UpdatePrefs, version: string, snoozed: boolean) {
  if (source === "background" && !prefs.checkUpdates) return "ignore";
  if (snoozed || prefs.skipped === version) {
    return source === "background" ? "ignore" : "notify";
  }
  return prefs.installMode;
}

export function changesSince(entries: string[], current: string, target: string) {
  return entries.filter(entry => {
    const version = entry.match(/^v(\d+\.\d+\.\d+)\b/)?.[1];
    return version && version.localeCompare(current, "en", { numeric: true }) > 0
      && version.localeCompare(target, "en", { numeric: true }) <= 0;
  }).join("\n\n");
}
