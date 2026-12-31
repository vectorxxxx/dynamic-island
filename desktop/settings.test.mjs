import test from "node:test";
import assert from "node:assert/strict";
import { duration, matches } from "./src/lib/settings.ts";
import { changeApps, isNotificationAllowed } from "./src/lib/notifications.ts";
test("shared timing supports precise edits and rejects invalid drafts", () => {
  for (const v of ["", "0", "-1", "30.1", "abc"])
    assert.equal(duration.parse(v), null);
  for (const v of [2.9, 3, 3.5, 4.7, 5.5, 5.55, 8, 10, 10.1, 30])
    assert.equal(duration.parse(String(v)), Math.round(v * 1000));
  assert.ok(matches("停留时长", "划词时长"));
});
test("invert filtered apps only and preserve other modes", () => {
  const apps = [
    { label: "Codex", appKey: "codex" },
    { label: "Demo", appKey: "demo" },
  ];
  for (const mode of ["selected", "ai", "chat", "all"]) {
    const cfg = {
      mode,
      mutedApps: ["CODEX", "other"],
      allowedApps: ["demo", "hidden"],
    };
    const next = { ...cfg, ...changeApps(cfg, apps, "invert") };
    assert.ok(
      next.mutedApps.includes("other") && next.allowedApps.includes("hidden"),
    );
    for (const a of apps) {
      const m = { app: a.label, aumid: a.appKey };
      assert.notEqual(
        isNotificationAllowed(m, next),
        isNotificationAllowed(m, cfg),
      );
    }
  }
});
import { positionAt, tickInterval } from "./src/lib/islandTime.ts";
test("clock cadence follows visible consumers while progress uses wall time", () => {
  assert.equal(tickInterval(false,false,true,true),60000);
  assert.equal(tickInterval(false,false,false,false),0);
  assert.equal(tickInterval(true,false,true,false),1000);
  assert.equal(tickInterval(true,true,false,false),500);
  assert.equal(positionAt({playing:true,position_secs:3,duration_secs:6},1000,7000),6);
  assert.equal(positionAt({playing:false,position_secs:3,duration_secs:6},1000,7000),3);
});
import { createPreferences, createLive } from "./src/lib/stores.ts";

test("v0.1.20 keys survive, partial metrics merge and writes target one key", () => {
  const values = new Map([
    ["dynamic-island.minimalMode", "1"],
    ["dynamic-island.standardShowClock", "0"],
    ["dynamic-island.pillMetricsConfig", '{"cpuPct":true,"ram":"oops"}'],
    ["dynamic-island.netSpeedMode", "max"],
    ["dynamic-island.tickerMode", "unknown"],
    ["dynamic-island.popStyle", "pill"],
    ["dynamic-island.realLaunch","true"],
  ]);
  const storage = {getItem:k=>values.get(k)??null,setItem:(k,v)=>values.set(k,v)};
  const prefs=createPreferences(storage);
  const state=prefs.getState();
  assert.equal(state.minimalMode,true);
  assert.equal(state.standardShowClock,false);
  assert.equal(state.pillMetricsConfig.cpuPct,true);
  assert.equal(state.pillMetricsConfig.ram,true);
  assert.equal(state.netSpeedMode,"max");
  assert.equal(state.tickerMode,"once");
  assert.equal(state.popStyle,"pill");
  assert.equal(state.realLaunch,false);
  assert.equal(state.autoUpdate,true);
  state.toggle("minimalMode");
  assert.equal(values.get("dynamic-island.minimalMode"),"0");
  assert.equal(values.size,7);
  state.metrics({gpuPct:true});
  assert.equal(createPreferences(storage).getState().pillMetricsConfig.cpuPct,true);
  assert.equal(createPreferences(storage).getState().pillMetricsConfig.gpuPct,true);
});
test("preferences still work without disk access", () => {
  const fail=()=>{throw Error("denied")};
  const store=createPreferences({getItem:fail,setItem:fail});
  store.getState().toggle("autoUpdate");
  assert.equal(store.getState().autoUpdate,false);
});
test("art is paired by track regardless of IPC order", () => {
  const live=createLive();
  const {setMedia, setArt}=live.getState();
  setArt("a","a.png");
  setMedia({track_key:"a", playing:false});
  assert.equal(live.getState().media.art,"a.png");
  setMedia({track_key:"b",playing:true});
  setArt("a","late.png");
  assert.equal(live.getState().media.art,null);
  setArt("b","b.png");
  assert.equal(live.getState().media.art,"b.png");
  for(const key of ["c", "d", "e", "f"]) setArt(key, "late.png");
  setMedia({track_key:"b", playing:false});
  assert.equal(live.getState().media.art,"b.png");
  setArt("b", null);
  assert.equal(live.getState().media.art,null);
});

test("new installations scroll once and explicit continuous scrolling survives an upgrade", () => {
  const values = new Map();
  const storage = { getItem: k => values.get(k) ?? null, setItem: (k,v) => values.set(k,v) };
  assert.equal(createPreferences(storage).getState().tickerMode, "once");
  for (const mode of ["marquee", "off", "pop", "once"]) {
    createPreferences(storage).getState().choose("tickerMode", mode);
    assert.equal(createPreferences(storage).getState().tickerMode, mode);
  }
});

import { hitRegions, regionsChanged } from "./src/lib/hitRegions.ts";
test("compact hit slop, expanded top clamp and auxiliary targets track motion", () => {
  const rect = {left: 50, top: 6, width: 200, height: 26};
  const pill = hitRegions(rect, true);
  assert.deepEqual(pill, {island:{x:48,y:4,w:204,h:30},banner:null,satellite:null});
  assert.equal(regionsChanged(pill, hitRegions({...rect,left:50.4},true)),false);
  assert.equal(regionsChanged(pill, hitRegions({...rect,left:51},true)),true);
  const expanded = hitRegions(rect,false,rect);
  assert.deepEqual(expanded.island,{x:38,y:0,w:224,h:44});
  assert.equal(regionsChanged(expanded, hitRegions(rect,false)),true);
  assert.equal(regionsChanged(pill, hitRegions(rect,true,null,rect)),true);
});

test("status motion persists independently from continuous text", () => {
  const values = new Map([["dynamic-island.tickerMode","marquee"]]);
  const storage = { getItem: k => values.get(k), setItem: (k,v) => values.set(k,v) };
  assert.equal(createPreferences(storage).getState().motionMode, "balanced");
  for (const mode of ["eco","balanced","smooth","off"]) {
    createPreferences(storage).getState().choose("motionMode",mode);
    const saved = createPreferences(storage).getState();
    assert.equal(saved.motionMode,mode);
    assert.equal(saved.tickerMode,"marquee");
  }
  values.set("dynamic-island.motionMode","bad");
  assert.equal(createPreferences(storage).getState().motionMode,"balanced");
  assert.ok(matches("状态动效","副岛"));
});
import { changesSince } from "./src/lib/updates.ts";
test("cross-version notes exclude older and future releases", () => {
  const items = ["v1.0.0", "v0.2.0", "v0.1.10", "v0.1.9", "v0.1.1"];
  assert.equal(changesSince(items, "0.1.9", "0.2.0"), "v0.2.0\n\nv0.1.10");
});
test("update preferences migrate and persist", () => {
  const data = new Map([["dynamic-island.autoUpdate", "0"], ["dynamic-island.updateMinutes", "-1"]]);
  const storage = {getItem:k=>data.get(k)??null, setItem:(k,v)=>data.set(k,v)};
  const prefs = createPreferences(storage).getState();
  assert.equal(prefs.installMode, "notify");
  assert.equal(prefs.updateMinutes, "120");
  prefs.choose("updateMinutes","45");
  prefs.choose("installMode","download");
  prefs.choose("skipped","0.2.1");
  prefs.toggle("checkUpdates");
  const saved = createPreferences(storage).getState();
  assert.equal(saved.checkUpdates,false);
  assert.equal(saved.installMode,"download");
  assert.equal(saved.skipped,"0.2.1");
  assert.equal(saved.updateMinutes,"45");
});
