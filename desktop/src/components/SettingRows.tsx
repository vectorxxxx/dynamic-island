import { SettingIcon } from "./SettingIcon";
import { Help } from "./SettingControls";
import { CloseIcon } from "./icons";
import { useState, useRef } from "react";
export function Toggle({
  on,
  label,
  disabled,
  onChange,
}: {
  disabled?: boolean;
  on: boolean;
  label: string;
  onChange: (v: boolean) => void;
}) {
  return (
    <button
      type="button"
      disabled={disabled}
      role="switch"
      aria-checked={on}
      aria-label={label}
      className={`ios-toggle${on ? " is-on" : ""}`}
      onClick={(e) => {
        e.stopPropagation();
        onChange(!on);
      }}
    >
      <span className="ios-toggle-thumb" />
    </button>
  );
}

export function Row({
  label,
  hint,
  status,
  hintTitle,
  sub,
  stacked,
  children,
}: {
  label: string;
  hint: React.ReactNode;
  status?: React.ReactNode;
  hintTitle?: string;
  sub?: boolean;
  stacked?: boolean;
  children: React.ReactNode;
}) {
  return (
    <div
      className={`settings-row${sub ? " is-sub" : ""}${stacked ? " is-stacked" : ""}`}
    >
      <div className="settings-row-text">
        <div className="settings-row-label">
          <SettingIcon />
          {label}
          {hint && <Help label={label}>{hint}</Help>}
        </div>
        {status && (
          <div className="settings-row-hint" title={hintTitle}>
            {status}
          </div>
        )}
      </div>
      <div className="settings-row-control">{children}</div>
    </div>
  );
}

function extractMainKey(e: React.KeyboardEvent): string | null {
  const code = e.code || "";
  if (/^Key[A-Z]$/.test(code)) return code.slice(3);
  if (/^Digit[0-9]$/.test(code)) return code.slice(5);
  if (code === "Space" || e.key === " ") return "Space";
  if (code === "Slash" || e.key === "/") return "/";
  if (code === "Semicolon" || e.key === ";") return ";";
  return null;
}

export function ShortcutRecorder({
  value,
  placeholder,
  allowClear = false,
  ariaLabel,
  onCommit,
}: {
  value: string;
  placeholder: string;
  allowClear?: boolean;
  ariaLabel: string;
  onCommit: (next: string) => void;
}) {
  const [recording, setRecording] = useState(false);
  const [livePreview, setLivePreview] = useState("");
  const boxRef = useRef<HTMLButtonElement>(null);

  const stopRecording = () => {
    setRecording(false);
    setLivePreview("");
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLButtonElement>) => {
    if (!recording) {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        e.stopPropagation();
        setRecording(true);
        setLivePreview("");
      }
      return;
    }

    e.preventDefault();
    e.stopPropagation();

    if (e.key === "Escape") {
      stopRecording();
      boxRef.current?.blur();
      return;
    }

    if (
      allowClear &&
      (e.key === "Backspace" || e.key === "Delete") &&
      !e.ctrlKey &&
      !e.altKey &&
      !e.shiftKey &&
      !e.metaKey
    ) {
      stopRecording();
      onCommit("");
      boxRef.current?.blur();
      return;
    }

    const mods: string[] = [];
    if (e.ctrlKey) mods.push("Ctrl");
    if (e.altKey) mods.push("Alt");
    if (e.shiftKey) mods.push("Shift");
    if (e.metaKey) mods.push("Win");

    const mainKey = extractMainKey(e);
    if (!mainKey) {
      setLivePreview(mods.length > 0 ? `${mods.join("+")}+…` : "请按下组合键…");
      return;
    }
    if (mods.length === 0) {
      setLivePreview("需含 Ctrl/Alt/Shift");
      return;
    }

    const combo = `${mods.join("+")}+${mainKey}`;
    stopRecording();
    onCommit(combo);
    boxRef.current?.blur();
  };

  return (
    <div className="pal-shortcut-row">
      <button
        ref={boxRef}
        type="button"
        aria-label={ariaLabel}
        className={`shortcut-recorder${recording ? " is-recording" : ""}${!value ? " is-empty" : ""}`}
        title={
          recording
            ? "直接按下组合键录入，Esc 取消"
            : "点击后直接按键盘组合键录入"
        }
        onClick={(e) => {
          e.stopPropagation();
          setRecording((r) => !r);
          setLivePreview("");
        }}
        onBlur={stopRecording}
        onKeyDown={handleKeyDown}
        onKeyUp={(e) => {
          if (recording) {
            e.preventDefault();
            e.stopPropagation();
            if (!e.ctrlKey && !e.altKey && !e.shiftKey && !e.metaKey) {
              setLivePreview("");
            }
          }
        }}
      >
        {recording ? livePreview || "请按下组合键…" : value || placeholder}
      </button>
      {allowClear && value && !recording && (
        <button
          type="button"
          className="shortcut-clear-btn"
          title="清除热键"
          aria-label="清除热键"
          onClick={(e) => {
            e.stopPropagation();
            onCommit("");
          }}
        >
          <CloseIcon size={10} />
        </button>
      )}
    </div>
  );
}

export function StatusBadge({
  tone,
  children,
}: {
  tone: "ok" | "warn" | "muted";
  children: React.ReactNode;
}) {
  return (
    <span className={`settings-status ${tone}`}>
      <span className="settings-status-dot" aria-hidden />
      {children}
    </span>
  );
}
