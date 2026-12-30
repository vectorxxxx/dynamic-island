import log from "../../../CHANGELOG.md?raw";

export const historyEntries = log.replace(/\r/g, "").split(/^## /m).slice(1).map(block => {
  const [heading, ...lines] = block.trim().split("\n");
  const [, version, date] = heading.match(/^\[(.+)\] - (.+)$/)!;
  return { version, date, notes: lines.join("\n").trim().replace(/^### /gm, "").replace(/^- /gm, "• ") };
});
