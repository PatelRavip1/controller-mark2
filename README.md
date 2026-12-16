# Controller Mark 2

**Controller Mark 2** is a single-binary Rust + Tauri v2 Windows desktop application (`controller-mark2.exe`) that turns an XInput game controller into a complete desktop mouse/keyboard input device, radial shortcut launcher, and offline voice-to-text dictation system.

---

## Features

- **250 Hz XInput Gamepad Mapper** (`src-tauri/src/gamepad.rs`, `input_sim.rs`)
  - Native 250 Hz XInput polling (`xinput1_4.dll` `XInputGetStateEx`, including Guide button support) with Win32 `SendInput` simulation.
  - Preloaded with the `EasySMX Daily Driver` profile and `.amgp` XML profile import.
- **Radial Shortcut Wheel** (`src-tauri/src/wheel.rs`, `src/windows/WheelOverlay.tsx`)
  - Frameless, transparent, non-focus-stealing (`WS_EX_NOACTIVATE`) radial shortcut overlay.
  - Preloaded with `Daily Wheel` (including nested ergonomic letter keyboards), toggled via `View` or `Ctrl+Alt+Space`, with `LT` / Right-Click back navigation.
- **Offline Voice Dictation, Shortcut Builder & Aliases** (`src-tauri/src/voice.rs`, `aliases.rs`, `VoiceHud.tsx`)
  - WASAPI microphone capture (`cpal`) with multi-tone audio cues and local `whisper-rs` (`whisper.cpp`) speech-to-text with Vulkan GPU acceleration, silence trimming, and repetition-loop collapse.
  - **Model Presets:** `large-v3-turbo-q5_0` (574 MB), `small-q5_1` (190 MB), `small` (488 MB), `base.en` (148 MB), and `tiny.en` (78 MB).
  - **Layer 1 Dictation (`LB` / `F9`):** Hold-to-speak with `fancy-regex` alias expansion (`alias.json`) and 5 output modes (`Paste`, `Terminal Paste`, `Type Unicode Keystrokes`, `Type Unicode Keystrokes + Clipboard`, `Clipboard Only`).
  - **Layer 2 Interactive Shortcut Builder (`LB` on Layer 2):** Tap once to toggle hands-free VAD key building (letters, numbers, `F1`–`F24`, 30+ symbols, modifiers, and named shortcuts from `voice_shortcuts.json`), with live Voice HUD status (`Checking…`, `Missed: …`), `A`/`Enter` to execute, `X`/`Backspace` to undo, and `B`/`Escape` to cancel.
- **HidHide & Windows System Integration** (`src-tauri/src/hidhide.rs`, `system.rs`)
  - Win32 `SetupDiGetClassDevsW` HID controller discovery and `HidHideCLI.exe` integration (with built-in `--elevated-op` UAC helper).
  - `ms-gamebar` popup suppression and Windows Startup task management.

---

## Default Controller Mappings (`EasySMX Daily Driver`)

| Input | Action | Notes |
| --- | --- | --- |
| **Left Stick** | Mouse cursor | `precision` curve, speed `65`, `deadZone` `4500`, `maxZone` `32000` (Layer 2: Mouse scroll) |
| **Right Stick** | Arrow keys (`Up/Right/Down/Left`) | `deadZone` `14000`, Turbo `180 ms` (Layer 2: `PageUp`/`End`/`PageDown`/`Home`) |
| **D-Pad** | Mouse scroll wheel | 8-way vertical & horizontal (`wheel_speed` `4`, `interval_ms` `28`; Layer 2: Arrow keys) |
| **RT / LT** | Left Click / **Layer Toggle / Dip** | `deadZone` `2000`; tap `LT` to toggle Layer 1/2 (shows HUD toast), hold `LT` to quick-dip; inside Shortcut Wheel, `LT` goes back one level |
| **A / B / X / Y** | `Enter` / `Escape` / `Backspace` / `Alt` | `X` has Turbo `75 ms`; `B` closes Shortcut Wheel (Layer 2: `Ctrl` / `Shift` / `Backspace` / `Alt`) |
| **LB / RB** | **Voice Hold (STT)** / `Tab` | Layer 1: Hold `LB` (or `F9`) to dictate. Layer 2: Tap `LB` for **Shortcut Builder** (`A` = Run, `X` = Undo, `B` = Cancel) |
| **L3 / R3** | Right Click / **Shortcut Wheel** | `R3` toggles **Daily Wheel** (Layer 2: `R3` = `Ctrl+S`) |
| **View (Back)** | `Delete` | Layer 2: `Alt+Left` |
| **Menu (Start)** | `Win` | Layer 2: `Alt+Right` |
| **Guide** *(center button)* | Middle Click | Supported directly via `XInputGetStateEx` (Layer 2: `Ctrl+T`) |

---

## Config & Model Locations

- **Settings, Profile, Wheel & Aliases:** `%APPDATA%\ControllerMark2\` (`settings.json`, `profile.json`, `menus.json`, `alias.json`; seeded from `src-tauri/defaults/`)
- **Voice Shortcuts:** `voice_shortcuts.json` (live-reloaded from the app/project root)
- **Whisper GGML Models:** `%LOCALAPPDATA%\ControllerMark2\models\` (defaults to `ggml-large-v3-turbo-q5_0.bin` with `Type Unicode Keystrokes + Clipboard`; also supports `ggml-small-q5_1.bin`, `ggml-small.bin`, `ggml-base.en.bin`, `ggml-tiny.en.bin`)

---

## Development

See [DEV_MODE.md](DEV_MODE.md) for the full MSVC/Tauri workflow:

```powershell
.\scripts\with_msvc.bat npm.cmd run tauri dev
```

To build the standalone production executable:

```powershell
.\scripts\with_msvc.bat npm.cmd run tauri build
Copy-Item "$env:CARGO_TARGET_DIR\release\controller-mark2.exe" ".\controller-mark2.exe" -Force
```
