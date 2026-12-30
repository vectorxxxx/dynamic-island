import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";

const read = file => readFileSync(file, "utf8");
const git = (...args) => execFileSync("git", args, { encoding: "utf8" }).trim();
const pkg = "desktop/package.json";
const log = "CHANGELOG.md";

export function nextVersion(previous, commits) {
  const [major, minor, patch] = previous.split(".").map(Number);
  if (!commits.length) return null;
  if (major && commits.some(c => c.breaking)) return [major + 1, 0, 0].join(".");
  if (commits.some(c => c.breaking || c.group === "新增")) return [major, minor + 1, 0].join(".");
  return [major, minor, patch + 1].join(".");
}

export function releases(text) {
  const seen = new Set();
  return text.replace(/\r/g, "").split(/^## /m).slice(1).map(block => {
    const [header, ...lines] = block.trim().split("\n");
    const version = header.match(/^\[(\d+\.\d+\.\d+)\] - \d{4}-\d\d-\d\d$/)?.[1];
    const notes = lines.join("\n").trim();
    assert(version && !seen.has(version), "版本标题无效或重复 " + header);
    seen.add(version);
    assert(/^### .+\n- \S/.test(notes) && !/(?:https?:|[a-z]:\\|@\w|gh[pousr]_|github_pat_|BEGIN .*PRIVATE KEY|password\s*=|token\s*=)/i.test(notes), "检查公开说明 " + header);
    return { version, notes };
  });
}

const firstPublicVersion = "0.9.0";

export function isInitialRelease(mode, current, head, entries, shallow) {
  if (mode !== "check" || current !== firstPublicVersion) return false;
  assert(!shallow, "首次发布必须检查完整历史");
  assert.equal(head.count, 1, "公开首版必须是唯一根提交");
  assert.equal(head.subject, "release: v" + firstPublicVersion);
  assert.equal(entries[0]?.version, firstPublicVersion);
  assert.equal(entries[1]?.version, "0.8.0", "必须保留上一版更新说明");
  return true;
}

function main(mode, output) {
  assert(["prepare", "check"].includes(mode));
  const current = JSON.parse(read(pkg)).version;
  const entries = releases(read(log));
  const initial = isInitialRelease(mode, current, {
    count: Number(git("rev-list", "--count", "HEAD")),
    subject: git("log", "-1", "--format=%s"),
  }, entries, git("rev-parse", "--is-shallow-repository") === "true");
  const base = mode === "prepare" ? current : entries[1].version;
  let commits = [];
  if (!initial) {
    const sha = git("log", "-1", "--format=%H", "--grep=^release: v" + base.replaceAll(".", "[.]") + "$", "-i");
    assert(sha && JSON.parse(git("show", sha + ":" + pkg)).version === base, "未找到基准 release: v" + base);
    const context = execFileSync(process.execPath, [fileURLToPath(import.meta.resolve("git-cliff/cli")), sha + "..HEAD", "--context"], { encoding: "utf8" });
    commits = JSON.parse(context).flatMap(release => release.commits);
  }
  const next = initial ? firstPublicVersion : nextVersion(base, commits);
  if (!next && mode === "prepare") return console.log("无需要发布的变更");
  assert(next, "没有可发布提交");
  if (mode === "prepare") {
    assert([base, next].includes(entries[0].version), "请检查更新日志首版");
    if (entries[0].version === base) {
      const date = new Date().toLocaleDateString("sv-SE", { timeZone: "Asia/Shanghai" });
      const groups = new Map();
      for (const c of commits) {
        const group = c.breaking ? "不兼容变更" : c.group;
        groups.set(group, [...(groups.get(group) ?? []), "- " + c.message.split("\n")[0]]);
      }
      const draft = [...groups].map(([title, items]) => "### " + title + "\n" + items.join("\n")).join("\n\n");
      writeFileSync(log, read(log).replace(/^## /m, () => "## [" + next + "] - " + date + "\n\n" + draft + "\n\n## "));
    }
    for (const path of [pkg, "desktop/src-tauri/tauri.conf.json", "desktop/src-tauri/Cargo.toml"]) {
      const before = read(path);
      const after = before.replace(/^(\s*"?version"?\s*[:=]\s*")[^"]+"/m, (_, prefix) => prefix + next + '"');
      assert.notEqual(after, before);
      writeFileSync(path, after);
    }
    execFileSync("cargo", ["check", "--manifest-path", "desktop/src-tauri/Cargo.toml"], { stdio: "inherit" });
    console.log("请审核 " + next + " 中文说明和对外分发内容，再运行 pnpm release:check");
    return;
  }
  assert.equal(current, next, "不符合提交类型对应的版本号");
  assert.equal(entries[0].version, next);
  assert.equal(JSON.parse(read("desktop/src-tauri/tauri.conf.json")).version, next);
  assert.equal(read("desktop/src-tauri/Cargo.toml").match(/^version = "([^"]+)"/m)[1], next);
  if (output) {
    mkdirSync(output, { recursive: true });
    for (const {version, notes} of entries) writeFileSync(output + "/v" + version + ".md", notes + "\n");
    writeFileSync(output + "/history.json", JSON.stringify(entries.map(({version, notes}) =>
      "v" + version + "\n" + notes.replace(/^### /gm, "").replace(/^- /gm, "• ")), null, 2));
  }
  console.log((initial ? "首次公开发布 " : base + " → ") + next + " · " + entries.length + " 个版本");
}
if (process.argv[1] === fileURLToPath(import.meta.url)) main(...process.argv.slice(2));
