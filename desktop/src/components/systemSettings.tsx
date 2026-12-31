import type {
  SettingsProps,
  SectionGroup,
  SettingExtras,
} from "./SettingsView";
import { ChevronRight } from "lucide-react";
import { Row } from "./SettingRows";
import { useState } from "react";
import { preferences } from "../lib/stores";
import { historyEntries } from "../lib/history";
import "./updates.css";

const intervals = new Map([["0", "仅启动时"], ["30", "每 30 分钟"], ["60", "每小时"], ["120", "每 2 小时"], ["360", "每 6 小时"], ["720", "每 12 小时"], ["1440", "每天"]]);

function Frequency() {
  const prefs = preferences.getState();
  const [custom, setCustom] = useState(!intervals.has(prefs.updateMinutes));
  return <div className="update-options">
    <select aria-label="检查频率" disabled={!prefs.checkUpdates} value={custom ? "" : prefs.updateMinutes}
      onChange={e => {
        setCustom(!e.target.value);
        if (e.target.value) prefs.choose("updateMinutes", e.target.value);
      }}>
      {[...intervals].map(([value, label]) => <option key={value} value={value}>{label}</option>)}
      <option value="">自定义</option>
    </select>
    {custom && <label><input type="number" aria-label="自定义分钟数" min={1} max={10080} disabled={!prefs.checkUpdates}
      defaultValue={prefs.updateMinutes === "0" ? "" : prefs.updateMinutes} placeholder="分钟" onKeyDown={e => { if (e.key === "Enter") e.currentTarget.blur(); }}
      onBlur={e => {
        const field = e.currentTarget;
        if (field.value && field.validity.valid) prefs.choose("updateMinutes", String(field.valueAsNumber));
        else field.value = prefs.updateMinutes;
      }} /> 分钟</label>}
  </div>;
}

export function systemSettings(
  {
    onDismissUpdate,
    updateMeta,
    updateState,
    onCheckForUpdate,
    onInstallUpdate,
  }: SettingsProps,
  { autostart, toggleAutostart, openDetail }: SettingExtras,
): SectionGroup[] {
  const prefs = preferences.getState();
  return [
    {
      section: "system",
      title: "常规",
      items: [
        {
          id: "startup",
          label: "开机自启动",
          hint: "登录 Windows 时自动启动灵动岛。关闭后仍可手动打开。",
          type: "switch",
          value: autostart,
          save: toggleAutostart,
        },
      ],
    },
    {
      section: "system",
      title: "软件更新",
      items: [
        {
          id: "checkUpdates", label: "自动检查更新", type: "switch", value: prefs.checkUpdates,
          hint: "启动约 12 秒后检查一次，之后按所选频率检查。关闭后仍可手动检查。",
          save: () => prefs.toggle("checkUpdates"),
        },
        {
          id: "frequency", label: "检查频率",
          render: label => <Row label={label} hint="启动后首次检查，间隔可设 1 至 10080 分钟"><Frequency /></Row>,
        },
        {
          id: "update", label: "更新方式",
          render: label => <Row label={label} hint="后台、设置页和托盘检查都按此方式更新。选择自动更新后，发现新版本会自动安装并重启灵动岛。">
            <select className="update-mode" aria-label={label} value={prefs.installMode}
              onChange={e => prefs.choose("installMode", e.target.value as typeof prefs.installMode)}>
              <option value="notify">仅提醒</option>
              <option value="download">下载后确认安装</option>
              <option value="auto">自动更新并重启</option>
            </select>
          </Row>,
        },
        {
          id: "whatsNew", label: "更新后显示新功能", type: "switch", value: prefs.showWhatsNew,
          hint: "首次打开新版时弹出更新摘要。完整说明可点击设置底部的版本号查看。",
          save: () => prefs.toggle("showWhatsNew"),
        },
        {
          id: "version",
          label: `当前版本 v${updateMeta.version}`,
          render: (label) => (
            <Row
              label={label}
              hint="检查后按所选更新方式处理，安装前会校验签名。已跳过或稍后提醒的版本仍需手动确认。"
              status={(() => {
                if (!updateMeta.configured) return "未配置更新签名公钥";
                if (updateState.phase === "checking")
                  return "正在检查 GitHub Release…";
                if (updateState.phase === "downloading") {
                  const pct =
                    updateState.total && updateState.total > 0
                      ? ` ${Math.min(100, Math.round((updateState.downloaded / updateState.total) * 100))}%`
                      : "";
                  return `正在下载新版本${updateState.availableVersion ? ` v${updateState.availableVersion}` : ""}${pct}…`;
                }
                if (
                  updateState.phase === "available" &&
                  updateState.availableVersion
                ) {
                  return (updateState.staged ? "已下载并验签 v" : "发现新版本 v") + updateState.availableVersion;
                }
                if (updateState.phase === "latest") return "已是最新版本";
                if (updateState.phase === "error" && updateState.error)
                  return updateState.error;
                return updateState.lastCheckedAt ? "上次检查 " + new Date(updateState.lastCheckedAt).toLocaleString() : null;
              })()}
              hintTitle={updateState.error || updateMeta.endpoint}
            >
              {updateState.phase === "available" ? (
                <button
                  type="button"
                  className="btn-pill btn-primary settings-cta-btn"
                  onClick={(e) => {
                    e.stopPropagation();
                    onInstallUpdate();
                  }}
                >
                  {updateState.staged ? "安装并重启" : "立即更新"}
                </button>
              ) : (
                <button
                  type="button"
                  className="cb-demo-chip"
                  title={prefs.installMode === "auto" ? "发现新版本将自动安装并重启灵动岛" : undefined}
                  disabled={
                    updateState.phase === "checking" ||
                    updateState.phase === "downloading" ||
                    !updateMeta.configured
                  }
                  onClick={(e) => {
                    e.stopPropagation();
                    onCheckForUpdate();
                  }}
                >
                  {updateState.phase === "checking"
                    ? "检查中…"
                    : updateState.phase === "downloading"
                      ? "更新中…"
                      : "检查更新"}
                </button>
              )}
            </Row>
          ),
        },
        {
          id: "history", label: "更新历史",
          render: label => <>
            <Row label={label} hint="按版本号、日期或关键词查找更新。也可以点击设置底部的版本号直接打开。">
              <button type="button" className="settings-link-btn" onClick={() => openDetail("history")}>
                查看 {historyEntries.length} 个版本 <ChevronRight size={12} />
              </button>
            </Row>
            {(updateState.phase === "available" || prefs.skipped) && <div className="update-history">
              {updateState.phase === "available" && <>
                <div className="update-notes">{updateState.releaseNotes || "此版本暂无说明"}</div>
                <div className="update-options">
                  <button className="cb-demo-chip" onClick={() => onDismissUpdate(false)}>1 小时后提醒</button>
                  <button className="cb-demo-chip" onClick={() => onDismissUpdate(true)}>跳过此版本</button>
                </div>
              </>}
              {prefs.skipped && <button className="cb-demo-chip" onClick={() => prefs.choose("skipped", "")}>取消跳过 v{prefs.skipped}</button>}
            </div>}
          </>,
        },
      ],
    },
  ];
}
