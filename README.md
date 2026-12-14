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
- **Offline Voice Dictation & Aliases** (`src-tauri/src/voice.rs`, `aliases.rs`, `VoiceHud.tsx`)
  - WASAPI microphone capture (`cpal`) with multi-tone audio cues and local `whisper-rs` (`whisper.cpp`) speech-to-text inference.
  - Hold-to-Speak via `LB` or global `F9` (`WH_KEYBOARD_LL`), `fancy-regex` alias expansion (`alias.json`), Win32 Clipboard/Unicode text insertion, and a floating Voice HUD pill.
- **HidHide & Windows System Integration** (`src-tauri/src/hidhide.rs`, `system.rs`)
  - Win32 `SetupDiGetClassDevsW` HID controller discovery and `HidHideCLI.exe` integration (with built-in `--elevated-op` UAC helper).
  - `ms-gamebar` popup suppression and Windows Startup task management.

---

## Default Controller Mappings (`EasySMX Daily Driver`)

| Input | Action | Notes |
| --- | --- | --- |
| **Left Stick** | Mouse cursor | `precision` curve, speed `65`, `deadZone` `4500`, `maxZone` `32000` |
| **Right Stick** | Arrow keys (`Up/Right/Down/Left`) | `deadZone` `14000`, Turbo `180 ms` |
| **D-Pad** | Mouse scroll wheel | 8-way vertical & horizontal (`wheelspeed` `12`) |
| **RT / LT** | Left Click / Right Click | `deadZone` `2000`; inside Shortcut Wheel, `LT` goes back one level |
| **A / B / X / Y** | `Enter` / `Escape` / `Backspace` / `Space` | `X` has Turbo `140 ms`; `B` closes Shortcut Wheel |
| **LB / RB** | **Voice Hold (STT)** / `Tab` | Hold `LB` (or `F9`) to speak, release to transcribe & paste |
| **L3 / R3** *(M1 / M2 paddles)* | `Shift` / `Ctrl` | Hold for capitals & shortcuts |
| **View (Back)** | Toggle **Daily Wheel** | Also triggered by `Ctrl+Alt+Space`; works over RDP |
| **Menu (Start)** | `Alt + Tab` | Window switcher |
| **Guide** *(center button)* | Middle Click | Supported directly via `XInputGetStateEx` |

---

## Config & Model Locations

- **Settings, Profile, Wheel & Aliases:** `%APPDATA%\ControllerMark2\` (`settings.json`, `profile.json`, `menus.json`, `alias.json`)
- **Whisper GGML Models:** `%LOCALAPPDATA%\ControllerMark2\models\` (pre-cached with `ggml-small-q5_1.bin`)

---

## Development

```bash
npm install
npm run tauri dev
```

To build the production executable:

```bash
npm run tauri build
```
