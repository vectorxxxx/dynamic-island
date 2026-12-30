import { invoke as tauriInvoke } from "@tauri-apps/api/core";
import { listen as tauriListen, type EventCallback } from "@tauri-apps/api/event";

export const isTauri =
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

/** Invoke a Rust command; no-ops gracefully when running in a plain browser. */
export async function invoke<T>(
  cmd: string,
  args?: Record<string, unknown>
): Promise<T | undefined> {
  if (!isTauri) return undefined;
  try {
    return await tauriInvoke<T>(cmd, args);
  } catch (e) {
    console.warn(`invoke ${cmd} failed`, e);
    return undefined;
  }
}

/** Invoke a Rust command and preserve backend error messages. */
export async function invokeResult<T>(
  cmd: string,
  args?: Record<string, unknown>
): Promise<{ ok: true; data: T } | { ok: false; error: string }> {
  if (!isTauri) {
    return { ok: false, error: "浏览器预览模式不支持调用桌面后端" };
  }
  try {
    const data = await tauriInvoke<T>(cmd, args);
    return { ok: true, data };
  } catch (e) {
    const error = e instanceof Error ? e.message : String(e ?? "未知错误");
    return { ok: false, error };
  }
}

/** Subscribe to a backend event; returns an unsubscribe function. */
export async function listen<T>(
  event: string,
  cb: EventCallback<T>
): Promise<() => void> {
  if (!isTauri) return () => {};
  try {
    return await tauriListen<T>(event, cb);
  } catch {
    return () => {};
  }
}
