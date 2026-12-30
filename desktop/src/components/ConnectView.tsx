import { useEffect, useState } from "react";
import { invokeResult } from "../lib/tauri";
import { Row, Toggle } from "./SettingRows";

interface Props {
  onBack: () => void;
}

export function ConnectView({ onBack }: Props) {
  return (
    <div className="panel" onClick={(e) => e.stopPropagation()} style={{ width: "100%" }}>
      <div className="view-head">
        <div className="panel-title">AI 代理</div>
        <button type="button" className="view-back" onClick={onBack}>
          完成
        </button>
      </div>

      <IntegrationList />
    </div>
  );
}

type Integration = {
  id: string;
  title: string;
  group?: string;
  skill?: string;
  rawDisplayName?: string;
  mode?: string;
  source: string;
  detected: boolean;
  enabled: boolean;
};
type SkillNameRule = {
  enabled: boolean;
  separator: string;
  groupSegment: number;
  titleSegment: number;
  fallbackGroup: string;
};
type Catalog = { agents: Integration[]; skills: Integration[]; nameRule?: SkillNameRule };

const DEFAULT_NAME_RULE: SkillNameRule = {
  enabled: true,
  separator: "|",
  groupSegment: 2,
  titleSegment: 3,
  fallbackGroup: "本地技能",
};

function previewSplit(sample: string, rule: SkillNameRule): { group: string; title: string } {
  const fallback = rule.fallbackGroup.trim() || "本地技能";
  const text = sample.trim();
  if (!rule.enabled || !rule.separator || !text.includes(rule.separator)) {
    return { group: fallback, title: text };
  }
  const parts = text.split(rule.separator).map(s => s.trim()).filter(Boolean);
  const group = rule.groupSegment > 0 ? (parts[rule.groupSegment - 1] || fallback) : fallback;
  const title = rule.titleSegment > 0 ? (parts[rule.titleSegment - 1] || text) : text;
  return { group, title };
}

function clampSeg(raw: string): number {
  const n = Number.parseInt(raw, 10);
  if (!Number.isFinite(n) || n < 0) return 0;
  return Math.min(n, 10);
}

export function IntegrationList({ skills = false }: { skills?: boolean }) {
  const [catalog, setCatalog] = useState<Catalog>();
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [ruleOpen, setRuleOpen] = useState(false);
  const [ruleDraft, setRuleDraft] = useState<SkillNameRule>(DEFAULT_NAME_RULE);

  async function refresh(change?: [string[], boolean], nameRule?: SkillNameRule) {
    if (busy) return;
    setBusy(true);
    const result = await invokeResult<Catalog>("integrations", {
      change: change ?? null,
      nameRule: nameRule ?? null,
    });
    if (result.ok) {
      setCatalog(result.data);
      if (result.data.nameRule) setRuleDraft(result.data.nameRule);
    }
    setError(result.ok ? "" : result.error);
    setBusy(false);
  }
  useEffect(() => { void refresh(); }, []);

  const list = (skills ? catalog?.skills : catalog?.agents) ?? [];
  const matches = list.filter(item =>
    [item.title, item.group, item.rawDisplayName, item.source, item.skill].some(text =>
      text?.toLowerCase().includes(query.trim().toLowerCase())
    )
  );
  const ids = matches.map(item => item.id);
  const enabled = list.filter(item => item.enabled).length;
  const activeRule = catalog?.nameRule ?? DEFAULT_NAME_RULE;
  const sampleText =
    list.find(item => item.rawDisplayName && ruleDraft.separator && item.rawDisplayName.includes(ruleDraft.separator))?.rawDisplayName
    ?? list.find(item => item.rawDisplayName)?.rawDisplayName
    ?? "团队 | 分组 | 示例流程";
  const preview = previewSplit(sampleText, ruleDraft);
  const ruleSummary = activeRule.enabled
    ? `拆分：${activeRule.separator} · 第${activeRule.groupSegment || "兜底"}段分组 / 第${activeRule.titleSegment || "全名"}段名称`
    : `未启用拆分 · 默认分组「${activeRule.fallbackGroup}」`;

  return (
    <>
      <div className="app-tools">
        <input className="settings-input" aria-label={skills ? "搜索技能" : "搜索代理"} placeholder="搜索名称或来源"
          value={query} onChange={e => setQuery(e.target.value)} />
        {[true, false].map(on => (
          <button key={String(on)} className="cb-demo-chip" disabled={busy || !ids.length}
            onClick={() => void refresh([ids, on])}>
            {on ? "全开" : "全关"} ({ids.length})
          </button>
        ))}
        <button className="cb-demo-chip" disabled={busy} onClick={() => void refresh()}>
          重新扫描
        </button>
      </div>
      {skills && (
        <div className="skill-rule-box">
          <div className="skill-rule-head">
            <span className="skill-rule-summary" title={ruleSummary}>{ruleSummary}</span>
            <button type="button" className="cb-demo-chip" onClick={() => setRuleOpen(v => !v)}>
              {ruleOpen ? "收起" : "拆分规则"}
            </button>
          </div>
          {ruleOpen && (
            <div className="skill-rule-body">
              <div className="skill-rule-toggle">
                <span>自动拆分 openai.yaml 的 display_name</span>
                <Toggle
                  label="自动拆分显示名"
                  on={ruleDraft.enabled}
                  disabled={busy}
                  onChange={v => setRuleDraft(r => ({ ...r, enabled: v }))}
                />
              </div>
              <div className="skill-rule-grid">
                <label className="skill-rule-field">
                  <span>分隔符</span>
                  <input
                    className="settings-input"
                    aria-label="名称分隔符"
                    value={ruleDraft.separator}
                    placeholder="|"
                    onChange={e => setRuleDraft(r => ({ ...r, separator: e.target.value }))}
                  />
                </label>
                <label className="skill-rule-field">
                  <span>默认分组</span>
                  <input
                    className="settings-input"
                    aria-label="默认分组名称"
                    value={ruleDraft.fallbackGroup}
                    placeholder="本地技能"
                    onChange={e => setRuleDraft(r => ({ ...r, fallbackGroup: e.target.value }))}
                  />
                </label>
                <label className="skill-rule-field">
                  <span>分组段号 (0=兜底)</span>
                  <input
                    className="settings-input"
                    type="number"
                    min={0}
                    max={10}
                    aria-label="分组段号"
                    value={ruleDraft.groupSegment}
                    onChange={e => setRuleDraft(r => ({ ...r, groupSegment: clampSeg(e.target.value) }))}
                  />
                </label>
                <label className="skill-rule-field">
                  <span>名称段号 (0=全名)</span>
                  <input
                    className="settings-input"
                    type="number"
                    min={0}
                    max={10}
                    aria-label="名称段号"
                    value={ruleDraft.titleSegment}
                    onChange={e => setRuleDraft(r => ({ ...r, titleSegment: clampSeg(e.target.value) }))}
                  />
                </label>
              </div>
              <div className="skill-rule-preview">
                <span>示例：<code>{sampleText}</code></span>
                <span>→ {preview.group} · <strong>{preview.title}</strong></span>
              </div>
              <div className="skill-rule-actions">
                <button
                  type="button"
                  className="cb-demo-chip"
                  disabled={busy}
                  onClick={() => setRuleDraft(DEFAULT_NAME_RULE)}
                >
                  恢复默认
                </button>
                <button
                  type="button"
                  className="cb-demo-chip"
                  disabled={busy}
                  onClick={() => void refresh(undefined, ruleDraft)}
                >
                  应用并重新扫描
                </button>
              </div>
            </div>
          )}
        </div>
      )}
      {busy && !catalog && <div className="settings-row">正在扫描本机…</div>}
      {error && <div className="settings-row" role="alert">{error}</div>}
      {catalog && <div className="integration-summary">
        已检测 {list.filter(item => item.detected).length} 项 · 已开启 {enabled} / {list.length}
        {skills ? " · 新技能默认关闭，开启后可通过 Codex 启动" : " · 新代理默认关闭，目录可能来自已卸载的应用"}
      </div>}
      {catalog && !matches.length && <div className="settings-row">未找到匹配的{skills ? "技能" : "代理"}</div>}
      {matches.map(item => {
        const source = skills
          ? [item.group, item.title !== item.skill && item.skill, item.detected ? item.source : "未找到 SKILL.md"].filter(Boolean).join(" · ")
          : [item.mode, item.source].filter(Boolean).join(" · ");
        return (
          <Row key={item.id} label={item.title} hint={null} status={source} hintTitle={source}>
            <Toggle label={item.title} on={item.enabled} disabled={busy}
              onChange={on => void refresh([[item.id], on])} />
          </Row>
        );
      })}
    </>
  );
}
