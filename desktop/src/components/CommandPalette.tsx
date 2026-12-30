import { useEffect, useMemo, useRef, useState } from "react";
import type { HubWorkflow, PaletteContext } from "../types";
import { CloseIcon, LinkIcon, SearchIcon, Sparkle, TerminalIcon } from "./icons";

export interface PaletteItem {
  id: string;
  kind: "oa_config" | "oa_open" | "workflow" | "utools";
  title: string;
  subtitle: string;
  badge?: string;
  workflow?: HubWorkflow;
  url?: string;
}

interface Props {
  workflows: HubWorkflow[];
  context: PaletteContext | null;
  query: string;
  realLaunch: boolean;
  shortcutLabel: string;
  onQueryChange: (q: string) => void;
  onClearContext: () => void;
  onExecute: (item: PaletteItem, query: string) => void;
  onClose: () => void;
}

const MAX_VISIBLE = 7;

export function CommandPalette({
  workflows,
  context,
  query,
  realLaunch,
  shortcutLabel,
  onQueryChange,
  onClearContext,
  onExecute,
  onClose,
}: Props) {
  const [activeIdx, setActiveIdx] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    setActiveIdx(0);
    const id = requestAnimationFrame(() => {
      inputRef.current?.focus();
    });
    return () => cancelAnimationFrame(id);
  }, [context?.kind, context?.url]);

  const items = useMemo<PaletteItem[]>(() => {
    const q = query.trim().toLowerCase();
    const list: PaletteItem[] = [];
    const hasOaUrl = context?.kind === "oa_url" && !!context.url;

    const matched = workflows.filter((wf) =>
      wf.enabled && (!q || [wf.id, wf.title, wf.skill, wf.group, ...(wf.aliases ?? [])]
        .some((s) => s.toLowerCase().includes(q)))
    );

    // Show only configured, enabled actions that can accept the current link.
    if (hasOaUrl && context?.url) {
      for (const wf of matched) {
        if (wf.contextMode !== "demand") continue;
        list.push({
          id: `oa:wf:${wf.id}`,
          kind: "oa_config",
          title: wf.title,
          subtitle: "携带当前链接发起",
          badge: realLaunch ? "启动" : "预演",
          url: context.url,
          workflow: wf,
        });
      }
      if (!q || "在浏览器打开链接".includes(q)) {
        list.push({
          id: "oa:open-url",
          kind: "oa_open",
          title: "在浏览器打开链接",
          subtitle: context.preview || context.url,
          badge: "链接",
          url: context.url,
        });
      }
    }

    for (const wf of matched) {
      if (hasOaUrl && wf.contextMode === "demand") continue;
      list.push({
        id: `wf:${wf.id}`,
        kind: "workflow",
        title: wf.title,
        subtitle: wf.group + (wf.contextMode === "demand" ? " · 需页面链接" : ""),
        badge: wf.contextMode === "demand" ? "链接" : realLaunch ? "启动" : "预演",
        workflow: wf,
      });
    }

    // 永远保留「在 uTools 中打开」兜底出口
    const utoolsMatches = !q || "utools 打开 搜索 插件 超级面板".includes(q);
    const capped = list.slice(0, utoolsMatches ? MAX_VISIBLE - 1 : MAX_VISIBLE);
    capped.push({
      id: "ext:utools",
      kind: "utools",
      title: "在 uTools 中打开",
      subtitle: q
        ? `切换到 uTools 继续处理「${q}」`
        : context?.kind === "text" || context?.kind === "oa_url" || context?.kind === "command"
          ? "交由 uTools 处理当前剪贴板内容"
          : "打开 uTools 搜索与通用工具",
      badge: "uTools",
    });

    return capped;
  }, [workflows, context, query, realLaunch]);

  useEffect(() => {
    setActiveIdx((prev) => (items.length === 0 ? 0 : Math.min(prev, items.length - 1)));
  }, [items.length]);

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      if (items.length > 0) setActiveIdx((i) => (i + 1) % items.length);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      if (items.length > 0) setActiveIdx((i) => (i - 1 + items.length) % items.length);
    } else if (e.key === "Enter") {
      e.preventDefault();
      const target = items[activeIdx] ?? items[0];
      if (target) onExecute(target, query.trim());
    } else if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onClose();
    }
  };

  const hasContext = context && context.kind !== "none";

  return (
    <div
      className="pal-shell"
      onClick={(e) => e.stopPropagation()}
      onKeyDown={handleKeyDown}
    >
      <div className="pal-head">
        <span className="pal-search-ico" aria-hidden>
          <SearchIcon size={15} />
        </span>

        {hasContext && (
          <span
            className={`pal-ctx-chip${context.kind === "oa_url" ? " is-oa" : ""}`}
            title={context.url || context.preview}
          >
            {context.kind === "oa_url" ? (
              <LinkIcon size={10} />
            ) : context.kind === "command" ? (
              <TerminalIcon size={10} />
            ) : null}
            <span className="pal-ctx-text">
              {context.kind === "oa_url"
                ? context.label || "页面链接"
                : context.kind === "command"
                  ? `命令 · ${context.charCount ?? context.preview.length} 字`
                  : `文本 · ${context.charCount ?? context.preview.length} 字`}
            </span>
            <button
              type="button"
              className="pal-ctx-x"
              title="移除当前上下文"
              aria-label="移除当前上下文"
              onClick={(e) => {
                e.stopPropagation();
                onClearContext();
                inputRef.current?.focus();
              }}
            >
              <CloseIcon size={9} />
            </button>
          </span>
        )}

        <input
          ref={inputRef}
          type="text"
          className="pal-input"
          value={query}
          placeholder={
            context?.kind === "oa_url"
              ? "选择链接动作或搜索工作流…"
              : "搜工作流或按回车交给 uTools…"
          }
          onChange={(e) => {
            onQueryChange(e.target.value);
            setActiveIdx(0);
          }}
          aria-label="灵动岛快捷命令搜索"
        />

        <button
          type="button"
          className="pal-esc-cap"
          title="关闭 (Esc)"
          onClick={(e) => {
            e.stopPropagation();
            onClose();
          }}
        >
          ESC
        </button>
      </div>

      <div className="pal-list" role="listbox" aria-label="可执行动作">
        {items.map((item, idx) => {
          const active = idx === activeIdx;
          return (
            <button
              key={item.id}
              type="button"
              role="option"
              aria-selected={active}
              className={`pal-item${active ? " is-active" : ""}${
                item.kind === "oa_config" ? " is-featured" : ""
              }${item.kind === "utools" ? " is-utools" : ""}`}
              onMouseEnter={() => {
                setActiveIdx(idx);
              }}
              onClick={(e) => {
                e.stopPropagation();
                onExecute(item, query.trim());
              }}
            >
              <span className={`pal-item-ico is-${item.kind}`} aria-hidden>
                {item.kind === "oa_open" ? (
                  <LinkIcon size={12} />
                ) : item.kind === "utools" ? (
                  <SearchIcon size={12} />
                ) : (
                  <Sparkle size={12} />
                )}
              </span>

              <div className="pal-item-body">
                <span className="pal-item-title">{item.title}</span>
                <span className="pal-item-sub">{item.subtitle}</span>
              </div>

              {item.badge && (
                <span className={`pal-item-badge is-${item.kind}`}>
                  {item.badge}
                </span>
              )}
              {active && <span className="pal-enter-glyph" aria-hidden>↵</span>}
            </button>
          );
        })}
      </div>

      <div className="pal-foot">
        <div className="pal-hints">
          <span><kbd>↑↓</kbd> 选择</span>
          <span><kbd>↵</kbd> 执行</span>
          <span><kbd>{shortcutLabel}</kbd> 呼出 / 收起</span>
        </div>
        <span className={`pal-mode-tag${realLaunch ? " is-real" : ""}`}>
          {realLaunch ? "真实启动模式" : "干跑预演模式"}
        </span>
      </div>
    </div>
  );
}
