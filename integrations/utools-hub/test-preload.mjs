import assert from "node:assert/strict";
import { existsSync, mkdtempSync, writeFileSync, unlinkSync, rmdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import http from "node:http";
import { once } from "node:events";
globalThis.window = {};
const { default: api } = await import("./preload.js");
import plugin from "./plugin.json" with { type: "json" };

assert.match(plugin.logo, /\.(png|jpg)$/i);
assert.ok(existsSync(new URL(plugin.logo, import.meta.url)));
assert.equal(plugin.features[0].code, "island");
for (const feature of plugin.features) {
  assert.ok(feature.cmds.length <= 5, `${feature.code} 的功能指令不能超过 5 个`);
}
const { loadWorkflows, filterWorkflows, launchWorkflow, beijingDate } = api;
const offline = async () => { throw new Error("连接拒绝"); };
assert.equal(window.exports.island.mode, "list");
assert.equal(window.exports.bridge.mode, "none");
assert.equal(typeof window.exports.bridge.args.enter, "function");
assert.deepEqual(plugin.features.find(f => f.code === "bridge").cmds, ["island-bridge"]);
let exits = 0;
const redirects = [];
const tools = { redirect: (...args) => redirects.push(args), outPlugin: () => exits++ };
for (const token of ["", "abc"]) {
  const payload = token ? "示例文本" : null;
  assert.equal(await api.runBridgeRedirect(tools, async (url, options) => {
    assert.equal(url, "http://127.0.0.1:8787/bridge/next");
    assert.equal(options.method, "GET");
    assert.equal(options.headers.Authorization, token ? "Bearer abc" : undefined);
    return Response.json({ item: { pluginName: "demo", label: "示例", payload } });
  }, token), true);
  assert.deepEqual(redirects.pop(), [["demo", "示例"], payload ?? ""]);
}
for (const request of [offline, async () => Response.json({ item: null }),
  async () => Response.json({ item: { label: "missing" } }), async () => new Response(null, { status: 403 })]) {
  assert.equal(await api.runBridgeRedirect(tools, request, ""), false);
}
assert.equal(exits, 4);
assert.equal(redirects.length, 0);
// Exercise the preload transport without consuming a live desktop task.
const server = http.createServer((req, res) => {
  assert.equal(req.url, "/bridge/next");
  assert.equal(req.headers.origin, undefined);
  assert.equal(req.headers.authorization, "Bearer test-only");
  res.end(JSON.stringify({ item: { pluginName: "demo", label: "示例", payload: "测试" } }));
});
server.listen(0, "127.0.0.1");
await once(server, "listening");
const originalGet = http.get;
const originalToken = process.env.DYNAMIC_ISLAND_TOKEN;
try {
  process.env.DYNAMIC_ISLAND_TOKEN = "test-only";
  window.utools = tools;
  http.get = (url, options, callback) => {
    const local = new URL(url);
    local.port = server.address().port;
    return originalGet(local, options, callback);
  };
  await window.exports.bridge.args.enter();
  assert.deepEqual(redirects.pop(), [["demo", "示例"], "测试"]);
} finally {
  http.get = originalGet;
  if (originalToken === undefined) delete process.env.DYNAMIC_ISLAND_TOKEN;
  else process.env.DYNAMIC_ISLAND_TOKEN = originalToken;
  server.close();
}
console.log("桥接入口、直达载荷、空任务、异常退出和鉴权通过");
const dir = mkdtempSync(join(tmpdir(), "island-preload-"));
const path = join(dir, "workflows.json");
const originalPath = process.env.DYNAMIC_ISLAND_WORKFLOWS;
const ops = { id: "demo", skill: "example", enabled: true, group: "示例", title: "文本处理",
  contextMode: "none", aliases: ["txt"], entryPoints: ["utools"] };
const guide = { ...ops, id: "form", title: "单据", contextMode: "demand", aliases: ["fill"] };
let items;
try {
  process.env.DYNAMIC_ISLAND_WORKFLOWS = path;
  assert.deepEqual(await loadWorkflows(offline), []);
  writeFileSync(path, JSON.stringify({ workflows: [ops, { ...ops, enabled: false }, { ...ops, entryPoints: [] }, guide] }));
  items = await loadWorkflows(offline);
  assert.deepEqual(items, [ops, guide]);
  assert.deepEqual(filterWorkflows(items, " TXT "), [ops]);
  assert.deepEqual(filterWorkflows(items, "单据"), [guide]);
  assert.deepEqual(filterWorkflows(items, "示例"), [ops, guide]);
  writeFileSync(path, JSON.stringify({ workflows: [] }));
  assert.deepEqual(await loadWorkflows(offline), []);
} finally {
  if (originalPath === undefined) delete process.env.DYNAMIC_ISLAND_WORKFLOWS;
  else process.env.DYNAMIC_ISLAND_WORKFLOWS = originalPath;
  if (existsSync(path)) unlinkSync(path);
  rmdirSync(dir);
}
assert.equal(beijingDate(new Date("2026-12-31T16:00:00Z")), "2027-01-01");
const hub = "http://127.0.0.1:8787";
assert.deepEqual(await loadWorkflows(async url => {
  assert.equal(url, hub + "/workflows");
  return Response.json({ workflows: [ops, { ...ops, enabled: false }, { ...ops, entryPoints: [] }] });
}), [ops]);
let calls = 0;
assert.equal(await launchWorkflow(guide, () => calls++), "需附带 OA 需求单据，请在 OA 需求详情页发起");
assert.equal(calls, 0);
for (const token of ["", "abc"]) {
  let sent;
  const result = await launchWorkflow(ops, async (url, options) => {
    sent = { url, ...options };
    return Response.json({});
  }, token);
  assert.match(result, /已入队/);
  assert.equal(sent.url, hub + "/launch");
  assert.equal(sent.method, "POST");
  assert.equal(sent.headers.Authorization, token ? "Bearer abc" : undefined);
  assert.deepEqual(JSON.parse(sent.body), { workflowId: ops.id, source: "utools", date: beijingDate(), dryRun: true });
}
assert.equal(await launchWorkflow(ops, offline), "未检测到灵动岛（127.0.0.1:8787），请先启动 Dynamic Island");
console.log("uTools 通过：" + items.length + " 个工作流、实时与离线加载、搜索、北京时间、需求拦截、启动与鉴权、离线提示");
