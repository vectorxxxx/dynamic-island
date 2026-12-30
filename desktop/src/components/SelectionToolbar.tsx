import { emit } from "@tauri-apps/api/event";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke, listen } from "../lib/tauri";
import type { ClipboardHint } from "../types";
import { ClipboardPill } from "./ClipboardPill";

export type SuggestionState = {
  hint: ClipboardHint;
  paused: boolean;
  busy: string | null;
  keywords: string[];
};

export type Choice =
  | { type: "action" | "quick"; value: string }
  | { type: "hover"; value: boolean }
  | { type: "dismiss" };

export function SelectionToolbar() {
  const [state, setState] = useState<SuggestionState | null>(null);
  const [expandedId, setExpandedId] = useState<string>();
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const subscription = listen<SuggestionState | null>("suggestions:state", e => setState(e.payload));
    let active = true;
    const ready = () => { if (active) void emit("suggestions:ready"); };
    const ping = listen("suggestions:ping", () => void subscription.then(ready));
    void subscription.then(ready);
    return () => {
      active = false;
      void subscription.then(off => off());
      void ping.then(off => off());
    };
  }, []);

  const hint = state?.hint;
  const more = !!hint && expandedId === hint.id;
  useLayoutEffect(() => {
    const bounds = box.current?.getBoundingClientRect();
    void invoke("position_suggestions", {
      anchor: hint?.anchor ?? null, width: bounds?.width ?? 0, height: bounds?.height ?? 0,
    });
  }, [hint?.id, more]);

  if (!state || !hint) return null;
  const choose = (choice: Choice) => void emit("suggestions:choice", { id: hint.id, choice });
  return (
    <div ref={box} className="selection-toolbar">
      <ClipboardPill key={hint.id} hint={hint} paused={state.paused} busyActionId={state.busy}
        utoolsQuickKeywords={state.keywords} moreOpen={more}
        onToggleMore={() => setExpandedId(more ? undefined : hint.id)}
        onAction={value => choose({ type: "action", value })}
        onQuickUtools={value => choose({ type: "quick", value })}
        onHoverChange={value => choose({ type: "hover", value })}
        onDismiss={() => choose({ type: "dismiss" })}
      />
    </div>
  );
}
