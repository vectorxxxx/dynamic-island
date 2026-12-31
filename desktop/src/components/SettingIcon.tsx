import { createContext, useContext } from "react";
import {
  Power, RefreshCw, Info, Copy, ListFilter, TextSelect, MousePointer2, PanelsTopLeft, Timer, ShieldCheck,
  Bell, BellOff, Play, CircleDot, BellRing, ListChecks, LayoutGrid, Gauge, Thermometer, ArrowDownUp, ChartNoAxesCombined, Network,
  Terminal, Keyboard, Cable, Zap, Bot, Rocket, AlignCenterHorizontal, Monitor, Maximize,
  Columns2, Minimize2, Tags, Clock3, Clock4, AudioLines, MoveHorizontal, Activity, Focus, Filter,
} from "lucide-react";

const icons = {
  startup: Power,
  update: RefreshCw,
  frequency: Timer,
  history: Clock3,
  whatsNew: Bell,
  checkUpdates: Network,
  version: Info,
  copy: Copy,
  kinds: ListFilter,
  selection: TextSelect,
  place: MousePointer2,
  fallback: PanelsTopLeft,
  duration: Timer,
  sensitive: ShieldCheck,
  style: Bell,
  popCompact: Minimize2,
  popDuration: Timer,
  preview: Play,
  badge: CircleDot,
  access: BellRing,
  range: ListChecks,
  apps: LayoutGrid,
  focusSync: Focus,
  snooze: BellOff,
  silentKeywords: Filter,
  metrics: Gauge,
  sensor: Thermometer,
  pill: ArrowDownUp,
  panel: ChartNoAxesCombined,
  speed: Network,
  palette: Terminal,
  shortcut: Keyboard,
  bridge: Cable,
  quick: Zap,
  skills: ListChecks,
  agent: Bot,
  launch: Rocket,
  align: AlignCenterHorizontal,
  follow: Monitor,
  avoid: Maximize,
  dual: Columns2,
  minimal: Minimize2,
  labels: Tags,
  standardClock: Clock3,
  minimalClock: Clock4,
  music: AudioLines,
  ticker: MoveHorizontal,
  motion: Activity,
};
export type SettingId = keyof typeof icons;
export const SettingContext = createContext<SettingId | null>(null);
export function SettingIcon() {
  const id = useContext(SettingContext);
  if (!id) return null;
  const Icon = icons[id];
  return <Icon className="setting-icon" size={14} strokeWidth={1.8} aria-hidden="true" />;
}
