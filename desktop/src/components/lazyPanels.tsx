import { useEffect, useState, type ComponentType } from "react";

// Share a single import across both trees. Commit immediately on resolution:
// a Suspense fallback here also delays the native height measurement.
function deferredPanel<P extends object>(load: () => Promise<ComponentType<P>>, height: number) {
  let ready: ComponentType<P> | undefined;
  let pending: Promise<ComponentType<P>> | undefined;
  function request() {
    return pending ??= load().then(component => ready = component).catch(error => {
      pending = undefined;
      throw error;
    });
  }
  function Panel(props: P) {
    const [Content, setContent] = useState(() => ready);
    const [failed, setFailed] = useState(false);
    useEffect(() => {
      if (Content || failed) return;
      let active = true;
      request().then(component => {
        if (active) setContent(() => component);
      }, () => { if (active) setFailed(true); });
      return () => { active = false; };
    }, [Content, failed]);
    if (Content) return <Content {...props} />;
    return <div className="panel" role="status" style={{ height, display: "grid", placeItems: "center" }}>
      {failed ? <button className="settings-link-btn" onClick={() => setFailed(false)}>加载失败，重试</button> : "正在加载…"}
    </div>;
  }
  return { Panel, warm: () => { void request().catch(() => {}); } };
}

export const { Panel: SettingsView, warm: warmSettings } =
  deferredPanel(() => import("./SettingsView").then(m => m.SettingsView), 360);
export const { Panel: DiskCleanupPanel, warm: warmDisk } =
  deferredPanel(() => import("./DiskCleanupPanel").then(m => m.DiskCleanupPanel), 300);
