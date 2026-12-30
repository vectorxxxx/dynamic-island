export type DurationConfig = {
  min: number;
  max: number;
  step: number;
  defaultMs: number;
  parse(raw: string): number | null;
};

function parsePositiveSeconds(raw: string, maxSeconds: number): number | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  const seconds = Number(trimmed);
  if (!Number.isFinite(seconds) || seconds <= 0 || seconds > maxSeconds) {
    return null;
  }
  const ms = Math.round(seconds * 1000);
  return ms >= 1 && ms <= maxSeconds * 1000 ? ms : null;
}

export const duration: DurationConfig = {
  min: 0.1,
  max: 30,
  step: 0.1,
  defaultMs: 5500,
  parse(raw: string) {
    return parsePositiveSeconds(raw, this.max);
  },
};

export const popDuration: DurationConfig & {
  normalize(raw: string | null | undefined): number;
} = {
  min: 0.1,
  max: 30,
  step: 0.1,
  defaultMs: 5000,
  parse(raw: string) {
    return parsePositiveSeconds(raw, this.max);
  },
  normalize(raw: string | null | undefined) {
    if (raw == null || raw.trim() === "") return this.defaultMs;
    const n = Number(raw);
    if (!Number.isFinite(n) || n <= 0) return this.defaultMs;
    return Math.min(this.max * 1000, Math.max(1, Math.round(n)));
  },
};

const aliases: Record<string, string> = {
  标准模式: "标准模式时钟 非精简模式",
  精简模式: "精简模式时钟 精简条显示时钟",
  提醒样式: "新消息提醒样式 横幅 胶囊滚动",
  卡片精简模式: "提醒卡片 精简 紧凑 小卡片 横幅 通知 精简模式",
  消息停留时长: "提醒时长 通知时长 停留 秒数 倒计时 自动 关闭 时间",
  状态动效: "工作灯 待确认 呼吸 副岛 旋转 节能 均衡 流畅 持续动画",
  文字滚动: "收起态文字滚动 单次 连续 慢滚 跑马灯",
  音乐频谱: "音乐实时频谱",
  全屏避让: "全屏自动避让",
  复制建议: "复制后自动微展开 剪贴板感应",
  划词建议: "划词松手自动弹出",
  胶囊网速: "胶囊显示实时网速",
  面板网速: "面板显示实时网速",
  接收范围: "聚合范围",
  停留时长: "划词时长 复制时长 剪贴板 延迟 倒计时",
  双岛模式: "音乐 AI 双岛分裂与融合",
  跨屏跟随: "鼠标 多屏",
  建议位置: "鼠标 光标 划词",
  显示指标: "CPU GPU 温度 内存 硬件",
  硬件温度采集: "CPU GPU 传感器",
  命令框热键: "快捷键 Alt+I",
  "uTools 桥接热键": "快捷键",
  应用管理: "本机应用选择 屏蔽 白名单",
  执行方式: "真实启动工作流 Codex",
};
export function matches(label: string, query: string, path = "") {
  return [label, aliases[label], path]
    .join(" ")
    .toLowerCase()
    .includes(query.trim().toLowerCase());
}
