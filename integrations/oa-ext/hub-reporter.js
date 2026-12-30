const source = "oa-ext";

async function post(path, fields, token) {
  const headers = { "Content-Type": "application/json" };
  if (token) headers.Authorization = "Bearer " + token;
  try {
    const response = await fetch("http://127.0.0.1:8787" + path, {
      method: "POST", headers, signal: AbortSignal.timeout(1500),
      body: JSON.stringify({ source, ...fields })
    });
    return await response.json();
  } catch {
    // 上报失败不影响扩展主流程。
    return null;
  }
}

export function reportBadge({ unread, pendingRead, collector, token }) {
  return post("/event", { state: "badge", title: "消息汇总", payload: { unread, pendingRead, collector } }, token);
}

export function reportTask({ runId, workflowId, state, title, detail, payload, token }) {
  return post("/event", { runId, workflowId, state, title, detail, payload }, token);
}

export function reportUnreadPipeline({ runId, state, detail, payload, token }) {
  return reportTask({ runId, workflowId: "oa-unread-today", state, title: "今日未读", detail, payload, token });
}

export function launchWithContext({ workflowId, mode, demandUrl, context, token }) {
  if (demandUrl != null || context?.demand != null) {
    context = {
      ...context, workflow: workflowId, mode: mode ?? context?.mode ?? "create",
      demand: { ...context?.demand, url: demandUrl ?? context?.demand?.url }
    };
  }
  return post("/launch", { workflowId, context }, token);
}

globalThis.DynamicIslandReporter = { reportBadge, reportTask, reportUnreadPipeline, launchWithContext };
