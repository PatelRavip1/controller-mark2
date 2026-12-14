import React from "react";
import {
  AppWindow,
  ArrowLeft,
  ArrowRight,
  Award,
  ChevronLeft,
  ChevronRight,
  ClipboardPaste,
  Copy,
  CornerDownLeft,
  Crop,
  Delete,
  Edit,
  FileEdit,
  FolderOpen,
  Globe,
  Keyboard,
  Link,
  Maximize2,
  Monitor,
  PlusSquare,
  Redo2,
  RefreshCw,
  RotateCcw,
  ScanText,
  Scissors,
  Search,
  SkipBack,
  SkipForward,
  Space,
  SquareStack,
  Terminal,
  Undo2,
  Volume2,
  Volume1,
  VolumeX,
  X,
  CheckSquare,
} from "lucide-react";

const ICON_MAP: Record<string, React.ComponentType<{ size?: number; strokeWidth?: number }>> = {
  award_star: Award,
  select_window: AppWindow,
  close: X,
  arrow_forward: ArrowRight,
  arrow_back: ArrowLeft,
  open_in_full: Maximize2,
  desktop_windows: Monitor,
  edit: Edit,
  content_copy: Copy,
  cut: Scissors,
  search: Search,
  undo: Undo2,
  redo: Redo2,
  select_all: CheckSquare,
  content_paste_go: ClipboardPaste,
  keyboard: Keyboard,
  chevron_right: ChevronRight,
  chevron_left: ChevronLeft,
  space_bar: Space,
  keyboard_return: CornerDownLeft,
  backspace: Delete,
  "submenu-item.svg": SquareStack,
  volume_up: Volume2,
  volume_down: Volume1,
  volume_off: VolumeX,
  skip_next: SkipForward,
  skip_previous: SkipBack,
  tab: SquareStack,
  add_box: PlusSquare,
  tab_move: ArrowRight,
  refresh: RefreshCw,
  link: Link,
  restore_page: RotateCcw,
  apps: AppWindow,
  folder_open: FolderOpen,
  public: Globe,
  terminal: Terminal,
  edit_note: FileEdit,
  document_scanner: ScanText,
  screenshot_region: Crop,
};

export const WheelIcon: React.FC<{ icon: string; iconTheme: string; size?: number }> = ({
  icon,
  iconTheme,
  size = 20,
}) => {
  if (iconTheme === "emoji" || icon.length <= 2) {
    return (
      <span
        style={{
          fontSize: size + 2,
          fontWeight: 700,
          lineHeight: 1,
          letterSpacing: "0.02em",
        }}
      >
        {icon}
      </span>
    );
  }
  const IconComp = ICON_MAP[icon] ?? AppWindow;
  return <IconComp size={size} strokeWidth={2} />;
};
