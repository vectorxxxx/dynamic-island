import type { ClipboardHintKind } from "../types";

export interface ClipboardKindMeta {
  id: ClipboardHintKind;
  label: string;
  desc: string;
  defaultEnabled: boolean;
}

/**
 * 剪贴板自动微展开触发范围（单一配置源）。
 * - oa_url：复制匹配的链接时，推荐本机配置的工作流
 * - local_path：复制本地文件或目录路径时，优先推荐「定位文件 / 打开文件夹 / 复制目录」
 * - web_url：复制普通网页链接时，优先推荐「打开链接 / uTools 匹配」
 * - command：复制 PowerShell / CMD / CLI 命令时，优先推荐一键打开终端执行（高危仅打开）
 * - text：复制普通有效文本时，按意图打分排序推荐最匹配的动作
 */
export const CLIPBOARD_KINDS: ReadonlyArray<ClipboardKindMeta> = [
  {
    id: "oa_url",
    label: "工作流链接",
    desc: "运行关联工作流、浏览器打开与 uTools 匹配",
    defaultEnabled: true,
  },
  {
    id: "local_path",
    label: "本地路径",
    desc: "资源管理器定位文件、打开目录与复制父目录",
    defaultEnabled: true,
  },
  {
    id: "command",
    label: "命令",
    desc: "PowerShell / CMD 打开执行（高危命令仅打开终端）",
    defaultEnabled: true,
  },
  {
    id: "web_url",
    label: "网页链接",
    desc: "浏览器打开与链接相关插件",
    defaultEnabled: true,
  },
  {
    id: "text",
    label: "复制文本",
    desc: "按内容语义排序推荐技能、uTools 插件与命令框",
    defaultEnabled: true,
  },
];

export function isClipboardKindEnabled(
  kind: string,
  disabledKinds: ReadonlyArray<string> | undefined
): boolean {
  if (!disabledKinds || disabledKinds.length === 0) return true;
  return !disabledKinds.includes(kind);
}

export function getDefaultDisabledKinds(): string[] {
  return CLIPBOARD_KINDS.filter((k) => !k.defaultEnabled).map((k) => k.id);
}
