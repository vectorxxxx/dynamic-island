import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { nextVersion, releases, isInitialRelease } from "./release.mjs";

test("highest impact wins once, breaking changes before and after 1.0", () => {
  assert.equal(nextVersion("0.1.25", []), null);
  assert.equal(nextVersion("0.1.25", [{group:"优化"}]), "0.1.26");
  assert.equal(nextVersion("0.1.25", [{group:"修复"}, {group:"新增"}]), "0.2.0");
  assert.equal(nextVersion("0.2.3", [{breaking:true}]), "0.3.0");
  assert.equal(nextVersion("1.2.3", [{breaking:true}, {group:"新增"}]), "2.0.0");
});

test("public changelog includes every historical release and rejects unsafe or duplicate entries", () => {
  const log = readFileSync(new URL("../CHANGELOG.md", import.meta.url), "utf8");
  assert.deepEqual(releases(log).slice(-26).map(r => r.version), Array.from({length:26}, (_, i) => "0.1." + (25-i)));
  assert.throws(() => releases(log + "\n" + log));
  assert.throws(() => releases(log + "\n- token=example"));
  assert.throws(() => releases(log + "\n## [2.0.0] - 2026-12-01\n"));
});

test("public bootstrap is limited to the complete v0.9.0 root and keeps older notes", () => {
  const root = { count: 1, subject: "release: v0.9.0" };
  const entries = [{version:"0.9.0"}, {version:"0.8.0"}];
  const initial = (head = root, notes = entries, shallow = false) =>
    isInitialRelease("check", "0.9.0", head, notes, shallow);
  assert.equal(initial(), true);
  assert.throws(() => initial({ ...root, count: 2 }));
  assert.throws(() => initial({ ...root, subject: "chore: example" }));
  assert.throws(() => initial(root, entries.slice(0, 1)));
  assert.throws(() => initial(root, entries, true));
  assert.equal(isInitialRelease("prepare", "0.9.0", root, entries, false), false);
  assert.equal(isInitialRelease("check", "0.9.1", root, entries, false), false);
  assert.equal(nextVersion("0.9.0", [{group:"修复"}]), "0.9.1");
  assert.equal(nextVersion("0.9.0", [{group:"新增"}]), "0.10.0");
});
