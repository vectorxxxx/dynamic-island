import {
  type LucideIcon,
  ChevronRight as LChevronRight,
  Music as LMusic,
  X as LX,
  Bell as LBell,
  Sparkle as LSparkle,
  Check as LCheck,
  Search as LSearch,
  Pin as LPin,
  HardDrive as LHardDrive,
  RefreshCw as LRefreshCw,
  Trash2 as LTrash2,
  Shield as LShield,
  Settings as LSettings,
  Zap as LZap,
  Calculator as LCalculator,
  NotepadText as LNotepadText,
  Activity as LActivity,
  Clipboard as LClipboard,
  Link as LLink,
  Folder as LFolder,
  Braces as LBraces,
  Clock as LClock,
  TriangleAlert as LTriangleAlert,
  FileText as LFileText,
  Image as LImage,
  Terminal as LTerminal,
} from "lucide-react";

interface IconProps {
  size?: number;
}

export function PlayIcon({ size = 16 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor">
      <path d="M8 5.14v13.72a1 1 0 0 0 1.54.84l10.5-6.86a1 1 0 0 0 0-1.68L9.54 4.3A1 1 0 0 0 8 5.14Z" />
    </svg>
  );
}

export function PauseIcon({ size = 16 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor">
      <rect x="6" y="5" width="4" height="14" rx="1.4" />
      <rect x="14" y="5" width="4" height="14" rx="1.4" />
    </svg>
  );
}

export function NextIcon({ size = 16 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor">
      <path d="M6 5.7v12.6a1 1 0 0 0 1.55.83l8.2-5.55v4.72a1 1 0 0 0 2 0V5.7a1 1 0 0 0-2 0v4.72L7.55 4.87A1 1 0 0 0 6 5.7Z" />
    </svg>
  );
}

export function PrevIcon({ size = 16 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor">
      <path d="M18 18.3V5.7a1 1 0 0 0-1.55-.83l-8.2 5.55V5.7a1 1 0 0 0-2 0v12.6a1 1 0 0 0 2 0v-4.72l8.2 5.55A1 1 0 0 0 18 18.3Z" />
    </svg>
  );
}

export function MinimalIcon({ size = 12 }: IconProps) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.1" strokeLinecap="round" strokeLinejoin="round">
      <rect x="3" y="8" width="18" height="8" rx="3" />
      <path d="M7.5 12h4M14.5 12h2" />
    </svg>
  );
}

// Preserve the existing size defaults and solid transport glyphs.
function symbol(Glyph: LucideIcon, defaultSize: number) {
  return function IslandIcon({ size = defaultSize }: IconProps) {
    return <Glyph size={size} strokeWidth={2} aria-hidden="true" />;
  };
}

export const ChevronRight = symbol(LChevronRight, 14);
export const MusicNote = symbol(LMusic, 16);
export const CloseIcon = symbol(LX, 12);
export const BellIcon = symbol(LBell, 14);
export const Sparkle = symbol(LSparkle, 15);
export const CheckIcon = symbol(LCheck, 12);
export const SearchIcon = symbol(LSearch, 12);
export const PinIcon = symbol(LPin, 12);
export const HardDriveIcon = symbol(LHardDrive, 13);
export const RefreshIcon = symbol(LRefreshCw, 12);
export const TrashIcon = symbol(LTrash2, 12);
export const ShieldIcon = symbol(LShield, 12);
export const SettingsIcon = symbol(LSettings, 12);
export const ZapIcon = symbol(LZap, 12);
export const CalculatorIcon = symbol(LCalculator, 12);
export const NotepadIcon = symbol(LNotepadText, 12);
export const ActivityIcon = symbol(LActivity, 12);
export const ClipboardIcon = symbol(LClipboard, 12);
export const LinkIcon = symbol(LLink, 12);
export const FolderIcon = symbol(LFolder, 12);
export const BracesIcon = symbol(LBraces, 12);
export const ClockIcon = symbol(LClock, 12);
export const AlertTriangleIcon = symbol(LTriangleAlert, 12);
export const FileTextIcon = symbol(LFileText, 12);
export const ImageIcon = symbol(LImage, 12);
export const TerminalIcon = symbol(LTerminal, 12);
