import test from "node:test";
import assert from "node:assert/strict";
import { enqueue, messageProgress, resolvePopDurationMs } from "../src/lib/popQueue.ts";
import { duration, popDuration } from "../src/lib/settings.ts";
const msg = (id, options = {}) => ({id, kind:"message", app:"A", title:"T", text:String(id), arrival:id*100, ...options});
const ids = items => items.map(p => p.id);

test("identical AI alerts stay bound to the originating session", () => {
  const alert = (id, agent, sessionId) => msg(id, {
    kind: "attention", title: "Codex", text: "等待输入", agent, sessionId,
  });
  const items = [alert(1, "codex", "a"), alert(2, "codex", "b"),
    alert(3, "codex", "a"), alert(4, "claude", "a")].reduce(enqueue, []);
  assert.deepEqual(ids(items), [1, 2, 4]);
});

test("a burst preserves the current item and prioritizes alerts in arrival order", () => {
  const items = [msg(1),msg(2),msg(3,{kind:"error"}),msg(4,{kind:"attention"}),msg(5)].reduce(enqueue, []);
  assert.deepEqual(ids(items), [1,3,4,2,5]);
});
test("overflow evicts the oldest waiting ordinary notification", () => {
  const items = [msg(1),msg(2,{kind:"error"}), ...[3,4,5,6,7,8].map(i=>msg(i))].reduce(enqueue, []);
  assert.deepEqual(ids(items), [1,2,5,6,7,8]);
});
test("merge duplicate messages without mixing apps or extending to unrelated bursts", () => {
  let items = [msg(1), msg(2), msg(3,{text:"2"}), msg(4,{text:"2",app:"B"}), msg(50,{text:"2"})].reduce(enqueue, []);
  assert.deepEqual(ids(items), [1,3,4,50]);
  assert.equal(items[1].count,2);
});
test("real transfer percentages only", () => {
  assert.equal(messageProgress("下载进度 64％"),64);
  assert.equal(messageProgress("Upload: 0%"),0);
  assert.equal(messageProgress("进度 103%"),undefined);
  assert.equal(messageProgress("CPU 25%"),undefined);
});
test("progress updates in place, different transfers stay separate", () => {
  const items = [msg(1,{text:"下载 3% A",progress:3}),msg(2,{text:"下载 5% B",progress:5}),msg(3,{text:"下载 70% A",progress:70})].reduce(enqueue,[]);
  assert.deepEqual(ids(items),[1,2]);
  assert.equal(items[0].progress,70);
});
test("a replaced Windows toast updates in place, including completion", () => {
  const items = [msg(1,{message:{id:3},progress:60}),msg(2,{message:{id:3},title:"完成"})].reduce(enqueue,[]);
  assert.deepEqual(ids(items),[1]);
  assert.equal(items[0].title,"完成");
});
test("resolvePopDurationMs keeps auto heuristic and honors >0s custom duration with cap", () => {
  assert.equal(resolvePopDurationMs({ kind: "done", title: "完成", text: "" }, "auto", 9000), 2400);
  assert.equal(resolvePopDurationMs({ kind: "error", title: "错误", text: "" }, "auto", 3000), 7000);
  assert.equal(resolvePopDurationMs({ kind: "message", title: "标题", text: "内容" }, "auto", 9000), 4600);
  assert.equal(resolvePopDurationMs({ kind: "done", title: "完成", text: "" }, "custom", 8500), 8500);
  assert.equal(resolvePopDurationMs({ kind: "message", title: "标题", text: "很长的文本" }, "custom", 500), 500);
  assert.equal(resolvePopDurationMs({ kind: "message", title: "标题", text: "" }, "custom", 50), 50);
  assert.equal(resolvePopDurationMs({ kind: "error", title: "错误", text: "" }, "custom", 45000), 30000);
  assert.equal(resolvePopDurationMs({ kind: "message", title: "标题", text: "" }, "custom", 0), 5000);
  assert.equal(resolvePopDurationMs({ kind: "message", title: "标题", text: "" }, "custom", Number.NaN), 5000);
});
test("duration and popDuration accept >0s up to 30s and preserve null/empty defaults", () => {
  for (const cfg of [duration, popDuration]) {
    assert.equal(cfg.parse(""), null);
    assert.equal(cfg.parse("0"), null);
    assert.equal(cfg.parse("-1"), null);
    assert.equal(cfg.parse("0.0001"), null);
    assert.equal(cfg.parse("0.05"), 50);
    assert.equal(cfg.parse("0.5"), 500);
    assert.equal(cfg.parse("4.1"), 4100);
    assert.equal(cfg.parse("30"), 30000);
    assert.equal(cfg.parse("30.1"), null);
  }
  assert.equal(popDuration.normalize(null), 5000);
  assert.equal(popDuration.normalize(undefined), 5000);
  assert.equal(popDuration.normalize(""), 5000);
  assert.equal(popDuration.normalize("0"), 5000);
  assert.equal(popDuration.normalize("-500"), 5000);
  assert.equal(popDuration.normalize("bad"), 5000);
  assert.equal(popDuration.normalize("500"), 500);
  assert.equal(popDuration.normalize("50"), 50);
  assert.equal(popDuration.normalize("49999"), 30000);
});
