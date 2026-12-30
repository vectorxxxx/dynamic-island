"use strict";

const hub = "http://127.0.0.1:8787";
const offline = "未检测到灵动岛（127.0.0.1:8787），请先启动 Dynamic Island";

function beijingDate(now = new Date()) {
  return new Date(now.getTime() + 8 * 3600000).toISOString().slice(0, 10);
}

function filterWorkflows(items, query = "") {
  const keyword = query.trim().toLowerCase();
  return items.filter(w => w.enabled === true && w.entryPoints.includes("utools") &&
    [w.id, w.title, w.skill, w.group, ...w.aliases].some(s => s.toLowerCase().includes(keyword)));
}

function localWorkflows() {
  const { join } = require("node:path");
  const file = process.env.DYNAMIC_ISLAND_WORKFLOWS || join(
    process.env.LOCALAPPDATA || join(require("node:os").homedir(), ".config"), "DynamicIsland", "workflows.json");
  try {
    const contents = require("node:fs").readFileSync(file, "utf8");
    return JSON.parse(contents.replace(/^\uFEFF/, "")).workflows;
  } catch (error) {
    if (error.code === "ENOENT") return [];
    throw error;
  }
}

async function loadWorkflows(request = globalThis.fetch) {
  try {
    const response = await request(hub + "/workflows", { signal: AbortSignal.timeout(1500) });
    if (response.ok) return filterWorkflows((await response.json()).workflows);
  } catch {
    // 总线不可用时只读取当前用户的本机工作流。
  }
  return filterWorkflows(localWorkflows());
}

async function launchWorkflow(workflow, request = globalThis.fetch, token = process.env.DYNAMIC_ISLAND_TOKEN) {
  if (workflow.contextMode === "demand") return "需附带 OA 需求单据，请在 OA 需求详情页发起";
  const headers = { "Content-Type": "application/json" };
  if (token) headers.Authorization = "Bearer " + token;
  try {
    const response = await request(hub + "/launch", {
      method: "POST", headers, signal: AbortSignal.timeout(3000),
      body: JSON.stringify({ workflowId: workflow.id, source: "utools", date: beijingDate(), dryRun: true })
    });
    if (response.ok) return workflow.title + "已入队";
    return (await response.json()).error || "启动失败";
  } catch {
    return offline;
  }
}

async function runBridgeRedirect(utoolsApi = window.utools, request = globalThis.fetch, token = process.env.DYNAMIC_ISLAND_TOKEN) {
  const headers = {};
  if (token) headers.Authorization = "Bearer " + token;
  try {
    const response = await request(hub + "/bridge/next", {
      method: "GET", headers, signal: AbortSignal.timeout(1200), redirect: "error"
    });
    const item = response.ok && (await response.json()).item;
    if (typeof item?.pluginName === "string" && item.pluginName.trim() &&
        typeof item.label === "string" && item.label.trim()) {
      const result = await utoolsApi.redirect([item.pluginName, item.label], item.payload ?? "");
      if (result !== false) return true;
    }
  } catch {
    // The bridge has no UI and never logs the response or payload.
  }
  utoolsApi.outPlugin?.();
  return false;
}

// Chromium fetch adds Origin. Use Node's loopback client in the actual preload.
function bridgeRequest(url, { headers, signal }) {
  return new Promise((resolve, reject) => {
    require("node:http").get(url, { headers, signal }, response => {
      let data = "";
      response.setEncoding("utf8");
      response.on("data", chunk => { data += chunk; });
      response.on("error", reject);
      response.on("end", () => resolve({ ok: response.statusCode === 200, json: () => JSON.parse(data) }));
    }).on("error", reject);
  });
}

if (typeof window !== "undefined") {
  let items = [];
  let query = "";
  const rows = () => filterWorkflows(items, query).map(w => ({
    ...w, description: w.group + " · " + w.skill, icon: "logo.png"
  }));
  window.exports = {
    bridge: {
      mode: "none",
      args: {
        async enter() {
          await runBridgeRedirect(window.utools, bridgeRequest);
        }
      }
    },
    island: {
      mode: "list",
      args: {
        placeholder: "搜索名称、拼音首字母或别名",
        async enter(action, callback) {
          query = ["灵动岛", "island", "hub"].includes(action.payload) ? "" : action.payload || "";
          try {
            items = await loadWorkflows();
            callback(rows());
          } catch {
            items = [];
            callback([]);
            window.utools.showNotification(offline);
          }
        },
        search(action, word, callback) {
          query = word;
          callback(rows());
        },
        async select(action, item) {
          window.utools.showNotification(await launchWorkflow(item));
        }
      }
    }
  };
}
if (typeof module !== "undefined") module.exports = { loadWorkflows, filterWorkflows, launchWorkflow, beijingDate, runBridgeRedirect };
