import assert from "node:assert/strict";
import { reportBadge, reportTask, reportUnreadPipeline, launchWithContext } from "./hub-reporter.js";

const original = globalThis.fetch;
const badge = { unread: 3, pendingRead: 1, collector: "online" };
const task = { runId: "1", workflowId: "sample-job", state: "running", title: "示例任务", detail: "处理中", payload: {} };
const demandUrl = "https://example.org/items/detail?RowGuid=12345678-1234-1234-1234-123456789abc";
try {
  assert.equal(globalThis.DynamicIslandReporter.reportBadge, reportBadge);
  let sent;
  globalThis.fetch = async (url, opts) => {
    sent = { url, ...opts };
    return Response.json({ ok: true });
  };
  function check(path, body, auth) {
    assert.equal(sent.url, "http://127.0.0.1:8787/" + path);
    assert.equal(sent.method, "POST");
    assert.equal(sent.headers.Authorization, auth);
    assert.equal(sent.headers["Content-Type"], "application/json");
    assert.ok(sent.signal instanceof AbortSignal);
    assert.deepEqual(JSON.parse(sent.body), { source: "oa-ext", ...body });
    sent = null;
  }
  await reportBadge({ ...badge, token: "abc" });
  check("event", { title: "消息汇总", state: "badge", payload: badge }, "Bearer abc");
  await reportTask(task);
  check("event", task);
  assert.equal(globalThis.DynamicIslandReporter.reportUnreadPipeline, reportUnreadPipeline);
  for (const state of ["queued", "running", "done", "error"]) {
    const event = {
      runId: "unread-1", state, detail: "批次进度",
      payload: { trigger: "example", newCount: 2, processed: state === "done" ? 2 : 0,
        failed: state === "error" ? 1 : 0, mode: "open-only" }
    };
    assert.deepEqual(await reportUnreadPipeline({ ...event, token: "abc" }), { ok: true });
    check("event", { ...event, workflowId: "oa-unread-today", title: "今日未读" }, "Bearer abc");
  }
  await launchWithContext({ workflowId: "sample-form", demandUrl, mode: "feedback" });
  check("launch", { workflowId: "sample-form", context: { workflow: "sample-form", mode: "feedback", demand: { url: demandUrl } } });
  const index = { workflowId: "sample-index", context: { messages: [] } };
  await launchWithContext(index);
  check("launch", index);
  globalThis.fetch = async () => { throw new Error("连接拒绝"); };
  assert.equal(await reportBadge(badge), null);
  assert.equal(await reportTask(task), null);
  assert.equal(await reportUnreadPipeline({ runId: "unread-1", state: "error" }), null);
  assert.equal(await launchWithContext(index), null);
} finally {
  globalThis.fetch = original;
}
console.log("OA 通过：角标、任务事件、今日未读、需求与索引上下文、鉴权、静默离线降级");
