import { useEffect, useMemo, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import type {
  DiskCleanRecord,
  DiskCleanResponse,
  DiskDrive,
  DiskRuleItem,
  DiskScanResponse,
} from "../types";
import {
  diskExitLabel,
  diskMeasurementLabel,
  diskSkipReasonLabel,
  formatBytes,
  formatTime,
} from "../lib/format";
import {
  CheckIcon,
  CloseIcon,
  RefreshIcon,
  ShieldIcon,
  Sparkle,
  TrashIcon,
} from "./icons";

interface Props {
  scan: DiskScanResponse | null;
  scanning: boolean;
  includeDev: boolean;
  scanError: string | null;
  busy: boolean;
  preview: DiskCleanResponse | null;
  result: DiskCleanResponse | null;
  actionError: string | null;
  selectedIds: string[];
  recycleDrives: string[];
  allowRecent: boolean;
  onSelectedIdsChange: (next: string[] | ((prev: string[]) => string[])) => void;
  onRecycleDrivesChange: (next: string[] | ((prev: string[]) => string[])) => void;
  onAllowRecentChange: (allow: boolean) => void;
  onToggleIncludeDev: () => void;
  onScan: (deep?: boolean) => void;
  onPreview: (ids: string[], recycleBinDrives: string[], allowRecent: boolean, permanent?: boolean) => void;
  onExecute: (
    ids: string[],
    recycleBinDrives: string[],
    allowRecent: boolean,
    previewToken?: string,
    permanent?: boolean
  ) => void;
  onClearPreview: () => void;
  onClearResult: () => void;
  onAnalyzeWithCodex: () => void;
}

function isActionableRule(rule: DiskRuleItem): boolean {
  return rule.risk !== "high" && rule.kind !== "deny" && rule.kind !== "report-only";
}

function isSecondaryRule(rule: DiskRuleItem, cleanmgrStatus?: string): boolean {
  if (rule.id === "cleanmgr-system" && cleanmgrStatus && cleanmgrStatus !== "configured") {
    return true;
  }
  if (rule.measurementStatus === "missing") return true;
  if (rule.kind === "directory-contents" && typeof rule.logicalBytes === "number" && rule.logicalBytes === 0) {
    return true;
  }
  if (rule.kind === "native-command" && rule.id !== "cleanmgr-system" && rule.logicalBytes === 0) {
    return true;
  }
  return false;
}

function driveRatio(d: DiskDrive): { pct: number; freePct: number; tone: "ok" | "warn" | "err" } {
  const used = d.Used ?? 0;
  const free = d.Free ?? 0;
  const total = used + free;
  if (total <= 0) return { pct: 0, freePct: 100, tone: "ok" };
  const pct = Math.min(100, Math.max(0, (used / total) * 100));
  const freePct = 100 - pct;
  const tone = freePct < 8 ? "err" : freePct < 15 ? "warn" : "ok";
  return { pct, freePct, tone };
}

function normalizeUnique(list: string[], uppercase = false): string[] {
  const mapped = list.map((x) => (uppercase ? x.trim().toUpperCase() : x.trim())).filter(Boolean);
  return [...new Set(mapped)].sort();
}

function sameStringSet(a: string[], b: string[], uppercase = false): boolean {
  const na = normalizeUnique(a, uppercase);
  const nb = normalizeUnique(b, uppercase);
  if (na.length !== nb.length) return false;
  return na.every((v, i) => v === nb[i]);
}

function shortenPath(raw?: string | null): string {
  const s = (raw || "").trim();
  if (!s) return "—";
  if (s.length <= 36) return s;
  const parts = s.split(/[\\/]+/).filter(Boolean);
  if (parts.length <= 2) return s;
  const tail = parts.slice(-2).join("\\");
  return `…\\${tail}`;
}

function recordSortRank(status: DiskCleanRecord["status"]): number {
  switch (status) {
    case "failed":
      return 0;
    case "preview":
      return 1;
    case "pending":
      return 2;
    case "done":
      return 3;
    case "skipped":
      return 5;
    default:
      return 4;
  }
}

function recentLabel(status?: string) {
  if (status === "recent") return "24h 内有写入";
  if (["safe", "old", "stale"].includes(status ?? "")) return "24h 内无写入";
  return "近期状态未知";
}

const storageFilters = ["全部", "Agent", "项目", "环境", "模型", "依赖"] as const;
function storageGroup(category: string) {
  if (category.startsWith("Agent")) return "Agent";
  if (category.includes("环境")) return "环境";
  if (category.includes("模型")) return "模型";
  if (category === "包管理缓存" || category === "Node 依赖") return "依赖";
  return "项目";
}

function storageImpact(category: string) {
  if (category === "项目数据" || category === "Agent 会话" || category === "Agent 运行数据")
    return "高风险 · 可能包含历史记录、工作区或业务数据，请保留";
  if (category === "Python 环境") return "中风险 · 先确认解释器引用和依赖清单";
  if (category === "本地模型") return "中风险 · 移除后可能需要重新下载模型";
  if (category.endsWith("构建")) return "可重建 · 下次构建需要重新编译，先确认没有运行中的任务";
  if (category === "Agent 缓存") return "中风险 · 可能包含运行时、日志和正在使用的临时文件";
  return "中风险 · 可能需要重新下载依赖或重建缓存";
}

function AgentStorage({ rows, selected, disabled, toggle }: {
  rows: NonNullable<DiskScanResponse["report"]["agentStorage"]>;
  selected: string[];
  disabled: boolean;
  toggle: (id: string) => void;
}) {
  const [filter, setFilter] = useState<string>("全部");
  const [all, setAll] = useState(false);
  const visible = rows.filter(r => filter === "全部" || storageGroup(r.category) === filter);
  if (!rows.length) return null;
  return (
    <section className="dk-group-block">
      <div className="dk-group-label">
        <span>Agent 与开发空间 · {visible.length}</span><span>已选 {selected.filter(id => id.startsWith("artifact-")).length} 项</span>
      </div>
      <div className="dk-storage-filters">
        {selected.some(id => id.startsWith("artifact-")) && (
          <button type="button" className="dk-icon-pill" disabled={disabled}
            onClick={() => selected.filter(id => id.startsWith("artifact-")).forEach(toggle)}>清除选择</button>
        )}
        {storageFilters.map(name => (
          <button type="button" key={name} aria-pressed={filter === name}
            className={`dk-icon-pill${filter === name ? " is-active" : ""}`}
            onClick={() => { setFilter(name); setAll(false); }}>{name}</button>
        ))}
      </div>
      <div className="dk-list-surface">
        {visible.length === 0 && <div className="dk-inspect">此范围未发现匹配目录</div>}
        {visible.slice(0, all ? undefined : 5).map(row => (
          <div key={row.path} className="dk-artifact">
            {row.cleanupId ? (
              <input type="checkbox" aria-label={`选择 ${row.path}`}
                disabled={disabled} checked={selected.includes(row.cleanupId)}
                onChange={() => toggle(row.cleanupId!)} />
            ) : <span className="dk-detail-meta">{row.partial ? "不完整" : "只读"}</span>}
          <details className="dk-inspect">
            <summary className="dk-storage-summary">
              <span className="dk-detail-path">{row.path.split(/[\\/]/).slice(-3).join("/")}</span>
              <span className="dk-detail-meta">{row.category}</span>
              <strong>{row.partial ? "≥ " : ""}{formatBytes(row.logicalBytes)}</strong>
            </summary>
            <div>{row.path}</div>
            <div>{recentLabel(row.recentStatus)}{row.partial && " · 统计不完整"}</div>
            <div>{storageImpact(row.category)}</div>
            <div>{row.cleanupId ? "默认整目录移至回收站" : row.partial
              ? "存在联接或读取失败，不能清理" : "此目录未开放清理，请保留或使用对应工具管理"}</div>
          </details>
          </div>
        ))}
      </div>
      {visible.length > 5 && <button type="button" className="dk-text-toggle inline"
        onClick={() => setAll(!all)}>{all ? "收起" : `查看全部 ${visible.length} 项`}</button>}
    </section>
  );
}

function ruleSubtitle(rule: DiskRuleItem, cleanmgrStatus?: string): string {
  if (rule.id === "cleanmgr-system" && cleanmgrStatus && cleanmgrStatus !== "configured") {
    return "需先以管理员运行 cleanmgr /sageset:1";
  }
  if (rule.measurementStatus === "missing") return "当前路径不存在";
  const parts: string[] = [];
  if (rule.kind === "native-command") {
    parts.push("原生命令 · 不经回收站");
  }
  if (rule.recentStatus === "recent") {
    parts.push("含 24h 内写入");
  } else if (rule.note && parts.length === 0) {
    return rule.note;
  }
  if (parts.length > 0) return parts.join(" · ");
  return recentLabel(rule.recentStatus);
}

function Chevron({ open }: { open: boolean }) {
  return (
    <span className={`dk-chevron${open ? " open" : ""}`} aria-hidden>
      ▸
    </span>
  );
}

export function DiskCleanupPanel({
  scan,
  scanning,
  includeDev,
  scanError,
  busy,
  preview,
  result,
  actionError,
  selectedIds,
  recycleDrives,
  allowRecent,
  onSelectedIdsChange,
  onRecycleDrivesChange,
  onAllowRecentChange,
  onToggleIncludeDev,
  onScan,
  onPreview,
  onExecute,
  onClearPreview,
  onClearResult,
  onAnalyzeWithCodex,
}: Props) {
  const [showSecondary, setShowSecondary] = useState(false);
  const [showRecycle, setShowRecycle] = useState(false);
  const [showReportOnly, setShowReportOnly] = useState(false);
  const [scanAction, setScanAction] = useState<"refresh" | "deep" | null>(null);
  const scanComplete = scanAction && !scanning && !scanError && scan;
  useEffect(() => {
    if (!scanAction || scanning) return;
    const timer = window.setTimeout(() => setScanAction(null), scanError ? 0 : 2200);
    return () => window.clearTimeout(timer);
  }, [scanAction, scanning, scanError]);

  const [showAllSkipped, setShowAllSkipped] = useState(false);
  const [showAllPending, setShowAllPending] = useState(false);

  const stage: "select" | "preview" | "result" = result
    ? "result"
    : preview
      ? "preview"
      : "select";

  useEffect(() => {
    setShowAllSkipped(false);
    setShowAllPending(false);
  }, [preview, result]);

  const report = scan?.report ?? null;
  const drives = useMemo(
    () => (report?.drives ?? []).filter((d) => /^[A-Z]$/i.test(d.Name.trim())),
    [report?.drives]
  );
  const rules = report?.rules ?? [];
  const cleanmgrStatus = report?.cleanmgrStatus?.status;

  const { primaryRules, secondaryRules, recycleRule, reportOnlyRules, ruleById } = useMemo(() => {
    const primary: DiskRuleItem[] = [];
    const secondary: DiskRuleItem[] = [];
    const readonly: DiskRuleItem[] = [];
    const byId = new Map<string, DiskRuleItem>();
    let recycle: DiskRuleItem | null = null;
    for (const r of rules) {
      byId.set(r.id, r);
      if (r.kind === "recycle-bin") {
        recycle = r;
      } else if (isActionableRule(r)) {
        if (["user-temp", "d3ds-cache", "cleanmgr-system"].includes(r.id) || isSecondaryRule(r, cleanmgrStatus)) secondary.push(r);
        else primary.push(r);
      } else {
        readonly.push(r);
      }
    }
    const sortBySize = (a: DiskRuleItem, b: DiskRuleItem) =>
      (b.logicalBytes ?? -1) - (a.logicalBytes ?? -1);
    primary.sort(sortBySize);
    secondary.sort(sortBySize);
    readonly.sort(sortBySize);
    return {
      primaryRules: primary,
      secondaryRules: secondary,
      recycleRule: recycle,
      reportOnlyRules: readonly,
      ruleById: byId,
    };
  }, [rules, cleanmgrStatus]);

  const driveLetters = useMemo(
    () =>
      drives
        .map((d) => d.Name.trim().toUpperCase())
        .filter((name) => /^[A-Z]$/.test(name)),
    [drives]
  );

  const isRecycleSelected = recycleRule ? selectedIds.includes(recycleRule.id) : false;

  // 若用户已选中回收站，自动展开回收站区域以便回看盘符
  useEffect(() => {
    if (isRecycleSelected) setShowRecycle(true);
  }, [isRecycleSelected]);

  const selectablePrimaryIds = useMemo(
    () => primaryRules.map((r) => r.id),
    [primaryRules]
  );

  const allPrimarySelected =
    selectablePrimaryIds.length > 0 &&
    selectablePrimaryIds.every((id) => selectedIds.includes(id));

  const toggleArtifact = (id: string) => {
    if (busy || scanning) return;
    onClearPreview();
    onClearResult();
    onAllowRecentChange(false);
    onRecycleDrivesChange([]);
    onSelectedIdsChange(prev => {
      const items = prev.filter(value => value.startsWith("artifact-"));
      return items.includes(id) ? items.filter(value => value !== id) : [...items, id];
    });
  };

  const toggleAllPrimary = () => {
    if (busy || selectablePrimaryIds.length === 0) return;
    onClearPreview();
    onClearResult();
    onAllowRecentChange(false);
    onRecycleDrivesChange([]);
    if (allPrimarySelected) {
      onSelectedIdsChange((prev) => prev.filter((id) => !selectablePrimaryIds.includes(id)));
    } else {
      onSelectedIdsChange((prev) => {
        const cleaned = prev.filter(id => id !== recycleRule?.id && !id.startsWith("artifact-"));
        return normalizeUnique([...cleaned, ...selectablePrimaryIds]);
      });
    }
  };

  const toggleRule = (rule: DiskRuleItem) => {
    if (busy) return;
    if (rule.id === "cleanmgr-system" && cleanmgrStatus && cleanmgrStatus !== "configured") {
      return;
    }
    onClearPreview();
    onClearResult();
    onAllowRecentChange(false);
    if (rule.kind === "recycle-bin") {
      onSelectedIdsChange((prev) => {
        if (prev.includes(rule.id)) {
          onRecycleDrivesChange([]);
          return [];
        }
        const defaultDrive = driveLetters.includes("C") ? ["C"] : driveLetters.slice(0, 1);
        onRecycleDrivesChange(defaultDrive);
        return [rule.id];
      });
      return;
    }
    onRecycleDrivesChange([]);
    onSelectedIdsChange((prev) => {
      const cleaned = prev.filter(id => id !== recycleRule?.id && !id.startsWith("artifact-"));
      return cleaned.includes(rule.id)
        ? cleaned.filter((id) => id !== rule.id)
        : [...cleaned, rule.id];
    });
  };

  const toggleRecycleDrive = (letter: string) => {
    if (busy || !recycleRule) return;
    onClearPreview();
    onClearResult();
    onSelectedIdsChange([recycleRule.id]);
    onRecycleDrivesChange((prev) =>
      prev.includes(letter) ? prev.filter((d) => d !== letter) : [...prev, letter].sort()
    );
  };

  const selectedBytes = useMemo(() => {
    let sum = 0;
    let hasKnown = false;
    for (const id of selectedIds) {
      const artifact = report?.agentStorage?.find(row => row.cleanupId === id);
      if (artifact) {
        sum += artifact.logicalBytes ?? 0;
        hasKnown = true;
        continue;
      }
      const r = ruleById.get(id);
      if (r && r.kind !== "recycle-bin" && typeof r.logicalBytes === "number") {
        sum += r.logicalBytes;
        hasKnown = true;
      }
    }
    return hasKnown ? sum : null;
  }, [selectedIds, ruleById, report]);

  const canPreview =
    !busy &&
    !scanning &&
    selectedIds.length > 0 &&
    (!isRecycleSelected || recycleDrives.length > 0);

  // 预览态与执行参数严格绑定
  const previewIds = preview?.ids ?? [];
  const previewRecycleDrives =
    preview?.recycleBinDrives ?? (preview && isRecycleSelected ? recycleDrives : []);
  const previewAllowRecent = preview?.allowRecent ?? allowRecent;
  const previewRules = useMemo(
    () => previewIds.map((id) => ruleById.get(id)).filter((r): r is DiskRuleItem => Boolean(r)),
    [previewIds, ruleById]
  );
  const previewIsRecycle = useMemo(() => {
    if (recycleRule && previewIds.includes(recycleRule.id)) return true;
    return previewIds.length === 1 && previewIds[0] === "recycle-bin";
  }, [previewIds, recycleRule]);
  const previewHasNativeCommand = useMemo(
    () => previewRules.some((r) => r.kind === "native-command"),
    [previewRules]
  );
  const previewHasDirRule = useMemo(
    () => previewRules.some((r) => r.kind === "directory-contents"),
    [previewRules]
  );
  const previewMatchesSelection = useMemo(() => {
    if (!preview || previewIds.length === 0) return false;
    if (!sameStringSet(previewIds, selectedIds)) return false;
    if (previewIsRecycle && !sameStringSet(previewRecycleDrives, recycleDrives, true)) return false;
    if (typeof preview.allowRecent === "boolean" && preview.allowRecent !== allowRecent) return false;
    return true;
  }, [preview, previewIds, selectedIds, previewIsRecycle, previewRecycleDrives, recycleDrives, allowRecent]);

  const previewArtifacts = previewIds.some(id => id.startsWith("artifact-"));
  const permanent = previewArtifacts && preview?.permanent === true;
  const previewSafetyText = permanent
    ? "永久删除整个目录及所有内容，无法恢复。请核对以下完整路径。"
    : previewArtifacts
    ? "整目录回收，容量不足时跳过。请先停止相关任务。"
    : previewIsRecycle
    ? `即将清空 ${previewRecycleDrives.join(", ")}: 回收站，清空后不可恢复。`
    : previewHasNativeCommand && previewHasDirRule
      ? "原生命令按工具自身语义清理（不经回收站）；目录项移至回收站。"
      : previewHasNativeCommand
        ? "原生命令按工具自身语义清理，不经过系统回收站。"
        : "仅移至系统回收站，容量不足时跳过。";

  const confirmButtonText = busy
    ? "处理中…"
    : permanent ? "永久删除 · 再次确认" : previewIsRecycle
      ? "确认清空回收站"
      : previewHasNativeCommand
        ? "确认执行清理"
        : "确认移至回收站";

  const devArtifacts = report?.devArtifacts ?? [];
  const unknownDirs = report?.wiztree?.unknownLargeDirs ?? [];
  const paths = new Set([...unknownDirs, ...devArtifacts, ...reportOnlyRules].map(r => r.path));
  const groups = [
    { label: "开发产物", items: devArtifacts },
    { label: "未匹配规则", items: unknownDirs },
    { label: "大目录明细", items: (report?.wiztree?.topDirs ?? []).filter(r => !paths.has(r.path)) },
    { label: "备份", items: report?.staleBackups ?? [] },
  ];
  const readonlyCount = groups.reduce((n, g) => n + g.items.length, reportOnlyRules.length);
  const warnings = [...(report?.warnings ?? []), ...(report?.wiztree?.degradationReasons ?? [])];

  const activeData = result ?? preview;
  const { pendingOrActionRecords, skippedRecords, skippedGroups } = useMemo(() => {
    const raw = (activeData?.records ?? []).filter((r) => r.status !== "start");
    const sorted = [...raw].sort((a, b) => recordSortRank(a.status) - recordSortRank(b.status));
    const nonSkipped = sorted.filter((r) => r.status !== "skipped");
    const skipped = sorted.filter((r) => r.status === "skipped");
    const groupMap = new Map<string, { rawReason: string; label: string; count: number }>();
    for (const r of skipped) {
      const rawReason = (r.reason || "other").trim();
      const label = diskSkipReasonLabel(rawReason);
      const key = rawReason.toLowerCase();
      const existing = groupMap.get(key);
      if (existing) existing.count += 1;
      else groupMap.set(key, { rawReason, label, count: 1 });
    }
    return {
      pendingOrActionRecords: nonSkipped,
      skippedRecords: skipped,
      skippedGroups: [...groupMap.values()].sort((a, b) => b.count - a.count),
    };
  }, [activeData]);

  const visiblePending = showAllPending
    ? pendingOrActionRecords
    : pendingOrActionRecords.slice(0, 6);
  const lastScanned = scan?.scannedAt ? formatTime(new Date(scan.scannedAt)) : null;

  const handleToggleAllowRecentInPreview = (checked: boolean) => {
    if (busy || !preview) return;
    onAllowRecentChange(checked);
    onPreview(preview.ids, previewRecycleDrives, checked, permanent);
  };

  const renderRuleRow = (r: DiskRuleItem) => {
    const checked = selectedIds.includes(r.id);
    const unconfigured =
      r.id === "cleanmgr-system" && cleanmgrStatus && cleanmgrStatus !== "configured";
    const measureHint = diskMeasurementLabel(r.measurementStatus);
    const sizeText =
      typeof r.logicalBytes === "number" ? formatBytes(r.logicalBytes) : measureHint || "—";
    const sub = ruleSubtitle(r, cleanmgrStatus);
    const isZero = r.logicalBytes === 0;
    const isRecent = r.recentStatus === "recent";

    return (
      <div key={r.id} className="dk-cache-item">
      <button
        aria-pressed={checked}
        type="button"
        className={`dk-row${checked ? " is-selected" : ""}${unconfigured ? " is-disabled" : ""}`}
        disabled={busy || Boolean(unconfigured)}
        onClick={() => toggleRule(r)}
      >
        <span className={`dk-check${checked ? " is-on" : ""}`} aria-hidden>
          {checked ? <CheckIcon size={10} /> : null}
        </span>
        <span className="dk-row-body">
          <span className="dk-row-title">{r.title}</span>
          <span className={`dk-row-sub${isRecent && !unconfigured ? " is-amber" : ""}`}>
            {sub}
          </span>
        </span>
        <span className={`dk-row-size${isZero || unconfigured ? " is-muted" : ""}`}>
          {sizeText}
        </span>
      </button>
      <details className="dk-inspect">
        <summary>明细 · {r.risk === "low" ? "低风险" : "中风险"} · {recentLabel(r.recentStatus)}</summary>
        <div>{r.id} · 分配 {formatBytes(r.allocatedBytes)}{r.partial && " · 统计不完整"}</div>
        <div>{r.path || r.command || r.title}</div>
        {(r.rootIsReparse || r.containsReparse) && <div>存在联接，预览时检查</div>}
        <div>{r.note}</div>
      </details>
      </div>
    );
  };

  const resultExit = result ? diskExitLabel(result.exitCode) : null;

  return (
    <div className="dk-panel" onClick={(e) => e.stopPropagation()}>
      {/* 紧凑一体式存储条 */}
      {drives.length > 0 && (
        <div className="dk-storage-bar">
          <div className="dk-drives">
            {drives.map((d, i) => {
              const info = driveRatio(d);
              return (
                <div key={d.Name} className={`dk-drive${i > 0 ? " has-sep" : ""}`}>
                  <div className="dk-drive-line">
                    <span className="dk-drive-name">{d.Name}:</span>
                    <span className={`dk-drive-free is-${info.tone}`}>
                      剩 {formatBytes(d.Free)}
                    </span>
                  </div>
                  <div className="dk-meter">
                    <div
                      className={`dk-meter-fill is-${info.tone}`}
                      style={{ width: `${info.pct}%` }}
                    />
                  </div>
                </div>
              );
            })}
          </div>
          <div className="dk-bar-actions">
            <button
              type="button"
              className={`dk-icon-pill${includeDev ? " is-active" : ""}`}
              onClick={onToggleIncludeDev}
              disabled={scanning || busy}
              title="扩展到 D 盘 workspace 系列目录，最多 6 层，仅报告"
            >
              扩展项目
            </button>
            <button
              type="button"
              className="dk-icon-btn"
              onClick={() => { setScanAction("refresh"); onScan(); }}
              disabled={scanning || busy}
              title={lastScanned ? `重新扫描（上次 ${lastScanned}）` : "扫描磁盘"}
              aria-label={scanning ? "扫描中" : scanComplete ? "扫描完成" : "扫描磁盘"}
            >
              <span className={scanning ? "disk-spin" : undefined}>
                {scanComplete ? <CheckIcon size={12} /> : <RefreshIcon size={12} />}
              </span>
            </button>
          </div>
        </div>
      )}

      {!drives.length && (
        <div className="dk-empty-bar">
          <span className="dk-empty-meta">
            {scanning ? "正在扫描磁盘…" : "扫描 Agent 与开发空间"}
          </span>
          <button
            type="button"
            className="dk-icon-pill is-active"
            onClick={() => { setScanAction("refresh"); onScan(); }}
            disabled={scanning || busy}
          >
            <span className={scanning ? "disk-spin" : undefined}>
              <RefreshIcon size={11} />
            </span>
            {scanning ? "扫描中" : "扫描"}
          </button>
        </div>
      )}

      {scanError && <div className="dk-inline-err">{scanError}</div>}
      {actionError && <div className="dk-inline-err">{actionError}</div>}

      {/* 分步三态视图：Select → Preview → Result */}
      <AnimatePresence mode="wait" initial={false}>
        {stage === "preview" && preview ? (
          <motion.div
            key="dk-preview"
            className="dk-stage"
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={{ duration: 0.16 }}
          >
            <div className="dk-subhead">
              <button
                type="button"
                className="dk-back-btn"
                disabled={busy}
                onClick={onClearPreview}
              >
                ‹ 返回修改
              </button>
              <span className="dk-subhead-title">确认清理</span>
              <span className="dk-subhead-meta">已选 {previewIds.length} 项规则</span>
            </div>

            <div className="dk-hero-card">
              <div className="dk-hero-stats">
                <div className="dk-stat">
                  <span className={`dk-stat-num${preview.summary.preview > 0 ? " is-blue" : " is-muted"}`}>
                    {preview.summary.preview}
                  </span>
                  <span className="dk-stat-label">待清理项</span>
                </div>
                <div className="dk-stat-sep" aria-hidden />
                <div className="dk-stat">
                  <span className={`dk-stat-num${preview.summary.skipped > 0 ? " is-amber" : " is-muted"}`}>
                    {preview.summary.skipped}
                  </span>
                  <span className="dk-stat-label">已跳过（保护）</span>
                </div>
              </div>
              <div className={permanent ? "dk-hero-note dk-danger" : "dk-hero-note"}>
                <ShieldIcon size={12} />
                <span>{previewSafetyText}</span>
              </div>
            </div>

            {!previewMatchesSelection && (
              <div className="dk-inline-warn">
                当前选项与预览不一致，请点击「返回修改」或切换下方开关重新预览。
              </div>
            )}

            <div className="dk-detail-scroll">
              {pendingOrActionRecords.length > 0 && (
                <div className="dk-group-block">
                  <div className="dk-group-label">
                    <span>待清理明细 · {pendingOrActionRecords.length}</span>
                  </div>
                  <div className="dk-list-surface">
                    {visiblePending.map((rec, i) => {
                      const title = previewArtifacts ? rec.path : shortenPath(rec.path || rec.id);
                      const rule = rec.id ? ruleById.get(rec.id) : undefined;
                      const meta =
                        rec.reason && rec.reason !== rec.path && rec.reason !== rec.id
                          ? shortenPath(rec.reason)
                          : rule?.kind === "native-command"
                            ? "原生命令"
                            : permanent ? "永久删除" : "移至回收站";
                      return (
                        <div key={`${rec.id}-${rec.path}-${i}`} className="dk-detail-row">
                          <span className="dk-dot is-blue" aria-hidden />
                          <span className={previewArtifacts ? "dk-artifact-path" : "dk-detail-path"} title={rec.path ?? rec.id ?? ""}>
                            {title}
                          </span>
                          <span className="dk-detail-meta">{meta}</span>
                        </div>
                      );
                    })}
                  </div>
                  {pendingOrActionRecords.length > 6 && (
                    <button
                      type="button"
                      className="dk-text-toggle"
                      onClick={() => setShowAllPending((v) => !v)}
                    >
                      {showAllPending
                        ? "收起部分明细"
                        : `查看全部 ${pendingOrActionRecords.length} 条待清理项`}
                    </button>
                  )}
                </div>
              )}

              {skippedRecords.length > 0 && (
                <div className="dk-group-block">
                  <div className="dk-group-label">
                    <span>已跳过明细 · {skippedRecords.length}</span>
                    <button
                      type="button"
                      className="dk-text-toggle inline"
                      onClick={() => setShowAllSkipped((v) => !v)}
                    >
                      {showAllSkipped ? "收起" : "展开路径"}
                    </button>
                  </div>
                  <div className="dk-list-surface">
                    {!showAllSkipped ? (
                      skippedGroups.map((g) => (
                        <div key={g.rawReason} className="dk-detail-row">
                          <span className="dk-dot is-amber" aria-hidden />
                          <span className="dk-detail-path" title={g.rawReason}>
                            {g.label}
                          </span>
                          <span className="dk-detail-meta">{g.count} 项</span>
                        </div>
                      ))
                    ) : (
                      skippedRecords.map((rec, i) => (
                        <div key={`${rec.id}-${rec.path}-${i}`} className="dk-detail-row">
                          <span className="dk-dot is-amber" aria-hidden />
                          <span className="dk-detail-path" title={rec.path ?? rec.id ?? ""}>
                            {shortenPath(rec.path || rec.id)}
                          </span>
                          <span className="dk-detail-meta" title={rec.reason ?? ""}>
                            {diskSkipReasonLabel(rec.reason)}
                          </span>
                        </div>
                      ))
                    )}
                  </div>
                </div>
              )}

              {preview.messages.length > 0 && (
                <div className="dk-msg-line">{preview.messages.slice(0, 2).join(" · ")}</div>
              )}
              {preview.stderr && <div className="dk-msg-line">{preview.stderr}</div>}
            </div>

            {previewArtifacts && (
              <label className="dk-switch-row">
                <span className="dk-switch-copy">
                  <span className="dk-switch-title dk-danger">本次允许永久删除</span>
                  <span className="dk-switch-sub">重新预览 · 不经回收站 · 需系统二次确认</span>
                </span>
                <input type="checkbox" checked={permanent} disabled={busy}
                  onChange={e => onPreview(preview.ids, [], allowRecent, e.target.checked)} />
                <span className={`dk-toggle dk-danger-toggle${permanent ? " is-on" : ""}`} aria-hidden>
                  <span className="dk-toggle-knob" />
                </span>
              </label>
            )}
            {!previewIsRecycle && (
              <label className="dk-switch-row">
                <span className="dk-switch-copy">
                  <span className="dk-switch-title">同时清理 24h 内写入项</span>
                  <span className="dk-switch-sub">切换后自动重新预览，仅解除时间保护</span>
                </span>
                <input
                  type="checkbox"
                  checked={allowRecent}
                  disabled={busy}
                  onChange={(e) => handleToggleAllowRecentInPreview(e.target.checked)}
                />
                <span className={`dk-toggle${allowRecent ? " is-on" : ""}`} aria-hidden>
                  <span className="dk-toggle-knob" />
                </span>
              </label>
            )}

            <div className="dk-footer">
              <button
                type="button"
                className="dk-btn-ghost"
                disabled={busy}
                onClick={onClearPreview}
              >
                取消
              </button>
              <button
                type="button"
                className={permanent ? "dk-btn-primary dk-danger-btn" : "dk-btn-primary"}
                disabled={
                  busy ||
                  !previewMatchesSelection ||
                  (previewArtifacts && !preview.previewToken) ||
                  (preview.summary.preview === 0 && !previewIsRecycle)
                }
                onClick={() =>
                  onExecute(
                    preview.ids,
                    previewRecycleDrives,
                    previewAllowRecent,
                    preview.previewToken,
                    permanent
                  )
                }
              >
                <CheckIcon size={12} />
                {confirmButtonText}
              </button>
            </div>
          </motion.div>
        ) : stage === "result" && result && resultExit ? (
          <motion.div
            key="dk-result"
            className="dk-stage"
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={{ duration: 0.16 }}
          >
            <div role="status" className={`dk-result-banner is-${resultExit.tone}`}>
              <span className={`dk-result-badge is-${resultExit.tone}`}>
                {resultExit.text}
              </span>
              <span className="dk-result-summary">
                成功 {result.summary.done} · 跳过 {result.summary.skipped} · 失败 {result.summary.failed}
              </span>
              <button
                type="button"
                className="dk-icon-btn ghost"
                onClick={onClearResult}
                aria-label="关闭结果"
              >
                <CloseIcon size={11} />
              </button>
            </div>

            <div className="dk-detail-scroll">
              {pendingOrActionRecords.length > 0 && (
                <div className="dk-group-block">
                  <div className="dk-group-label">
                    <span>执行明细 · {pendingOrActionRecords.length}</span>
                  </div>
                  <div className="dk-list-surface">
                    {visiblePending.map((rec, i) => (
                      <div key={`${rec.id}-${rec.path}-${i}`} className="dk-detail-row">
                        <span
                          className={`dk-dot ${rec.status === "failed" ? "is-red" : "is-green"}`}
                          aria-hidden
                        />
                        <span className="dk-detail-path" title={rec.path ?? rec.id ?? ""}>
                          {shortenPath(rec.path || rec.id)}
                        </span>
                        <span className="dk-detail-meta">
                          {rec.status === "failed" ? "失败" : "完成"}
                        </span>
                      </div>
                    ))}
                  </div>
                  {pendingOrActionRecords.length > 6 && (
                    <button
                      type="button"
                      className="dk-text-toggle"
                      onClick={() => setShowAllPending((v) => !v)}
                    >
                      {showAllPending
                        ? "收起部分明细"
                        : `查看全部 ${pendingOrActionRecords.length} 条`}
                    </button>
                  )}
                </div>
              )}

              {skippedRecords.length > 0 && (
                <div className="dk-group-block">
                  <div className="dk-group-label">
                    <span>已跳过 · {skippedRecords.length}</span>
                    <button
                      type="button"
                      className="dk-text-toggle inline"
                      onClick={() => setShowAllSkipped((v) => !v)}
                    >
                      {showAllSkipped ? "收起" : "展开路径"}
                    </button>
                  </div>
                  <div className="dk-list-surface">
                    {!showAllSkipped ? (
                      skippedGroups.map((g) => (
                        <div key={g.rawReason} className="dk-detail-row">
                          <span className="dk-dot is-amber" aria-hidden />
                          <span className="dk-detail-path">{g.label}</span>
                          <span className="dk-detail-meta">{g.count} 项</span>
                        </div>
                      ))
                    ) : (
                      skippedRecords.map((rec, i) => (
                        <div key={`${rec.id}-${rec.path}-${i}`} className="dk-detail-row">
                          <span className="dk-dot is-amber" aria-hidden />
                          <span className="dk-detail-path" title={rec.path ?? rec.id ?? ""}>
                            {shortenPath(rec.path || rec.id)}
                          </span>
                          <span className="dk-detail-meta">{diskSkipReasonLabel(rec.reason)}</span>
                        </div>
                      ))
                    )}
                  </div>
                </div>
              )}

              {result.messages.length > 0 && (
                <div className="dk-msg-line">{result.messages.slice(0, 3).join(" · ")}</div>
              )}
              {result.stderr && <div className="dk-msg-line">{result.stderr}</div>}
            </div>

            <div className="dk-footer">
              <button
                type="button"
                className="dk-btn-ghost"
                onClick={() => { setScanAction("refresh"); onScan(); }}
                disabled={scanning || busy}
              >
                重新扫描
              </button>
              <button
                type="button"
                className="dk-btn-primary"
                onClick={onClearResult}
              >
                返回列表
              </button>
            </div>
          </motion.div>
        ) : (
          <motion.div
            key="dk-select"
            className="dk-stage"
            initial={{ opacity: 0, y: 4 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={{ duration: 0.14 }}
          >
            {!report && !scanning && !scanError ? (
              <div className="dk-empty-hint">
                点击右上角扫描，盘点当前盘符空间与可安全清理项。
              </div>
            ) : null}

            {report && (
              <div className="dk-scroll">
                <div className="dk-group-label">
                  <span role="status">
                    {scanning ? "本地扫描中…" : scanComplete
                      ? scanAction === "deep" ? "全盘深扫完成" : "扫描完成"
                      : "本机检测 · 无需 AI"}
                  </span>
                  <button type="button" className="dk-text-toggle inline" disabled={scanning || busy}
                    title="扫描 C/D 盘及开发产物，可能耗时数分钟并生成较大的本地 CSV 快照"
                    onClick={() => { setShowReportOnly(true); setScanAction("deep"); onScan(true); }}>
                    {scanAction === "deep" && scanning ? "深扫中…" : "全盘深扫"}
                  </button>
                </div>
                {warnings.map((w, i) => <div className="dk-msg-line" key={i}>{w}</div>)}
                {report.agentStorage && <AgentStorage key={scan?.scannedAt} rows={report.agentStorage}
                  selected={selectedIds} disabled={busy || scanning} toggle={toggleArtifact} />}
                {primaryRules.length > 0 && (
                  <div className="dk-group-block">
                    <div className="dk-group-label">
                      <span>开发缓存 · {primaryRules.length}</span>
                      <button
                        type="button"
                        className="dk-text-toggle inline"
                        disabled={busy}
                        onClick={toggleAllPrimary}
                      >
                        {allPrimarySelected ? "取消全选" : "全选"}
                      </button>
                    </div>
                    <div className="dk-list-surface">
                      {primaryRules.map(renderRuleRow)}
                    </div>
                  </div>
                )}

                {/* 折叠区：0 B / 不存在 / 未配置项 */}
                {secondaryRules.length > 0 && (
                  <div className="dk-disclosure">
                    <button
                      type="button"
                      className="dk-disclosure-head"
                      onClick={() => setShowSecondary((v) => !v)}
                    >
                      <span className="dk-disclosure-left">
                        <Chevron open={showSecondary} />
                        <span>系统清理与暂不可用项</span>
                      </span>
                      <span className="dk-disclosure-count">{secondaryRules.length}</span>
                    </button>
                    {showSecondary && (
                      <div className="dk-list-surface dk-disclosure-body">
                        {secondaryRules.map(renderRuleRow)}
                      </div>
                    )}
                  </div>
                )}

                {/* 折叠区：清空回收站（单独高风险操作） */}
                {recycleRule && (
                  <div className="dk-disclosure">
                    <button
                      type="button"
                      className="dk-disclosure-head"
                      onClick={() => setShowRecycle((v) => !v)}
                    >
                      <span className="dk-disclosure-left">
                        <Chevron open={showRecycle} />
                        <TrashIcon size={11} />
                        <span>清空回收站</span>
                      </span>
                      <span className="dk-disclosure-count">
                        {isRecycleSelected ? `已选 ${recycleDrives.join(", ")}:` : "单独执行"}
                      </span>
                    </button>
                    {showRecycle && (
                      <div className="dk-recycle-body">
                        <span className="dk-recycle-hint">
                          选择要清空的盘符（清空后不可恢复，不受 24h 保护）：
                        </span>
                        <div className="dk-drive-chips">
                          {driveLetters.map((letter) => {
                            const active = isRecycleSelected && recycleDrives.includes(letter);
                            return (
                              <button
                                key={letter}
                                type="button"
                                className={`dk-icon-pill${active ? " is-active" : ""}`}
                                disabled={busy}
                                onClick={() => toggleRecycleDrive(letter)}
                              >
                                {letter}:
                              </button>
                            );
                          })}
                        </div>
                      </div>
                    )}
                  </div>
                )}

                {/* 折叠区：仅报告 / 禁止自动清理 */}
                {readonlyCount > 0 && (
                  <div className="dk-disclosure">
                    <button
                      type="button"
                      className="dk-disclosure-head"
                      onClick={() => setShowReportOnly((v) => !v)}
                    >
                      <span className="dk-disclosure-left">
                        <Chevron open={showReportOnly} />
                        <span>仅报告 · 禁止自动清理</span>
                      </span>
                      <span className="dk-disclosure-count">{readonlyCount}</span>
                    </button>
                    {showReportOnly && (
                      <div className="dk-list-surface dk-disclosure-body">
                        <div className="dk-inspect">目录包含子目录，容量不可累加。展开可选取路径。</div>
                        {groups.map(({ label, items }) => items.length > 0 && (
                          <div key={label}>
                            <div className="dk-group-label">{label} · {items.length}</div>
                            {[...items].sort((a,b) => (b.logicalBytes ?? 0) - (a.logicalBytes ?? 0)).map(a => (
                              <details key={a.path} className="dk-inspect">
                                <summary>{formatBytes(a.logicalBytes)} · {shortenPath(a.path)}</summary>
                                <div>{a.path}</div>
                                <div>{recentLabel("recentStatus" in a ? String(a.recentStatus) : undefined)}</div>
                              </details>
                            ))}
                          </div>
                        ))}
                        {reportOnlyRules.map(r => (
                          <details key={r.id} className="dk-inspect">
                            <summary>{formatBytes(r.logicalBytes)} · {r.title} · {r.risk === "high" ? "高风险" : "中风险"}</summary>
                            <div>{r.id} · {recentLabel(r.recentStatus)} · 分配 {formatBytes(r.allocatedBytes)}{r.partial && " · 统计不完整"}</div>
                            <div>{r.path || diskMeasurementLabel(r.measurementStatus)}</div>
                            <div>{r.note}</div>
                          </details>
                        ))}
                      </div>
                    )}
                  </div>
                )}
              </div>
            )}

            {/* 底部唯一行动条 */}
            <div className="dk-footer">
              <button
                type="button"
                className="dk-btn-primary"
                disabled={!canPreview}
                onClick={() => onPreview(selectedIds, recycleDrives, allowRecent)}
              >
                {busy
                  ? "预览中…"
                  : selectedIds.length === 0
                    ? "请勾选要清理的项目"
                    : isRecycleSelected
                      ? `预览清空（${recycleDrives.join(", ")}:）`
                      : `预览清理 · ${selectedIds.length} 项${selectedBytes !== null ? ` · ${formatBytes(selectedBytes)}` : ""}`}
              </button>
              <button
                type="button"
                className="dk-link-subtle"
                onClick={onAnalyzeWithCodex}
                title="拉起 Codex 工作流深入排查未知大目录"
              >
                <Sparkle size={11} />
                AI 分析
              </button>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
