import test from "node:test";
import assert from "node:assert/strict";
import {
  sessionReturnActions,
  sessionReturnFeedback,
  sessionReturnTarget,
  sessionForPop,
} from "../src/lib/sessionReturn.ts";

test("only the same agent, session and lifetime can own an AI banner", () => {
  const pop = { kind: "attention", title: "Codex", agent: "codex", sessionId: "A", sessionStartedAt: 101 };
  const source = { id: "A", agent: "codex", started_at: 101, return_target: "terminal" };
  const other = [{ ...source, agent: "claude" }, { ...source, id: "B" }, { ...source, started_at: 102 }];
  assert.equal(sessionForPop(pop, other), undefined);
  assert.equal(sessionForPop(pop, [...other, source]), source);
  assert.equal(sessionForPop({ ...pop, kind: "message" }, [source]), undefined);
  assert.equal(sessionForPop({ ...pop, title: "待确认 · 任务" }, [source]), undefined);
  assert.equal(sessionForPop(pop, [{ ...source, return_target: "folder" }]), undefined);
  assert.equal(sessionForPop(null, [source]), undefined);
});

test("only explicitly supported session destinations become actions", () => {
  for (const target of ["codex", "terminal", "folder"]) {
    assert.equal(sessionReturnTarget(target), target);
  }
  for (const value of [undefined, null, "window", "process", "file:///demo", { cwd: "demo", agent: "codex" }]) {
    assert.equal(sessionReturnTarget(value), null);
  }
  assert.match(sessionReturnActions.codex.title, /Codex.*原会话/);
  assert.match(sessionReturnActions.terminal.title, /原终端/);
  assert.match(sessionReturnActions.folder.title, /项目目录/);
});

test("opening a Codex link, opening a folder and activating a terminal describe different outcomes", () => {
  const codex = sessionReturnFeedback("codex", "opened", true);
  const folder = sessionReturnFeedback("folder", "opened", false);
  const terminal = sessionReturnFeedback("terminal", "activated", true);
  assert.match(codex.message, /交给 Codex/);
  assert.match(folder.message, /项目目录/);
  assert.match(terminal.message, /终端/);
  for (const result of [codex, folder, terminal]) {
    assert.equal(result.success, true);
    assert.equal(result.offerFolder, false);
  }
});

test("foreground restrictions guide the user to the taskbar without claiming a switch", () => {
  const feedback = sessionReturnFeedback("terminal", "flashed", true);
  assert.match(feedback.message, /任务栏/);
  assert.equal(feedback.success, false);
  assert.equal(feedback.offerFolder, false);
});

test("an unidentifiable terminal offers its verified Codex thread before a directory", () => {
  const alt = sessionReturnFeedback("terminal", "unavailable", true, true);
  assert.equal(alt.offerCodex, true);
  assert.equal(alt.offerFolder, false);
  assert.match(alt.message, /Codex/);
  assert.equal(sessionReturnFeedback("codex", "unavailable", true, true).offerFolder, true);
  assert.equal(sessionReturnFeedback("terminal", "failed", true, true).offerCodex, undefined);
});

test("only a missing primary target with a verified folder can offer a separate folder action", () => {
  for (const target of ["codex", "terminal"]) {
    const missing = sessionReturnFeedback(target, "unavailable", true);
    assert.equal(missing.success, false);
    assert.equal(missing.offerFolder, true);
    assert.match(missing.message, /可打开目录/);
    assert.equal(sessionReturnFeedback(target, "unavailable", false).offerFolder, false);
    assert.equal(sessionReturnFeedback(target, "failed", true).offerFolder, false);
  }
  assert.equal(sessionReturnFeedback("folder", "unavailable", true).offerFolder, false);
});

test("unexpected or mismatched native results never leak private details or report success", () => {
  const failed = sessionReturnFeedback("terminal", "failed", true);
  assert.equal(failed.success, false);
  assert.equal(failed.offerFolder, false);
  assert.deepEqual(sessionReturnFeedback("terminal", "opened", true), failed);
  assert.deepEqual(sessionReturnFeedback("folder", "activated", true), failed);
  assert.deepEqual(sessionReturnFeedback("codex", "private command details", true), failed);
});
