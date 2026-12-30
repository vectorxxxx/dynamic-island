import { Info, RotateCcw } from "lucide-react";
import * as Tooltip from "@radix-ui/react-tooltip";
import * as Slider from "@radix-ui/react-slider";
import { useEffect, useRef, useState } from "react";
import { duration, type DurationConfig } from "../lib/settings";

export function Help({
  label,
  children,
}: {
  label: string;
  children: React.ReactNode;
}) {
  const [open, setOpen] = useState(false);
  return (
    <Tooltip.Root open={open} onOpenChange={setOpen}>
      <Tooltip.Trigger
        type="button"
        className="setting-help"
        aria-label={label + "说明"}
        onClick={() => setOpen(true)}
      >
        <Info size={13} aria-hidden />
      </Tooltip.Trigger>
      <Tooltip.Portal>
        <Tooltip.Content
          side="top"
          sideOffset={5}
          collisionPadding={10}
          className="setting-tip"
          onEscapeKeyDown={(e) => {
            e.preventDefault();
            setOpen(false);
          }}
        >
          {children}
          <Tooltip.Arrow fill="#30333a" />
        </Tooltip.Content>
      </Tooltip.Portal>
    </Tooltip.Root>
  );
}

export function DurationEditor({
  ms,
  save,
  config = duration,
  ariaLabel = "停留时长（秒）",
  inputLabel = "停留秒数",
}: {
  ms: number;
  save: (ms: number) => void;
  config?: DurationConfig;
  ariaLabel?: string;
  inputLabel?: string;
}) {
  const initial = String(ms / 1000);
  const defaultSec = String(config.defaultMs / 1000);
  const [draft, setDraft] = useState(initial);
  const [error, setError] = useState(false);
  const cancel = useRef(false);
  useEffect(() => setDraft(initial), [initial]);
  function commit(raw: string) {
    const value = config.parse(raw);
    setError(value === null);
    setDraft(value === null ? initial : String(value / 1000));
    if (value !== null && value !== ms) save(value);
  }
  const sliderSec = Math.min(
    config.max,
    Math.max(config.min, (config.parse(draft) ?? ms) / 1000),
  );
  return (
    <div className="duration-editor">
      <Slider.Root
        className="duration-track"
        min={config.min}
        max={config.max}
        step={config.step}
        value={[sliderSec]}
        onValueChange={([v]) => setDraft(String(v))}
        onValueCommit={([v]) => commit(String(v))}
      >
        <Slider.Track>
          <Slider.Range />
        </Slider.Track>
        <Slider.Thumb
          aria-label={ariaLabel}
          aria-valuetext={draft + " 秒"}
        />
      </Slider.Root>
      <input
        type="number"
        aria-label={inputLabel}
        min={config.min}
        max={config.max}
        step="any"
        value={draft}
        onChange={(e) => {
          setError(false);
          setDraft(e.currentTarget.value);
        }}
        onBlur={() => {
          if (!cancel.current) commit(draft);
          cancel.current = false;
        }}
        onKeyDown={(e) => {
          if (e.key === "Escape") {
            e.stopPropagation();
            cancel.current = true;
            setDraft(initial);
            setError(false);
            e.currentTarget.blur();
          }
          if (e.key === "Enter") e.currentTarget.blur();
        }}
      />{" "}
      秒
      <button
        type="button"
        className="settings-link-btn"
        aria-label={`恢复默认 ${defaultSec} 秒`}
        title={`恢复默认 ${defaultSec} 秒`}
        onClick={() => commit(defaultSec)}
      >
        <RotateCcw size={14} aria-hidden />
      </button>
      {error && (
        <small role="alert">
          请输入大于 0 且不超过 {config.max} 秒的数值
        </small>
      )}
    </div>
  );
}
