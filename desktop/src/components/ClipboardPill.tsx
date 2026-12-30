import type { ClipboardHint, ClipboardHintAction } from "../types";
import { ClipboardIcon, CloseIcon, FolderIcon, LinkIcon, Sparkle, TerminalIcon } from "./icons";

interface PillProps {
  hint: ClipboardHint;
  paused: boolean;
  busyActionId: string | null;
  utoolsQuickKeywords?: ReadonlyArray<string>;
  moreOpen?: boolean;
  onToggleMore?: () => void;
  onAction: (actionId: string) => void;
  onQuickUtools?: (keyword: string) => void;
  onDismiss: () => void;
  onHoverChange: (hovering: boolean) => void;
  onExpand?: () => void;
}

function actionClass(act: ClipboardHintAction): string {
  const kind = act.kind;
  if (act.primary) {
    return (
      "cb-btn is-primary" +
      (kind === "skill" ? " is-skill" : "") +
      (kind === "shell" ? " is-shell" : "")
    );
  }
  if (kind === "skill") return "cb-btn is-skill";
  if (kind === "shell") return "cb-btn is-shell";
  if (kind === "native") return "cb-btn is-native";
  if (kind === "utools") return "cb-btn is-utools";
  return "cb-btn";
}

function actionTitle(act: ClipboardHintAction): string | undefined {
  if (act.kind === "utools") {
    const src = act.pluginName ? `uTools · ${act.pluginName}` : "uTools 指令";
    return act.utoolsKeyword ? `${src}（搜索「${act.utoolsKeyword}」）` : src;
  }
  if (act.kind === "skill") return "灵动岛工作流 Skill";
  if (act.kind === "shell") {
    return act.label.includes("仅打开")
      ? "检测到高危命令：仅打开空终端，不会自动执行"
      : "打开终端并执行命令（保留窗口查看输出）";
  }
  if (act.kind === "native") return "系统原生快捷操作";
  if (act.kind === "link") return "浏览器打开链接";
  return undefined;
}

function renderHintIcon(kind: string) {
  if (kind === "command") return <TerminalIcon size={13} />;
  if (kind === "local_path") return <FolderIcon size={13} />;
  if (kind === "oa_url" || kind === "web_url") return <LinkIcon size={13} />;
  return <ClipboardIcon size={13} />;
}

/**
 * iOS 灵动岛风格「微展开通知卡片」：
 * 复制内容时从顶部胶囊优雅微展开几秒，按意图评分排序展示 Top 3 最优动作，
 * 其余次优/通用动作折叠在「+N」更多区中，不丢弃候选；不抢焦点、悬停暂停倒计时。
 */
export function ClipboardPill({
  hint,
  paused,
  busyActionId,
  utoolsQuickKeywords = [],
  moreOpen = false,
  onToggleMore,
  onAction,
  onQuickUtools,
  onDismiss,
  onHoverChange,
  onExpand,
}: PillProps) {
  const allActions = hint.actions;
  const existingKeywords = new Set(
    allActions
      .map((a) => (a.utoolsKeyword || a.label || "").trim().toLowerCase())
      .filter(Boolean)
  );
  const quickWords = utoolsQuickKeywords
    .map((k) => k.trim())
    .filter((k) => k && !existingKeywords.has(k.toLowerCase()))
    .slice(0, 2);

  const primaryActions = allActions.slice(0, 3);
  const overflowActions = allActions.slice(3);
  const inlineQuickBudget = overflowActions.length === 0 ? Math.max(0, 3 - primaryActions.length) : 0;
  const inlineQuickWords = quickWords.slice(0, inlineQuickBudget);
  const overflowQuickWords = quickWords.slice(inlineQuickBudget);
  const overflowCount = overflowActions.length + overflowQuickWords.length;

  const ttlMs = hint.ttlMs && hint.ttlMs > 0 ? hint.ttlMs : 5500;
  const isOa = hint.kind === "oa_url";
  const isPath = hint.kind === "local_path";
  const isCommand = hint.kind === "command";
  const isDangerCommand = isCommand && !!hint.detail?.includes("高危");

  const renderActionBtn = (act: ClipboardHintAction) => {
    const busy = busyActionId === act.id;
    return (
      <button
        key={act.id}
        type="button"
        disabled={busyActionId !== null}
        className={actionClass(act)}
        title={actionTitle(act)}
        onClick={(e) => {
          e.stopPropagation();
          onAction(act.id);
        }}
      >
        {act.kind === "skill" && !busy && (
          <span className="cb-btn-ico" aria-hidden>
            <Sparkle size={10} />
          </span>
        )}
        {act.kind === "shell" && !busy && (
          <span className="cb-btn-ico" aria-hidden>
            <TerminalIcon size={11} />
          </span>
        )}
        {act.kind === "utools" && !busy && (
          <span className="cb-utools-dot" aria-hidden />
        )}
        <span>{busy ? "…" : act.label}</span>
      </button>
    );
  };

  const renderQuickBtn = (kw: string) => {
    const actionKey = `quick:${kw}`;
    const busy = busyActionId === actionKey;
    return (
      <button
        key={actionKey}
        type="button"
        disabled={busyActionId !== null}
        className="cb-btn is-quick"
        title={`唤起 uTools 并搜索「${kw}」`}
        onClick={(e) => {
          e.stopPropagation();
          onQuickUtools?.(kw);
        }}
      >
        <span className="cb-utools-dot" aria-hidden />
        <span>{busy ? "…" : kw}</span>
      </button>
    );
  };

  return (
    <div
      className="cb-card"
      role="status"
      aria-live="polite"
      onMouseEnter={() => onHoverChange(true)}
      onMouseLeave={() => onHoverChange(false)}
      onClick={(e) => {
        e.stopPropagation();
        onExpand?.();
      }}
    >
      <div className="cb-card-top">
        <span
          className={`cb-card-badge${isOa ? " is-oa" : ""}${isPath ? " is-path" : ""}${isCommand ? (isDangerCommand ? " is-command is-danger" : " is-command") : ""}`}
          aria-hidden
        >
          {renderHintIcon(hint.kind)}
        </span>

        <div className="cb-card-body">
          <div className="cb-card-meta">
            <span className="cb-card-label">{hint.label}</span>
            {(hint.source === "selection" || hint.detail) && (
              <span className="cb-card-detail">
                {hint.source === "selection"
                  ? hint.detail
                    ? `划词 · ${hint.detail}`
                    : "划词"
                  : hint.detail}
              </span>
            )}
          </div>
          {hint.preview && (
            <div
              className={`cb-card-preview${isPath || isCommand ? " is-mono" : ""}`}
              title={hint.preview}
            >
              {hint.preview}
            </div>
          )}
        </div>

        <button
          type="button"
          className="cb-close"
          title="忽略"
          aria-label="关闭剪贴板提示"
          onClick={(e) => {
            e.stopPropagation();
            onDismiss();
          }}
        >
          <CloseIcon size={11} />
        </button>
      </div>

      <div className="cb-card-actions">
        {primaryActions.map(renderActionBtn)}
        {inlineQuickWords.map(renderQuickBtn)}
        {overflowCount > 0 && onToggleMore && (
          <button
            type="button"
            className={`cb-btn is-more${moreOpen ? " is-open" : ""}`}
            aria-expanded={moreOpen}
            title={moreOpen ? "收起其他候选动作" : `展开其余 ${overflowCount} 个按匹配度排序的动作`}
            onClick={(e) => {
              e.stopPropagation();
              onToggleMore();
            }}
          >
            {moreOpen ? "收起" : `+${overflowCount}`}
          </button>
        )}
      </div>

      {moreOpen && overflowCount > 0 && (
        <div className="cb-card-more" onClick={(e) => e.stopPropagation()}>
          {overflowActions.map(renderActionBtn)}
          {overflowQuickWords.map(renderQuickBtn)}
        </div>
      )}

      <span
        key={hint.id}
        className={`cb-progress${paused ? " is-paused" : ""}`}
        style={{ animationDuration: `${ttlMs}ms` }}
        aria-hidden
      />
    </div>
  );
}

/**
 * 展开面板顶部内联的剪贴板感应卡片（用户正停留在展开面板时展示）。
 */
export function ClipboardBanner({
  hint,
  paused,
  busyActionId,
  utoolsQuickKeywords = [],
  onAction,
  onQuickUtools,
  onDismiss,
  onHoverChange,
}: PillProps) {
  const actions = hint.actions.slice(0, 2);
  const existingKeywords = new Set(
    actions
      .map((a) => (a.utoolsKeyword || a.label || "").trim().toLowerCase())
      .filter(Boolean)
  );
  const quickWords = utoolsQuickKeywords
    .map((k) => k.trim())
    .filter((k) => k && !existingKeywords.has(k.toLowerCase()))
    .slice(0, 1);
  const ttlMs = hint.ttlMs && hint.ttlMs > 0 ? hint.ttlMs : 5500;
  const isPath = hint.kind === "local_path";
  const isCommand = hint.kind === "command";
  const isDangerCommand = isCommand && !!hint.detail?.includes("高危");

  return (
    <div
      className="cb-banner"
      role="status"
      aria-live="polite"
      onMouseEnter={() => onHoverChange(true)}
      onMouseLeave={() => onHoverChange(false)}
      onClick={(e) => e.stopPropagation()}
    >
      <span
        className={`cb-badge${isCommand ? (isDangerCommand ? " is-command is-danger" : " is-command") : ""}`}
        aria-hidden
      >
        {renderHintIcon(hint.kind)}
      </span>

      <div className="cb-banner-info">
        <div className="cb-banner-head">
          <span className="cb-banner-label">{hint.label}</span>
          {hint.detail && <span className="cb-banner-detail">{hint.detail}</span>}
        </div>
        {hint.preview && (
          <div className={`cb-banner-preview${isPath || isCommand ? " is-mono" : ""}`} title={hint.preview}>
            {hint.preview}
          </div>
        )}
      </div>

      <div className="cb-actions">
        {actions.map((act) => {
          const busy = busyActionId === act.id;
          return (
            <button
              key={act.id}
              type="button"
              disabled={busyActionId !== null}
              className={actionClass(act)}
              title={actionTitle(act)}
              onClick={(e) => {
                e.stopPropagation();
                onAction(act.id);
              }}
            >
              {busy ? "…" : act.label}
            </button>
          );
        })}
        {quickWords.map((kw) => (
          <button
            key={`quick:${kw}`}
            type="button"
            disabled={busyActionId !== null}
            className="cb-btn is-quick"
            onClick={(e) => {
              e.stopPropagation();
              onQuickUtools?.(kw);
            }}
          >
            {kw}
          </button>
        ))}
        <button
          type="button"
          className="cb-close"
          title="忽略"
          aria-label="关闭剪贴板提示"
          onClick={(e) => {
            e.stopPropagation();
            onDismiss();
          }}
        >
          <CloseIcon size={10} />
        </button>
      </div>

      <span
        key={hint.id}
        className={`cb-progress${paused ? " is-paused" : ""}`}
        style={{ animationDuration: `${ttlMs}ms` }}
        aria-hidden
      />
    </div>
  );
}
