import React, { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  Activity,
  AlertTriangle,
  Cpu,
  Download,
  Gamepad2,
  Languages,
  LayoutDashboard,
  Mic,
  Pause,
  Play,
  Plus,
  Power,
  RefreshCw,
  RotateCcw,
  Save,
  Search,
  Shield,
  Sparkles,
  Target,
  Trash2,
  Upload,
  Volume2,
} from "lucide-react";
import {
  ActivityLogEntry,
  AliasConfig,
  AppSettings,
  BindingAction,
  BootstrapPayload,
  ButtonBinding,
  ControllerProfile,
  GamepadTelemetry,
  HidHideStatus,
  KandoMenuFile,
  MenuNode,
  ModelDownloadProgress,
  ModelPresetInfo,
  SystemStatus,
  TranscriptEntry,
} from "../types";
import { GamepadVisualizer } from "../components/GamepadVisualizer";

type TabId = "overview" | "controller" | "wheel" | "voice" | "aliases" | "system";

type CaptureTarget =
  | keyof ControllerProfile
  | "stick_up"
  | "stick_right"
  | "stick_down"
  | "stick_left";

const SPECIAL_ACTIONS: { label: string; action: BindingAction }[] = [
  { label: "Voice Hold", action: { type: "voice_hold" } },
  { label: "Voice Shortcut", action: { type: "voice_shortcut" } },
  { label: "Shortcut Wheel", action: { type: "toggle_wheel" } },
  { label: "Left Click", action: { type: "mouse_button", button: "left" } },
  { label: "Right Click", action: { type: "mouse_button", button: "right" } },
  { label: "Middle Click", action: { type: "mouse_button", button: "middle" } },
  { label: "Layer Toggle / Dip", action: { type: "layer_shift" } },
  { label: "Unbound", action: { type: "none" } },
];

const BUTTON_KEYS: { key: keyof ControllerProfile; title: string }[] = [
  { key: "a", title: "A (Bottom)" },
  { key: "b", title: "B (Right)" },
  { key: "x", title: "X (Left)" },
  { key: "y", title: "Y (Top)" },
  { key: "lb", title: "LB (Left Bumper)" },
  { key: "rb", title: "RB (Right Bumper)" },
  { key: "lt", title: "LT (Left Trigger)" },
  { key: "rt", title: "RT (Right Trigger)" },
  { key: "l3", title: "L3 / M1 Paddle" },
  { key: "r3", title: "R3 / M2 Paddle" },
  { key: "view", title: "View (Back)" },
  { key: "menu", title: "Menu (Start)" },
  { key: "guide", title: "Guide (Center)" },
  { key: "dpad_up", title: "D-Pad Up" },
  { key: "dpad_down", title: "D-Pad Down" },
  { key: "dpad_left", title: "D-Pad Left" },
  { key: "dpad_right", title: "D-Pad Right" },
];

export const Dashboard: React.FC = () => {
  const [tab, setTab] = useState<TabId>("overview");
  const [loading, setLoading] = useState(true);
  const [toast, setToast] = useState<string | null>(null);

  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [profile, setProfile] = useState<ControllerProfile | null>(null);
  const [menus, setMenus] = useState<KandoMenuFile | null>(null);
  const [aliases, setAliases] = useState<AliasConfig | null>(null);
  const [transcripts, setTranscripts] = useState<TranscriptEntry[]>([]);
  const [logs, setLogs] = useState<ActivityLogEntry[]>([]);

  const [mapperActive, setMapperActive] = useState(false);
  const [f9HookActive, setF9HookActive] = useState(false);
  const [modelLoaded, setModelLoaded] = useState(false);
  const [systemStatus, setSystemStatus] = useState<SystemStatus | null>(null);
  const [hidhideStatus, setHidhideStatus] = useState<HidHideStatus | null>(null);
  const [inputDevices, setInputDevices] = useState<string[]>([]);
  const [modelPresets, setModelPresets] = useState<ModelPresetInfo[]>([]);
  const [downloadProg, setDownloadProg] = useState<ModelDownloadProgress | null>(null);

  const [telemetry, setTelemetry] = useState<GamepadTelemetry>({
    connected: false,
    slot: 0,
    lx: 0,
    ly: 0,
    rx: 0,
    ry: 0,
    lt: 0,
    rt: 0,
    buttons: 0,
    mapperActive: false,
  });

  // Wheel editor navigation path
  const [wheelPath, setWheelPath] = useState<number[]>([]);
  // Alias search & sandbox
  const [aliasSearch, setAliasSearch] = useState("");
  const [newAliasPhrase, setNewAliasPhrase] = useState("");
  const [newAliasVal, setNewAliasVal] = useState("");
  const [sandboxIn, setSandboxIn] = useState(
    "c-d D colon backward slash controller mark2 question mark"
  );
  const [sandboxOut, setSandboxOut] = useState("");
  const [capturingBtn, setCapturingBtn] = useState<CaptureTarget | null>(null);
  const [editingLayer, setEditingLayer] = useState<1 | 2>(1);
  const amgpInputRef = useRef<HTMLInputElement>(null);

  const flash = (msg: string) => {
    setToast(msg);
    setTimeout(() => setToast((cur) => (cur === msg ? null : cur)), 3200);
  };

  useEffect(() => {
    const load = async () => {
      try {
        const data = await invoke<BootstrapPayload>("get_bootstrap_data");
        setSettings(data.settings);
        setProfile(data.profile);
        setMenus(data.menus);
        setAliases(data.aliases);
        setTranscripts(data.transcripts);
        setLogs(data.logs);
        setMapperActive(data.mapperActive);
        setF9HookActive(data.f9HookActive);
        setModelLoaded(data.modelLoaded);
        setSystemStatus(data.systemStatus);
        setHidhideStatus(data.hidhideStatus);
        setInputDevices(data.inputDevices);
        setModelPresets(data.modelPresets);
      } finally {
        setLoading(false);
      }
    };
    void load();

    const u1 = listen<GamepadTelemetry>("gamepad-telemetry", (e) => {
      setTelemetry(e.payload);
    });
    const u2 = listen<ActivityLogEntry>("activity-log", (e) => {
      setLogs((prev) => [...prev.slice(-140), e.payload]);
    });
    const u3 = listen<TranscriptEntry>("transcript-added", (e) => {
      setTranscripts((prev) => [...prev.slice(-45), e.payload]);
    });
    const u4 = listen<{ mapperActive: boolean; f9HookActive: boolean }>(
      "runtime-flags",
      (e) => {
        setMapperActive(e.payload.mapperActive);
        setF9HookActive(e.payload.f9HookActive);
      }
    );
    const u5 = listen<boolean>("voice-model-status", (e) => {
      setModelLoaded(e.payload);
    });
    const u6 = listen<ModelDownloadProgress>("model-download-progress", (e) => {
      setDownloadProg(e.payload);
      if (e.payload.done) {
        void invoke<BootstrapPayload>("get_bootstrap_data").then((d) => {
          setModelPresets(d.modelPresets);
          setModelLoaded(d.modelLoaded);
        });
      }
    });
    const u7 = listen<ControllerProfile>("profile-reloaded", (e) => {
      setProfile(e.payload);
      flash("Reloaded mappings from mappings.json");
    });

    return () => {
      void u1.then((f) => f());
      void u2.then((f) => f());
      void u3.then((f) => f());
      void u4.then((f) => f());
      void u5.then((f) => f());
      void u6.then((f) => f());
      void u7.then((f) => f());
    };
  }, []);

  useEffect(() => {
    void invoke<string>("preview_aliases", { text: sandboxIn }).then(setSandboxOut);
  }, [sandboxIn, aliases]);

  const currentWheelNode = useMemo(() => {
    if (!menus || !menus.menus[0]) return null;
    let node: MenuNode = menus.menus[0].root;
    for (const idx of wheelPath) {
      if (node.children && node.children[idx]) {
        node = node.children[idx];
      } else {
        break;
      }
    }
    return node;
  }, [menus, wheelPath]);

  const filteredAliases = useMemo(() => {
    if (!aliases) return [];
    const q = aliasSearch.trim().toLowerCase();
    return Object.entries(aliases.aliases)
      .filter(([k, v]) => !q || k.toLowerCase().includes(q) || v.toLowerCase().includes(q))
      .sort((a, b) => a[0].localeCompare(b[0]));
  }, [aliases, aliasSearch]);

  useEffect(() => {
    if (!capturingBtn || !profile) {
      void invoke("cancel_key_capture_cmd");
      return;
    }

    void invoke("begin_key_capture_cmd");
    let active = true;

    const finishCapture = (vks: number[], label: string) => {
      if (!active || !vks || vks.length === 0) return;
      active = false;

      let next: ControllerProfile;
      if (
        capturingBtn === "stick_up" ||
        capturingBtn === "stick_right" ||
        capturingBtn === "stick_down" ||
        capturingBtn === "stick_left"
      ) {
        const singleVk = vks[vks.length - 1];
        if (editingLayer === 2) {
          const l2 = { ...profile.layer2 };
          if (capturingBtn === "stick_up") {
            l2.stick_up_vk = singleVk;
            l2.stick_up_label = label;
          } else if (capturingBtn === "stick_right") {
            l2.stick_right_vk = singleVk;
            l2.stick_right_label = label;
          } else if (capturingBtn === "stick_down") {
            l2.stick_down_vk = singleVk;
            l2.stick_down_label = label;
          } else {
            l2.stick_left_vk = singleVk;
            l2.stick_left_label = label;
          }
          next = { ...profile, layer2: l2 };
        } else {
          const rs = { ...profile.right_stick };
          if (capturingBtn === "stick_up") {
            rs.up_vk = singleVk;
            rs.up_label = label;
          } else if (capturingBtn === "stick_right") {
            rs.right_vk = singleVk;
            rs.right_label = label;
          } else if (capturingBtn === "stick_down") {
            rs.down_vk = singleVk;
            rs.down_label = label;
          } else {
            rs.left_vk = singleVk;
            rs.left_label = label;
          }
          next = { ...profile, right_stick: rs };
        }
      } else {
        const action: BindingAction =
          vks.length > 1
            ? { type: "key_chord", vks, label }
            : { type: "key", vk: vks[0], label };
        const isDpadKey =
          capturingBtn === "dpad_up" ||
          capturingBtn === "dpad_down" ||
          capturingBtn === "dpad_left" ||
          capturingBtn === "dpad_right";
        if (editingLayer === 2 && capturingBtn !== "lt") {
          const l2Key = capturingBtn as keyof typeof profile.layer2;
          const binding = profile.layer2[l2Key] as ButtonBinding;
          next = {
            ...profile,
            layer2: {
              ...profile.layer2,
              ...(isDpadKey ? { dpad_scroll: false } : {}),
              [l2Key]: {
                ...binding,
                label,
                action,
              },
            },
          };
        } else {
          const binding = profile[capturingBtn] as ButtonBinding;
          next = {
            ...profile,
            ...(isDpadKey ? { dpad_scroll: false } : {}),
            [capturingBtn]: {
              ...binding,
              label,
              action,
            },
          };
        }
      }
      setCapturingBtn(null);
      setProfile(next);
      void invoke("cancel_key_capture_cmd");
      void invoke("save_profile", { profile: next }).then(() => {
        flash(`Mapped ${String(capturingBtn).toUpperCase()} -> ${label}`);
      });
    };

    const unlistenPromise = listen<{ vks: number[]; label: string }>("key-captured", (event) => {
      const { vks, label } = event.payload;
      finishCapture(vks, label);
    });

    const jsModVk = (kc: number): number | null => {
      if (kc === 17 || kc === 162 || kc === 163) return 0xa2;
      if (kc === 18 || kc === 164 || kc === 165) return 0xa4;
      if (kc === 16 || kc === 160 || kc === 161) return 0xa0;
      if (kc === 91 || kc === 92) return 0x5b;
      return null;
    };
    const jsVkLabel = (kc: number, key: string): string => {
      if (kc === 0xa2 || kc === 17) return "Ctrl";
      if (kc === 0xa4 || kc === 18) return "Alt";
      if (kc === 0xa0 || kc === 16) return "Shift";
      if (kc === 0x5b || kc === 91 || kc === 92) return "Win";
      if (kc === 38) return "Up";
      if (kc === 40) return "Down";
      if (kc === 37) return "Left";
      if (kc === 39) return "Right";
      if (kc === 13) return "Enter";
      if (kc === 27) return "Esc";
      if (kc === 8) return "Backspace";
      if (kc === 9) return "Tab";
      if (kc === 32) return "Space";
      if (kc >= 112 && kc <= 135) return `F${kc - 111}`;
      if (key && key.length === 1) return key.toUpperCase();
      return key || `VK_${kc.toString(16).toUpperCase()}`;
    };

    let heldMod: number | null = null;
    const onKeyDown = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      const kc = e.keyCode;
      const mod = jsModVk(kc);
      if (mod !== null) {
        heldMod = mod;
        return;
      }
      const vks: number[] = [];
      if (e.ctrlKey) vks.push(0xa2);
      if (e.altKey) vks.push(0xa4);
      if (e.shiftKey) vks.push(0xa0);
      if (e.metaKey) vks.push(0x5b);
      vks.push(kc);
      const label = vks.map((v) => jsVkLabel(v, v === kc ? e.key : "")).join("+");
      finishCapture(vks, label);
    };
    const onKeyUp = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      const mod = jsModVk(e.keyCode);
      if (mod !== null && heldMod === mod) {
        heldMod = null;
        finishCapture([mod], jsVkLabel(mod, ""));
      }
    };

    window.addEventListener("keydown", onKeyDown, true);
    window.addEventListener("keyup", onKeyUp, true);

    const onMouseDown = () => {
      setCapturingBtn(null);
      void invoke("cancel_key_capture_cmd");
    };

    const timer = window.setTimeout(() => {
      window.addEventListener("mousedown", onMouseDown, { once: true });
    }, 50);

    return () => {
      active = false;
      window.clearTimeout(timer);
      window.removeEventListener("mousedown", onMouseDown);
      window.removeEventListener("keydown", onKeyDown, true);
      window.removeEventListener("keyup", onKeyUp, true);
      void unlistenPromise.then((u) => u());
      void invoke("cancel_key_capture_cmd");
    };
  }, [capturingBtn, profile, editingLayer]);

  if (loading || !settings || !profile || !menus || !aliases || !systemStatus || !hidhideStatus) {
    return (
      <div className="app-shell" style={{ alignItems: "center", justifyContent: "center" }}>
        <div style={{ color: "#98989f", fontSize: 13 }}>Loading Controller Mark 2...</div>
      </div>
    );
  }

  const refreshSys = async () => {
    const res = await invoke<{
      systemStatus: SystemStatus;
      hidhideStatus: HidHideStatus;
      modelPresets: ModelPresetInfo[];
    }>("refresh_system_and_hidhide");
    setSystemStatus(res.systemStatus);
    setHidhideStatus(res.hidhideStatus);
    setModelPresets(res.modelPresets);
  };

  const applySysResult = (res: {
    systemStatus: SystemStatus;
    hidhideStatus: HidHideStatus;
    modelPresets: ModelPresetInfo[];
  }) => {
    setSystemStatus(res.systemStatus);
    setHidhideStatus(res.hidhideStatus);
    setModelPresets(res.modelPresets);
  };

  const handleToggleMapper = async () => {
    const next = !mapperActive;
    await invoke("set_mapper_active", { active: next });
    setMapperActive(next);
  };

  const handleToggleF9 = async () => {
    const next = !f9HookActive;
    await invoke("set_f9_hook_active", { active: next });
    setF9HookActive(next);
  };

  const handleActivateMark2 = async () => {
    try {
      const res = await invoke<any>("activate_mark2");
      applySysResult(res);
      setMapperActive(true);
      setF9HookActive(true);
      flash("Controller Mark 2 is now active!");
    } catch (err) {
      flash(`Activation error: ${err}`);
    }
  };

  const handleRestoreLegacy = async () => {
    try {
      const res = await invoke<any>("restore_legacy_v1_cmd");
      applySysResult(res);
      setMapperActive(false);
      setF9HookActive(false);
      flash("Restored Legacy v1 processes.");
    } catch (err) {
      flash(`Restore error: ${err}`);
    }
  };

  const handleSaveSettings = async (next: AppSettings) => {
    setSettings(next);
    await invoke("save_settings", { settings: next });
    flash("Settings saved.");
  };

  const handleSaveProfile = async (next: ControllerProfile) => {
    setProfile(next);
    await invoke("save_profile", { profile: next });
    flash("Controller profile saved.");
  };

  const handleAmgpFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const xml = await file.text();
    try {
      const imported = await invoke<ControllerProfile>("import_amgp_profile", { xml });
      setProfile(imported);
      flash(`Imported '${imported.name}'`);
    } catch (err) {
      flash(`Import failed: ${err}`);
    }
    e.target.value = "";
  };

  const updateWheelChildren = (updater: (children: MenuNode[]) => MenuNode[]) => {
    const clone: KandoMenuFile = JSON.parse(JSON.stringify(menus));
    let node: MenuNode = clone.menus[0].root;
    for (const idx of wheelPath) {
      if (node.children && node.children[idx]) {
        node = node.children[idx];
      }
    }
    node.children = updater(node.children ?? []);
    setMenus(clone);
  };

  return (
    <div className="app-shell">
      <div className="workspace">
        {/* Sidebar */}
        <aside className="sidebar">
          <div className="sidebar-section-label">Workspace</div>
          <button
            type="button"
            className={`nav-item ${tab === "overview" ? "active" : ""}`}
            onClick={() => setTab("overview")}
          >
            <LayoutDashboard size={16} /> Overview
          </button>
          <button
            type="button"
            className={`nav-item ${tab === "controller" ? "active" : ""}`}
            onClick={() => setTab("controller")}
          >
            <Gamepad2 size={16} /> Controller
          </button>
          <button
            type="button"
            className={`nav-item ${tab === "wheel" ? "active" : ""}`}
            onClick={() => setTab("wheel")}
          >
            <Target size={16} /> Shortcut Wheel
          </button>

          <div className="sidebar-section-label">Speech & Symbols</div>
          <button
            type="button"
            className={`nav-item ${tab === "voice" ? "active" : ""}`}
            onClick={() => setTab("voice")}
          >
            <Mic size={16} /> Voice STT
          </button>
          <button
            type="button"
            className={`nav-item ${tab === "aliases" ? "active" : ""}`}
            onClick={() => setTab("aliases")}
          >
            <Languages size={16} /> Voice Aliases
          </button>

          <div className="sidebar-section-label">Drivers & OS</div>
          <button
            type="button"
            className={`nav-item ${tab === "system" ? "active" : ""}`}
            onClick={() => setTab("system")}
          >
            <Shield size={16} /> HidHide & System
          </button>

          <div
            style={{
              marginTop: "auto",
              padding: "10px 8px 4px",
              borderTop: "1px solid var(--mac-border)",
              display: "flex",
              flexDirection: "column",
              gap: 6,
            }}
          >
            <div style={{ display: "flex", flexWrap: "wrap", gap: 5 }}>
              <span className={`pill ${telemetry.connected ? "green" : "amber"}`} style={{ fontSize: 10.5 }}>
                <Gamepad2 size={11} />
                {telemetry.connected ? `Slot ${telemetry.slot}` : "No Controller"}
              </span>
              <span className={`pill ${mapperActive ? "green" : "amber"}`} style={{ fontSize: 10.5 }}>
                {mapperActive ? "Active" : "Paused"}
              </span>
              <span className={`pill ${modelLoaded ? "blue" : "amber"}`} style={{ fontSize: 10.5 }}>
                <Mic size={11} />
                {modelLoaded ? settings.voice_model : "No Model"}
              </span>
              <span className={`pill ${(telemetry.activeLayer ?? 1) === 2 ? "amber" : "blue"}`} style={{ fontSize: 10.5 }}>
                Layer {telemetry.activeLayer ?? 1}
              </span>
            </div>
            <div style={{ fontSize: 11, color: "#98989f" }}>
              {systemStatus.isElevated ? "Running Elevated (Admin)" : "Standard User Mode"}
            </div>
            <div style={{ display: "flex", gap: 6 }}>
              <button
                type="button"
                className="btn primary"
                style={{ flex: 1, fontSize: 12, padding: "7px 8px" }}
                onClick={() => void invoke("open_wheel_now")}
              >
                <Target size={13} /> Wheel
              </button>
              <button
                type="button"
                className="btn"
                style={{ fontSize: 12, padding: "7px 9px" }}
                onClick={() => void invoke("quit_app")}
                title="Quit Controller Mark 2"
              >
                <Power size={13} />
              </button>
            </div>
          </div>
        </aside>

        {/* Main Content */}
        <main className="content-area">
          {toast && (
            <div
              style={{
                position: "fixed",
                bottom: 18,
                right: 22,
                zIndex: 50,
                background: "rgba(30, 30, 36, 0.96)",
                border: "1px solid rgba(10, 132, 255, 0.45)",
                borderRadius: 10,
                padding: "9px 14px",
                fontSize: 12.5,
                boxShadow: "0 12px 32px rgba(0,0,0,0.45)",
              }}
            >
              {toast}
            </div>
          )}

          {/* TAB 1: OVERVIEW */}
          {tab === "overview" && (
            <>
              {systemStatus.legacy.any_running && (
                <div
                  className="mac-card"
                  style={{
                    borderColor: "rgba(255, 159, 10, 0.45)",
                    background: "linear-gradient(135deg, rgba(255, 159, 10, 0.12), rgba(29, 29, 34, 0.95))",
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "space-between",
                    gap: 16,
                  }}
                >
                  <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
                    <AlertTriangle size={22} color="#ff9f0a" />
                    <div>
                      <div style={{ fontWeight: 600, fontSize: 13.5 }}>
                        Legacy Controller v1 Detected — Mark 2 Mapper Paused Safely
                      </div>
                      <div style={{ fontSize: 12, color: "#c7c7cc", marginTop: 2 }}>
                        Running:{" "}
                        {[
                          systemStatus.legacy.antimicrox_running && "AntiMicroX",
                          systemStatus.legacy.kando_running && "Kando",
                          systemStatus.legacy.voice_py_running && "voice.py",
                        ]
                          .filter(Boolean)
                          .join(", ")}
                        . You can configure and preview live controller inputs right now, or click Activate Mark 2 to take over cleanly.
                      </div>
                    </div>
                  </div>
                  <button type="button" className="btn primary" onClick={handleActivateMark2}>
                    <Play size={13} /> Activate Mark 2
                  </button>
                </div>
              )}

              <div className="grid-4">
                <div className="mac-card">
                  <div style={{ fontSize: 11.5, color: "#98989f" }}>Controller</div>
                  <div style={{ fontSize: 16, fontWeight: 600, marginTop: 6 }}>
                    {telemetry.connected ? "Connected" : "Waiting"}
                  </div>
                  <div style={{ fontSize: 11.5, color: "#5ce67e", marginTop: 4 }}>
                    {profile.name}
                  </div>
                </div>
                <div className="mac-card">
                  <div style={{ fontSize: 11.5, color: "#98989f" }}>Input Mapper (250 Hz)</div>
                  <div style={{ fontSize: 16, fontWeight: 600, marginTop: 6 }}>
                    {mapperActive ? "Active" : "Paused"}
                  </div>
                  <div style={{ fontSize: 11.5, color: "#98989f", marginTop: 4 }}>
                    Native XInput + SendInput
                  </div>
                </div>
                <div className="mac-card">
                  <div style={{ fontSize: 11.5, color: "#98989f" }}>Voice STT (Whisper.cpp)</div>
                  <div style={{ fontSize: 16, fontWeight: 600, marginTop: 6 }}>
                    {modelLoaded ? "Model Loaded" : "Download Needed"}
                  </div>
                  <div style={{ fontSize: 11.5, color: "#5cb3ff", marginTop: 4 }}>
                    LB + {settings.voice_hotkey} ({settings.voice_hotkey_mode})
                  </div>
                </div>
                <div className="mac-card">
                  <div style={{ fontSize: 11.5, color: "#98989f" }}>HidHide Cloak</div>
                  <div style={{ fontSize: 16, fontWeight: 600, marginTop: 6 }}>
                    {hidhideStatus.cloakEnabled === true
                      ? "Cloaked"
                      : hidhideStatus.cliInstalled
                      ? hidhideStatus.isElevated
                        ? "Off"
                        : "Admin to Query"
                      : "Not Installed"}
                  </div>
                  <div style={{ fontSize: 11.5, color: "#98989f", marginTop: 4 }}>
                    {hidhideStatus.devices.length} HID gamepad(s)
                  </div>
                </div>
              </div>

              <div className="grid-2">
                <div className="mac-card">
                  <div className="mac-card-title">Quick Controls</div>
                  <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
                    <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                      <div>
                        <div style={{ fontSize: 13, fontWeight: 500 }}>Controller Mouse & Key Mapper</div>
                        <div style={{ fontSize: 11.5, color: "#98989f" }}>
                          Replaces AntiMicroX (`EasySMX Daily Driver`)
                        </div>
                      </div>
                      <button
                        type="button"
                        className={`mac-switch ${mapperActive ? "on" : ""}`}
                        onClick={handleToggleMapper}
                      />
                    </div>
                    <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                      <div>
                        <div style={{ fontSize: 13, fontWeight: 500 }}>Global {settings.voice_hotkey} Voice Hook</div>
                        <div style={{ fontSize: 11.5, color: "#98989f" }}>
                          Replaces `voice.py` WH_KEYBOARD_LL daemon
                        </div>
                      </div>
                      <button
                        type="button"
                        className={`mac-switch ${f9HookActive ? "on" : ""}`}
                        onClick={handleToggleF9}
                      />
                    </div>
                    <div style={{ display: "flex", gap: 8, flexWrap: "wrap", paddingTop: 4 }}>
                      <button type="button" className="btn" onClick={() => void invoke("open_wheel_now")}>
                        <Target size={13} /> Test Shortcut Wheel
                      </button>
                      <button
                        type="button"
                        className="btn"
                        onClick={() => void invoke("test_voice_cue", { kind: "start" })}
                      >
                        <Volume2 size={13} /> Test Audio Cue
                      </button>
                      {!systemStatus.legacy.any_running && (
                        <button type="button" className="btn" onClick={handleRestoreLegacy}>
                          <Pause size={13} /> Switch Back to Legacy v1
                        </button>
                      )}
                    </div>
                  </div>
                </div>

                <div className="mac-card">
                  <div className="mac-card-title">
                    <span>Unified Rust Architecture</span>
                    <span className="pill green">Single Binary</span>
                  </div>
                  <div style={{ fontSize: 12.5, color: "#c7c7cc", lineHeight: 1.55 }}>
                    <div>• <strong>Gamepad Engine:</strong> 250 Hz in-process XInput (supports Guide button `0x0400`).</div>
                    <div>• <strong>Radial Wheel:</strong> Frameless non-activating Tauri overlay (`Daily Wheel`).</div>
                    <div>• <strong>Voice STT:</strong> Native WASAPI `cpal` + statically linked `whisper.cpp` + `fancy-regex` aliases.</div>
                    <div>• <strong>HidHide & System:</strong> `SetupDi` HID discovery, `ms-gamebar` suppression, self-elevating UAC helper.</div>
                  </div>
                </div>
              </div>

              <div className="mac-card">
                <div className="mac-card-title">
                  <span>Live Activity Feed</span>
                  <Activity size={15} color="#98989f" />
                </div>
                <div
                  style={{
                    maxHeight: 200,
                    overflowY: "auto",
                    display: "flex",
                    flexDirection: "column",
                    gap: 6,
                    fontSize: 12,
                    fontFamily: "ui-monospace, SFMono-Regular, Consolas, monospace",
                  }}
                >
                  {[...logs].reverse().map((l, i) => (
                    <div key={i} style={{ display: "flex", gap: 10, color: "#d1d1d6" }}>
                      <span style={{ color: "#6e6e77" }}>{l.timestamp}</span>
                      <span style={{ color: "#5cb3ff", minWidth: 64 }}>[{l.category}]</span>
                      <span>{l.message}</span>
                    </div>
                  ))}
                </div>
              </div>
            </>
          )}

          {/* TAB 2: CONTROLLER */}
          {tab === "controller" && (
            <>
              <div className="mac-card">
                <div className="mac-card-title">
                  <span>Live EasySMX Visualizer ({profile.name})</span>
                  <div style={{ display: "flex", gap: 8 }}>
                    <input
                      ref={amgpInputRef}
                      type="file"
                      accept=".amgp,.xml"
                      style={{ display: "none" }}
                      onChange={handleAmgpFile}
                    />
                    <button
                      type="button"
                      className="btn"
                      onClick={() => amgpInputRef.current?.click()}
                    >
                      <Upload size={13} /> Import .amgp
                    </button>
                    <button
                      type="button"
                      className="btn"
                      onClick={async () => {
                        const def = await invoke<ControllerProfile>("reset_profile_default");
                        setProfile(def);
                        flash("Reset to EasySMX Daily Driver.");
                      }}
                    >
                      <RotateCcw size={13} /> Reset Default
                    </button>
                    <button
                      type="button"
                      className="btn primary"
                      onClick={() => void handleSaveProfile(profile)}
                    >
                      <Save size={13} /> Save Profile
                    </button>
                  </div>
                </div>
                <div className="grid-2" style={{ alignItems: "center" }}>
                  <GamepadVisualizer telemetry={telemetry} profile={profile} />
                  <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
                    <div className="grid-2">
                      <div>
                        <label style={{ fontSize: 11.5, color: "#98989f" }}>L-Stick Deadzone</label>
                        <input
                          type="number"
                          className="input"
                          value={profile.left_stick.dead_zone}
                          onChange={(e) =>
                            setProfile({
                              ...profile,
                              left_stick: { ...profile.left_stick, dead_zone: Number(e.target.value) },
                            })
                          }
                        />
                      </div>
                      <div>
                        <label style={{ fontSize: 11.5, color: "#98989f" }}>Mouse Speed</label>
                        <input
                          type="number"
                          className="input"
                          value={profile.left_stick.speed_x}
                          onChange={(e) => {
                            const v = Number(e.target.value);
                            setProfile({
                              ...profile,
                              left_stick: { ...profile.left_stick, speed_x: v, speed_y: v },
                            });
                          }}
                        />
                      </div>
                      <div>
                        <label style={{ fontSize: 11.5, color: "#98989f" }}>R-Stick Deadzone</label>
                        <input
                          type="number"
                          className="input"
                          value={profile.right_stick.dead_zone}
                          onChange={(e) =>
                            setProfile({
                              ...profile,
                              right_stick: { ...profile.right_stick, dead_zone: Number(e.target.value) },
                            })
                          }
                        />
                      </div>
                      <div>
                        <label style={{ fontSize: 11.5, color: "#98989f" }}>R-Stick Turbo (ms)</label>
                        <input
                          type="number"
                          className="input"
                          value={profile.right_stick.turbo_interval_ms}
                          onChange={(e) =>
                            setProfile({
                              ...profile,
                              right_stick: {
                                ...profile.right_stick,
                                turbo_interval_ms: Number(e.target.value),
                              },
                            })
                          }
                        />
                      </div>
                      <div>
                        <label style={{ fontSize: 11.5, color: "#98989f" }}>D-Pad Scroll Speed</label>
                        <input
                          type="number"
                          className="input"
                          value={profile.dpad.wheel_speed}
                          onChange={(e) =>
                            setProfile({
                              ...profile,
                              dpad: { ...profile.dpad, wheel_speed: Number(e.target.value) },
                            })
                          }
                        />
                      </div>
                      <div>
                        <label style={{ fontSize: 11.5, color: "#98989f" }}>Trigger Deadzone</label>
                        <input
                          type="number"
                          className="input"
                          value={profile.trigger_dead_zone}
                          onChange={(e) =>
                            setProfile({ ...profile, trigger_dead_zone: Number(e.target.value) })
                          }
                        />
                      </div>
                    </div>
                    {editingLayer === 2 && (
                      <div
                        style={{
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "space-between",
                          padding: "6px 10px",
                          borderRadius: 8,
                          background: "rgba(137, 180, 250, 0.08)",
                          border: "1px solid rgba(137, 180, 250, 0.22)",
                        }}
                      >
                        <span style={{ fontSize: 12 }}>
                          Layer 2 Left Stick = Mouse Scroll (Off = Custom Keys)
                        </span>
                        <button
                          type="button"
                          className={`mac-switch ${profile.layer2.stick_scroll ? "on" : ""}`}
                          onClick={() =>
                            void handleSaveProfile({
                              ...profile,
                              layer2: {
                                ...profile.layer2,
                                stick_scroll: !profile.layer2.stick_scroll,
                              },
                            })
                          }
                          title="Toggle Layer 2 Left Stick between Mouse Scroll and Custom Directional Keys"
                        />
                      </div>
                    )}
                    <div
                      style={{
                        display: "flex",
                        alignItems: "center",
                        justifyContent: "space-between",
                        padding: "6px 10px",
                        borderRadius: 8,
                        background: "rgba(137, 180, 250, 0.08)",
                        border: "1px solid rgba(137, 180, 250, 0.22)",
                      }}
                    >
                      <span style={{ fontSize: 12 }}>
                        Right Stick = Mouse · Left Stick = Arrows
                      </span>
                      <button
                        type="button"
                        className={`mac-switch ${profile.mouse_on_right_stick ? "on" : ""}`}
                        onClick={() =>
                          void handleSaveProfile({
                            ...profile,
                            mouse_on_right_stick: !profile.mouse_on_right_stick,
                          })
                        }
                        title="Toggle which stick controls the Mouse vs Arrow keys"
                      />
                    </div>
                    {editingLayer === 2 && (
                      <div
                        style={{
                          display: "flex",
                          alignItems: "center",
                          justifyContent: "space-between",
                          padding: "6px 10px",
                          borderRadius: 8,
                          background: "rgba(137, 180, 250, 0.08)",
                          border: "1px solid rgba(137, 180, 250, 0.22)",
                        }}
                      >
                        <span style={{ fontSize: 12 }}>
                          Layer 2 Left Stick = Mouse Scroll (Off = Custom Keys)
                        </span>
                        <button
                          type="button"
                          className={`mac-switch ${profile.layer2.stick_scroll ? "on" : ""}`}
                          onClick={() =>
                            void handleSaveProfile({
                              ...profile,
                              layer2: {
                                ...profile.layer2,
                                stick_scroll: !profile.layer2.stick_scroll,
                              },
                            })
                          }
                          title="Toggle Layer 2 Left Stick between Mouse Scroll and Custom Directional Keys"
                        />
                      </div>
                    )}
                    <div
                      style={{
                        display: "flex",
                        alignItems: "center",
                        justifyContent: "space-between",
                        padding: "6px 10px",
                        borderRadius: 8,
                        background: "rgba(137, 180, 250, 0.08)",
                        border: "1px solid rgba(137, 180, 250, 0.22)",
                      }}
                    >
                      <span style={{ fontSize: 12 }}>
                        Layer {editingLayer} D-Pad = Mouse Scroll (Off = Custom Buttons)
                      </span>
                      <button
                        type="button"
                        className={`mac-switch ${
                          (editingLayer === 2 ? profile.layer2.dpad_scroll : profile.dpad_scroll) ? "on" : ""
                        }`}
                        onClick={() =>
                          void handleSaveProfile(
                            editingLayer === 2
                              ? {
                                  ...profile,
                                  layer2: {
                                    ...profile.layer2,
                                    dpad_scroll: !profile.layer2.dpad_scroll,
                                  },
                                }
                              : {
                                  ...profile,
                                  dpad_scroll: !profile.dpad_scroll,
                                }
                          )
                        }
                        title="Toggle D-Pad between Mouse Scroll Wheel and Custom Button Mappings"
                      />
                    </div>
                    <div style={{ fontSize: 11.5, color: "#a6adc8" }}>
                      Raw Telemetry — L: ({telemetry.lx}, {telemetry.ly}) · R: ({telemetry.rx}, {telemetry.ry})
                    </div>
                  </div>
                </div>
              </div>

              <div className="mac-card" style={{ padding: "10px 14px" }}>
                <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: 12 }}>
                  <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
                    <button
                      type="button"
                      className={`btn ${editingLayer === 1 ? "primary" : ""}`}
                      onClick={() => {
                        setCapturingBtn(null);
                        setEditingLayer(1);
                      }}
                    >
                      Layer 1 (Primary)
                    </button>
                    <button
                      type="button"
                      className={`btn ${editingLayer === 2 ? "primary" : ""}`}
                      onClick={() => {
                        setCapturingBtn(null);
                        setEditingLayer(2);
                      }}
                    >
                      Layer 2 (LT Tap Toggle / Hold Dip)
                    </button>
                  </div>
                  <span style={{ fontSize: 11.5, color: "#a6adc8" }}>
                    Active right now: <strong>Layer {telemetry.activeLayer ?? 1}</strong>
                  </span>
                </div>
              </div>

              <div className="mac-card">
                <div className="mac-card-title">
                  <span>
                    {profile.mouse_on_right_stick ? "Left Stick" : "Right Stick"} — Directional Keys (Layer {editingLayer})
                  </span>
                  <span style={{ fontSize: 11.5, color: "#a6adc8", fontWeight: 400 }}>
                    Click any direction and press a key to remap
                  </span>
                </div>
                <div className="grid-4">
                  {(
                    (editingLayer === 2
                      ? [
                          ["stick_up", "Stick Up", profile.layer2.stick_up_label || "PageUp"],
                          ["stick_down", "Stick Down", profile.layer2.stick_down_label || "PageDown"],
                          ["stick_left", "Stick Left", profile.layer2.stick_left_label || "Home"],
                          ["stick_right", "Stick Right", profile.layer2.stick_right_label || "End"],
                        ]
                      : [
                          ["stick_up", "Stick Up", profile.right_stick.up_label || "Up"],
                          ["stick_down", "Stick Down", profile.right_stick.down_label || "Down"],
                          ["stick_left", "Stick Left", profile.right_stick.left_label || "Left"],
                          ["stick_right", "Stick Right", profile.right_stick.right_label || "Right"],
                        ]) as [CaptureTarget, string, string][]
                  ).map(([target, dirLabel, keyLabel]) => {
                    const isCap = capturingBtn === target;
                    return (
                      <button
                        key={target}
                        type="button"
                        className={`btn ${isCap ? "primary" : ""}`}
                        style={{
                          flexDirection: "column",
                          alignItems: "flex-start",
                          gap: 3,
                          padding: "8px 12px",
                        }}
                        onMouseDown={(e) => e.stopPropagation()}
                        onClick={() => setCapturingBtn(isCap ? null : target)}
                      >
                        <span style={{ fontSize: 11, opacity: 0.72 }}>{dirLabel}</span>
                        <span style={{ fontSize: 13, fontWeight: 600 }}>
                          {isCap ? "Press key..." : keyLabel}
                        </span>
                      </button>
                    );
                  })}
                </div>
              </div>

              <div className="mac-card">
                <div className="mac-card-title">
                  <span>Button &amp; Trigger Mappings (Layer {editingLayer})</span>
                  <span style={{ fontSize: 11.5, color: "#a6adc8", fontWeight: 400 }}>
                    Click any button row and press any key or combo (Win, Win+Z, Enter, Backspace, etc.)
                  </span>
                </div>
                <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                  {BUTTON_KEYS.filter(({ key }) => !(editingLayer === 2 && key === "lt")).map(({ key, title }) => {
                    const binding = (
                      editingLayer === 2
                        ? profile.layer2[key as keyof typeof profile.layer2]
                        : profile[key]
                    ) as ButtonBinding;
                    const isCapturing = capturingBtn === key;
                    return (
                      <div
                        key={key}
                        style={{
                          display: "flex",
                          flexDirection: "column",
                          gap: 6,
                          padding: "6px 10px",
                          borderRadius: 8,
                          background: isCapturing ? "rgba(137, 180, 250, 0.14)" : "rgba(49, 50, 68, 0.35)",
                          border: isCapturing ? "1px solid rgba(137, 180, 250, 0.6)" : "1px solid transparent",
                        }}
                      >
                        <div
                          style={{
                            display: "grid",
                            gridTemplateColumns: "170px 1fr 86px 86px",
                            gap: 10,
                            alignItems: "center",
                          }}
                        >
                          <span style={{ fontSize: 12.5, fontWeight: 500 }}>{title}</span>
                          <button
                            type="button"
                            className={`btn ${isCapturing ? "primary" : ""}`}
                            style={{
                              justifyContent: "space-between",
                              padding: "6px 11px",
                              fontSize: 12.5,
                              fontWeight: 600,
                            }}
                            onMouseDown={(e) => e.stopPropagation()}
                            onClick={() => setCapturingBtn(isCapturing ? null : key)}
                            title="Click, then press any keyboard key or shortcut combo"
                          >
                            <span>
                              {isCapturing ? "Press any key or combo..." : binding.label || "Unbound"}
                            </span>
                            <span style={{ fontSize: 10.5, opacity: 0.72, fontWeight: 500 }}>
                              {isCapturing ? "Listening" : "Set Key"}
                            </span>
                          </button>
                          <label style={{ display: "flex", alignItems: "center", gap: 6, fontSize: 12 }}>
                            <input
                              type="checkbox"
                              checked={binding.turbo}
                              onChange={(e) =>
                                setProfile(
                                  editingLayer === 2
                                    ? {
                                        ...profile,
                                        layer2: {
                                          ...profile.layer2,
                                          [key]: { ...binding, turbo: e.target.checked },
                                        },
                                      }
                                    : {
                                        ...profile,
                                        [key]: { ...binding, turbo: e.target.checked },
                                      }
                                )
                              }
                            />
                            Turbo
                          </label>
                          <input
                            type="number"
                            className="input"
                            disabled={!binding.turbo}
                            value={binding.turbo_interval_ms}
                            onChange={(e) =>
                              setProfile(
                                editingLayer === 2
                                  ? {
                                      ...profile,
                                      layer2: {
                                        ...profile.layer2,
                                        [key]: { ...binding, turbo_interval_ms: Number(e.target.value) },
                                      },
                                    }
                                  : {
                                      ...profile,
                                      [key]: { ...binding, turbo_interval_ms: Number(e.target.value) },
                                    }
                              )
                            }
                            title="Turbo interval (ms)"
                          />
                        </div>
                        {isCapturing && (
                          <div
                            style={{ display: "flex", flexWrap: "wrap", gap: 6, paddingLeft: 180 }}
                            onMouseDown={(e) => e.stopPropagation()}
                          >
                            {SPECIAL_ACTIONS.map((sp) => (
                              <button
                                key={sp.label}
                                type="button"
                                className="btn"
                                style={{ padding: "3px 9px", fontSize: 11 }}
                                onClick={() => {
                                  const isDpadKey =
                                    key === "dpad_up" ||
                                    key === "dpad_down" ||
                                    key === "dpad_left" ||
                                    key === "dpad_right";
                                  const next: ControllerProfile =
                                    editingLayer === 2
                                      ? {
                                          ...profile,
                                          layer2: {
                                            ...profile.layer2,
                                            ...(isDpadKey ? { dpad_scroll: false } : {}),
                                            [key]: { ...binding, label: sp.label, action: sp.action },
                                          },
                                        }
                                      : {
                                          ...profile,
                                          ...(isDpadKey ? { dpad_scroll: false } : {}),
                                          [key]: { ...binding, label: sp.label, action: sp.action },
                                        };
                                  setCapturingBtn(null);
                                  void handleSaveProfile(next);
                                }}
                              >
                                {sp.label}
                              </button>
                            ))}
                          </div>
                        )}
                      </div>
                    );
                  })}
                </div>
              </div>
            </>
          )}

          {/* TAB 3: SHORTCUT WHEEL */}
          {tab === "wheel" && currentWheelNode && (
            <div className="mac-card">
              <div className="mac-card-title">
                <span>Daily Wheel Editor (Kando Compatible)</span>
                <div style={{ display: "flex", gap: 8 }}>
                  <button
                    type="button"
                    className="btn"
                    onClick={() => void invoke("open_wheel_now")}
                  >
                    <Target size={13} /> Open Overlay
                  </button>
                  <button
                    type="button"
                    className="btn"
                    onClick={async () => {
                      const def = await invoke<KandoMenuFile>("reset_menus_default");
                      setMenus(def);
                      setWheelPath([]);
                      flash("Reset Daily Wheel to default.");
                    }}
                  >
                    <RotateCcw size={13} /> Reset
                  </button>
                  <button
                    type="button"
                    className="btn primary"
                    onClick={async () => {
                      await invoke("save_menus", { menus });
                      flash("Shortcut Wheel saved.");
                    }}
                  >
                    <Save size={13} /> Save Wheel
                  </button>
                </div>
              </div>

              <div style={{ display: "flex", alignItems: "center", gap: 8, marginBottom: 12, flexWrap: "wrap" }}>
                <button type="button" className="btn" onClick={() => setWheelPath([])}>
                  Root ({menus.menus[0].root.name})
                </button>
                {wheelPath.map((_, idx) => (
                  <button
                    key={idx}
                    type="button"
                    className="btn"
                    onClick={() => setWheelPath(wheelPath.slice(0, idx + 1))}
                  >
                    / Level {idx + 1}
                  </button>
                ))}
                {wheelPath.length > 0 && (
                  <button
                    type="button"
                    className="btn"
                    onClick={() => setWheelPath(wheelPath.slice(0, -1))}
                  >
                    Back
                  </button>
                )}
                <button
                  type="button"
                  className="btn success"
                  style={{ marginLeft: "auto" }}
                  onClick={() =>
                    updateWheelChildren((children) => [
                      ...children,
                      {
                        name: "New Shortcut",
                        icon: "apps",
                        iconTheme: "material-symbols-rounded",
                        type: "button",
                        selectWorkflow: {
                          actions: [
                            { type: "close-menu" },
                            { type: "simulate-hotkey", hotkey: "ControlLeft+KeyC" },
                          ],
                        },
                      },
                    ])
                  }
                >
                  <Plus size={13} /> Add Slice
                </button>
              </div>

              <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                {(currentWheelNode.children ?? []).map((child, idx) => {
                  const hkAction = child.selectWorkflow?.actions.find(
                    (a) => a.type === "simulate-hotkey"
                  );
                  return (
                    <div
                      key={idx}
                      style={{
                        display: "grid",
                        gridTemplateColumns: "180px 105px 1fr 80px 140px",
                        gap: 8,
                        alignItems: "center",
                        padding: "8px 10px",
                        borderRadius: 8,
                        background: "rgba(255,255,255,0.03)",
                      }}
                    >
                      <input
                        className="input"
                        value={child.name}
                        onChange={(e) =>
                          updateWheelChildren((arr) =>
                            arr.map((it, i) => (i === idx ? { ...it, name: e.target.value } : it))
                          )
                        }
                      />
                      <span className={`pill ${child.type === "submenu" ? "blue" : ""}`}>
                        {child.type}
                      </span>
                      {child.type === "button" ? (
                        <input
                          className="input"
                          value={hkAction?.hotkey ?? ""}
                          placeholder="e.g. ControlLeft+KeyC"
                          onChange={(e) =>
                            updateWheelChildren((arr) =>
                              arr.map((it, i) => {
                                if (i !== idx) return it;
                                const acts = (it.selectWorkflow?.actions ?? []).filter(
                                  (a) => a.type !== "simulate-hotkey"
                                );
                                acts.push({ type: "simulate-hotkey", hotkey: e.target.value });
                                return {
                                  ...it,
                                  selectWorkflow: {
                                    ...it.selectWorkflow,
                                    actions: acts,
                                  },
                                };
                              })
                            )
                          }
                        />
                      ) : (
                        <span style={{ fontSize: 12, color: "#98989f" }}>
                          {child.children?.length ?? 0} sub-items
                        </span>
                      )}
                      <input
                        type="number"
                        className="input"
                        placeholder="Auto"
                        value={child.angle ?? ""}
                        onChange={(e) =>
                          updateWheelChildren((arr) =>
                            arr.map((it, i) =>
                              i === idx
                                ? {
                                    ...it,
                                    angle: e.target.value === "" ? undefined : Number(e.target.value),
                                  }
                                : it
                            )
                          )
                        }
                        title="Optional fixed degree angle (0=top)"
                      />
                      <div style={{ display: "flex", gap: 6, justifyContent: "flex-end" }}>
                        {child.type === "submenu" && (
                          <button
                            type="button"
                            className="btn"
                            onClick={() => setWheelPath([...wheelPath, idx])}
                          >
                            Open
                          </button>
                        )}
                        <button
                          type="button"
                          className="btn danger"
                          onClick={() =>
                            updateWheelChildren((arr) => arr.filter((_, i) => i !== idx))
                          }
                        >
                          <Trash2 size={13} />
                        </button>
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          )}

          {/* TAB 4: VOICE STT */}
          {tab === "voice" && (
            <>
              <div className="mac-card">
                <div className="mac-card-title">
                  <span>Whisper Models (Local Rust `whisper.cpp`)</span>
                  <span className={`pill ${modelLoaded ? "green" : "amber"}`}>
                    {modelLoaded ? "Active in RAM" : "Not Loaded"}
                  </span>
                </div>
                {downloadProg && !downloadProg.done && (
                  <div style={{ marginBottom: 12 }}>
                    <div style={{ fontSize: 12, marginBottom: 4 }}>
                      Downloading {downloadProg.preset}: {downloadProg.percent.toFixed(1)}%
                    </div>
                    <div style={{ height: 6, borderRadius: 99, background: "rgba(255,255,255,0.1)", overflow: "hidden" }}>
                      <div style={{ width: `${downloadProg.percent}%`, height: "100%", background: "#0a84ff" }} />
                    </div>
                  </div>
                )}
                <div className="grid-2">
                  {modelPresets.map((m) => (
                    <div
                      key={m.id}
                      style={{
                        padding: 12,
                        borderRadius: 10,
                        background: "rgba(255,255,255,0.03)",
                        border:
                          settings.voice_model === m.id
                            ? "1px solid rgba(10,132,255,0.5)"
                            : "1px solid var(--mac-border)",
                        display: "flex",
                        justifyContent: "space-between",
                        alignItems: "center",
                      }}
                    >
                      <div>
                        <div style={{ fontSize: 13, fontWeight: 600 }}>{m.label}</div>
                        <div style={{ fontSize: 11.5, color: "#98989f" }}>
                          {m.filename} · ~{m.sizeMb} MB
                        </div>
                      </div>
                      {m.installed ? (
                        <button
                          type="button"
                          className={`btn ${settings.voice_model === m.id ? "primary" : ""}`}
                          onClick={() =>
                            void handleSaveSettings({ ...settings, voice_model: m.id })
                          }
                        >
                          {settings.voice_model === m.id ? "Selected" : "Use"}
                        </button>
                      ) : (
                        <button
                          type="button"
                          className="btn"
                          onClick={() => {
                            void invoke("download_whisper_model", { preset: m.id }).then(() =>
                              handleSaveSettings({ ...settings, voice_model: m.id })
                            );
                          }}
                        >
                          <Download size={13} /> Download
                        </button>
                      )}
                    </div>
                  ))}
                </div>
              </div>

              <div className="mac-card">
                <div className="mac-card-title">
                  <span>Dictation & Audio Settings</span>
                  <button
                    type="button"
                    className="btn primary"
                    onClick={() => void handleSaveSettings(settings)}
                  >
                    <Save size={13} /> Save Settings
                  </button>
                </div>
                <div className="grid-3">
                  <div>
                    <label style={{ fontSize: 11.5, color: "#98989f" }}>Microphone</label>
                    <select
                      className="input"
                      value={settings.voice_input_device ?? ""}
                      onChange={(e) =>
                        setSettings({
                          ...settings,
                          voice_input_device: e.target.value || null,
                        })
                      }
                    >
                      <option value="">System Default</option>
                      {inputDevices.map((d) => (
                        <option key={d} value={d}>
                          {d}
                        </option>
                      ))}
                    </select>
                  </div>
                  <div>
                    <label style={{ fontSize: 11.5, color: "#98989f" }}>Keyboard Hotkey</label>
                    <input
                      className="input"
                      value={settings.voice_hotkey}
                      onChange={(e) =>
                        setSettings({ ...settings, voice_hotkey: e.target.value })
                      }
                    />
                  </div>
                  <div>
                    <label style={{ fontSize: 11.5, color: "#98989f" }}>Trigger Mode</label>
                    <select
                      className="input"
                      value={settings.voice_hotkey_mode}
                      onChange={(e) =>
                        setSettings({
                          ...settings,
                          voice_hotkey_mode: e.target.value as "hold" | "toggle",
                        })
                      }
                    >
                      <option value="hold">Hold to Speak (Push-to-Talk)</option>
                      <option value="toggle">Toggle Start / Stop</option>
                    </select>
                  </div>
                  <div>
                    <label style={{ fontSize: 11.5, color: "#98989f" }}>Output Method</label>
                    <select
                      className="input"
                      value={settings.voice_output_method}
                      onChange={(e) =>
                        setSettings({
                          ...settings,
                          voice_output_method: e.target.value as AppSettings["voice_output_method"],
                        })
                      }
                    >
                      <option value="paste">Paste (Clipboard + Ctrl+V)</option>
                      <option value="terminal-paste">Terminal Paste (Ctrl+Shift+V)</option>
                      <option value="type">Type Unicode Keystrokes</option>
                      <option value="type-and-clipboard">Type Unicode Keystrokes + Clipboard</option>
                      <option value="clipboard">Clipboard Only</option>
                    </select>
                  </div>
                  <div>
                    <label style={{ fontSize: 11.5, color: "#98989f" }}>
                      Cue Volume ({Math.round(settings.voice_beep_volume * 100)}%)
                    </label>
                    <input
                      type="range"
                      min="0"
                      max="0.5"
                      step="0.01"
                      value={settings.voice_beep_volume}
                      onChange={(e) =>
                        setSettings({ ...settings, voice_beep_volume: Number(e.target.value) })
                      }
                      style={{ width: "100%", marginTop: 8 }}
                    />
                  </div>
                  <div>
                    <label style={{ fontSize: 11.5, color: "#98989f" }}>Language / Beam Size</label>
                    <div style={{ display: "flex", gap: 6 }}>
                      <input
                        className="input"
                        value={settings.voice_language}
                        onChange={(e) =>
                          setSettings({ ...settings, voice_language: e.target.value })
                        }
                        title="en or auto"
                      />
                      <input
                        type="number"
                        className="input"
                        value={settings.voice_beam_size}
                        onChange={(e) =>
                          setSettings({ ...settings, voice_beam_size: Number(e.target.value) })
                        }
                        title="Beam size (1-8)"
                      />
                    </div>
                  </div>
                </div>
              </div>

              <div className="mac-card">
                <div className="mac-card-title">Recent Dictations</div>
                {transcripts.length === 0 ? (
                  <div style={{ fontSize: 12.5, color: "#98989f" }}>
                    Hold <strong>LB</strong> on your controller or <strong>{settings.voice_hotkey}</strong> to dictate.
                  </div>
                ) : (
                  <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                    {[...transcripts].reverse().map((t, i) => (
                      <div
                        key={i}
                        style={{
                          padding: 10,
                          borderRadius: 8,
                          background: "rgba(255,255,255,0.03)",
                          fontSize: 12.5,
                        }}
                      >
                        <div style={{ display: "flex", justifyContent: "space-between", color: "#98989f", fontSize: 11 }}>
                          <span>{t.timestamp} · {t.duration_s.toFixed(1)}s</span>
                          <span>{t.inserted ? "Inserted" : "Copied"}</span>
                        </div>
                        <div style={{ marginTop: 4, fontWeight: 500 }}>{t.final_text}</div>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </>
          )}

          {/* TAB 5: VOICE ALIASES */}
          {tab === "aliases" && (
            <>
              <div className="mac-card">
                <div className="mac-card-title">
                  <span>Live Alias Preview Sandbox</span>
                  <Sparkles size={15} color="#0a84ff" />
                </div>
                <div className="grid-2">
                  <div>
                    <label style={{ fontSize: 11.5, color: "#98989f" }}>Spoken Transcript Input</label>
                    <input
                      className="input"
                      value={sandboxIn}
                      onChange={(e) => setSandboxIn(e.target.value)}
                    />
                  </div>
                  <div>
                    <label style={{ fontSize: 11.5, color: "#98989f" }}>Aliased Output</label>
                    <input
                      className="input"
                      readOnly
                      value={sandboxOut}
                      style={{ color: "#5ce67e", fontFamily: "ui-monospace, Consolas, monospace" }}
                    />
                  </div>
                </div>
              </div>

              <div className="mac-card">
                <div className="mac-card-title">
                  <span>Symbol & CLI Aliases ({Object.keys(aliases.aliases).length} rules)</span>
                  <div style={{ display: "flex", gap: 8 }}>
                    <button
                      type="button"
                      className="btn"
                      onClick={async () => {
                        const def = await invoke<AliasConfig>("reset_aliases_default");
                        setAliases(def);
                        flash("Reset aliases to default.");
                      }}
                    >
                      <RotateCcw size={13} /> Reset
                    </button>
                    <button
                      type="button"
                      className="btn primary"
                      onClick={async () => {
                        await invoke("save_aliases", { aliases });
                        flash("Voice aliases saved.");
                      }}
                    >
                      <Save size={13} /> Save Aliases
                    </button>
                  </div>
                </div>

                <div className="grid-2" style={{ marginBottom: 12 }}>
                  <div>
                    <label style={{ fontSize: 11.5, color: "#98989f" }}>Hotwords (comma-separated)</label>
                    <input
                      className="input"
                      value={aliases.hotwords.join(", ")}
                      onChange={(e) =>
                        setAliases({
                          ...aliases,
                          hotwords: e.target.value
                            .split(",")
                            .map((s) => s.trim())
                            .filter(Boolean),
                        })
                      }
                    />
                  </div>
                  <div>
                    <label style={{ fontSize: 11.5, color: "#98989f" }}>Whisper Initial Prompt</label>
                    <input
                      className="input"
                      value={aliases.initial_prompt ?? ""}
                      onChange={(e) =>
                        setAliases({ ...aliases, initial_prompt: e.target.value })
                      }
                    />
                  </div>
                </div>

                <div style={{ display: "flex", gap: 8, marginBottom: 12 }}>
                  <div style={{ position: "relative", flex: 1 }}>
                    <Search size={13} style={{ position: "absolute", left: 10, top: 10, color: "#98989f" }} />
                    <input
                      className="input"
                      style={{ paddingLeft: 28 }}
                      placeholder="Filter aliases (e.g. slash, agy, bracket)..."
                      value={aliasSearch}
                      onChange={(e) => setAliasSearch(e.target.value)}
                    />
                  </div>
                  <input
                    className="input"
                    style={{ width: 200 }}
                    placeholder="Spoken phrase"
                    value={newAliasPhrase}
                    onChange={(e) => setNewAliasPhrase(e.target.value)}
                  />
                  <input
                    className="input"
                    style={{ width: 120 }}
                    placeholder="Symbol/text"
                    value={newAliasVal}
                    onChange={(e) => setNewAliasVal(e.target.value)}
                  />
                  <button
                    type="button"
                    className="btn success"
                    onClick={() => {
                      if (!newAliasPhrase) return;
                      setAliases({
                        ...aliases,
                        aliases: { ...aliases.aliases, [newAliasPhrase]: newAliasVal },
                      });
                      setNewAliasPhrase("");
                      setNewAliasVal("");
                    }}
                  >
                    <Plus size={13} /> Add
                  </button>
                </div>

                <div style={{ maxHeight: 280, overflowY: "auto", display: "flex", flexDirection: "column", gap: 6 }}>
                  {filteredAliases.map(([phrase, val]) => (
                    <div
                      key={phrase}
                      style={{
                        display: "grid",
                        gridTemplateColumns: "1fr 160px 44px",
                        gap: 8,
                        alignItems: "center",
                        padding: "5px 8px",
                        borderRadius: 7,
                        background: "rgba(255,255,255,0.03)",
                      }}
                    >
                      <span style={{ fontSize: 12.5, fontFamily: "ui-monospace, Consolas, monospace" }}>
                        {JSON.stringify(phrase)}
                      </span>
                      <input
                        className="input"
                        value={val}
                        onChange={(e) =>
                          setAliases({
                            ...aliases,
                            aliases: { ...aliases.aliases, [phrase]: e.target.value },
                          })
                        }
                      />
                      <button
                        type="button"
                        className="btn danger"
                        style={{ padding: 6 }}
                        onClick={() => {
                          const copy = { ...aliases.aliases };
                          delete copy[phrase];
                          setAliases({ ...aliases, aliases: copy });
                        }}
                      >
                        <Trash2 size={12} />
                      </button>
                    </div>
                  ))}
                </div>
              </div>
            </>
          )}

          {/* TAB 6: HIDHIDE & SYSTEM */}
          {tab === "system" && (
            <>
              <div className="mac-card">
                <div className="mac-card-title">
                  <span>HidHide Device Firewall</span>
                  <div style={{ display: "flex", gap: 8 }}>
                    <button type="button" className="btn" onClick={refreshSys}>
                      <RefreshCw size={13} /> Refresh
                    </button>
                    <button
                      type="button"
                      className="btn primary"
                      onClick={async () => {
                        try {
                          const res = await invoke<any>("apply_hidhide_setup");
                          applySysResult(res);
                          flash("HidHide configured for Controller Mark 2.");
                        } catch (err) {
                          flash(`HidHide error: ${err}`);
                        }
                      }}
                    >
                      <Shield size={13} /> Whitelist Mark 2 & Cloak
                    </button>
                  </div>
                </div>

                <div style={{ display: "flex", gap: 10, marginBottom: 14, flexWrap: "wrap" }}>
                  <span className={`pill ${hidhideStatus.cliInstalled ? "green" : "red"}`}>
                    HidHideCLI: {hidhideStatus.cliInstalled ? "Installed" : "Missing"}
                  </span>
                  <span className={`pill ${hidhideStatus.cloakEnabled ? "green" : "amber"}`}>
                    Cloak:{" "}
                    {hidhideStatus.cloakEnabled === null
                      ? "Click Refresh after Elevation"
                      : hidhideStatus.cloakEnabled
                      ? "ON"
                      : "OFF"}
                  </span>
                  {hidhideStatus.cliInstalled && (
                    <>
                      <button
                        type="button"
                        className="btn"
                        onClick={async () => {
                          const res = await invoke<any>("hidhide_set_cloak", { enable: true });
                          applySysResult(res);
                        }}
                      >
                        Cloak ON
                      </button>
                      <button
                        type="button"
                        className="btn"
                        onClick={async () => {
                          const res = await invoke<any>("hidhide_set_cloak", { enable: false });
                          applySysResult(res);
                        }}
                      >
                        Cloak OFF
                      </button>
                    </>
                  )}
                </div>

                <div style={{ display: "flex", flexDirection: "column", gap: 8 }}>
                  {hidhideStatus.devices.length === 0 ? (
                    <div style={{ fontSize: 12.5, color: "#98989f" }}>
                      No HID game controllers detected via SetupDi right now.
                    </div>
                  ) : (
                    hidhideStatus.devices.map((dev) => (
                      <div
                        key={dev.instanceId}
                        style={{
                          display: "flex",
                          justifyContent: "space-between",
                          alignItems: "center",
                          padding: "8px 12px",
                          borderRadius: 8,
                          background: "rgba(255,255,255,0.03)",
                        }}
                      >
                        <div>
                          <div style={{ fontSize: 13, fontWeight: 500 }}>{dev.friendlyName}</div>
                          <div style={{ fontSize: 11, color: "#98989f", fontFamily: "ui-monospace, Consolas, monospace" }}>
                            {dev.instanceId}
                          </div>
                        </div>
                        <div style={{ display: "flex", gap: 8 }}>
                          <button
                            type="button"
                            className="btn"
                            onClick={async () => {
                              const res = await invoke<any>("hidhide_set_device", {
                                instanceId: dev.instanceId,
                                hide: !dev.hidden,
                              });
                              applySysResult(res);
                            }}
                          >
                            {dev.hidden ? "Unhide" : "Hide"}
                          </button>
                        </div>
                      </div>
                    ))
                  )}
                </div>
              </div>

              <div className="mac-card">
                <div className="mac-card-title">
                  <span>Windows Integration & Startup</span>
                  <Cpu size={15} color="#98989f" />
                </div>
                <div style={{ display: "flex", flexDirection: "column", gap: 12 }}>
                  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                    <div>
                      <div style={{ fontSize: 13, fontWeight: 500 }}>
                        Silence `ms-gamebar` Popups
                      </div>
                      <div style={{ fontSize: 11.5, color: "#98989f" }}>
                        Redirects `ms-gamebar*` protocols to `systray.exe` when pressing Guide button.
                      </div>
                    </div>
                    <button
                      type="button"
                      className={`mac-switch ${systemStatus.msGamebarSilenced ? "on" : ""}`}
                      onClick={async () => {
                        const res = await invoke<any>("set_ms_gamebar", {
                          enable: !systemStatus.msGamebarSilenced,
                        });
                        applySysResult(res);
                      }}
                    />
                  </div>

                  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                    <div>
                      <div style={{ fontSize: 13, fontWeight: 500 }}>
                        Elevated Logon Startup Task (`Controller Mark 2 Elevated`)
                      </div>
                      <div style={{ fontSize: 11.5, color: "#98989f" }}>
                        Auto-starts elevated on logon so controller + voice work inside Task Manager & Admin apps.
                      </div>
                    </div>
                    <button
                      type="button"
                      className={`mac-switch ${systemStatus.startupTaskRegistered ? "on" : ""}`}
                      onClick={async () => {
                        const res = await invoke<any>("set_startup_task", {
                          enable: !systemStatus.startupTaskRegistered,
                        });
                        applySysResult(res);
                      }}
                    />
                  </div>

                  <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
                    <div>
                      <div style={{ fontSize: 13, fontWeight: 500 }}>Start Minimized to Tray</div>
                      <div style={{ fontSize: 11.5, color: "#98989f" }}>
                        Hide main dashboard window on launch.
                      </div>
                    </div>
                    <button
                      type="button"
                      className={`mac-switch ${settings.start_minimized ? "on" : ""}`}
                      onClick={() =>
                        void handleSaveSettings({
                          ...settings,
                          start_minimized: !settings.start_minimized,
                        })
                      }
                    />
                  </div>

                  <div
                    style={{
                      marginTop: 6,
                      padding: 10,
                      borderRadius: 8,
                      background: "rgba(255,255,255,0.03)",
                      fontSize: 11.5,
                      color: "#98989f",
                      lineHeight: 1.6,
                    }}
                  >
                    <div><strong>Executable:</strong> {systemStatus.exePath}</div>
                    <div><strong>Config Directory:</strong> {systemStatus.configDir}</div>
                    <div><strong>Models Directory:</strong> {systemStatus.modelsDir}</div>
                  </div>
                </div>
              </div>
            </>
          )}
        </main>
      </div>
    </div>
  );
};
