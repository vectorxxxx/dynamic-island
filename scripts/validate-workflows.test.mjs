import test from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, writeFileSync, unlinkSync, rmdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { loadRegistry, validateRegistry } from "./validate-workflows.mjs";

const registry = {
  version: 1, updatedAt: "2026-02-28T00:00:00Z", hub: "http://127.0.0.1:8787",
  demandUrlPrefixes: ["https://example.org/tickets/detail"],
  workflows: [{
    id: "local-example", title: "测试", group: "示例", skill: "example",
    aliases: ["test"], contextMode: "none", entryPoints: ["utools"],
    enabled: true, requiresApproval: true, defaultPrompt: "预览",
    clipboardKeywords: ["示例"], clipboardAction: "preview", nativeAction: "sample"
  }]
};

test("schema permits arbitrary local workflows and rejects ambiguous registries", () => {
  validateRegistry(registry);
  validateRegistry({ ...registry, workflows: [] });
  for (const mutate of [
    r => r.updatedAt = "2026-02-30T00:00:00Z",
    r => r.extra = true,
    r => r.workflows.push({ ...r.workflows[0], title: "重复" }),
    r => r.workflows[0].contextMode = "invalid",
    r => r.workflows[0].clipboardKeywords = [],
    ...["http://example.org/t", "https://user@example.org/t", "https://example.org/t?x=2",
      "https://example.org/#x"].map(url => r => r.demandUrlPrefixes = [url]),
    ...["aliases", "clipboardKeywords", "entryPoints"].map(key => r => {
      const values = r.workflows[0][key];
      values.push(" " + values[0].toUpperCase() + " ");
    })
  ]) {
    const copy = structuredClone(registry);
    mutate(copy);
    assert.throws(() => validateRegistry(copy));
  }
});

test("a missing file starts empty, edits load afresh, invalid files are rejected", () => {
  const dir = mkdtempSync(join(tmpdir(), "island-test-"));
  const path = join(dir, "workflows.json");
  const old = process.env.DYNAMIC_ISLAND_WORKFLOWS;
  try {
    process.env.DYNAMIC_ISLAND_WORKFLOWS = path;
    assert.deepEqual(loadRegistry().workflows, []);
    writeFileSync(path, "\uFEFF" + JSON.stringify(registry));
    assert.deepEqual(loadRegistry(), registry);
    writeFileSync(path, "{}");
    assert.throws(() => loadRegistry());
    writeFileSync(path, "{");
    assert.throws(() => loadRegistry());
  } finally {
    if (old === undefined) delete process.env.DYNAMIC_ISLAND_WORKFLOWS;
    else process.env.DYNAMIC_ISLAND_WORKFLOWS = old;
    try { unlinkSync(path); } catch (error) { if (error.code !== "ENOENT") throw error; }
    rmdirSync(dir);
  }
});
