export function changesSince(entries: string[], current: string, target: string) {
  return entries.filter(entry => {
    const version = entry.match(/^v(\d+\.\d+\.\d+)\b/)?.[1];
    return version && version.localeCompare(current, "en", { numeric: true }) > 0
      && version.localeCompare(target, "en", { numeric: true }) <= 0;
  }).join("\n\n");
}
