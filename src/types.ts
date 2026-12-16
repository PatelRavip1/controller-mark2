export type OutputMethod = "paste" | "terminal-paste" | "type" | "type-and-clipboard" | "clipboard";
export type HotkeyMode = "hold" | "toggle";
export type StickCurve = "precision" | "linear" | "quadratic";

export interface AppSettings {
  voice_model: string;
  voice_hotkey: string;
  voice_hotkey_mode: HotkeyMode;
  voice_language: string;
  voice_beam_size: number;
  voice_input_device: string | null;
  voice_output_method: OutputMethod;
  voice_type_delay_ms: number;
  voice_beep_enabled: boolean;
  voice_beep_volume: number;
  voice_reminder_interval_s: number;
  restore_clipboard_after_paste: boolean;
  wheel_hotkey: string;
  wheel_warp_mouse: boolean;
  wheel_rmb_selects_parent: boolean;
  start_minimized: boolean;
}

export type BindingAction =
  | { type: "none" }
  | { type: "key"; vk: number; label: string }
  | { type: "key_chord"; vks: number[]; label: string }
  | { type: "mouse_button"; button: string }
  | { type: "toggle_wheel" }
  | { type: "voice_hold" }
  | { type: "voice_shortcut" }
  | { type: "layer_shift" };

export interface ButtonBinding {
  label: string;
  action: BindingAction;
  turbo: boolean;
  turbo_interval_ms: number;
}

export interface Layer2Config {
  stick_scroll: boolean;
  dpad_scroll: boolean;
  dpad_up: ButtonBinding;
  dpad_down: ButtonBinding;
  dpad_left: ButtonBinding;
  dpad_right: ButtonBinding;
  stick_up_vk: number;
  stick_right_vk: number;
  stick_down_vk: number;
  stick_left_vk: number;
  stick_up_label: string;
  stick_right_label: string;
  stick_down_label: string;
  stick_left_label: string;
  rt: ButtonBinding;
  a: ButtonBinding;
  b: ButtonBinding;
  x: ButtonBinding;
  y: ButtonBinding;
  lb: ButtonBinding;
  rb: ButtonBinding;
  l3: ButtonBinding;
  r3: ButtonBinding;
  view: ButtonBinding;
  menu: ButtonBinding;
  guide: ButtonBinding;
}

export interface ControllerProfile {
  name: string;
  mouse_on_right_stick: boolean;
  left_stick: {
    dead_zone: number;
    max_zone: number;
    speed_x: number;
    speed_y: number;
    curve: StickCurve;
  };
  right_stick: {
    dead_zone: number;
    turbo_interval_ms: number;
    up_vk: number;
    right_vk: number;
    down_vk: number;
    left_vk: number;
    up_label?: string;
    right_label?: string;
    down_label?: string;
    left_label?: string;
  };
  dpad: {
    wheel_speed: number;
    interval_ms: number;
  };
  dpad_scroll: boolean;
  dpad_up: ButtonBinding;
  dpad_down: ButtonBinding;
  dpad_left: ButtonBinding;
  dpad_right: ButtonBinding;
  trigger_dead_zone: number;
  lt: ButtonBinding;
  rt: ButtonBinding;
  a: ButtonBinding;
  b: ButtonBinding;
  x: ButtonBinding;
  y: ButtonBinding;
  lb: ButtonBinding;
  rb: ButtonBinding;
  l3: ButtonBinding;
  r3: ButtonBinding;
  view: ButtonBinding;
  menu: ButtonBinding;
  guide: ButtonBinding;
  layer2: Layer2Config;
}

export interface WorkflowAction {
  type: string;
  hotkey?: string;
}

export interface Workflow {
  quickSelectKey?: string;
  actions: WorkflowAction[];
}

export interface MenuNode {
  name: string;
  icon: string;
  iconTheme: string;
  type: "root" | "submenu" | "button";
  angle?: number;
  children?: MenuNode[];
  openWorkflow?: Workflow;
  activateWorkflow?: Workflow;
  selectWorkflow?: Workflow;
}

export interface MenuEntry {
  root: MenuNode;
  shortcut: string;
  shortcutID: string;
  useFixedPosition: boolean;
  anchored: boolean;
  hoverMode: boolean;
}

export interface KandoMenuFile {
  version: string;
  menus: MenuEntry[];
  collections: unknown[];
}

export interface AliasConfig {
  hotwords: string[];
  initial_prompt: string | null;
  aliases: Record<string, string>;
}

export interface TranscriptEntry {
  timestamp: string;
  raw_text: string;
  final_text: string;
  duration_s: number;
  inserted: boolean;
}

export interface ActivityLogEntry {
  timestamp: string;
  category: string;
  message: string;
}

export interface LegacyStatus {
  antimicrox_running: boolean;
  kando_running: boolean;
  voice_py_running: boolean;
  any_running: boolean;
}

export interface SystemStatus {
  isElevated: boolean;
  legacy: LegacyStatus;
  msGamebarSilenced: boolean;
  startupTaskRegistered: boolean;
  exePath: string;
  configDir: string;
  modelsDir: string;
}

export interface HidControllerDevice {
  instanceId: string;
  friendlyName: string;
  hidden: boolean;
}

export interface HidHideStatus {
  cliInstalled: boolean;
  cliPath: string;
  isElevated: boolean;
  cloakEnabled: boolean | null;
  currentExeWhitelisted: boolean | null;
  whitelistedApps: string[];
  devices: HidControllerDevice[];
  error: string | null;
}

export interface ModelPresetInfo {
  id: string;
  label: string;
  filename: string;
  sizeMb: number;
  installed: boolean;
  loaded: boolean;
}

export interface BootstrapPayload {
  settings: AppSettings;
  profile: ControllerProfile;
  menus: KandoMenuFile;
  aliases: AliasConfig;
  transcripts: TranscriptEntry[];
  logs: ActivityLogEntry[];
  mapperActive: boolean;
  f9HookActive: boolean;
  wheelOpen: boolean;
  modelLoaded: boolean;
  controllerConnected: boolean;
  systemStatus: SystemStatus;
  hidhideStatus: HidHideStatus;
  inputDevices: string[];
  modelPresets: ModelPresetInfo[];
}

export interface GamepadTelemetry {
  connected: boolean;
  slot: number;
  lx: number;
  ly: number;
  rx: number;
  ry: number;
  lt: number;
  rt: number;
  buttons: number;
  mapperActive: boolean;
  activeLayer?: number;
}

export interface WheelItemView {
  index: number;
  name: string;
  icon: string;
  iconTheme: string;
  nodeType: string;
  angle: number;
  hotkey: string | null;
  quickSelectKey: string | null;
}

export interface WheelViewState {
  open: boolean;
  menuName: string;
  currentTitle: string;
  path: number[];
  depth: number;
  selectedIndex?: number | null;
  items: WheelItemView[];
}

export interface VoiceHudPayload {
  phase: "listening" | "transcribing" | "inserted" | "error" | "idle" | "shortcut" | "layer";
  text: string;
  elapsedS: number;
}

export interface ModelDownloadProgress {
  preset: string;
  downloadedBytes: number;
  totalBytes: number;
  percent: number;
  done: boolean;
  error: string | null;
}
